//! Процессы: список для диспетчера и завершение.

use std::collections::HashMap;

/// Без этих программ рабочий стол развалится: кнопки завершения у них нет.
pub const KEEP: [&str; 15] = [
    "sway",
    "swaybg",
    "waybar",
    "systemd",
    "(sd-pam)",
    "dbus-daemon",
    "dbus-broker",
    "dbus-broker-lau",
    "pipewire",
    "pipewire-pulse",
    "wireplumber",
    "Xwayland",
    "python3",
    "gtklock",
    "swayidle",
];

/// Имя, тики процессора, байты памяти.
pub type Sample = (String, u64, u64);

/// Размер страницы памяти, байт.
fn page() -> u64 {
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as u64 }
}

/// Сколько «тиков» процессорного времени в секунде.
fn ticks_per_second() -> f64 {
    unsafe { libc::sysconf(libc::_SC_CLK_TCK) as f64 }
}

/// {pid: (имя, тики процессора, байты памяти)} для своих процессов.
pub fn processes() -> HashMap<u32, Sample> {
    let mut found = HashMap::new();
    let me = unsafe { libc::getuid() };
    let Ok(entries) = std::fs::read_dir("/proc") else { return found };
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        use std::os::unix::fs::MetadataExt;
        if entry.metadata().map(|m| m.uid()).ok() != Some(me) {
            continue;
        }
        let (Ok(stat), Ok(statm)) = (std::fs::read_to_string(format!("/proc/{pid}/stat")), std::fs::read_to_string(format!("/proc/{pid}/statm"))) else {
            continue;
        };
        let Some(close) = stat.rfind(')') else { continue };
        let name = stat[..close].split_once('(').map(|x| x.1).unwrap_or("").to_string();
        let fields: Vec<&str> = stat[close + 1..].split_whitespace().collect();
        let memory: Vec<u64> = statm.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if fields.len() < 13 || memory.len() < 3 {
            continue;
        }
        let ticks = fields[11].parse::<u64>().unwrap_or(0) + fields[12].parse::<u64>().unwrap_or(0);
        // общие страницы вычитаем, иначе у многопроцессных программ память считается много раз
        found.insert(pid, (name, ticks, memory[1].saturating_sub(memory[2]) * page()));
    }
    found
}

/// Процессы с одним именем, объединённые в строку: суммарная загрузка процессора, память и номера.
#[derive(Debug, Clone)]
pub struct Group {
    pub name: String,
    pub cpu: f64,
    pub memory: u64,
    pub pids: Vec<u32>,
}

/// Сгруппировать процессы по имени; загрузка считается по приросту тиков между двумя замерами (`seconds` — время между ними) и делится на число ядер, то есть это доля всей машины.
pub fn summarize(before: &HashMap<u32, Sample>, now: &HashMap<u32, Sample>, seconds: f64) -> Vec<Group> {
    log::trace!("core:system/desktop/processes::summarize({})", [crate::journal::arg("seconds", &seconds)].join(", "));
    let cpus = std::thread::available_parallelism().map(|n| n.get() as f64).unwrap_or(1.0);
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Group> = HashMap::new();
    for (pid, (name, ticks, memory)) in now {
        let g = groups.entry(name.clone()).or_insert_with(|| {
            order.push(name.clone());
            Group { name: name.clone(), cpu: 0.0, memory: 0, pids: vec![] }
        });
        if let Some(old) = before.get(pid).filter(|o| &o.0 == name && seconds > 0.0) {
            g.cpu += ticks.saturating_sub(old.1) as f64 / ticks_per_second() / seconds / cpus * 100.0;
        }
        g.memory += memory;
        g.pids.push(*pid);
    }
    order.into_iter().filter_map(|n| groups.remove(&n)).collect()
}

/// Просит программу завершиться (SIGTERM); номер мог достаться другой программе — такие пропускаем.
pub fn finish(name: &str, pids: &[u32]) {
    log::debug!("core:system/desktop/processes::finish({})", [crate::journal::arg("name", &name)].join(", "));
    for pid in pids {
        let Ok(comm) = std::fs::read_to_string(format!("/proc/{pid}/comm")) else { continue };
        if comm.trim_end_matches('\n') != name {
            continue;
        }
        unsafe { libc::kill(*pid as i32, libc::SIGTERM) };
    }
}
