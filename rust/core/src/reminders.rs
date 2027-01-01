//! Напоминания: несколько на задачу, отсрочка и однократная доставка.
//!
//! Поля задачи: `reminders` — за сколько минут до срока напомнить (нет поля — одно напоминание в момент срока),
//! `snooze_until` — точный момент (UTC), до которого напоминания молчат.
//! Срок без времени напоминает в 9:00 по местным часам, срок со временем — в этот момент по местным часам:
//! при смене часового пояса напоминание остаётся на том же показании часов и не приходит второй раз.
//! Что уже доставлено, записано в файле этого компьютера; ключ содержит срок, поэтому перенос срока и
//! следующий повтор задачи напоминают заново, а перезапуск и пробуждение после сна — нет.
use crate::{Problem, Result};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Час напоминания для срока без времени.
pub const DEFAULT_HOUR: u32 = 9;
/// Просроченное напоминание старше этого срока не показывается: оно только помечается доставленным.
pub const GRACE_SECS: i64 = 24 * 3600;
/// Первый запуск на этом компьютере: старше 10 минут не показываем, чтобы не вывалить накопленное разом.
pub const FRESH_GRACE_SECS: i64 = 600;
/// Записи о доставке старше этого срока забываются.
const KEEP_SECS: i64 = 60 * 24 * 3600;
const MAX_OFFSETS: usize = 6;
const MAX_MINUTES: i64 = 30 * 24 * 60;
/// Наибольшая отсрочка, минут.
pub const MAX_SNOOZE_MINUTES: i64 = MAX_MINUTES;

/// Уведомление, которое нужно показать.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    pub space: String,
    pub task: String,
    pub title: String,
    pub body: String,
    /// Срок уже наступил: уведомление срочное.
    pub urgent: bool,
    pub keys: Vec<String>,
}

/// Минуты до срока из значения поля: список чисел или строка «0, 15, 60».
/// Пустая строка возвращает `None` (значение по умолчанию), «нет» — пустой список.
pub fn parse_offsets(value: &Value) -> Result<Option<Vec<i64>>> {
    let words: Vec<String> = match value {
        Value::Array(items) => {
            items.iter().map(|v| v.as_i64().map(|n| n.to_string()).ok_or_else(|| Problem::new("Напоминания: целые минуты до срока"))).collect::<Result<_>>()?
        }
        Value::String(text) => text.split([',', ';', ' ']).map(str::trim).filter(|w| !w.is_empty()).map(str::to_owned).collect(),
        Value::Null => return Ok(None),
        _ => return Err(Problem::new("Напоминания: список минут до срока")),
    };
    if matches!(value, Value::String(_)) && words.is_empty() {
        return Ok(None);
    }
    if words.len() == 1 && words[0].eq_ignore_ascii_case("нет") {
        return Ok(Some(vec![]));
    }
    let mut offsets = Vec::new();
    for word in words {
        let minutes: i64 = word.parse().map_err(|_| Problem::new("Напоминания: целые минуты до срока"))?;
        if !(0..=MAX_MINUTES).contains(&minutes) {
            return Err(Problem::new("Напоминания: от 0 минут до 30 суток"));
        }
        if !offsets.contains(&minutes) {
            offsets.push(minutes);
        }
    }
    if offsets.len() > MAX_OFFSETS {
        return Err(Problem::new(format!("Напоминаний не больше {MAX_OFFSETS}")));
    }
    offsets.sort_unstable_by(|a, b| b.cmp(a));
    Ok(Some(offsets))
}

/// Минуты до срока для задачи: по умолчанию одно напоминание в момент срока.
pub fn offsets(task: &Value) -> Vec<i64> {
    match task.get("reminders") {
        Some(list) => parse_offsets(list).ok().flatten().unwrap_or_else(|| vec![0]),
        None => vec![0],
    }
}

/// Момент срока по местным часам; срок без времени — 9:00.
pub fn due_moment(due: &str) -> Option<NaiveDateTime> {
    let (date, time) = match due.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t)),
        None => (due, None),
    };
    let day = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let time = match time {
        Some(t) => NaiveTime::parse_from_str(t, "%H:%M").or_else(|_| NaiveTime::parse_from_str(t, "%H:%M:%S")).ok()?,
        None => NaiveTime::from_hms_opt(DEFAULT_HOUR, 0, 0)?,
    };
    Some(day.and_time(time))
}

fn unix_of(text: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(text).ok().map(|d| d.timestamp())
}

fn how_early(minutes: i64) -> String {
    match minutes {
        0 => "срок наступил".into(),
        m if m % 1440 == 0 => format!("до срока {} дн.", m / 1440),
        m if m % 60 == 0 => format!("до срока {} ч", m / 60),
        m => format!("до срока {m} мин"),
    }
}

/// Что нужно показать сейчас и какие ключи пометить доставленными без показа.
/// `now` — местное время, `now_unix` — точный момент; задачи берутся как есть из хранилища.
pub fn pending(tasks: &[Value], now: NaiveDateTime, now_unix: i64, delivered: &HashMap<String, i64>, grace: i64) -> (Vec<Reminder>, Vec<String>) {
    log::trace!("core:reminders::pending({})", [crate::journal::arg("tasks", &tasks)].join(", "));
    let (mut shown, mut silent) = (Vec::new(), Vec::new());
    for task in tasks {
        let (id, due) = (task["id"].as_str().unwrap_or(""), task["due"].as_str().unwrap_or(""));
        if id.is_empty() || due.is_empty() || crate::store::is_done(task) {
            continue;
        }
        let Some(moment) = due_moment(due) else { continue };
        let until = task.get("snooze_until").and_then(Value::as_str).and_then(unix_of);
        if until.is_some_and(|u| now_unix < u) {
            continue;
        }
        // (ключ, сколько секунд назад пришло время, текст, срочно ли)
        let mut ready: Vec<(String, i64, String, bool)> = Vec::new();
        for minutes in offsets(task) {
            let at = moment - Duration::minutes(minutes);
            if at <= now {
                ready.push((format!("{id}|{due}|{minutes}"), (now - at).num_seconds(), how_early(minutes), minutes == 0));
            }
        }
        if let Some(u) = until {
            ready.push((format!("{id}|{due}|snooze|{u}"), now_unix - u, "отсрочка закончилась".into(), now >= moment));
        }
        ready.retain(|(key, ..)| !delivered.contains_key(key));
        // Из просроченных показываем одно, самое свежее: после сна не должно прийти пять уведомлений об одной задаче.
        let latest = ready.iter().filter(|r| r.1 <= grace).min_by_key(|r| r.1).cloned();
        silent.extend(ready.iter().map(|r| r.0.clone()));
        if let Some((_, _, body, urgent)) = latest {
            let keys = ready.iter().map(|r| r.0.clone()).collect();
            let body = if urgent && now > moment + Duration::minutes(2) { format!("срок был в {}", moment.format("%H:%M")) } else { body };
            shown.push(Reminder {
                space: task["space"].as_str().unwrap_or("").into(),
                task: id.into(),
                title: task["title"].as_str().unwrap_or("").into(),
                body,
                urgent,
                keys,
            });
        }
    }
    // Ключи показанных напоминаний отмечаются отдельно: здесь остаются только те, что молчат.
    let shown_keys: Vec<&String> = shown.iter().flat_map(|r| &r.keys).collect();
    silent.retain(|k| !shown_keys.contains(&k));
    (shown, silent)
}

/// Отметки о доставке: файл этого компьютера, в Git данных не попадает.
pub struct Ledger {
    path: PathBuf,
    delivered: HashMap<String, i64>,
    fresh: bool,
}

/// Где лежат отметки: рядом с журналом, $XDG_STATE_HOME/chernila/reminders.json.
pub fn ledger_path() -> PathBuf {
    crate::journal::path().with_file_name("reminders.json")
}

impl Ledger {
    pub fn open(path: &Path) -> Self {
        let text = std::fs::read_to_string(path);
        let fresh = matches!(&text, Err(e) if e.kind() == std::io::ErrorKind::NotFound);
        let delivered = text.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Self { path: path.to_owned(), delivered, fresh }
    }

    fn save(&mut self, now_unix: i64) -> Result<()> {
        self.delivered.retain(|_, at| now_unix - *at < KEEP_SECS);
        let text = serde_json::to_string(&json!(self.delivered))?;
        crate::storage::replace(&self.path, text.as_bytes(), true)
    }
}

/// Один проход: что пора показать. Давние напоминания помечаются доставленными сразу (показывать нечего),
/// а те, что пора показать, остаются непомеченными до `acknowledge`: если уведомление не ушло, их вернёт следующий проход.
pub fn due(tasks: &[Value], ledger_file: &Path, now: NaiveDateTime, now_unix: i64) -> Result<Vec<Reminder>> {
    log::trace!("core:reminders::due({})", [crate::journal::arg("ledger_file", &ledger_file)].join(", "));
    with_ledger(ledger_file, |ledger| {
        let grace = if ledger.fresh { FRESH_GRACE_SECS } else { GRACE_SECS };
        let (shown, silent) = pending(tasks, now, now_unix, &ledger.delivered, grace);
        // Первый проход создаёт файл, чтобы короткое окно «первого запуска» действовало один раз.
        let changed = ledger.fresh || !silent.is_empty();
        for key in &silent {
            ledger.delivered.insert(key.clone(), now_unix);
        }
        log::info!("reminders: to show {}, marked without showing {}", shown.len(), silent.len());
        Ok((shown, changed))
    })
}

/// Отметить напоминания доставленными после того, как уведомление действительно ушло.
pub fn acknowledge(ledger_file: &Path, keys: &[String], now_unix: i64) -> Result<()> {
    log::trace!("core:reminders::acknowledge({})", [crate::journal::arg("keys", &keys)].join(", "));
    with_ledger(ledger_file, |ledger| {
        for key in keys {
            ledger.delivered.insert(key.clone(), now_unix);
        }
        Ok(((), !keys.is_empty()))
    })?;
    Ok(())
}

/// Файл отметок под блокировкой: два процесса не должны показать одно напоминание дважды.
fn with_ledger<T>(ledger_file: &Path, work: impl FnOnce(&mut Ledger) -> Result<(T, bool)>) -> Result<T> {
    if let Some(dir) = ledger_file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = std::fs::OpenOptions::new().create(true).append(true).open(ledger_file.with_extension("lock"))?;
    lock.lock()?;
    let mut ledger = Ledger::open(ledger_file);
    let (value, changed) = work(&mut ledger)?;
    if changed {
        ledger.save(chrono::Utc::now().timestamp())?;
    }
    Ok(value)
}

impl Reminder {
    /// Для интерфейса: куда вести и что показывать.
    pub fn to_value(&self) -> Value {
        json!({"space": self.space, "id": self.task, "title": self.title, "body": self.body, "urgent": self.urgent, "keys": self.keys})
    }
}
