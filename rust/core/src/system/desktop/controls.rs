//! Переключатели и ползунки системы: яркость, звук, Bluetooth, «не засыпать»; запуск программ.

use crate::proc;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// Адрес устройства вывода звука по умолчанию в wpctl.
pub const SINK: &str = "@DEFAULT_AUDIO_SINK@";
/// Адрес микрофона по умолчанию в wpctl.
pub const SOURCE: &str = "@DEFAULT_AUDIO_SOURCE@";

/// Вывод команды за три секунды; пусто, если не вышло.
pub fn output(program: &str, args: &[&str]) -> String {
    log::trace!("core:system/desktop/controls::output({})", [crate::journal::arg("program", &program), crate::journal::arg("args", &args)].join(", "));
    match proc::run(Command::new(program).args(args), Duration::from_secs(3)) {
        Ok(Some(out)) => out.stdout.trim().to_string(),
        _ => String::new(),
    }
}

/// Запустить и не ждать.
pub fn run(program: &str, args: &[&str]) {
    log::debug!("core:system/desktop/controls::run({})", [crate::journal::arg("program", &program), crate::journal::arg("args", &args)].join(", "));
    if let Err(e) = proc::detached(Command::new(program).args(args)) {
        log::warn!("{program}: {e}");
    }
}

/// Включён ли Bluetooth: по строке «Soft blocked» в rfkill.
fn bluetooth_on() -> bool {
    let listing = output("rfkill", &["list", "bluetooth"]);
    let tail = listing.split("Soft blocked").last().unwrap_or("");
    tail.split('\n').next().unwrap_or("").contains(": no")
}

/// Включён ли режим «не засыпать»: по ответу `inhibit-idle`.
fn no_sleep_on() -> bool {
    output("inhibit-idle", &[]).replace("\":\"", "\": \"").contains("\"alt\": \"on\"")
}

/// Переключатель системы: название, как узнать состояние и команды включения и выключения.
pub struct Toggle {
    pub name: &'static str,
    pub state: fn() -> bool,
    pub on: &'static [&'static str],
    pub off: &'static [&'static str],
}

/// Микрофон включён, если он не заглушён.
fn microphone_on() -> bool {
    let v = output("wpctl", &["get-volume", SOURCE]);
    !v.is_empty() && !v.contains("MUTED")
}

/// Подпись, «включено ли», команда включения, команда выключения.
pub const TOGGLES: [Toggle; 6] = [
    Toggle {
        name: "Wi-Fi",
        state: || output("nmcli", &["radio", "wifi"]) == "enabled",
        on: &["nmcli", "radio", "wifi", "on"],
        off: &["nmcli", "radio", "wifi", "off"],
    },
    Toggle { name: "Bluetooth", state: bluetooth_on, on: &["rfkill", "unblock", "bluetooth"], off: &["rfkill", "block", "bluetooth"] },
    Toggle {
        name: "Не беспокоить",
        state: || output("makoctl", &["mode"]).contains("do-not-disturb"),
        on: &["makoctl", "mode", "-a", "do-not-disturb"],
        off: &["makoctl", "mode", "-r", "do-not-disturb"],
    },
    Toggle {
        name: "Тёплый свет",
        state: || !output("pgrep", &["-x", "wlsunset"]).is_empty(),
        on: &["/usr/share/sway/scripts/sunset.sh", "toggle"],
        off: &["/usr/share/sway/scripts/sunset.sh", "toggle"],
    },
    Toggle { name: "Не засыпать", state: no_sleep_on, on: &["inhibit-idle", "interactive"], off: &["inhibit-idle", "off"] },
    Toggle { name: "Микрофон", state: microphone_on, on: &["wpctl", "set-mute", SOURCE, "0"], off: &["wpctl", "set-mute", SOURCE, "1"] },
];

/// Громкость в процентах или None, если не удалось прочитать.
pub fn volume() -> Option<i64> {
    let out = output("wpctl", &["get-volume", SINK]);
    let parts: Vec<&str> = out.split_whitespace().collect();
    parts.get(1)?.parse::<f64>().ok().map(|v| (v * 100.0).round_ties_even() as i64)
}

/// Яркость экрана в процентах или None.
pub fn brightness() -> Option<i64> {
    let out = output("brightnessctl", &["-m"]);
    out.split(',').nth(3)?.trim_end_matches('%').parse().ok()
}

/// Ползунок: название, нижняя граница, как прочитать значение и как записать.
pub struct Slider {
    pub name: &'static str,
    pub low: i64,
    pub value: fn() -> Option<i64>,
    pub write: fn(i64),
}

/// Ползунки «Звук» (0–100) и «Яркость» (не ниже 5, чтобы экран не гас).
pub const SLIDERS: [Slider; 2] = [
    Slider { name: "Звук", low: 0, value: volume, write: |v| run("wpctl", &["set-volume", SINK, &format!("{v}%")]) },
    Slider { name: "Яркость", low: 5, value: brightness, write: |v| run("brightnessctl", &["-q", "set", &format!("{v}%")]) },
];

/// Файл .desktop по шаблону с «*» в имени: сначала в ~/.local/share/applications, потом в /usr/share/applications.
fn desktop_app(home: &Path, pattern: &str) -> Option<PathBuf> {
    log::trace!("core:system/desktop/controls::desktop_app({})", [crate::journal::arg("home", &home), crate::journal::arg("pattern", &pattern)].join(", "));
    let (prefix, suffix) = pattern.split_once('*')?;
    for folder in [home.join(".local/share/applications"), PathBuf::from("/usr/share/applications")] {
        let mut names: Vec<String> =
            std::fs::read_dir(&folder).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        names.sort();
        if let Some(name) = names.into_iter().find(|n| n.starts_with(prefix) && n.ends_with(suffix) && n.len() >= prefix.len() + suffix.len()) {
            return Some(folder.join(name));
        }
    }
    None
}

/// Как запустить кнопку быстрого запуска.
pub enum Start {
    Program(String),
    Desktop(PathBuf),
}

/// Кнопки быстрого запуска, для которых программа найдена в системе.
pub fn launchers(home: &Path) -> Vec<(&'static str, Start)> {
    log::trace!("core:system/desktop/controls::launchers({})", [crate::journal::arg("home", &home)].join(", "));
    let program = |name: &str| proc::which(name).map(|_| Start::Program(name.to_string()));
    let board = home.join(".config/sway/chernila/board.sh");
    let found = [
        ("терминал", program("terminator")),
        ("chrome", program("google-chrome-stable")),
        ("webstorm", desktop_app(home, "jetbrains-webstorm*.desktop").map(Start::Desktop)),
        ("goland", desktop_app(home, "jetbrains-goland*.desktop").map(Start::Desktop)),
        ("rustrover", desktop_app(home, "jetbrains-rustrover*.desktop").map(Start::Desktop)),
        ("telegram", desktop_app(home, "org.telegram.desktop*.desktop").map(Start::Desktop)),
        ("файлы", program("pcmanfm-qt")),
        ("доска", proc::which("rnote").map(|_| Start::Program(board.to_string_lossy().into_owned()))),
    ];
    found.into_iter().filter_map(|(label, start)| start.map(|s| (label, s))).collect()
}

/// Запустить программу кнопки.
pub fn start(how: &Start) {
    log::debug!("core:system/desktop/controls::start");
    match how {
        Start::Program(name) => run(name, &[]),
        Start::Desktop(path) => run("gio", &["launch", &path.to_string_lossy()]),
    }
}
