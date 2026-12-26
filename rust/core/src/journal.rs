//! Журнал стола: файл ~/.local/state/chernila/desk.log с вращением (3 файла по 1 МБ).
//!
//! Обычно пишет главное (запуск, ошибки, медленные запросы); в режиме отладки — каждый запрос
//! интерфейса, системные команды, записи на диск и сообщения самого интерфейса.
//! Формат строк тот же, что у Python-версии: файл читают обе.

use fancy_regex::Regex;
use log::{Level, LevelFilter, Log, Metadata, Record};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

/// Предел размера файла журнала, байт; при превышении он сдвигается в desk.log.1, .2 (см. `numbered`).
const LIMIT: u64 = 1_000_000;

/// Начало записи журнала: дата, время и уровень; по нему отличают новую запись от строк трассировки.
static LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2} [\d:.]+ (\w+)\s").unwrap());
/// Ключи, значения которых в журнал не пишутся: содержат token, pass или secret.
static SECRET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)token|pass|secret").unwrap());
/// Открытый файл журнала, общий для всех потоков.
static FILE: Mutex<Option<fs::File>> = Mutex::new(None);

/// Файл журнала: $XDG_STATE_HOME/chernila/desk.log (по умолчанию ~/.local/state/chernila/desk.log).
pub fn path() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    base.join("chernila/desk.log")
}

/// Путь старого журнала с номером (desk.log.1, desk.log.2).
fn numbered(n: u8) -> PathBuf {
    let p = path();
    p.with_file_name(format!("{}.{n}", p.file_name().unwrap().to_string_lossy()))
}

/// Обработчик `log`: пишет записи в файл в виде «дата время УРОВЕНЬ [поток] текст».
struct Journal;

/// Название уровня в журнале; debug и trace пишутся как DEBUG.
fn python_level(level: Level) -> &'static str {
    match level {
        Level::Error => "ERROR",
        Level::Warn => "WARNING",
        Level::Info => "INFO",
        Level::Debug | Level::Trace => "DEBUG",
    }
}

impl Log for Journal {
    /// Нужно ли писать запись такого уровня (зависит от режима отладки).
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    /// Дописать запись в файл журнала.
    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let thread = std::thread::current();
        let line = format!(
            "{} {:<7} [{}] {}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
            python_level(record.level()),
            thread.name().unwrap_or("поток"),
            record.args()
        );
        let mut guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
        let Some(file) = guard.as_mut() else { return };
        if file.metadata().is_ok_and(|m| m.len() + line.len() as u64 > LIMIT) {
            let _ = fs::rename(numbered(1), numbered(2));
            let _ = fs::rename(path(), numbered(1));
            if let Ok(fresh) = fs::OpenOptions::new().create(true).append(true).open(path()) {
                *file = fresh;
            }
        }
        let _ = file.write_all(line.as_bytes());
    }

    /// Ничего не делает: запись идёт сразу.
    fn flush(&self) {}
}

/// Открывает файл журнала; повторный вызов только переключает подробность.
pub fn setup(debug: bool) {
    let mut guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let opened = path().parent().map(fs::create_dir_all).transpose().and_then(|_| fs::OpenOptions::new().create(true).append(true).open(path()));
        match opened {
            Ok(file) => {
                *guard = Some(file);
                let _ = log::set_logger(&Journal);
                // необработанные ошибки попадают в журнал, а не пропадают в stderr
                let previous = std::panic::take_hook();
                std::panic::set_hook(Box::new(move |info| {
                    log::error!("необработанная ошибка: {info}");
                    previous(info);
                }));
            }
            Err(e) => eprintln!("журнал недоступен: {e}"),
        }
    }
    drop(guard);
    set_debug(debug || std::env::var("CHERNILA_DEBUG").as_deref() == Ok("1"));
}

/// Включить или выключить подробный режим (уровень DEBUG).
pub fn set_debug(on: bool) {
    log::set_max_level(if on { LevelFilter::Debug } else { LevelFilter::Info });
    log::info!("режим отладки {}", if on { "включён" } else { "выключен" });
}

/// Включён ли подробный режим.
pub fn debugging() -> bool {
    log::max_level() >= LevelFilter::Debug
}

/// Запись от интерфейса (JS): уровень debug попадёт в файл только в режиме отладки.
pub fn write(level: &str, source: &str, text: &str) {
    let level = match level.to_lowercase().as_str() {
        "debug" => Level::Debug,
        "warn" | "warning" => Level::Warn,
        "error" => Level::Error,
        _ => Level::Info,
    };
    log::log!(level, "[{}] {}", source.chars().take(12).collect::<String>(), text.chars().take(2000).collect::<String>());
}

/// Короткая безопасная запись аргументов запроса: длинные тексты и картинки сокращаются, секреты скрыты.
pub fn brief(value: &Value, limit: usize) -> String {
    /// Сократить значение для журнала: секретные поля заменяются на «***», картинки на «<картинка, N зн.>», длинные строки и списки (больше 6) обрезаются.
    fn cut(item: &Value, key: &str, limit: usize) -> Value {
        if SECRET.is_match(key).unwrap_or(false) {
            return json!("***");
        }
        match item {
            Value::String(s) if key == "image" && !s.is_empty() => json!(format!("<картинка, {} зн.>", s.chars().count())),
            Value::String(s) if s.chars().count() > limit => {
                json!(format!("{}…(+{})", s.chars().take(limit).collect::<String>(), s.chars().count() - limit))
            }
            Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), cut(v, k, limit))).collect()),
            Value::Array(a) => {
                let mut items: Vec<Value> = a.iter().take(6).map(|v| cut(v, "", limit)).collect();
                if a.len() > 6 {
                    items.push(json!(format!("…(+{})", a.len() - 6)));
                }
                Value::Array(items)
            }
            other => other.clone(),
        }
    }
    cut(value, "", limit).to_string().chars().take(400).collect()
}

/// Примерный размер ответа для журнала.
pub fn size(value: &Value) -> String {
    format!("{:.1} КБ", value.to_string().len() as f64 / 1024.0)
}

/// Одна запись журнала: уровень и текст (вместе с трассировкой).
struct Entry {
    level: String,
    text: String,
}

/// Записи журнала по порядку; строки трассировки прикрепляются к своей записи.
fn entries() -> Vec<Entry> {
    let mut found: Vec<Entry> = Vec::new();
    for file in [numbered(2), numbered(1), path()] {
        let Ok(bytes) = fs::read(&file) else { continue };
        for line in String::from_utf8_lossy(&bytes).lines() {
            if let Some(m) = LINE.captures(line).ok().flatten() {
                found.push(Entry { level: m[1].to_lowercase(), text: line.to_string() });
            } else if let Some(last) = found.last_mut() {
                last.text.push('\n');
                last.text.push_str(line);
            }
        }
    }
    found
}

/// Серьёзность уровня для фильтра: 0 отладка, 1 информация, 2 предупреждение, 3 ошибка.
fn rank(level: &str) -> u8 {
    match level.to_uppercase().as_str() {
        "INFO" => 1,
        "WARN" | "WARNING" => 2,
        "ERROR" | "CRITICAL" => 3,
        _ => 0,
    }
}

/// Последние записи не ниже уровня и с подстрокой; text — те же записи одним куском.
pub fn read(lines: i64, level: &str, query: &str) -> Value {
    let floor = rank(level);
    let needle = query.trim().to_lowercase();
    let everything = entries();
    let total = everything.len();
    let mut shown: Vec<&Entry> = everything.iter().filter(|e| rank(&e.level) >= floor && e.text.to_lowercase().contains(&needle)).collect();
    let keep = lines.clamp(1, 5000) as usize;
    shown = shown.split_off(shown.len().saturating_sub(keep));
    let bytes: u64 = [path(), numbered(1), numbered(2)].iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum();
    json!({"entries": shown.iter().map(|e| json!({"level": e.level, "text": e.text})).collect::<Vec<_>>(),
           "total": total, "shown": shown.len(), "path": path().to_string_lossy(), "size": format!("{:.0} КБ", bytes as f64 / 1024.0),
           "text": shown.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join("\n")})
}

/// Очистить журнал: удалить старые файлы и обнулить текущий.
pub fn clear() {
    let _ = fs::remove_file(numbered(1));
    let _ = fs::remove_file(numbered(2));
    let mut guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = guard.as_mut() {
        let _ = file.set_len(0);
    } else {
        let _ = fs::write(path(), "");
    }
    drop(guard);
    log::info!("журнал очищен");
}
