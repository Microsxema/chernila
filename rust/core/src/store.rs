//! Хранилище: пространства, дела, заметки, вишлист, долги, стикеры, зоны, закреплённое, холст.

pub(crate) mod board;
pub(crate) mod canvas;
pub(crate) mod debts;
pub(crate) mod entities;
pub(crate) mod money;
pub(crate) mod notes;
mod projects;
pub(crate) mod tags;
pub(crate) mod views;
pub(crate) mod wishlist;
pub(crate) mod workspace;
use crate::repository::{Key, Repository, WriteSession};
use crate::text::*;
use crate::{Problem, Result};
use base64::Engine;
pub use board::{is_done, next_due};
use chrono::{Local, NaiveDateTime};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
pub const IGNORE: &str = "*.tmp\n*.broken\n*.pem\n*.key\nid_rsa*\nid_ed25519*\n.env\n.chernila-backup/\n";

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
    log::trace!("core:store::id_of({})", [crate::journal::arg_json("v", v)].join(", "));
    v.get("id").and_then(Value::as_str).unwrap_or("")
}

/// Записать поле в JSON-объект; для не-объектов ничего не делает.
fn set(v: &mut Value, key: &str, x: Value) {
    log::debug!("core:store::set({})", [crate::journal::arg_json("v", v), crate::journal::arg("key", &key), crate::journal::arg_json("x", &x)].join(", "));
    if let Some(o) = v.as_object_mut() {
        o.insert(key.to_string(), x);
    }
}

/// Поле записи как текст (пустая строка, если поля нет).
fn text_of(v: &Value, key: &str) -> String {
    log::trace!("core:store::text_of({})", [crate::journal::arg_json("v", v), crate::journal::arg("key", &key)].join(", "));
    v.get(key).map(pystr).unwrap_or_default()
}

/// Поле, которое передано и не равно null (аргумент «не задан» в Python).
fn given<'a>(fields: &'a Obj, key: &str) -> Option<&'a Value> {
    log::trace!("core:store::given({})", [crate::journal::arg("key", &key)].join(", "));
    fields.get(key).filter(|v| !v.is_null())
}

/// Прямоугольник [x, y, ширина, высота] из первых четырёх чисел; отрицательные значения обрезаются до нуля.
fn box_of(values: &[Value]) -> Result<Vec<Value>> {
    log::trace!("core:store::box_of({})", [crate::journal::arg("values", &values)].join(", "));
    values.iter().take(4).map(|v| Ok(Value::from(to_int(v)?.max(0)))).collect()
}

/// Разобрать картинку из base64: принимает любой мусор между символами и любые варианты отступа «=».
fn decode_image(data: &str) -> Result<Vec<u8>> {
    log::trace!("core:store::decode_image({})", [crate::journal::arg("data", &data)].join(", "));
    use base64::engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig};
    let engine = GeneralPurpose::new(&base64::alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent));
    let clean: String = data.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/')).collect();
    engine.decode(clean).map_err(|_| Problem::new("Картинка повреждена"))
}

/// Настоящий путь папки (без ссылок); если не получилось, путь как есть.
fn resolve_dir(path: &Path) -> PathBuf {
    log::trace!("core:store::resolve_dir({})", [crate::journal::arg("path", &path)].join(", "));
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Хранилище данных стола: обычные папки и JSON-файлы в корне (`root`, по умолчанию ~/Desk), без базы данных.
pub struct Store {
    pub root: PathBuf,
    pub(crate) repository: Arc<dyn Repository>,
}

impl Store {
    /// Открыть хранилище; создаёт корневую папку и .gitignore, если их ещё нет.
    pub fn new(root: impl AsRef<Path>) -> Result<Store> {
        let root = root.as_ref();
        Self::with_repository(root, Arc::new(crate::storage::LocalRepository::open(root)?))
    }

    /// root нужен для локальных вложений и совместимости с прежними интеграциями.
    pub fn with_repository(root: impl AsRef<Path>, repository: Arc<dyn Repository>) -> Result<Self> {
        let store = Self { root: root.as_ref().to_owned(), repository };
        {
            let writer = store.writer()?;
            if store.spaces()?.is_empty() {
                store.insert_space(writer.as_ref(), "Личное")?;
            }
        }
        Ok(store)
    }

    fn writer(&self) -> Result<Box<dyn WriteSession + '_>> {
        crate::repository::writer(self.repository.as_ref())
    }

    fn read(&self, key: &Key, want_array: bool) -> Result<Value> {
        log::trace!("core:store::read({})", [crate::journal::arg("want_array", &want_array)].join(", "));
        let Some(bytes) = self.repository.get(key)? else {
            return Ok(if want_array { json!([]) } else { json!({}) });
        };
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(v) if v.is_array() == want_array && (v.is_array() || v.is_object()) => Ok(v),
            _ => Err(Problem::new(format!("Повреждены данные ({}). Восстановите их из копии", self.repository.describe(key)))),
        }
    }

    /// Прочитать файл-список.
    fn list(&self, path: &Key) -> Result<Vec<Value>> {
        Ok(match self.read(path, true)? {
            Value::Array(a) => a,
            _ => unreachable!(),
        })
    }

    /// Прочитать файл-объект.
    fn map(&self, path: &Key) -> Result<Obj> {
        Ok(match self.read(path, false)? {
            Value::Object(o) => o,
            _ => unreachable!(),
        })
    }

    fn write<T: Serialize + ?Sized>(&self, writer: &dyn WriteSession, key: &Key, data: &T) -> Result<()> {
        writer.put(key, to_text(data)?.as_bytes())
    }

    fn space_id(&self, space: &str) -> Result<String> {
        log::trace!("core:store::space_id({})", [crate::journal::arg("space", &space)].join(", "));
        if space.is_empty() || matches!(space, "." | "..") || space.contains('/') || !self.spaces()?.iter().any(|s| id_of(s) == space) {
            return Err(Problem::new("Пространство не найдено"));
        }
        Ok(space.to_owned())
    }

    /// Всё для отрисовки пространства одним ответом: список пространств с числом открытых задач, задачи, колонки, закрепления, заметки, вишлист, долги, холст, стикеры, зоны.
    pub fn state(&self, space: &str) -> Result<Value> {
        log::trace!("core:store::state({})", [crate::journal::arg("space", &space)].join(", "));
        // Повреждение одного списка не должно закрывать доступ к остальным разделам.
        fn section<T: Default>(result: Result<T>, warnings: &mut Vec<String>) -> T {
            result.unwrap_or_else(|e| {
                warnings.push(e.0);
                T::default()
            })
        }
        let mut spaces = self.spaces()?;
        if !spaces.iter().any(|s| id_of(s) == space) {
            return Err(Problem::new("Пространство не найдено"));
        }
        let mut warnings = Vec::new();
        let mut tasks = Vec::new();
        for s in &mut spaces {
            let mine = section(self.tasks(id_of(s)), &mut warnings);
            set(s, "open", mine.iter().filter(|t| !is_done(t)).count().into());
            if id_of(s) == space {
                tasks = mine;
                warnings.extend(self.name_projects(&mut tasks).err().map(|e| e.0));
            }
        }
        let mut state = json!({"spaces":spaces,"space":space,"tasks":tasks,
            "columns":section(self.columns(space),&mut warnings),
            "pins":section(self.pins(space),&mut warnings),"notes":section(self.notes(space),&mut warnings),
            "wishes":section(self.wishes(),&mut warnings),"debts":section(self.debts(),&mut warnings),
            "canvas":section(self.canvas(space),&mut warnings),"stickers":section(self.stickers(space),&mut warnings),
            "zones":section(self.zones(space),&mut warnings)});
        if !warnings.is_empty() {
            state["warnings"] = json!(warnings);
        }
        Ok(state)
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
        self.name_projects(&mut all)?;
        Ok(all)
    }

    /// Всё для календаря: пространства с колонками, дела всех пространств, а также деньги и часы по своим датам.
    pub fn calendar(&self) -> Result<Value> {
        let mut spaces = Vec::new();
        for mut s in self.spaces()? {
            let columns = self.columns(id_of(&s))?;
            set(&mut s, "columns", Value::Array(columns));
            spaces.push(s);
        }
        Ok(json!({"spaces": spaces, "tasks": self.board()?, "money": self.money_events()}))
    }
}

/// Особая «колонка» для записей календаря: задача не лежит на доске, но видна в календаре и в срочном.
pub const CALENDAR_ONLY: &str = "calendar";

/// Сегодняшняя дата в формате ГГГГ-ММ-ДД.
fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}
