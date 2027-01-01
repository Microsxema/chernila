//! Серверы: адреса, проверка доступа, вход, список из ~/.ssh/config.

use crate::files::*;
use crate::proc::{self, Out};
use crate::text::truthy;
use fancy_regex::Regex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Допустимый адрес сервера: user@host, host:порт, IPv6 в скобках; не начинается с «-» (чтобы адрес не стал параметром ssh).
pub static SERVER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A(?!-)[\w.@:\[\]-]+\z").unwrap());
/// Адрес оканчивается портом «:число».
static PORT_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r":\d+\z").unwrap());
/// Строка «Host …» в ~/.ssh/config.
static HOST_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?im)^\s*host[\s=]+(.+)$").unwrap());

/// Похоже ли на допустимый адрес сервера.
pub fn is_server(text: &str) -> bool {
    log::trace!("core:system/connections/servers::is_server({})", [crate::journal::arg("text", &text)].join(", "));
    SERVER.is_match(text).unwrap_or(false)
}

/// Сохранённый сервер: название, заметка, адрес, теги и признак «скрыт».
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Server {
    pub name: String,
    pub note: String,
    pub server: String,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub workspace: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

/// Адрес в виде, который понимает ssh: с портом получается ssh://адрес.
pub fn destination(server: &str) -> String {
    log::trace!("core:system/connections/servers::destination({})", [crate::journal::arg("server", &server)].join(", "));
    if PORT_END.is_match(server).unwrap_or(false) {
        format!("ssh://{server}")
    } else {
        server.to_string()
    }
}

/// «user@host», «user@host:2222» или «ssh -p 2222 user@host» -> адрес; пусто, если не разобрать.
pub fn address(text: &str) -> String {
    log::trace!("core:system/connections/servers::address({})", [crate::journal::arg("text", &text)].join(", "));
    let Some(mut words) = shlex::split(text) else { return String::new() };
    if words.first().map(String::as_str) == Some("ssh") {
        words.remove(0);
    }
    let (mut server, mut port) = (String::new(), String::new());
    let mut words = words.into_iter();
    while let Some(word) = words.next() {
        if let Some(rest) = word.strip_prefix("-p") {
            port = if rest.is_empty() { words.next().unwrap_or_default() } else { rest.to_string() };
        } else if ["-i", "-o", "-J", "-F", "-l", "-L", "-R", "-D"].contains(&word.as_str()) {
            words.next();
        } else if !word.starts_with('-') && server.is_empty() {
            server = word;
        }
    }
    if !port.is_empty() {
        server = if port.chars().all(|c| c.is_ascii_digit()) { format!("{server}:{port}") } else { String::new() };
    }
    if is_server(&server) {
        server
    } else {
        String::new()
    }
}

/// Имена Host из ~/.ssh/config, кроме шаблонов.
pub fn from_config(home: &Path) -> Vec<String> {
    log::trace!("core:system/connections/servers::from_config({})", [crate::journal::arg("home", &home)].join(", "));
    let Ok(text) = std::fs::read_to_string(home.join(".ssh/config")) else { return Vec::new() };
    let mut found: Vec<String> = Vec::new();
    for caps in HOST_LINE.captures_iter(&text).flatten() {
        for name in caps[1].split_whitespace() {
            if is_server(name) && !found.iter().any(|f| f == name) {
                found.push(name.to_string());
            }
        }
    }
    found
}

/// Прочитать servers.json; записи с недопустимым адресом отбрасываются.
pub fn load(path: &Path) -> Vec<Server> {
    log::debug!("core:system/connections/servers::load({})", [crate::journal::arg("path", &path)].join(", "));
    load_items(path, decode)
}
pub(crate) fn decode(s: &serde_json::Value) -> Option<Option<Server>> {
    let server = field(s, "server")?;
    if !is_server(&server) {
        return Some(None);
    }
    Some(Some(Server {
        name: field(s, "name")?,
        note: field(s, "note")?,
        server,
        tags: string_list(s, "tags")?,
        workspace: s["workspace"].as_str().unwrap_or_default().into(),
        hidden: s.get("hidden").is_some_and(truthy),
    }))
}

/// Записать servers.json.
pub fn save(path: &Path, items: &[Server]) -> crate::Result<()> {
    log::debug!("core:system/connections/servers::save({})", [crate::journal::arg("path", &path)].join(", "));
    save_json(path, items, true)
}

/// Терминал с ssh; не закрывается сам, чтобы было видно ошибку. Без DBus: иначе запущенный terminator склеивает аргументы в одну строку.
pub fn connect(server: &str) {
    log::debug!("core:system/connections/servers::connect({})", [crate::journal::arg("server", &server)].join(", "));
    if proc::which("terminator").is_some() {
        let _ = proc::detached(Command::new("terminator").args([
            "--no-dbus",
            "-x",
            "sh",
            "-c",
            "ssh -- \"$1\"; printf \"\\nEnter — закрыть \"; read _",
            "sh",
            &destination(server),
        ]));
    }
}

/// Что сказал ssh при пробном входе: (стиль, текст).
pub fn judge_check(done: &Out, elapsed: Duration) -> (String, String) {
    if done.code == 0 {
        return ("on".into(), format!("доступен · вход по ключу · {} мс", elapsed.as_millis()));
    }
    let last = done.stderr.trim().lines().last().unwrap_or("ошибка").to_string();
    if last.contains("Permission denied") {
        return ("wait".into(), "сервер отвечает, нужен пароль или другой ключ".into());
    }
    if done.stderr.contains("Host key verification failed") {
        return ("wait".into(), "ключ сервера не подтверждён: нажми «подключиться»".into());
    }
    ("error".into(), last)
}

/// Пробует войти без пароля и ничего не выполняет. Возвращает (стиль, текст).
pub fn check(server: &str) -> (String, String) {
    let started = Instant::now();
    let dest = destination(server);
    match proc::run(Command::new("ssh").args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "--", &dest, "true"]), Duration::from_secs(20)) {
        Ok(Some(done)) => judge_check(&done, started.elapsed()),
        Ok(None) => ("error".into(), "не отвечает".into()),
        Err(_) => ("error".into(), "ssh не найден".into()),
    }
}

/// Путь servers.json в папке данных.
pub fn store_path(dir: &Path) -> PathBuf {
    log::trace!("core:system/connections/servers::store_path({})", [crate::journal::arg("dir", &dir)].join(", "));
    dir.join("servers.json")
}
