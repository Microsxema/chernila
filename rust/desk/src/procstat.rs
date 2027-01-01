//! Сколько стол занимает в системе: память, потоки, дескрипторы, процессорное время.
//!
//! Значения читаются из `/proc/self`. Раз в `EVERY` секунд записывается точка в историю
//! (последний час в памяти стола), по ней видно, растёт ли память со временем, то есть течёт ли она.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::time::Duration;

use gtk4::glib;

/// Как часто снимается точка.
pub const EVERY: Duration = Duration::from_secs(10);
/// Сколько точек хранится: 360 по 10 секунд — час.
const KEEP: usize = 360;

/// Один снимок. Память в килобайтах.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sample {
    /// Всё, что процесс держит в оперативной памяти (VmRSS).
    pub rss: u64,
    /// Куча и стек самого стола (RssAnon): по ней видно утечку.
    pub anon: u64,
    /// Библиотеки и отображённые файлы (RssFile).
    pub file: u64,
    /// Пик за всё время работы (VmHWM).
    pub peak: u64,
    pub threads: u64,
    pub fds: u64,
    /// Процессорное время, секунды.
    pub cpu: f64,
    /// Сколько работает, секунды.
    pub uptime: f64,
}

thread_local! {
    /// Последние замеры процесса стола в памяти потока интерфейса.
    static HISTORY: RefCell<VecDeque<Sample>> = const { RefCell::new(VecDeque::new()) };
}

/// Достаёт число килобайт из строки вида `VmRSS:   12345 kB`.
fn kb(status: &str, key: &str) -> u64 {
    log::trace!("desk:procstat::kb({})", [chernila_core::journal::arg("status", &status), chernila_core::journal::arg("key", &key)].join(", "));
    status
        .lines()
        .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix(':')))
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

/// Разбор `/proc/self/status`. Потоки и дескрипторы, процессорное время и время работы заполняются отдельно.
pub fn parse_status(status: &str) -> Sample {
    log::trace!("desk:procstat::parse_status({})", [chernila_core::journal::arg("status", &status)].join(", "));
    Sample {
        rss: kb(status, "VmRSS"),
        anon: kb(status, "RssAnon"),
        file: kb(status, "RssFile"),
        peak: kb(status, "VmHWM"),
        threads: kb(status, "Threads"),
        ..Sample::default()
    }
}

/// Процессорное время и время запуска из `/proc/self/stat` (поля после имени программы в скобках).
pub fn parse_stat(stat: &str, ticks: f64) -> Option<(f64, f64)> {
    log::trace!("desk:procstat::parse_stat({})", [chernila_core::journal::arg("stat", &stat), chernila_core::journal::arg("ticks", &ticks)].join(", "));
    let after = stat.rsplit_once(')')?.1;
    let f: Vec<&str> = after.split_whitespace().collect();
    // после «)» идут поля с третьего: состояние — f[0], utime — f[11], stime — f[12], starttime — f[19]
    let num = |i: usize| f.get(i).and_then(|s| s.parse::<f64>().ok());
    Some(((num(11)? + num(12)?) / ticks, num(19)? / ticks))
}

/// Один замер: память (всего, куча, файлы, пик), потоки, открытые файлы, процессорное время и время работы.
pub fn take() -> Sample {
    let mut s = std::fs::read_to_string("/proc/self/status").map(|t| parse_status(&t)).unwrap_or_default();
    s.fds = std::fs::read_dir("/proc/self/fd").map_or(0, |d| d.count() as u64);
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    let boot = std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next().and_then(|n| n.parse::<f64>().ok())).unwrap_or(0.0);
    if let Some((cpu, started)) = std::fs::read_to_string("/proc/self/stat").ok().and_then(|t| parse_stat(&t, ticks)) {
        s.cpu = cpu;
        s.uptime = (boot - started).max(0.0);
    }
    s
}

/// Сделать замер и добавить его в историю (она ограничена).
fn record() {
    let s = take();
    HISTORY.with(|h| {
        let mut h = h.borrow_mut();
        if h.len() == KEEP {
            h.pop_front();
        }
        h.push_back(s);
    });
}

/// Запускает снятие точек: одна сразу и дальше каждые `EVERY`. Стоит копейки: одно чтение `/proc`.
pub fn start() {
    log::debug!("desk:procstat::start");
    record();
    glib::timeout_add_local(EVERY, || {
        record();
        glib::ControlFlow::Continue
    });
}

/// История замеров, старые первыми.
pub fn history() -> Vec<Sample> {
    HISTORY.with(|h| h.borrow().iter().copied().collect())
}

/// Столбики `▁▂▃▄▅▆▇█` по значениям; не больше `width` символов (длиннее ряд усредняется).
pub fn spark(values: &[u64], width: usize) -> String {
    log::trace!("desk:procstat::spark({})", [chernila_core::journal::arg("width", &width)].join(", "));
    if values.is_empty() || width == 0 {
        return String::new();
    }
    let cells: Vec<f64> = (0..width.min(values.len()))
        .map(|i| {
            let n = width.min(values.len());
            let (a, b) = (i * values.len() / n, ((i + 1) * values.len() / n).max(i * values.len() / n + 1));
            values[a..b].iter().sum::<u64>() as f64 / (b - a) as f64
        })
        .collect();
    let (lo, hi) = cells.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    /// Восемь ступеней высоты для текстового графика.
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    cells.iter().map(|v| if hi - lo < 1.0 { BARS[0] } else { BARS[(((v - lo) / (hi - lo)) * 7.0).round() as usize] }).collect()
}

/// «1 ч 05 мин», «12 мин», «40 с».
pub fn duration(secs: f64) -> String {
    log::trace!("desk:procstat::duration({})", [chernila_core::journal::arg("secs", &secs)].join(", "));
    let s = secs as u64;
    match s {
        0..=59 => format!("{s} с"),
        60..=3599 => format!("{} мин", s / 60),
        _ => format!("{} ч {:02} мин", s / 3600, s % 3600 / 60),
    }
}

/// Память в человеческом виде из килобайт.
pub fn mem(kb: u64) -> String {
    log::trace!("desk:procstat::mem({})", [chernila_core::journal::arg("kb", &kb)].join(", "));
    if kb >= 1024 * 10 {
        format!("{} МБ", kb / 1024)
    } else if kb >= 1024 {
        format!("{:.1} МБ", kb as f64 / 1024.0)
    } else {
        format!("{kb} КБ")
    }
}

/// Куда движется память: `(изменение за окно в КБ, длина окна в секундах)` по первой и последней точке.
pub fn trend(points: &[Sample], pick: fn(&Sample) -> u64) -> Option<(i64, f64)> {
    let (first, last) = (points.first()?, points.last()?);
    (points.len() >= 2).then(|| (pick(last) as i64 - pick(first) as i64, (points.len() - 1) as f64 * EVERY.as_secs_f64()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_parsed() {
        let text = "Name:\tchernila-desk\nVmHWM:\t  250000 kB\nVmRSS:\t  200000 kB\nRssAnon:\t   40000 kB\nRssFile:\t  150000 kB\nThreads:\t12\n";
        let s = parse_status(text);
        assert_eq!((s.rss, s.anon, s.file, s.peak, s.threads), (200_000, 40_000, 150_000, 250_000, 12));
    }

    #[test]
    fn missing_fields_are_zero() {
        assert_eq!(parse_status("Name: x\n"), Sample::default());
    }

    #[test]
    fn stat_with_spaces_and_brackets_in_the_name() {
        // имя программы может содержать пробелы и скобки: берём всё после последней «)»
        let stat = "123 (my (prog) x) S 1 2 3 4 5 6 7 8 9 10 500 250 0 0 20 0 4 0 1000 99 88";
        let (cpu, started) = parse_stat(stat, 100.0).unwrap();
        assert_eq!(cpu, 7.5);
        assert_eq!(started, 10.0);
    }

    #[test]
    fn spark_scales_between_min_and_max() {
        assert_eq!(spark(&[1, 1, 1], 10), "▁▁▁");
        assert_eq!(spark(&[0, 100], 10), "▁█");
        assert_eq!(spark(&[0, 0, 100, 100], 2), "▁█");
        assert_eq!(spark(&[], 5), "");
    }

    #[test]
    fn trend_needs_two_points() {
        let a = Sample { anon: 1000, ..Sample::default() };
        let b = Sample { anon: 1500, ..Sample::default() };
        assert_eq!(trend(&[a], |s| s.anon), None);
        assert_eq!(trend(&[a, b], |s| s.anon), Some((500, 10.0)));
    }

    #[test]
    fn units_are_readable() {
        assert_eq!(duration(40.0), "40 с");
        assert_eq!(duration(300.0), "5 мин");
        assert_eq!(duration(3900.0), "1 ч 05 мин");
        assert_eq!(mem(512), "512 КБ");
        assert_eq!(mem(2048), "2.0 МБ");
        assert_eq!(mem(204_800), "200 МБ");
    }
}
