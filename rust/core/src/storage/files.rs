//! Небольшие json-файлы настроек этого компьютера (серверы, туннели, проекты, работа).

use crate::store::to_text;
use crate::Result;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Читает список. `convert`: None — запись испорчена (весь файл откладывается в сторону),
/// Some(None) — запись не подходит и пропускается, Some(Some(x)) — берём.
pub fn load_items<T>(path: &Path, convert: impl Fn(&Value) -> Option<Option<T>>) -> Vec<T> {
    log::debug!("core:storage/files::load_items({})", [crate::journal::arg("path", &path)].join(", "));
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return set_aside(path),
    };
    let parsed = serde_json::from_str::<Value>(&text).ok().and_then(|v| match v {
        Value::Array(items) => items.iter().map(&convert).collect::<Option<Vec<_>>>(),
        _ => None,
    });
    match parsed {
        Some(items) => items.into_iter().flatten().collect(),
        None => set_aside(path),
    }
}

/// Испорченный файл не затираем: откладываем в сторону.
pub fn set_aside<T>(path: &Path) -> Vec<T> {
    log::debug!("core:storage/files::set_aside({})", [crate::journal::arg("path", &path)].join(", "));
    let _ = fs::rename(path, path.with_extension("broken"));
    Vec::new()
}

/// Запись через временный файл. Как в Python: отступ 1, без перевода строки в конце.
pub fn save_json<T: Serialize + ?Sized>(path: &Path, data: &T, private: bool) -> Result<()> {
    log::debug!("core:storage/files::save_json({})", [crate::journal::arg("path", &path), crate::journal::arg("private", &private)].join(", "));
    let text = to_text(data)?;
    crate::storage::replace(path, text.trim_end_matches('\n').as_bytes(), private)
}

/// Поле как строка; None, если его нет (в Python — KeyError).
pub fn field(item: &Value, key: &str) -> Option<String> {
    log::trace!("core:storage/files::field({})", [crate::journal::arg_json("item", item), crate::journal::arg("key", &key)].join(", "));
    item.get(key).map(crate::text::pystr)
}

/// Список строк из поля; пустое поле — пустой список; None, если там не список и не строка.
pub fn string_list(item: &Value, key: &str) -> Option<Vec<String>> {
    log::trace!("core:storage/files::string_list({})", [crate::journal::arg_json("item", item), crate::journal::arg("key", &key)].join(", "));
    match item.get(key) {
        None => Some(Vec::new()),
        Some(Value::Array(a)) => Some(a.iter().map(crate::text::pystr).collect()),
        Some(Value::String(s)) => Some(s.chars().map(String::from).collect()),
        Some(_) => None,
    }
}
