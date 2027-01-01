//! Сигналы о срочном и чтение состояния системы (батарея, диск, процессор).

use crate::proc;
use crate::tunnels::{self, Tunnel};
use crate::work::{self, Work};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::Value;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// Уровень «красный»: нужно сделать сейчас.
pub const RED: i32 = 2;
/// Уровень «жёлтый»: скоро или стоит заметить.
pub const YELLOW: i32 = 1;

/// Состояние системы, которое читается долго.
#[derive(Default)]
pub struct SystemState {
    pub battery: Option<(i64, String)>,
    pub temp: Option<i64>,
    pub disk: Option<u64>,
    pub tunnels: Vec<(Tunnel, String, String)>,
    pub failed: Vec<(String, String)>,
    pub hot: bool,
    pub work: Work,
}

/// Откуда сигнал: задача, батарея, диск, туннель, служба, температура, таймер или счёт.
pub enum Kind {
    Task(Value),
    Battery,
    Disk,
    Tunnel(String),
    Unit,
    Temp,
    Timer,
    Bill,
}

impl Kind {
    /// Имя вида сигнала для интерфейса.
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Task(_) => "task",
            Kind::Battery => "battery",
            Kind::Disk => "disk",
            Kind::Tunnel(_) => "tunnel",
            Kind::Unit => "unit",
            Kind::Temp => "temp",
            Kind::Timer => "timer",
            Kind::Bill => "bill",
        }
    }
}

/// Один сигнал: уровень, ключ (чтобы его можно было скрыть), заголовок, причина и вид.
pub struct Signal {
    pub level: i32,
    pub key: String,
    pub title: String,
    pub why: String,
    pub kind: Kind,
}

/// Разобрать срок задачи в дату и время.
fn stamp(due: &str) -> Option<NaiveDateTime> {
    log::trace!("core:system/desktop/signals::stamp({})", [crate::journal::arg("due", &due)].join(", "));
    work::parse_stamp(due)
}

/// Срок для показа: время, если сегодня, иначе дата и время.
pub fn due_text(due: &str, now: NaiveDateTime) -> String {
    log::trace!("core:system/desktop/signals::due_text({})", [crate::journal::arg("due", &due)].join(", "));
    let when = stamp(due).unwrap_or(now);
    when.format(if when.date() == now.date() { "%H:%M" } else { "%d.%m %H:%M" }).to_string()
}

/// Вывод команды за 10 секунд; пустая строка, если не получилось.
fn output(program: &str, args: &[&str]) -> String {
    log::trace!("core:system/desktop/signals::output({})", [crate::journal::arg("program", &program), crate::journal::arg("args", &args)].join(", "));
    match proc::run(Command::new(program).args(args), Duration::from_secs(10)) {
        Ok(Some(out)) => out.stdout.trim().to_string(),
        _ => String::new(),
    }
}

/// Сколько свободных байт на диске, где лежит путь.
fn free_bytes(path: &Path) -> Option<u64> {
    log::trace!("core:system/desktop/signals::free_bytes({})", [crate::journal::arg("path", &path)].join(", "));
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0).then(|| st.f_bavail as u64 * st.f_frsize as u64)
}

/// Медленная часть проверок: выполняется в отдельном потоке.
pub fn read_system(home: &Path, items: Vec<tunnels::Tunnel>) -> SystemState {
    log::trace!("core:system/desktop/signals::read_system({})", [crate::journal::arg("home", &home)].join(", "));
    let mut state = SystemState { disk: free_bytes(home), ..Default::default() };
    if let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") {
        for bat in entries.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("BAT")) {
            let read = |name: &str| std::fs::read_to_string(bat.path().join(name)).ok();
            if let (Some(capacity), Some(status)) = (read("capacity").and_then(|c| c.trim().parse().ok()), read("status")) {
                state.battery = Some((capacity, status.trim().to_string()));
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir("/sys/class/thermal") {
        for zone in entries.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("thermal_zone")) {
            let read = |name: &str| std::fs::read_to_string(zone.path().join(name)).ok();
            if read("type").is_some_and(|t| t.trim() == "x86_pkg_temp") {
                if let Some(t) = read("temp").and_then(|t| t.trim().parse::<i64>().ok()) {
                    state.temp = Some(t.div_euclid(1000));
                }
            }
        }
    }
    state.tunnels = items
        .into_iter()
        .map(|t| {
            let (kind, text) = tunnels::status(&t);
            (t, kind, text)
        })
        .collect();
    for scope in ["--system", "--user"] {
        for line in output("systemctl", &[scope, "--failed", "--plain", "--no-legend"]).lines() {
            if let Some(unit) = line.split_whitespace().next().filter(|_| !line.starts_with("chernila-tunnel-")) {
                state.failed.push((scope.to_string(), unit.to_string()));
            }
        }
    }
    state
}

/// Красные первыми. `tasks` — дела с полем due вида 2026-12-20T15:00.
pub fn signals(tasks: &[Value], state: &SystemState, now: NaiveDateTime) -> Vec<Signal> {
    log::trace!("core:system/desktop/signals::signals({})", [crate::journal::arg("tasks", &tasks)].join(", "));
    let mut found: Vec<Signal> = Vec::new();
    for t in tasks {
        let due = t["due"].as_str().unwrap_or("");
        if due.is_empty() || crate::store::is_done(t) {
            continue;
        }
        let Some(when) = stamp(due) else { continue };
        let minutes = (when - now).num_milliseconds() as f64 / 60000.0;
        let (id, title) = (t["id"].as_str().unwrap_or(""), t["title"].as_str().unwrap_or(""));
        if minutes <= 0.0 {
            found.push(Signal {
                level: RED,
                key: format!("task:{id}"),
                title: title.into(),
                why: format!("срок был в {}", due_text(due, now)),
                kind: Kind::Task(t.clone()),
            });
        } else if minutes <= 60.0 {
            found.push(Signal {
                level: YELLOW,
                key: format!("task:{id}"),
                title: title.into(),
                why: format!("через {} мин", minutes as i64 + 1),
                kind: Kind::Task(t.clone()),
            });
        }
    }
    if let Some((capacity, status)) = &state.battery {
        if status == "Discharging" && *capacity <= 20 {
            found.push(Signal {
                level: if *capacity <= 8 { RED } else { YELLOW },
                key: "battery".into(),
                title: format!("батарея {capacity}%"),
                why: "зарядка не подключена".into(),
                kind: Kind::Battery,
            });
        }
    }
    /// Гибибайт в байтах.
    const GIB: u64 = 1 << 30;
    if let Some(free) = state.disk.filter(|f| *f < 15 * GIB) {
        found.push(Signal {
            level: if free < 5 * GIB { RED } else { YELLOW },
            key: "disk".into(),
            title: "диск почти полон".into(),
            why: format!("свободно {:.1} ГБ", free as f64 / GIB as f64),
            kind: Kind::Disk,
        });
    }
    for (tunnel, kind, text) in &state.tunnels {
        if kind == "error" || kind == "wait" {
            found.push(Signal {
                level: if kind == "error" { RED } else { YELLOW },
                key: format!("tunnel:{}", tunnel.id),
                title: format!("туннель «{}» {}", tunnel.name, if kind == "error" { "отключился" } else { "подключается" }),
                why: text.clone(),
                kind: Kind::Tunnel(tunnel.workspace.clone()),
            });
        }
    }
    for (scope, unit) in &state.failed {
        found.push(Signal {
            level: RED,
            key: format!("unit:{unit}"),
            title: format!("служба {unit} упала"),
            why: if scope == "--system" { "системная" } else { "пользовательская" }.into(),
            kind: Kind::Unit,
        });
    }
    if let (Some(temp), true) = (state.temp.filter(|t| *t != 0), state.hot) {
        found.push(Signal {
            level: if temp >= 95 { RED } else { YELLOW },
            key: "temp".into(),
            title: format!("процессор {temp}°"),
            why: "держится дольше минуты".into(),
            kind: Kind::Temp,
        });
    }
    if let Some(timer) = work::running(&state.work) {
        let spent = work::hours(timer, now);
        let note = timer["note"].as_str().unwrap_or("");
        found.push(Signal {
            level: if spent >= 4.0 { YELLOW } else { 0 },
            key: format!("timer:{}", timer["id"].as_str().unwrap_or("")),
            title: format!("идёт таймер {} · {}", work::clock(spent), work::name_of(&state.work, timer["client"].as_str().unwrap_or(""))),
            why: if spent >= 4.0 {
                "давно не останавливался".into()
            } else if note.is_empty() {
                "работа".into()
            } else {
                note.into()
            },
            kind: Kind::Timer,
        });
    }
    for bill in &state.work.invoices {
        let date = bill["date"].as_str().and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok());
        let Some(date) = date else { continue };
        let days = (now.date() - date).num_days();
        if !crate::text::truthy(&bill["paid"]) && days >= 14 {
            found.push(Signal {
                level: YELLOW,
                key: format!("bill:{}", bill["id"].as_str().unwrap_or("")),
                title: format!("{} не оплатила счёт", work::name_of(&state.work, bill["client"].as_str().unwrap_or(""))),
                why: format!("{} · {days} дн. назад", work::money(bill["sum"].as_f64().unwrap_or(0.0), bill["currency"].as_str().unwrap_or(""))),
                kind: Kind::Bill,
            });
        }
    }
    found.sort_by_key(|s| -s.level);
    found
}
