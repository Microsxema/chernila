//! Хранилище: пространства, дела, заметки, вишлист, долги, стикеры, зоны, закреплённое, холст.

use crate::text::*;
use crate::{Problem, Result};
use base64::Engine;
use chrono::{Local, NaiveDateTime};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Объект JSON с сохранением порядка ключей.
pub type Obj = Map<String, Value>;

/// Цвета пространств (палитра Flexoki); пространству назначается один из них.
pub const COLORS: [&str; 8] = ["#da702c", "#4385be", "#879a39", "#8b7ec8", "#ce5d97", "#d0a215", "#3aa99f", "#878580"];
/// Виды записей вишлиста: Nintendo, игра, вещь.
pub const KINDS: [&str; 3] = ["nintendo", "game", "thing"];
/// Состояния записи вишлиста: хочу, играю, пройдено, позже, куплено.
pub const STATES: [&str; 5] = ["want", "playing", "done", "later", "bought"];
/// Отдельная вещь (ref — её адрес) или целая панель.
pub const PIN_KINDS: [&str; 9] = ["server", "tunnel", "project", "client", "servers", "tunnels", "projects", "system", "controls"];
/// Предел размера картинки, 20 МБ.
pub const MAX_IMAGE: usize = 20 * 1024 * 1024;
/// Содержимое .gitignore в папке данных: временные файлы, ключи и .env никогда не попадают в git.
pub const IGNORE: &str = "*.tmp\n*.broken\n*.pem\n*.key\nid_rsa*\nid_ed25519*\n.env\n";

/// Колонки задач по умолчанию, пока пользователь не менял их.
fn default_columns() -> Vec<Value> {
    vec![json!({"id": "todo", "name": "к выполнению"}), json!({"id": "doing", "name": "в работе"}), json!({"id": "done", "name": "выполнено"})]
}

/// Короткий уникальный номер записи: 10 символов от случайного UUID.
pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..10].to_string()
}

/// Запись JSON так же, как Python: `indent=1`, без экранирования не-ASCII, перевод строки в конце.
pub fn to_text<T: Serialize + ?Sized>(data: &T) -> Result<String> {
    to_text_indent(data, b" ")
}

/// То же с другим отступом (в Python `indent=4`).
pub fn to_text_indent<T: Serialize + ?Sized>(data: &T, indent: &[u8]) -> Result<String> {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(indent);
    data.serialize(&mut serde_json::Serializer::with_formatter(&mut out, formatter))?;
    out.push(b'\n');
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Поле «id» записи или пустая строка.
fn id_of(v: &Value) -> &str {
    v.get("id").and_then(Value::as_str).unwrap_or("")
}

/// Записать поле в JSON-объект; для не-объектов ничего не делает.
fn set(v: &mut Value, key: &str, x: Value) {
    if let Some(o) = v.as_object_mut() {
        o.insert(key.to_string(), x);
    }
}

/// Поле записи как текст (пустая строка, если поля нет).
fn text_of(v: &Value, key: &str) -> String {
    v.get(key).map(pystr).unwrap_or_default()
}

/// Поле, которое передано и не равно null (аргумент «не задан» в Python).
fn given<'a>(fields: &'a Obj, key: &str) -> Option<&'a Value> {
    fields.get(key).filter(|v| !v.is_null())
}

/// Прямоугольник [x, y, ширина, высота] из первых четырёх чисел; отрицательные значения обрезаются до нуля.
fn box_of(values: &[Value]) -> Result<Vec<Value>> {
    values.iter().take(4).map(|v| Ok(Value::from(to_int(v)?.max(0)))).collect()
}

/// Разобрать картинку из base64: принимает любой мусор между символами и любые варианты отступа «=».
fn decode_image(data: &str) -> Result<Vec<u8>> {
    use base64::engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig};
    let engine = GeneralPurpose::new(&base64::alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent));
    let clean: String = data.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/')).collect();
    engine.decode(clean).map_err(|_| Problem::new("Картинка повреждена"))
}

/// Настоящий путь папки (без ссылок); если не получилось, путь как есть.
fn resolve_dir(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Хранилище данных стола: обычные папки и JSON-файлы в корне (`root`, по умолчанию ~/Desk), без базы данных.
pub struct Store {
    pub root: PathBuf,
}

impl Store {
    /// Открыть хранилище; создаёт корневую папку и .gitignore, если их ещё нет.
    pub fn new(root: impl AsRef<Path>) -> Result<Store> {
        let store = Store { root: root.as_ref().to_path_buf() };
        fs::create_dir_all(&store.root)?;
        let ignore = store.root.join(".gitignore");
        if !ignore.exists() {
            fs::write(&ignore, IGNORE)?;
        }
        if store.spaces()?.is_empty() {
            store.add_space("Личное")?;
        }
        Ok(store)
    }

    // --- файлы

    /// Прочитать JSON-файл. Нет файла — пустой список или объект. Битый файл (или с неверным типом) не затирается: переименовывается в «имя.<номер>.broken», вместо него читается пустое значение.
    fn read(&self, path: &Path, want_array: bool) -> Result<Value> {
        let default = if want_array { json!([]) } else { json!({}) };
        let text = match fs::read_to_string(path) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(default),
            Err(e) if e.kind() == std::io::ErrorKind::InvalidData => None,
            Err(e) => return Err(e.into()),
        };
        match text.and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            Some(v) if v.is_array() == want_array && (v.is_array() || v.is_object()) => Ok(v),
            _ => {
                // испорченный файл не затираем: откладываем в сторону
                let name = path.file_name().unwrap().to_string_lossy();
                fs::rename(path, path.with_file_name(format!("{name}.{}.broken", new_id())))?;
                Ok(default)
            }
        }
    }

    /// Прочитать файл-список.
    fn list(&self, path: &Path) -> Result<Vec<Value>> {
        Ok(match self.read(path, true)? {
            Value::Array(a) => a,
            _ => unreachable!(),
        })
    }

    /// Прочитать файл-объект.
    fn map(&self, path: &Path) -> Result<Obj> {
        Ok(match self.read(path, false)? {
            Value::Object(o) => o,
            _ => unreachable!(),
        })
    }

    /// Записать файл атомарно: сначала во временный .tmp, потом переименовать, чтобы сбой не оставил половину файла.
    fn write_text(&self, path: &Path, text: &str) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_file_name(format!("{}.tmp", path.file_name().unwrap().to_string_lossy()));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// Записать значение в файл как JSON.
    fn write<T: Serialize + ?Sized>(&self, path: &Path, data: &T) -> Result<()> {
        self.write_text(path, &to_text(data)?)
    }

    /// Папка пространства; ошибка, если такого пространства нет.
    fn space_dir(&self, space: &str) -> Result<PathBuf> {
        if !self.spaces()?.iter().any(|s| id_of(s) == space) {
            return Err(Problem::new("Пространство не найдено"));
        }
        Ok(self.root.join("spaces").join(space))
    }

    // --- пространства

    /// Список пространств (spaces.json).
    pub fn spaces(&self) -> Result<Vec<Value>> {
        self.list(&self.root.join("spaces.json"))
    }

    /// Создать пространство: название, цвет по очереди из палитры, своя папка.
    pub fn add_space(&self, name: &str) -> Result<Value> {
        let name = squash(name);
        if name.is_empty() {
            return Err(Problem::new("Пустое название"));
        }
        let mut items = self.spaces()?;
        let item = json!({"id": new_id(), "name": name, "color": COLORS[items.len() % COLORS.len()]});
        items.push(item.clone());
        self.write(&self.root.join("spaces.json"), &items)?;
        Ok(item)
    }

    /// Переименовать пространство; пустое имя игнорируется.
    pub fn rename_space(&self, space: &str, name: &str) -> Result<()> {
        let mut items = self.spaces()?;
        for item in items.iter_mut().filter(|i| id_of(i) == space) {
            if !name.trim().is_empty() {
                set(item, "name", Value::from(squash(name)));
            }
        }
        self.write(&self.root.join("spaces.json"), &items)
    }

    /// Сменить цвет пространства на один из COLORS.
    pub fn color_space(&self, space: &str, color: &str) -> Result<()> {
        if !COLORS.contains(&color) {
            return Err(Problem::new("Неизвестный цвет"));
        }
        let mut items = self.spaces()?;
        for item in items.iter_mut().filter(|i| id_of(i) == space) {
            set(item, "color", Value::from(color));
        }
        self.write(&self.root.join("spaces.json"), &items)
    }

    // --- дела

    /// Задачи пространства (tasks.json).
    pub fn tasks(&self, space: &str) -> Result<Vec<Value>> {
        self.list(&self.space_dir(space)?.join("tasks.json"))
    }

    /// Сохранить задачи пространства.
    fn save_tasks(&self, space: &str, items: &[Value]) -> Result<()> {
        self.write(&self.space_dir(space)?.join("tasks.json"), items)
    }

    /// Добавить задачу из строки: срок и #теги разбираются из текста; задача попадает в первую колонку, кроме «done»; пустая — ошибка.
    pub fn add_task(&self, space: &str, text: &str, now: Option<NaiveDateTime>) -> Result<Value> {
        let parsed = parse_task(text, now.unwrap_or_else(|| Local::now().naive_local()));
        if parsed.title.is_empty() {
            return Err(Problem::new("Пустая задача"));
        }
        let column = self.columns(space)?.iter().map(|c| id_of(c).to_string()).find(|c| c != "done");
        let mut task = Obj::new();
        task.insert("title".into(), parsed.title.into());
        task.insert("tags".into(), tags_value(parsed.tags));
        task.insert("due".into(), parsed.due.into());
        task.insert("id".into(), new_id().into());
        task.insert("column".into(), column.ok_or_else(|| Problem::new("Нет колонки для дела"))?.into());
        let task = Value::Object(task);
        let mut items = self.tasks(space)?;
        items.push(task.clone());
        self.save_tasks(space, &items)?;
        Ok(task)
    }

    /// Изменить поля задачи: колонка (только существующая), название, теги, срок; неверный срок — ошибка.
    pub fn update_task(&self, space: &str, task: &str, fields: &Obj) -> Result<()> {
        let mut items = self.tasks(space)?;
        let known: Vec<String> = self.columns(space)?.iter().map(|c| id_of(c).to_string()).collect();
        for item in items.iter_mut().filter(|i| id_of(i) == task) {
            if let Some(column) = fields.get("column").and_then(Value::as_str).filter(|c| known.iter().any(|k| k == c)) {
                set(item, "column", column.into());
            }
            let title = fields.get("title").map(pystr).unwrap_or_default();
            if !title.trim().is_empty() {
                set(item, "title", title.trim().into());
            }
            if let Some(tags) = fields.get("tags") {
                set(item, "tags", tags_value(norm_tags(tags)));
            }
            if let Some(due) = fields.get("due") {
                let due = pystr(due);
                if !due.is_empty() && !valid_due(&due) {
                    return Err(Problem::new("Срок: дата вида 2027-01-31 или 2027-01-31T15:00"));
                }
                set(item, "due", due.into());
            }
        }
        self.save_tasks(space, &items)
    }

    /// Колонки доски задач; без колонки «done» возвращаются колонки по умолчанию.
    pub fn columns(&self, space: &str) -> Result<Vec<Value>> {
        let found = self.list(&self.space_dir(space)?.join("columns.json"))?;
        Ok(if found.iter().any(|c| c.get("id").and_then(Value::as_str) == Some("done")) { found } else { default_columns() })
    }

    /// Весь список по порядку. Дела из убранной колонки переезжают в первую.
    pub fn set_columns(&self, space: &str, columns: &[Value]) -> Result<()> {
        let known: Vec<String> = self.columns(space)?.iter().map(|c| id_of(c).to_string()).collect();
        let mut result: Vec<Value> = Vec::new();
        for item in columns {
            let name = squash(&item.get("name").map(pystr).unwrap_or_default());
            if name.is_empty() {
                return Err(Problem::new("У колонки должно быть название"));
            }
            let ident = match item.get("id").and_then(Value::as_str) {
                Some(i) if known.iter().any(|k| k == i) => i.to_string(),
                _ => new_id(),
            };
            if !result.iter().any(|c| id_of(c) == ident) {
                result.push(json!({"id": ident, "name": name}));
            }
        }
        let ids: Vec<&str> = result.iter().map(id_of).collect();
        if !ids.contains(&"done") || ids.len() < 2 {
            return Err(Problem::new("Нужна колонка «выполнено» и хотя бы ещё одна"));
        }
        let first = ids.iter().find(|i| **i != "done").unwrap().to_string();
        let mut tasks = self.tasks(space)?;
        for task in tasks.iter_mut() {
            if !ids.contains(&text_of(task, "column").as_str()) {
                set(task, "column", first.clone().into());
            }
        }
        self.write(&self.space_dir(space)?.join("columns.json"), &result)?;
        self.save_tasks(space, &tasks)
    }

    /// Удалить задачу.
    pub fn delete_task(&self, space: &str, task: &str) -> Result<()> {
        let items: Vec<Value> = self.tasks(space)?.into_iter().filter(|t| id_of(t) != task).collect();
        self.save_tasks(space, &items)
    }

    // --- заметки: md-файлы, картинки рядом в img/

    /// Путь файла заметки; имя должно быть одним словом без разделителей путей.
    fn note_path(&self, space: &str, name: &str) -> Result<PathBuf> {
        if !is_one_word(name) {
            return Err(Problem::new("Недопустимое имя заметки"));
        }
        Ok(self.space_dir(space)?.join("notes").join(format!("{name}.md")))
    }

    /// Заметки пространства: файлы .md в папке notes, самые свежие первыми; заголовок — первая непустая строка без «#».
    pub fn notes(&self, space: &str) -> Result<Vec<Value>> {
        let folder = self.space_dir(space)?.join("notes");
        let mut files: Vec<(PathBuf, std::time::SystemTime)> = match fs::read_dir(&folder) {
            Ok(entries) => entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "md"))
                .filter_map(|p| fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| (p, t)))
                .collect(),
            Err(_) => Vec::new(),
        };
        files.sort_by_key(|a| std::cmp::Reverse(a.1));
        let mut found = Vec::new();
        for (path, modified) in files {
            let text = read_text(&path)?;
            let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
            let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
            let heading = first.trim_start_matches(['#', ' ']).trim();
            let seconds = modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            found.push(json!({"name": stem, "title": if heading.is_empty() { stem.as_str() } else { heading },
                              "text": text, "changed": seconds}));
        }
        Ok(found)
    }

    /// Создать заметку (название по умолчанию «Без названия»); возвращает её имя.
    pub fn add_note(&self, space: &str, title: &str, body: &str) -> Result<String> {
        let title = match squash(title) {
            t if t.is_empty() => "Без названия".to_string(),
            t => t,
        };
        let base = slug(&title).unwrap_or_else(new_id);
        let (mut name, mut n) = (base.clone(), 1);
        while self.note_path(space, &name)?.exists() {
            n += 1;
            name = format!("{base}-{n}");
        }
        self.write_text(&self.note_path(space, &name)?, &format!("# {title}\n\n{body}"))?;
        Ok(name)
    }

    /// Сохранить текст заметки; если файл уже удалён — ошибка, чтобы не воскресить её.
    pub fn save_note(&self, space: &str, name: &str, text: &str) -> Result<()> {
        let path = self.note_path(space, name)?;
        if !path.exists() {
            return Err(Problem::new("Заметка удалена"));
        }
        self.write_text(&path, text)
    }

    /// Удалить заметку; отсутствие файла не ошибка.
    pub fn delete_note(&self, space: &str, name: &str) -> Result<()> {
        match fs::remove_file(self.note_path(space, name)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    // --- картинки

    /// Сохранить картинку в папку: формат по первым байтам (png, jpg, gif, webp), предел MAX_IMAGE; возвращает имя файла.
    fn save_image(&self, folder: &Path, data: &[u8]) -> Result<String> {
        if data.len() > MAX_IMAGE {
            return Err(Problem::new("Картинка больше 20 МБ"));
        }
        let ext = [(&b"\x89PNG"[..], "png"), (&b"\xff\xd8\xff"[..], "jpg"), (&b"GIF8"[..], "gif"), (&b"RIFF"[..], "webp")]
            .iter()
            .find(|(magic, _)| data.starts_with(magic))
            .map(|(_, e)| *e)
            .ok_or_else(|| Problem::new("Это не картинка (нужны png, jpg, gif или webp)"))?;
        fs::create_dir_all(folder)?;
        let name = format!("{}-{}.{ext}", Local::now().format("%Y%m%d"), new_id());
        fs::write(folder.join(&name), data)?;
        Ok(name)
    }

    /// data — base64; возвращает путь, который пишется в md.
    pub fn note_image(&self, space: &str, data: &str) -> Result<String> {
        let name = self.save_image(&self.space_dir(space)?.join("notes").join("img"), &decode_image(data)?)?;
        Ok(format!("img/{name}"))
    }

    /// Картинка из папки данных по пути из интерфейса; наружу выйти нельзя.
    pub fn file(&self, relative: &str) -> Result<PathBuf> {
        let missing = || Problem::new("Файл не найден");
        let path = self.root.join(relative).canonicalize().map_err(|_| missing())?;
        let root = resolve_dir(&self.root);
        let inside = path.ancestors().skip(1).any(|a| a == root);
        if !inside || !path.is_file() || path.components().any(|c| c.as_os_str() == ".git") {
            return Err(missing());
        }
        Ok(path)
    }

    // --- вишлист, общий для всех пространств

    /// Вишлист: записи из wishlist/items.json; у старых записей без валюты подставляется «₽».
    pub fn wishes(&self) -> Result<Vec<Value>> {
        // у записей, сделанных до появления валюты, цена в рублях
        let mut items = self.list(&self.root.join("wishlist").join("items.json"))?;
        for w in items.iter_mut() {
            let cur = w.get("currency").filter(|c| truthy(c)).cloned().unwrap_or_else(|| "₽".into());
            set(w, "currency", cur);
            let tags = w.get("tags").cloned().unwrap_or_else(|| json!([]));
            set(w, "tags", tags);
        }
        Ok(items)
    }

    /// Сохранить вишлист.
    fn save_wishes(&self, items: &[Value]) -> Result<()> {
        self.write(&self.root.join("wishlist").join("items.json"), items)
    }

    /// Добавить запись в вишлист: название, вид, цена, картинка, валюта, теги.
    pub fn add_wish(&self, title: &str, kind: &str, price_in: &Value, image: Option<&str>, currency_in: &Value, tags: &Value) -> Result<Value> {
        let title = match squash(title) {
            t if t.is_empty() => "Без названия".to_string(),
            t => t,
        };
        let mut item = json!({"id": new_id(), "title": title, "kind": if KINDS.contains(&kind) { kind } else { "thing" },
            "price": price(price_in)?, "currency": currency(currency_in)?, "tags": tags_value(norm_tags(tags)),
            "state": "want", "link": "", "note": "", "image": ""});
        if let Some(image) = image.filter(|i| !i.is_empty()) {
            let name = self.save_image(&self.root.join("wishlist").join("img"), &decode_image(image)?)?;
            set(&mut item, "image", name.into());
        }
        let mut items = self.wishes()?;
        items.push(item.clone());
        self.save_wishes(&items)?;
        Ok(item)
    }

    /// Изменить запись вишлиста: название, ссылка, заметка, вид, состояние, цена, валюта, теги, картинка (из base64).
    pub fn update_wish(&self, wish: &str, image: Option<&str>, fields: &Obj) -> Result<()> {
        let mut items = self.wishes()?;
        for item in items.iter_mut().filter(|i| id_of(i) == wish) {
            for key in ["title", "link", "note"] {
                if let Some(v) = fields.get(key) {
                    set(item, key, pystr(v).trim().into());
                }
            }
            if let Some(kind) = fields.get("kind").and_then(Value::as_str).filter(|k| KINDS.contains(k)) {
                set(item, "kind", kind.into());
            }
            if let Some(state) = fields.get("state").and_then(Value::as_str).filter(|s| STATES.contains(s)) {
                set(item, "state", state.into());
            }
            if let Some(v) = fields.get("price") {
                set(item, "price", price(v)?);
            }
            if let Some(v) = fields.get("currency") {
                set(item, "currency", currency(v)?.into());
            }
            if let Some(v) = fields.get("tags") {
                set(item, "tags", tags_value(norm_tags(v)));
            }
            if let Some(image) = image.filter(|i| !i.is_empty()) {
                let name = self.save_image(&self.root.join("wishlist").join("img"), &decode_image(image)?)?;
                set(item, "image", name.into());
            }
        }
        self.save_wishes(&items)
    }

    /// Удалить запись вишлиста.
    pub fn delete_wish(&self, wish: &str) -> Result<()> {
        let items: Vec<Value> = self.wishes()?.into_iter().filter(|w| id_of(w) != wish).collect();
        self.save_wishes(&items)
    }

    // --- долги: кому я должен и кто должен мне, общие для всех пространств

    /// Долги (debts.json); у старых записей без тегов добавляется пустой список.
    pub fn debts(&self) -> Result<Vec<Value>> {
        let mut items = self.list(&self.root.join("debts.json"))?;
        for item in items.iter_mut() {
            if item.get("tags").is_none() {
                set(item, "tags", json!([]));
            }
            let paid: f64 = item.get("paid").and_then(Value::as_array).map(|a| a.iter().map(|p| p["amount"].as_f64().unwrap_or(0.0)).sum()).unwrap_or(0.0);
            let left = round2(item["amount"].as_f64().unwrap_or(0.0) - paid);
            set(item, "left", Value::from(left));
        }
        Ok(items)
    }

    /// Сохранить долги; вычисляемое поле «left» (остаток) в файл не пишется.
    fn save_debts(&self, items: &[Value]) -> Result<()> {
        let clean: Vec<Value> = items
            .iter()
            .map(|d| match d {
                Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| k.as_str() != "left").map(|(k, v)| (k.clone(), v.clone())).collect()),
                other => other.clone(),
            })
            .collect();
        self.write(&self.root.join("debts.json"), &clean)
    }

    /// Добавить долг: с кем, сумма с валютой, направление, заметка, срок, теги.
    pub fn add_debt(&self, who: &str, amount: &str, direction: &str, note: &str, due: &str, tags: &Value) -> Result<String> {
        let who = squash(who);
        if who.is_empty() {
            return Err(Problem::new("Укажите, с кем долг"));
        }
        let (value, cur) = money(amount, "₽")?;
        if !due.is_empty() && !is_iso_day(due) {
            return Err(Problem::new("Срок вернуть: дата вида 2027-01-31"));
        }
        let id = new_id();
        let item = json!({"id": id, "who": who, "amount": value, "currency": cur,
            "direction": if direction == "in" { "in" } else { "out" }, "note": note.trim(),
            "date": today(), "due": due, "tags": tags_value(norm_tags(tags)), "paid": []});
        let mut items = self.debts()?;
        items.push(item);
        self.save_debts(&items)?;
        Ok(id)
    }

    /// Позиция долга в списке или ошибка «Долг не найден».
    fn debt_index(items: &[Value], debt: &str) -> Result<usize> {
        items.iter().position(|d| id_of(d) == debt).ok_or_else(|| Problem::new("Долг не найден"))
    }

    /// Записать платёж по долгу (дата и сумма в «paid»); платёж больше остатка — ошибка.
    pub fn pay_debt(&self, debt: &str, amount: &str) -> Result<()> {
        let mut items = self.debts()?;
        let at = Self::debt_index(&items, debt)?;
        let currency = text_of(&items[at], "currency");
        let left = items[at]["left"].as_f64().unwrap_or(0.0);
        let (value, _) = money(amount, &currency)?;
        if value > left + 0.005 {
            return Err(Problem::new(format!("Остаток меньше: {} {}", fmt_g(left), currency)));
        }
        if let Some(paid) = items[at].get_mut("paid").and_then(Value::as_array_mut) {
            paid.push(json!({"date": today(), "amount": value}));
        }
        self.save_debts(&items)
    }

    /// Занял (или одолжил) ещё: сумма долга растёт, прибавка остаётся в истории.
    pub fn more_debt(&self, debt: &str, amount: &str) -> Result<()> {
        let mut items = self.debts()?;
        let at = Self::debt_index(&items, debt)?;
        let (value, _) = money(amount, &text_of(&items[at], "currency"))?;
        let total = round2(items[at]["amount"].as_f64().unwrap_or(0.0) + value);
        let item = &mut items[at];
        set(item, "amount", Value::from(total));
        if item.get("more").is_none() {
            set(item, "more", json!([]));
        }
        if let Some(more) = item.get_mut("more").and_then(Value::as_array_mut) {
            more.push(json!({"date": today(), "amount": value}));
        }
        self.save_debts(&items)
    }

    /// Изменить долг: с кем, сумма (не меньше уже возвращённого), заметка, срок, теги.
    pub fn edit_debt(&self, debt: &str, fields: &Obj) -> Result<()> {
        let mut items = self.debts()?;
        let at = Self::debt_index(&items, debt)?;
        let item = &mut items[at];
        if let Some(who) = given(fields, "who") {
            let who = squash(&pystr(who));
            if who.is_empty() {
                return Err(Problem::new("Укажите, с кем долг"));
            }
            set(item, "who", who.into());
        }
        if let Some(amount) = given(fields, "amount").filter(|a| a.as_str() != Some("")) {
            let (value, cur) = money(&pystr(amount), &text_of(item, "currency"))?;
            let returned = item["amount"].as_f64().unwrap_or(0.0) - item["left"].as_f64().unwrap_or(0.0);
            if value + 0.005 < returned {
                return Err(Problem::new("Сумма меньше уже возвращённого"));
            }
            set(item, "amount", value.into());
            set(item, "currency", cur.into());
        }
        if let Some(note) = given(fields, "note") {
            set(item, "note", pystr(note).trim().into());
        }
        if let Some(due) = given(fields, "due") {
            if truthy(due) && !is_iso_day(&pystr(due)) {
                return Err(Problem::new("Срок вернуть: дата вида 2027-01-31"));
            }
            set(item, "due", due.clone());
        }
        if let Some(tags) = given(fields, "tags") {
            set(item, "tags", tags_value(norm_tags(tags)));
        }
        self.save_debts(&items)
    }

    /// Удалить долг.
    pub fn delete_debt(&self, debt: &str) -> Result<()> {
        let items: Vec<Value> = self.debts()?.into_iter().filter(|d| id_of(d) != debt).collect();
        self.save_debts(&items)
    }

    // --- теги: общий слой для всех разделов

    /// Переименовывает тег везде, где он записан в данных стола; если новый уже есть — теги сливаются.
    /// Возвращает, сколько объектов изменилось.
    pub fn tag_rename(&self, old: &str, new: &str) -> Result<usize> {
        let (old, new) = tag_pair(old, new)?;
        if old == new {
            return Ok(0);
        }
        let inline = inline_tag(&old);
        let replacement = format!("#{new}");
        let mut changed = 0;
        for space in self.spaces()? {
            let sid = id_of(&space).to_string();
            let mut tasks = self.tasks(&sid)?;
            let n = swap_tag(&mut tasks, &old, &new);
            if n > 0 {
                self.save_tasks(&sid, &tasks)?;
                changed += n;
            }
            let mut zones = self.zones(&sid)?;
            let n = swap_tag(&mut zones, &old, &new);
            if n > 0 {
                self.save_zones(&sid, &zones)?;
                changed += n;
            }
            let mut stickers = self.stickers(&sid)?;
            let mut hit = 0;
            for t in stickers.iter_mut() {
                let text = text_of(t, "text");
                if inline.is_match(&text).unwrap_or(false) {
                    set(t, "text", inline.replace_all(&text, fancy_regex::NoExpand(&replacement)).into_owned().into());
                    hit += 1;
                }
            }
            if hit > 0 {
                self.write(&self.space_dir(&sid)?.join("stickers.json"), &stickers)?;
                changed += hit;
            }
            if let Ok(entries) = fs::read_dir(self.space_dir(&sid)?.join("notes")) {
                for path in entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "md")) {
                    let text = read_text(&path)?;
                    if inline.is_match(&text).unwrap_or(false) {
                        self.write_text(&path, &inline.replace_all(&text, fancy_regex::NoExpand(&replacement)))?;
                        changed += 1;
                    }
                }
            }
        }
        let mut wishes = self.wishes()?;
        let n = swap_tag(&mut wishes, &old, &new);
        if n > 0 {
            self.save_wishes(&wishes)?;
            changed += n;
        }
        let mut debts = self.debts()?;
        let n = swap_tag(&mut debts, &old, &new);
        if n > 0 {
            self.save_debts(&debts)?;
            changed += n;
        }
        Ok(changed)
    }

    // --- стикеры и зоны на холсте

    /// Стикеры пространства (stickers.json).
    pub fn stickers(&self, space: &str) -> Result<Vec<Value>> {
        self.list(&self.space_dir(space)?.join("stickers.json"))
    }

    /// Добавить стикер с текстом и, если есть, картинкой; цвет (0–3) выбирается по кругу.
    pub fn add_sticker(&self, space: &str, text: &str, image: Option<&str>) -> Result<String> {
        let mut items = self.stickers(space)?;
        let mut item = json!({"id": new_id(), "text": text, "color": items.len() % 4, "image": ""});
        if let Some(image) = image.filter(|i| !i.is_empty()) {
            let name = self.save_image(&self.space_dir(space)?.join("notes").join("img"), &decode_image(image)?)?;
            set(&mut item, "image", name.into());
        }
        let id = id_of(&item).to_string();
        items.push(item);
        self.write(&self.space_dir(space)?.join("stickers.json"), &items)?;
        Ok(id)
    }

    /// Изменить текст или цвет стикера.
    pub fn update_sticker(&self, space: &str, sticker: &str, text: Option<&str>, color: Option<i64>) -> Result<()> {
        let mut items = self.stickers(space)?;
        for item in items.iter_mut().filter(|i| id_of(i) == sticker) {
            if let Some(text) = text {
                set(item, "text", text.into());
            }
            if let Some(color) = color {
                set(item, "color", color.rem_euclid(4).into());
            }
        }
        self.write(&self.space_dir(space)?.join("stickers.json"), &items)
    }

    /// Удалить стикер.
    pub fn delete_sticker(&self, space: &str, sticker: &str) -> Result<()> {
        let items: Vec<Value> = self.stickers(space)?.into_iter().filter(|s| id_of(s) != sticker).collect();
        self.write(&self.space_dir(space)?.join("stickers.json"), &items)
    }

    /// Зоны обзора (рамки с названием на холсте); теги всегда присутствуют.
    pub fn zones(&self, space: &str) -> Result<Vec<Value>> {
        let mut items = self.list(&self.space_dir(space)?.join("zones.json"))?;
        for z in items.iter_mut() {
            let tags = z.get("tags").cloned().unwrap_or_else(|| json!([]));
            set(z, "tags", tags);
        }
        Ok(items)
    }

    /// Сохранить зоны пространства.
    fn save_zones(&self, space: &str, items: &[Value]) -> Result<()> {
        self.write(&self.space_dir(space)?.join("zones.json"), items)
    }

    /// Добавить зону; без указанной области ставится 520×360 в точке (20, 20).
    pub fn add_zone(&self, space: &str, title: &str, area: Option<&[Value]>) -> Result<()> {
        let mut items = self.zones(space)?;
        let area = match area.filter(|a| !a.is_empty()) {
            Some(a) => box_of(a)?,
            None => vec![20.into(), 20.into(), 520.into(), 360.into()],
        };
        let (name, tags) = split_tags(title);
        items.push(json!({"id": new_id(), "title": if name.is_empty() { "зона".to_string() } else { name },
            "tags": tags_value(tags), "box": area}));
        self.save_zones(space, &items)
    }

    /// Изменить зону: название («сайт #тег» делится на название и тег), теги, область (box), свёрнутость, состав (members).
    pub fn update_zone(&self, space: &str, zone: &str, fields: &Obj) -> Result<()> {
        let mut items = self.zones(space)?;
        for item in items.iter_mut().filter(|i| id_of(i) == zone) {
            if let Some(title) = given(fields, "title").map(pystr).filter(|t| !t.trim().is_empty()) {
                // «сайт #ромашка» в названии зоны: слово остаётся названием, #тег уходит в теги
                // (в поле названия теги видны и правятся вместе с ним, поэтому набор тегов заменяется)
                let (name, found) = split_tags(&title);
                if !name.is_empty() {
                    set(item, "title", name.into());
                }
                set(item, "tags", tags_value(found));
            }
            if let Some(tags) = given(fields, "tags") {
                set(item, "tags", tags_value(norm_tags(tags)));
            }
            if let Some(area) = given(fields, "box").and_then(Value::as_array) {
                set(item, "box", Value::Array(box_of(area)?));
            }
            if let Some(folded) = given(fields, "folded") {
                set(item, "folded", truthy(folded).into());
            }
            if let Some(members) = given(fields, "members").and_then(Value::as_array) {
                set(item, "members", Value::Array(members.iter().map(|m| Value::from(pystr(m))).collect()));
            }
        }
        self.save_zones(space, &items)
    }

    /// Удалить зону.
    pub fn delete_zone(&self, space: &str, zone: &str) -> Result<()> {
        let items: Vec<Value> = self.zones(space)?.into_iter().filter(|z| id_of(z) != zone).collect();
        self.save_zones(space, &items)
    }

    // --- закреплённое: что угодно со стола можно положить на холст отдельной карточкой

    /// Закреплённые на обзоре карточки пространства (pins.json).
    pub fn pins(&self, space: &str) -> Result<Vec<Value>> {
        self.list(&self.space_dir(space)?.join("pins.json"))
    }

    /// Закрепить на обзоре вещь или целую панель (виды — PIN_KINDS); повторное закрепление того же — ошибка.
    pub fn add_pin(&self, space: &str, kind: &str, reference: &str, title: &str) -> Result<()> {
        if !PIN_KINDS.contains(&kind) {
            return Err(Problem::new("Такую карточку добавить нельзя"));
        }
        let mut items = self.pins(space)?;
        if items.iter().any(|p| text_of(p, "kind") == kind && text_of(p, "ref") == reference) {
            return Err(Problem::new("Она уже на холсте"));
        }
        let title: String = squash(title).chars().take(80).collect();
        items.push(json!({"id": new_id(), "kind": kind, "ref": reference, "title": if title.is_empty() { kind } else { title.as_str() }}));
        self.write(&self.space_dir(space)?.join("pins.json"), &items)
    }

    /// Снять закрепление и убрать положение карточки с холста.
    pub fn remove_pin(&self, space: &str, pin: &str) -> Result<()> {
        let items: Vec<Value> = self.pins(space)?.into_iter().filter(|p| id_of(p) != pin).collect();
        self.write(&self.space_dir(space)?.join("pins.json"), &items)?;
        let mut layout = self.canvas(space)?;
        if layout.shift_remove(&format!("pin:{pin}")).is_some_and(|v| !v.is_null()) {
            self.write(&self.space_dir(space)?.join("canvas.json"), &layout)?;
        }
        Ok(())
    }

    // --- холст

    /// Положения карточек на холсте обзора: ключ — карточка, значение — [x, y, ширина, высота].
    pub fn canvas(&self, space: &str) -> Result<Obj> {
        self.map(&self.space_dir(space)?.join("canvas.json"))
    }

    /// area = [x, y, ширина, высота] или None, чтобы убрать карточку с холста.
    pub fn place(&self, space: &str, card: &str, area: Option<&[Value]>) -> Result<()> {
        let mut layout = self.canvas(space)?;
        let value = match area {
            None => Value::Null,
            Some(a) => Value::Array(box_of(a)?),
        };
        layout.insert(card.to_string(), value);
        self.write(&self.space_dir(space)?.join("canvas.json"), &layout)
    }

    /// Сбросить расстановку карточек на холсте; стол расставит их заново.
    pub fn arrange(&self, space: &str) -> Result<()> {
        self.write(&self.space_dir(space)?.join("canvas.json"), &Obj::new())
    }

    /// Всё для отрисовки пространства одним ответом: список пространств с числом открытых задач, задачи, колонки, закрепления, заметки, вишлист, долги, холст, стикеры, зоны.
    pub fn state(&self, space: &str) -> Result<Value> {
        let mut spaces = Vec::new();
        for s in self.spaces()? {
            let open = self.tasks(id_of(&s))?.iter().filter(|t| text_of(t, "column") != "done").count();
            let mut s = s;
            set(&mut s, "open", open.into());
            spaces.push(s);
        }
        Ok(json!({"spaces": spaces, "space": space, "tasks": self.tasks(space)?, "columns": self.columns(space)?,
            "pins": self.pins(space)?, "notes": self.notes(space)?, "wishes": self.wishes()?, "debts": self.debts()?,
            "canvas": self.canvas(space)?, "stickers": self.stickers(space)?, "zones": self.zones(space)?}))
    }

    /// Дела всех пространств — для сигналов о срочном.
    pub fn board(&self) -> Result<Vec<Value>> {
        let mut all = Vec::new();
        for s in self.spaces()? {
            for mut t in self.tasks(id_of(&s))? {
                set(&mut t, "space", id_of(&s).into());
                set(&mut t, "sheet", s["name"].clone());
                all.push(t);
            }
        }
        Ok(all)
    }
}

/// Сегодняшняя дата в формате ГГГГ-ММ-ДД.
fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

/// Срок дела: дата или дата со временем, как принимает Python `fromisoformat`.
fn valid_due(text: &str) -> bool {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
        || ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S"].iter().any(|f| NaiveDateTime::parse_from_str(text, f).is_ok())
}

/// Чтение как в Python: перевод строки приводится к «\n», неверные байты заменяются.
fn read_text(path: &Path) -> Result<String> {
    Ok(String::from_utf8_lossy(&fs::read(path)?).replace("\r\n", "\n").replace('\r', "\n"))
}
