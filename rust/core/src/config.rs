//! Настройки этого компьютера и место, где лежат данные стола.

use crate::store::Obj;
use crate::{Problem, Result};
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Допустимые масштабы интерфейса: 90%, 100%, 115%, 130%.
pub const ZOOMS: [f64; 4] = [0.9, 1.0, 1.15, 1.3];

/// Домашняя папка пользователя.
fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// Файл настроек этого компьютера: ~/.config/chernila/desk.json (не в папке данных, не попадает в git).
pub fn config_file() -> PathBuf {
    home().join(".config/chernila/desk.json")
}

/// Прочитать файл настроек; нет файла или не объект — None.
fn read_config() -> Option<Obj> {
    match serde_json::from_str::<Value>(&fs::read_to_string(config_file()).ok()?).ok()? {
        Value::Object(o) => Some(o),
        _ => None,
    }
}

/// Настройки этого компьютера (в git не уходят).
pub fn settings() -> Obj {
    let mut found = read_config().unwrap_or_default();
    let notify = found.get("notify") != Some(&Value::Bool(false));
    let zoom = match found.get("zoom") {
        Some(z) if z.as_f64().is_some_and(|f| ZOOMS.contains(&f)) => z.clone(),
        _ => Value::from(1.0),
    };
    let stream = found.get("stream") == Some(&Value::Bool(true));
    let debug = found.get("debug") == Some(&Value::Bool(true));
    found.insert("notify".into(), notify.into());
    found.insert("zoom".into(), zoom);
    found.insert("stream".into(), stream.into());
    found.insert("debug".into(), debug.into());
    found
}

/// Как `json.dumps` в Python без отступов: «, » и «: » между элементами.
struct Spaced;

impl serde_json::ser::Formatter for Spaced {
    /// Формат JSON, как у Python: элементы через «, ».
    fn begin_array_value<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        log::trace!("core:config::begin_array_value({})", [crate::journal::arg("first", &first)].join(", "));
        if first {
            Ok(())
        } else {
            w.write_all(b", ")
        }
    }
    /// Ключи объекта через «, ».
    fn begin_object_key<W: ?Sized + Write>(&mut self, w: &mut W, first: bool) -> io::Result<()> {
        log::trace!("core:config::begin_object_key({})", [crate::journal::arg("first", &first)].join(", "));
        if first {
            Ok(())
        } else {
            w.write_all(b", ")
        }
    }
    /// Ключ и значение через «: ».
    fn begin_object_value<W: ?Sized + Write>(&mut self, w: &mut W) -> io::Result<()> {
        w.write_all(b": ")
    }
}

/// JSON одной строкой, как `json.dumps` в Python.
pub fn to_text_spaced<T: serde::Serialize + ?Sized>(data: &T) -> Result<String> {
    let mut out = Vec::new();
    data.serialize(&mut serde_json::Serializer::with_formatter(&mut out, Spaced))?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Сохранить одну настройку (data, notify, stream, debug, zoom); других ключей и типов значений не принимает.
pub fn save_setting(key: &str, value: &Value) -> Result<()> {
    log::debug!("core:config::save_setting({})", [crate::journal::arg("key", &key), crate::journal::arg_json("value", value)].join(", "));
    let allowed = matches!((key, value), ("data", Value::String(_)) | ("notify" | "stream" | "debug", Value::Bool(_)) | ("zoom", Value::Number(_)));
    if !allowed {
        return Err(Problem::new("Неизвестная настройка"));
    }
    let config = config_file();
    if let Some(parent) = config.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut all = settings();
    all.insert(key.to_string(), value.clone());
    fs::write(config, to_text_spaced(&all)? + "\n")?;
    Ok(())
}

/// Где лежат данные: $DESK_DATA, выбранная в настройках папка или ~/Desk.
pub fn data_root() -> PathBuf {
    if let Some(path) = std::env::var_os("DESK_DATA").filter(|p| !p.is_empty()) {
        return PathBuf::from(path);
    }
    match read_config().and_then(|c| c.get("data").and_then(Value::as_str).map(PathBuf::from)) {
        Some(chosen) => chosen,
        None => home().join("Desk"),
    }
}

/// Путь без символических ссылок, даже если конца пути ещё нет.
fn resolve(path: &Path) -> PathBuf {
    log::trace!("core:config::resolve({})", [crate::journal::arg("path", &path)].join(", "));
    let absolute = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut tail = Vec::new();
    let mut head = absolute.as_path();
    loop {
        if let Ok(real) = head.canonicalize() {
            return tail.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_os_string());
                head = parent;
            }
            _ => return absolute,
        }
    }
}

/// Рекурсивно скопировать папку.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    log::trace!("core:config::copy_tree({})", [crate::journal::arg("from", &from), crate::journal::arg("to", &to)].join(", "));
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Переезд в другую папку: пустая получает копию данных, папка стола берётся как есть.
///
/// Чужую непустую папку не принимаем: всё в ней ушло бы в git вместе с заметками.
pub fn move_data(current: &Path, chosen: &str) -> Result<PathBuf> {
    log::debug!("core:config::move_data({})", [crate::journal::arg("current", &current), crate::journal::arg("chosen", &chosen)].join(", "));
    let current = resolve(current);
    if chosen.trim().is_empty() {
        return Err(Problem::new("Укажите папку"));
    }
    let expanded = match chosen.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => home().join(rest.trim_start_matches('/')),
        _ => PathBuf::from(chosen),
    };
    let new = resolve(&expanded);
    if new == current {
        return Ok(new);
    }
    let home = resolve(&home());
    if new == home || current.ancestors().skip(1).any(|a| a == new) || new.ancestors().skip(1).any(|a| a == current) {
        return Err(Problem::new("Нужна отдельная папка: не домашняя и не вложенная в текущую"));
    }
    if !new.join("spaces.json").is_file() {
        if new.exists() && (!new.is_dir() || fs::read_dir(&new)?.next().is_some()) {
            return Err(Problem::new("Папка не пуста и не является папкой стола. Выберите пустую."));
        }
        copy_tree(&current, &new)?; // старая остаётся на месте
    }
    save_setting("data", &Value::from(new.to_string_lossy().into_owned()))?;
    Ok(new)
}
