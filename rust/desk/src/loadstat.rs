//! Нагрузка всей машины за последний час: процессор, память, температура и скорость сети.
//!
//! Раз в `EVERY` секунд снимается точка из `/proc` и `/sys`. История хранится в памяти стола (как у `procstat`),
//! поэтому после перезапуска стола она начинается заново.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Duration;

use gtk4::glib;

/// Как часто снимается точка.
pub const EVERY: Duration = Duration::from_secs(10);
/// Сколько точек хранится: 360 по 10 секунд — час.
const KEEP: usize = 360;

/// Одна точка. Проценты целые; скорость в байтах в секунду.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub cpu: u64,
    pub mem: u64,
    /// Температура процессора, °C (0, если датчика нет).
    pub temp: u64,
    pub rx: u64,
    pub tx: u64,
}

/// Счётчики, по разнице которых считаются проценты и скорость.
#[derive(Debug, Clone, Copy, Default)]
struct Counters {
    busy: u64,
    total: u64,
    rx: u64,
    tx: u64,
}

#[derive(Default)]
struct State {
    points: VecDeque<Point>,
    last: Option<Counters>,
    /// Счётчики сети при первом замере: от них считается трафик за сеанс.
    first: Option<Counters>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Из первой строки `/proc/stat`: (занято, всего) в тиках; простой и ожидание ввода-вывода считаются свободным временем.
pub fn parse_cpu(stat: &str) -> Option<(u64, u64)> {
    log::trace!("desk:loadstat::parse_cpu({})", [chernila_core::journal::arg("stat", &stat)].join(", "));
    let f: Vec<u64> = stat.lines().next()?.strip_prefix("cpu")?.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    if f.len() < 5 {
        return None;
    }
    let total: u64 = f.iter().take(8).sum();
    Some((total - f[3] - f[4], total))
}

/// Доля занятой памяти в процентах по `/proc/meminfo` (MemAvailable считает и кэш свободным).
pub fn parse_mem(meminfo: &str) -> Option<u64> {
    log::trace!("desk:loadstat::parse_mem({})", [chernila_core::journal::arg("meminfo", &meminfo)].join(", "));
    let kb = |key: &str| meminfo.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')?.split_whitespace().next()?.parse::<u64>().ok());
    let (total, free) = (kb("MemTotal")?, kb("MemAvailable")?);
    (total > 0).then(|| (total - free.min(total)) * 100 / total)
}

/// Температура процессора, °C: датчик пакета, а если его нет — первая тепловая зона.
fn temp() -> u64 {
    let Ok(zones) = std::fs::read_dir("/sys/class/thermal") else { return 0 };
    let mut any = 0;
    for zone in zones.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("thermal_zone")) {
        let read = |name: &str| std::fs::read_to_string(zone.path().join(name)).ok();
        let Some(t) = read("temp").and_then(|t| t.trim().parse::<i64>().ok()).map(|t| (t / 1000).max(0) as u64) else { continue };
        if read("type").is_some_and(|k| k.trim() == "x86_pkg_temp") {
            return t;
        }
        if any == 0 {
            any = t;
        }
    }
    any
}

/// Суммарные счётчики байт по проводным и беспроводным интерфейсам (туннели, мосты и docker не считаются, иначе трафик задваивается).
fn net_bytes() -> (u64, u64) {
    let Ok(list) = std::fs::read_dir("/sys/class/net") else { return (0, 0) };
    let mut sum = (0, 0);
    for e in list.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(name.starts_with("wl") || name.starts_with("en") || name.starts_with("eth")) {
            continue;
        }
        let read = |f: &str| std::fs::read_to_string(e.path().join("statistics").join(f)).ok().and_then(|t| t.trim().parse::<u64>().ok()).unwrap_or(0);
        sum = (sum.0 + read("rx_bytes"), sum.1 + read("tx_bytes"));
    }
    sum
}

/// Снять точку и добавить её в историю.
fn record() {
    let (busy, total) = std::fs::read_to_string("/proc/stat").ok().and_then(|t| parse_cpu(&t)).unwrap_or((0, 0));
    let (rx, tx) = net_bytes();
    let now = Counters { busy, total, rx, tx };
    let mem = std::fs::read_to_string("/proc/meminfo").ok().and_then(|t| parse_mem(&t)).unwrap_or(0);
    let temp = temp();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.first.get_or_insert(now);
        if let Some(prev) = s.last {
            let dt = EVERY.as_secs();
            let (dbusy, dtotal) = (now.busy.saturating_sub(prev.busy), now.total.saturating_sub(prev.total));
            let point = Point {
                cpu: (dbusy * 100).checked_div(dtotal).unwrap_or(0).min(100),
                mem,
                temp,
                rx: now.rx.saturating_sub(prev.rx) / dt,
                tx: now.tx.saturating_sub(prev.tx) / dt,
            };
            if s.points.len() == KEEP {
                s.points.pop_front();
            }
            s.points.push_back(point);
        }
        s.last = Some(now);
    });
}

/// Запуск замеров: первый сразу (он только запоминает счётчики), дальше каждые `EVERY`.
pub fn start() {
    log::debug!("desk:loadstat::start");
    record();
    glib::timeout_add_local(EVERY, || {
        record();
        glib::ControlFlow::Continue
    });
}

/// История, старые точки первыми.
pub fn history() -> Vec<Point> {
    STATE.with(|s| s.borrow().points.iter().copied().collect())
}

/// Сколько байт принято и отправлено с первого замера.
pub fn traffic() -> (u64, u64) {
    STATE.with(|s| {
        let s = s.borrow();
        match (s.first, s.last) {
            (Some(a), Some(b)) => (b.rx.saturating_sub(a.rx), b.tx.saturating_sub(a.tx)),
            _ => (0, 0),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_line_is_split_into_busy_and_total() {
        // user nice system idle iowait irq softirq steal
        assert_eq!(parse_cpu("cpu  100 0 100 700 100 0 0 0 0 0\ncpu0 1 1 1 1 1"), Some((200, 1000)));
        assert_eq!(parse_cpu("cpu 1 2"), None);
        assert_eq!(parse_cpu("intr 5"), None);
    }

    #[test]
    fn memory_share_uses_available_not_free() {
        assert_eq!(parse_mem("MemTotal:  1000 kB\nMemFree: 10 kB\nMemAvailable:  400 kB\n"), Some(60));
        assert_eq!(parse_mem("MemFree: 1 kB"), None);
    }
}
