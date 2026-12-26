//! Всё, что интерфейс может попросить у стола: имя метода и аргументы в JSON -> ответ.
//! Без окон и GTK: так же будет отвечать и сервер MCP.

use crate::config::{self, ZOOMS};
use crate::store::{Obj, Store, COLORS};
use crate::sync::Sync;
use crate::text::{pystr, truthy};
use crate::{journal, Problem, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Входная точка ядра для данных и git: хранилище и синхронизация. Принимает вызовы по имени метода и аргументам в JSON.
pub struct Api {
    pub store: Store,
    pub sync: Sync,
}

/// Методы, которые могут думать долго (git): их выполняют не в потоке интерфейса.
pub const SLOW: [&str; 5] = ["push", "pull", "set_remote", "set_author", "status"];

/// Аргументы вызова как объект JSON; не объект — пустой.
pub(crate) fn args_obj(args: &Value) -> Obj {
    args.as_object().cloned().unwrap_or_default()
}

/// Обязательное поле аргументов или ошибка «Не хватает поля».
pub(crate) fn need<'a>(args: &'a Obj, key: &str) -> Result<&'a Value> {
    args.get(key).ok_or_else(|| Problem::new(format!("Не хватает поля «{key}»")))
}

/// Обязательное поле как текст.
pub(crate) fn text(args: &Obj, key: &str) -> Result<String> {
    Ok(pystr(need(args, key)?))
}

/// Поле как текст или значение по умолчанию.
pub(crate) fn text_or(args: &Obj, key: &str, default: &str) -> String {
    args.get(key).map(pystr).unwrap_or_else(|| default.to_string())
}

/// Необязательное поле; null считается «не задано».
pub(crate) fn opt<'a>(args: &'a Obj, key: &str) -> Option<&'a Value> {
    args.get(key).filter(|v| !v.is_null())
}

/// Копия аргументов без перечисленных ключей.
pub(crate) fn without(args: &Obj, keys: &[&str]) -> Obj {
    args.iter().filter(|(k, _)| !keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Значение как массив; не массив — None.
pub(crate) fn list(value: Option<&Value>) -> Option<Vec<Value>> {
    value.and_then(Value::as_array).cloned()
}

/// Файл в каталоге времени выполнения ($XDG_RUNTIME_DIR, иначе /tmp): chernila-<имя>.
pub(crate) fn runtime(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()).unwrap_or_else(|| "/tmp".into())).join(format!("chernila-{name}"))
}

impl Api {
    /// Открыть хранилище и синхронизацию для папки данных.
    pub fn new(root: impl AsRef<Path>) -> Result<Api> {
        Ok(Api { store: Store::new(&root)?, sync: Sync::new(&root) })
    }

    /// Метод ли это хранилища, git или настроек (а не системы и не окна).
    pub fn knows(method: &str) -> bool {
        STORE_CALLS.contains(&method)
            || ["state", "log", "log_read", "log_clear", "push", "pull", "status", "set_author", "set_remote", "settings", "set_setting"].contains(&method)
    }

    /// Выполнить метод по имени: чтение состояния, журнал, git, настройки или изменение данных (store_call).
    pub fn call(&self, method: &str, args: &Value) -> Result<Value> {
        let a = args_obj(args);
        let s = &self.store;
        let none = Ok(Value::Null);
        match method {
            "state" => {
                let spaces = s.spaces()?;
                let wanted = a.get("space").and_then(Value::as_str).unwrap_or("");
                let space = if spaces.iter().any(|x| x["id"] == wanted) { wanted.to_string() } else { spaces[0]["id"].as_str().unwrap_or("").to_string() };
                let _ = std::fs::write(runtime("space"), &space); // сюда лягут снимки по Super+Print
                s.state(&space)
            }
            "log" => {
                journal::write(&text_or(&a, "level", "info"), "ui", &text_or(&a, "text", ""));
                none
            }
            "log_read" => Ok(journal::read(a.get("lines").and_then(Value::as_i64).unwrap_or(300), &text_or(&a, "level", "debug"), &text_or(&a, "query", ""))),
            "log_clear" => {
                journal::clear();
                none
            }
            "push" => Ok(self.sync.push()?.into()),
            "pull" => Ok(self.sync.pull()?.into()),
            "status" => self.sync.status(),
            "set_author" => {
                self.sync.set_author(&text_or(&a, "name", ""), &text_or(&a, "email", ""))?;
                none
            }
            "set_remote" => {
                self.sync.set_remote(&text(&a, "url")?)?;
                none
            }
            "settings" => {
                let mut all = config::settings();
                all.insert("colors".into(), json!(COLORS));
                all.insert("zooms".into(), json!(ZOOMS));
                Ok(Value::Object(all))
            }
            "set_setting" => {
                let key = text_or(&a, "key", "");
                let value = a.get("value").cloned().unwrap_or(Value::Null);
                if !["notify", "zoom", "stream", "debug"].contains(&key.as_str()) {
                    return Err(Problem::new("Неизвестная настройка"));
                }
                config::save_setting(&key, &value)?;
                if key == "debug" {
                    journal::set_debug(truthy(&value));
                } else {
                    log::info!("настройка {key} = {}", pystr(&value));
                }
                none
            }
            _ => self.store_call(method, &a),
        }
    }

    /// Изменения данных хранилища: пространства, задачи, заметки, вишлист, стикеры, зоны, закрепления, долги.
    fn store_call(&self, method: &str, a: &Obj) -> Result<Value> {
        let s = &self.store;
        let sp = || text(a, "space");
        Ok(match method {
            "tag_rename" => s.tag_rename(&text(a, "old")?, &text(a, "new")?)?.into(),
            "add_space" => s.add_space(&text(a, "name")?)?,
            "rename_space" => unit(s.rename_space(&sp()?, &text(a, "name")?))?,
            "color_space" => unit(s.color_space(&sp()?, &text(a, "color")?))?,
            "add_task" => s.add_task(&sp()?, &text(a, "text")?, None)?,
            "update_task" => unit(s.update_task(&sp()?, &text(a, "task")?, &without(a, &["space", "task"])))?,
            "delete_task" => unit(s.delete_task(&sp()?, &text(a, "task")?))?,
            "add_note" => s.add_note(&sp()?, &text(a, "title")?, &text_or(a, "body", ""))?.into(),
            "save_note" => unit(s.save_note(&sp()?, &text(a, "name")?, &text(a, "text")?))?,
            "delete_note" => unit(s.delete_note(&sp()?, &text(a, "name")?))?,
            "note_image" => s.note_image(&sp()?, &text(a, "data")?)?.into(),
            "add_wish" => {
                let image = opt(a, "image").map(pystr);
                s.add_wish(
                    &text_or(a, "title", ""),
                    &text_or(a, "kind", "thing"),
                    a.get("price").unwrap_or(&json!(0)),
                    image.as_deref(),
                    a.get("currency").unwrap_or(&json!("₽")),
                    a.get("tags").unwrap_or(&json!("")),
                )?
            }
            "update_wish" => {
                let image = opt(a, "image").map(pystr);
                unit(s.update_wish(&text(a, "wish")?, image.as_deref(), &without(a, &["wish", "image"])))?
            }
            "delete_wish" => unit(s.delete_wish(&text(a, "wish")?))?,
            "place" => {
                let area = list(opt(a, "box"));
                unit(s.place(&sp()?, &text(a, "card")?, area.as_deref()))?
            }
            "arrange" => unit(s.arrange(&sp()?))?,
            "add_sticker" => {
                let image = opt(a, "image").map(pystr);
                s.add_sticker(&sp()?, &text_or(a, "text", ""), image.as_deref())?.into()
            }
            "update_sticker" => {
                let (text_arg, color) = (opt(a, "text").map(pystr), opt(a, "color").map(crate::text::to_int).transpose()?);
                unit(s.update_sticker(&sp()?, &text(a, "sticker")?, text_arg.as_deref(), color))?
            }
            "delete_sticker" => unit(s.delete_sticker(&sp()?, &text(a, "sticker")?))?,
            "add_zone" => {
                let area = list(opt(a, "box"));
                unit(s.add_zone(&sp()?, &text(a, "title")?, area.as_deref()))?
            }
            "update_zone" => unit(s.update_zone(&sp()?, &text(a, "zone")?, &without(a, &["space", "zone"])))?,
            "delete_zone" => unit(s.delete_zone(&sp()?, &text(a, "zone")?))?,
            "set_columns" => unit(s.set_columns(&sp()?, &list(a.get("columns")).unwrap_or_default()))?,
            "add_pin" => unit(s.add_pin(&sp()?, &text(a, "kind")?, &text_or(a, "ref", ""), &text_or(a, "title", "")))?,
            "remove_pin" => unit(s.remove_pin(&sp()?, &text(a, "pin")?))?,
            "debts" => Value::Array(s.debts()?),
            "add_debt" => s
                .add_debt(
                    &text_or(a, "who", ""),
                    &text_or(a, "amount", ""),
                    &text_or(a, "direction", "out"),
                    &text_or(a, "note", ""),
                    &text_or(a, "due", ""),
                    a.get("tags").unwrap_or(&json!("")),
                )?
                .into(),
            "pay_debt" => unit(s.pay_debt(&text(a, "debt")?, &text_or(a, "amount", "")))?,
            "more_debt" => unit(s.more_debt(&text(a, "debt")?, &text_or(a, "amount", "")))?,
            "edit_debt" => unit(s.edit_debt(&text(a, "debt")?, &without(a, &["debt"])))?,
            "delete_debt" => unit(s.delete_debt(&text(a, "debt")?))?,
            _ => return Err(Problem::new("Неизвестная команда")),
        })
    }
}

/// Превратить результат «без значения» в пустой ответ (null).
fn unit(done: Result<()>) -> Result<Value> {
    done.map(|_| Value::Null)
}

/// Имена методов изменения данных, которые обрабатывает store_call.
pub const STORE_CALLS: [&str; 31] = [
    "tag_rename",
    "add_space",
    "rename_space",
    "add_task",
    "update_task",
    "delete_task",
    "add_note",
    "save_note",
    "delete_note",
    "note_image",
    "add_wish",
    "update_wish",
    "delete_wish",
    "place",
    "arrange",
    "add_sticker",
    "update_sticker",
    "delete_sticker",
    "add_zone",
    "update_zone",
    "delete_zone",
    "color_space",
    "set_columns",
    "add_pin",
    "remove_pin",
    "debts",
    "add_debt",
    "pay_debt",
    "more_debt",
    "edit_debt",
    "delete_debt",
];
