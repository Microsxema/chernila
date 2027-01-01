//! Журнал стола: файл ~/.local/state/chernila/desk.log с вращением (5 файлов по 5 МБ, всего до 25 МБ).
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

/// Предел размера файла журнала, байт; при превышении он сдвигается в desk.log.1, .2 и так далее (см. `numbered`).
const LIMIT: u64 = 5_000_000;
/// Сколько файлов хранится вместе с текущим; самый старый удаляется при сдвиге.
const FILES: u8 = 5;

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

/// Все файлы журнала от нового к старому: текущий, затем desk.log.1 и так далее.
fn files() -> Vec<PathBuf> {
    std::iter::once(path()).chain((1..FILES).map(numbered)).collect()
}

/// Обработчик `log`: пишет записи в файл в виде «дата время УРОВЕНЬ [поток] текст».
struct Journal;

/// Название уровня в журнале; debug и trace пишутся как DEBUG.
fn python_level(level: Level) -> &'static str {
    match level {
        Level::Error => "ERROR",
        Level::Warn => "WARNING",
        Level::Info => "INFO",
        Level::Debug => "DEBUG",
        Level::Trace => "TRACE",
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
            for n in (1..FILES - 1).rev() {
                let _ = fs::rename(numbered(n), numbered(n + 1));
            }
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
                    log::error!("unhandled panic: {info}");
                    previous(info);
                }));
            }
            Err(e) => eprintln!("журнал недоступен: {e}"),
        }
    }
    drop(guard);
    set_debug(debug || std::env::var("CHERNILA_DEBUG").as_deref() == Ok("1"));
    watch_setting();
}

/// Окно и службы — отдельные процессы: переключатель «Режим отладки» меняет файл настроек, а каждый процесс
/// раз в две секунды смотрит на него и сам меняет свой уровень журнала (без перезапуска).
fn watch_setting() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let spawned = std::thread::Builder::new().name("log-level".into()).spawn(|| {
            let stamp = || fs::metadata(crate::config::config_file()).and_then(|m| m.modified()).ok();
            let mut seen = stamp();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let now = stamp();
                if now != seen {
                    seen = now;
                    set_debug(crate::config::settings().get("debug") == Some(&Value::Bool(true)));
                }
            }
        });
        if let Err(e) = spawned {
            eprintln!("слежение за режимом отладки не запущено: {e}");
        }
    });
}

/// Уровень из переменной CHERNILA_LOG (error, warn, info, debug, trace); она сильнее настройки отладки.
fn level_override() -> Option<LevelFilter> {
    std::env::var("CHERNILA_LOG").ok()?.trim().parse().ok()
}

/// Включить или выключить подробный режим (уровень DEBUG); CHERNILA_LOG=trace включает ещё и самые частые записи.
pub fn set_debug(on: bool) {
    log::set_max_level(level_override().unwrap_or(if on { LevelFilter::Debug } else { LevelFilter::Info }));
    log::info!("log level set to {}", log::max_level());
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

/// Записи одного файла по порядку; строки трассировки прикрепляются к своей записи.
fn parse(file: &PathBuf) -> Vec<Entry> {
    let mut found: Vec<Entry> = Vec::new();
    let Ok(bytes) = fs::read(file) else { return found };
    for line in String::from_utf8_lossy(&bytes).lines() {
        if let Some(m) = LINE.captures(line).ok().flatten() {
            found.push(Entry { level: m[1].to_lowercase(), text: line.to_string() });
        } else if let Some(last) = found.last_mut() {
            last.text.push('\n');
            last.text.push_str(line);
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
    let keep = lines.clamp(1, 5000) as usize;
    let wanted = |e: &Entry| rank(&e.level) >= floor && e.text.to_lowercase().contains(&needle);
    // Читаем от нового файла к старому и останавливаемся, когда набралось достаточно записей.
    let (mut everything, mut matched) = (Vec::new(), 0);
    for file in files() {
        let mut part = parse(&file);
        matched += part.iter().filter(|e| wanted(e)).count();
        part.append(&mut everything);
        everything = part;
        if matched >= keep {
            break;
        }
    }
    let total = everything.len();
    let mut shown: Vec<&Entry> = everything.iter().filter(|e| wanted(e)).collect();
    shown = shown.split_off(shown.len().saturating_sub(keep));
    let bytes: u64 = files().iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum();
    json!({"entries": shown.iter().map(|e| json!({"level": e.level, "text": e.text})).collect::<Vec<_>>(),
           "total": total, "shown": shown.len(), "path": path().to_string_lossy(), "size": format!("{:.0} КБ", bytes as f64 / 1024.0),
           "text": shown.iter().map(|e| e.text.as_str()).collect::<Vec<_>>().join("\n")})
}

/// Очистить журнал: удалить старые файлы и обнулить текущий.
pub fn clear() {
    for n in 1..FILES {
        let _ = fs::remove_file(numbered(n));
    }
    let mut guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(file) = guard.as_mut() {
        let _ = file.set_len(0);
    } else {
        let _ = fs::write(path(), "");
    }
    drop(guard);
    log::info!("log file cleared");
}

/// Аргумент функции для записи «вход в функцию»: `имя=значение`. Значение сокращается, секреты скрыты.
pub fn arg(name: &str, value: &dyn std::fmt::Debug) -> String {
    if SECRET.is_match(name).unwrap_or(false) {
        return format!("{name}=***");
    }
    let text = format!("{value:?}");
    let count = text.chars().count();
    if count > 160 {
        format!("{name}={}…(+{})", text.chars().take(160).collect::<String>(), count - 160)
    } else {
        format!("{name}={text}")
    }
}

/// То же для JSON-аргументов: вложенные секреты скрыты, картинки и длинные тексты сокращены (`brief`).
pub fn arg_json(name: &str, value: &Value) -> String {
    if SECRET.is_match(name).unwrap_or(false) {
        return format!("{name}=***");
    }
    format!("{name}={}", brief(value, 120))
}
