//! Туннели ssh: разбор команды, запуск и остановка (systemd-run), проверка.

use crate::files::*;
use crate::proc;
use crate::servers::{destination, is_server};
use fancy_regex::Regex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

/// Виды SSH-туннелей: L — порт сервера к себе, R — свой порт на сервер, D — SOCKS-прокси.
pub const KINDS: [(&str, &str); 3] = [("L", "-L  порт сервера к себе"), ("R", "-R  свой порт на сервер"), ("D", "-D  SOCKS-прокси")];
/// Параметры ssh для фонового туннеля: без оболочки (-N), без вопросов (BatchMode), с проверкой связи и таймаутом.
pub const SSH_OPTIONS: [&str; 9] = ["-N", "-o", "BatchMode=yes", "-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=30", "-o", "ConnectTimeout=10"];

/// Цель «хост:порт» (хост — имя или IPv6 в скобках).
static TARGET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A([\w.-]+|\[[0-9a-fA-F:]+\]):(\d+)\z").unwrap());
/// Разбивает строку по двоеточиям, не трогая IPv6 в квадратных скобках.
static PARTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]*\]|[^:]+").unwrap());
/// Только буквы, цифры и подчёркивание: так проверяется номер туннеля.
static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A\w+\z").unwrap());

/// Параметры ssh по умолчанию.
pub fn ssh_options() -> Vec<String> {
    SSH_OPTIONS.iter().map(|s| s.to_string()).collect()
}

/// Сохранённый туннель: номер, название, заметка, вид, сервер, порт, цель и теги.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tunnel {
    pub id: String,
    pub name: String,
    pub note: String,
    pub kind: String,
    pub server: String,
    pub port: String,
    pub target: String,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub workspace: String,
}

/// Результат разбора строки с командой ssh (вид, сервер, порт, цель) и что из неё пропущено.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub kind: String,
    pub server: String,
    pub port: String,
    pub target: String,
    pub skipped: String,
}

/// Порт — целое число от 1 до 65535.
fn valid_port(text: &str) -> bool {
    log::trace!("core:system/connections/tunnels::valid_port({})", [crate::journal::arg("text", &text)].join(", "));
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()) && text.parse::<u64>().is_ok_and(|p| 0 < p && p < 65536)
}

/// Почему такой туннель нельзя сохранить; пустая строка — можно.
pub fn problem(t: &Tunnel) -> String {
    if t.name.is_empty() {
        return "нужно название".into();
    }
    if !is_server(&t.server) {
        return "сервер: user@host, user@host:2222 или имя из ~/.ssh/config".into();
    }
    if !valid_port(&t.port) {
        return "порт: число от 1 до 65535".into();
    }
    if t.kind != "D" {
        match TARGET.captures(&t.target).ok().flatten() {
            Some(m) if valid_port(&m[2]) => {}
            _ => return "куда: host:port, например db.local:5432".into(),
        }
    }
    String::new()
}

/// Разбирает вставленную команду ssh; None, если это не она.
pub fn parse(text: &str) -> Option<Parsed> {
    log::trace!("core:system/connections/tunnels::parse({})", [crate::journal::arg("text", &text)].join(", "));
    let mut words = shlex::split(&text.replace('↵', " "))?;
    if words.first().map(String::as_str) == Some("ssh") {
        words.remove(0);
    }
    let (mut found, mut server, mut port, mut skipped): (Option<(char, String)>, String, String, Vec<String>) = (None, String::new(), String::new(), vec![]);
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        let head: String = word.chars().take(2).collect();
        let rest: String = word.chars().skip(2).collect();
        if ["-L", "-R", "-D"].contains(&head.as_str()) {
            found = Some((head.chars().nth(1).unwrap(), if rest.is_empty() { words.next().unwrap_or_default() } else { rest }));
        } else if head == "-p" {
            port = if rest.is_empty() { words.next().unwrap_or_default() } else { rest };
        } else if ["-i", "-o", "-J", "-l", "-F"].contains(&head.as_str()) {
            skipped.push(head);
            if rest.is_empty() {
                words.next();
            }
        } else if !word.starts_with('-') && server.is_empty() {
            server = word;
        }
    }
    let (kind, spec) = found?;
    if server.is_empty() {
        return None;
    }
    let parts: Vec<String> = PARTS.find_iter(&spec).flatten().map(|m| m.as_str().to_string()).collect();
    let (local, target) = if kind == 'D' {
        (parts.last().cloned().unwrap_or_default(), String::new())
    } else if parts.len() >= 3 {
        // возможный адрес привязки впереди отбрасываем
        let n = parts.len();
        (parts[n - 3].clone(), format!("{}:{}", parts[n - 2], parts[n - 1]))
    } else {
        return None;
    };
    Some(Parsed {
        kind: kind.to_string(),
        server: if port.is_empty() { server } else { format!("{server}:{port}") },
        port: local,
        target,
        skipped: skipped.join(" "),
    })
}

/// Аргумент пересылки для ssh: «порт» для SOCKS, иначе «порт:цель».
pub fn forward(t: &Tunnel) -> String {
    if t.kind == "D" {
        t.port.clone()
    } else {
        format!("{}:{}", t.port, t.target)
    }
}

/// Полная команда ssh для туннеля с заданными параметрами.
pub fn command(t: &Tunnel, options: &[String]) -> Vec<String> {
    log::trace!("core:system/connections/tunnels::command({})", [crate::journal::arg("options", &options)].join(", "));
    let mut all = vec!["ssh".to_string()];
    all.extend(options.iter().cloned());
    all.extend([format!("-{}", t.kind), forward(t), "--".into(), destination(&t.server)]);
    all
}

/// Описание туннеля человеческим языком: откуда куда и через какой сервер.
pub fn describe(t: &Tunnel) -> String {
    match t.kind.as_str() {
        "L" => format!("localhost:{}  →  {}  через {}", t.port, t.target, t.server),
        "R" => format!("{}:{}  →  {}  на этом ноутбуке", t.server, t.port, t.target),
        _ => format!("SOCKS localhost:{}  через {}", t.port, t.server),
    }
}

/// Имя временной службы systemd, в которой работает туннель: chernila-tunnel-<номер>.
pub fn unit(t: &Tunnel) -> String {
    format!("chernila-tunnel-{}", t.id)
}

/// Слушает ли кто-то этот порт на компьютере.
pub fn listening(port: &str) -> bool {
    log::trace!("core:system/connections/tunnels::listening({})", [crate::journal::arg("port", &port)].join(", "));
    let Ok(number) = port.parse::<u32>() else { return false };
    let wanted = format!(":{number:04X}");
    ["/proc/net/tcp", "/proc/net/tcp6"].iter().any(|name| {
        std::fs::read_to_string(name).is_ok_and(|table| {
            table.lines().skip(1).any(|line| {
                let f: Vec<&str> = line.split_whitespace().collect();
                f.len() > 3 && f[3] == "0A" && f[1].ends_with(&wanted)
            })
        })
    })
}

/// ('off'|'wait'|'on'|'error', пояснение).
pub fn status(t: &Tunnel) -> (String, String) {
    let name = unit(t);
    let state = proc::output("systemctl", &["--user", "is-active", &name]);
    match state.as_str() {
        "active" if t.kind == "R" || listening(&t.port) => ("on".into(), "работает".into()),
        "active" | "activating" => ("wait".into(), "подключается…".into()),
        "failed" => {
            let log = proc::output("journalctl", &["--user", "-u", &name, "_COMM=ssh", "-n", "1", "-o", "cat"]);
            ("error".into(), if log.is_empty() { "ssh завершился с ошибкой".into() } else { log })
        }
        _ => ("off".into(), "выключен".into()),
    }
}

/// Возвращает текст ошибки или пустую строку.
pub fn start(t: &Tunnel) -> String {
    log::debug!("core:system/connections/tunnels::start");
    if t.kind != "R" && listening(&t.port) {
        return format!("порт {} уже занят", t.port);
    }
    let name = unit(t);
    proc::output("systemctl", &["--user", "reset-failed", &name]);
    let mut run = Command::new("systemd-run");
    run.args(["--user", "--quiet"]).arg(format!("--unit={name}"));
    if let Some(sock) = std::env::var_os("SSH_AUTH_SOCK").filter(|s| !s.is_empty()) {
        run.arg(format!("--setenv=SSH_AUTH_SOCK={}", sock.to_string_lossy()));
    }
    run.args(command(t, &ssh_options()));
    match proc::run(&mut run, Duration::from_secs(30)) {
        Ok(Some(out)) if out.code != 0 => out.stderr.trim().to_string(),
        Ok(Some(_)) => String::new(),
        Ok(None) => "systemd-run не ответил".into(),
        Err(e) => e.to_string(),
    }
}

/// Остановить службу туннеля и сбросить её состояние сбоя.
pub fn stop(t: &Tunnel) {
    log::debug!("core:system/connections/tunnels::stop");
    let name = unit(t);
    proc::output("systemctl", &["--user", "stop", &name]);
    proc::output("systemctl", &["--user", "reset-failed", &name]);
}

/// Прочитать tunnels.json; записи неверного вида, с неверным номером или с проблемами отбрасываются.
pub fn load(path: &Path) -> Vec<Tunnel> {
    log::debug!("core:system/connections/tunnels::load({})", [crate::journal::arg("path", &path)].join(", "));
    let items: Vec<Tunnel> = load_items(path, decode);
    items
}
pub(crate) fn decode(item: &serde_json::Value) -> Option<Option<Tunnel>> {
    let t = Tunnel {
        id: field(item, "id")?,
        name: field(item, "name")?,
        note: field(item, "note")?,
        kind: field(item, "kind")?,
        server: field(item, "server")?,
        port: field(item, "port")?,
        target: field(item, "target")?,
        tags: string_list(item, "tags")?,
        workspace: item["workspace"].as_str().unwrap_or_default().into(),
    };
    (KINDS.iter().any(|(k, _)| *k == t.kind) && WORDS.is_match(&t.id).unwrap_or(false) && problem(&t).is_empty()).then_some(Some(t))
}

/// Записать tunnels.json.
pub fn save(path: &Path, items: &[Tunnel]) -> crate::Result<()> {
    log::debug!("core:system/connections/tunnels::save({})", [crate::journal::arg("path", &path)].join(", "));
    save_json(path, items, true)
}

/// Путь tunnels.json в папке данных.
pub fn store_path(dir: &Path) -> PathBuf {
    log::trace!("core:system/connections/tunnels::store_path({})", [crate::journal::arg("dir", &dir)].join(", "));
    dir.join("tunnels.json")
}
