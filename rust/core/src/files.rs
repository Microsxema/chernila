//! Небольшие json-файлы настроек этого компьютера (серверы, туннели, проекты, работа).

use crate::store::to_text;
use crate::Result;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Читает список. `convert`: None — запись испорчена (весь файл откладывается в сторону),
/// Some(None) — запись не подходит и пропускается, Some(Some(x)) — берём.
pub fn load_items<T>(path: &Path, convert: impl Fn(&Value) -> Option<Option<T>>) -> Vec<T> {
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
    let _ = fs::rename(path, path.with_extension("broken"));
    Vec::new()
}

/// Запись через временный файл. Как в Python: отступ 1, без перевода строки в конце.
pub fn save_json<T: Serialize + ?Sized>(path: &Path, data: &T, private: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    let text = to_text(data)?;
    let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(if private { 0o600 } else { 0o644 }).open(&tmp)?;
    file.write_all(text.trim_end_matches('\n').as_bytes())?;
    drop(file);
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Поле как строка; None, если его нет (в Python — KeyError).
pub fn field(item: &Value, key: &str) -> Option<String> {
    item.get(key).map(crate::text::pystr)
}

/// Список строк из поля; пустое поле — пустой список; None, если там не список и не строка.
pub fn string_list(item: &Value, key: &str) -> Option<Vec<String>> {
    match item.get(key) {
        None => Some(Vec::new()),
        Some(Value::Array(a)) => Some(a.iter().map(crate::text::pystr).collect()),
        Some(Value::String(s)) => Some(s.chars().map(String::from).collect()),
        Some(_) => None,
    }
}
