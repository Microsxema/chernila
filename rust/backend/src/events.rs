//! Слежение за папкой данных: любая запись, будь то окно, служба, MCP или `git pull`,
//! превращается в короткое событие с названием затронутого раздела.
use std::collections::HashMap;
use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

const WATCH: u32 = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_MOVED_FROM | libc::IN_DELETE | libc::IN_CREATE;
/// События одной записи приходят пачкой: ждём, пока папка успокоится.
const QUIET: Duration = Duration::from_millis(120);

/// Раздел данных по пути относительно папки данных; None — служебный файл, о котором сообщать не нужно.
pub fn topic(rel: &Path) -> Option<String> {
    log::trace!("backend:events::topic({})", [chernila_core::journal::arg("rel", &rel)].join(", "));
    let parts: Vec<&str> = rel.components().filter_map(|c| if let Component::Normal(s) = c { s.to_str() } else { None }).collect();
    let first = *parts.first()?;
    let last = *parts.last()?;
    if first == ".git" || last.ends_with(".tmp") || last.starts_with(".op-") || last.starts_with(".chernila-") || last.ends_with(".broken") {
        return None;
    }
    Some(match first {
        "spaces.json" => "spaces".into(),
        "spaces" => format!("space:{}", parts.get(1)?),
        "views.json" => "views".into(),
        "debts.json" => "debts".into(),
        "wishlist" => "wishes".into(),
        "projects.json" | "servers.json" | "tunnels.json" | "work.json" | "invoices" => "system".into(),
        _ => return None,
    })
}

struct Watcher {
    fd: OwnedFd,
    root: PathBuf,
    dirs: HashMap<i32, PathBuf>,
}

impl Watcher {
    fn new(root: &Path) -> io::Result<Self> {
        log::trace!("backend:events::new({})", [chernila_core::journal::arg("root", &root)].join(", "));
        // SAFETY: простой системный вызов без указателей.
        let raw = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: дескриптор только что создан и принадлежит нам.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut w = Self { fd, root: root.to_owned(), dirs: HashMap::new() };
        w.add_tree(root);
        Ok(w)
    }

    /// Наблюдать за папкой и всеми вложенными, кроме `.git`.
    fn add_tree(&mut self, dir: &Path) {
        log::debug!("backend:events::add_tree({})", [chernila_core::journal::arg("dir", &dir)].join(", "));
        let Ok(c) = CString::new(dir.as_os_str().as_encoded_bytes()) else { return };
        // SAFETY: `c` — корректная строка C, дескриптор жив.
        let wd = unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), c.as_ptr(), WATCH) };
        if wd >= 0 {
            self.dirs.insert(wd, dir.to_owned());
        } else {
            log::warn!("watcher: could not watch a directory ({})", io::Error::last_os_error());
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            if e.file_name() != ".git" && e.file_type().is_ok_and(|t| t.is_dir()) {
                self.add_tree(&e.path());
            }
        }
    }

    fn collect(&self, dir: &Path, found: &mut Vec<PathBuf>) {
        log::trace!("backend:events::collect({})", [chernila_core::journal::arg("dir", &dir)].join(", "));
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            if e.file_name() == ".git" {
                continue;
            }
            if let Ok(rel) = e.path().strip_prefix(&self.root) {
                found.push(rel.to_owned());
            }
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                self.collect(&e.path(), found);
            }
        }
    }

    /// Ждать данных до `wait` (None — бесконечно); true, если есть что читать.
    fn ready(&self, wait: Option<Duration>) -> bool {
        let mut p = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let ms = wait.map_or(-1, |d| d.as_millis() as i32);
        // SAFETY: один корректный pollfd.
        unsafe { libc::poll(&mut p, 1, ms) > 0 }
    }

    /// Прочитать накопленное и вернуть пути затронутых файлов.
    fn drain(&mut self) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut buf = [0u8; 16 * 1024];
        // SAFETY: буфер принадлежит нам, длина передана верно.
        let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            return found;
        }
        let (mut at, end) = (0usize, n as usize);
        while at + 16 <= end {
            let wd = i32::from_ne_bytes(buf[at..at + 4].try_into().unwrap());
            let mask = u32::from_ne_bytes(buf[at + 4..at + 8].try_into().unwrap());
            let len = u32::from_ne_bytes(buf[at + 12..at + 16].try_into().unwrap()) as usize;
            let name = &buf[at + 16..(at + 16 + len).min(end)];
            let name = String::from_utf8_lossy(&name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())]).into_owned();
            at += 16 + len;
            if mask & libc::IN_IGNORED != 0 {
                self.dirs.remove(&wd);
                continue;
            }
            let Some(dir) = self.dirs.get(&wd).cloned() else { continue };
            let path = dir.join(&name);
            if mask & libc::IN_ISDIR != 0 && mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0 && name != ".git" {
                self.add_tree(&path);
                // записи могли появиться в новой папке раньше, чем на неё встали часы: сообщаем обо всём, что в ней уже лежит
                self.collect(&path, &mut found);
            }
            if let Ok(rel) = path.strip_prefix(&self.root) {
                found.push(rel.to_owned());
            }
        }
        found
    }
}

/// Следить за папкой и передавать названия затронутых разделов; возвращается при ошибке `emit` (клиент ушёл).
pub fn watch(root: &Path, mut emit: impl FnMut(Vec<String>) -> io::Result<()>) -> io::Result<()> {
    log::trace!("backend:events::watch({})", [chernila_core::journal::arg("root", &root)].join(", "));
    let mut w = Watcher::new(root)?;
    log::info!("watching the data folder: directories {}", w.dirs.len());
    loop {
        w.ready(None);
        let mut paths = w.drain();
        while w.ready(Some(QUIET)) {
            paths.extend(w.drain());
        }
        let mut topics: Vec<String> = paths.iter().filter_map(|p| topic(p)).collect();
        topics.sort();
        topics.dedup();
        if !topics.is_empty() {
            log::debug!("events: {} (changed paths {})", topics.join(", "), paths.len());
            emit(topics)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_map_to_sections() {
        let t = |p: &str| topic(Path::new(p));
        assert_eq!(t("spaces/ab12/tasks.json").as_deref(), Some("space:ab12"));
        assert_eq!(t("spaces/ab12/notes/x.md").as_deref(), Some("space:ab12"));
        assert_eq!(t("spaces.json").as_deref(), Some("spaces"));
        assert_eq!(t("wishlist/items.json").as_deref(), Some("wishes"));
        assert_eq!(t("debts.json").as_deref(), Some("debts"));
        assert_eq!(t("servers.json").as_deref(), Some("system"));
        for ignored in [".git/index", "schema.json", ".op-1.tmp", "spaces/a/tasks.json.tmp", ".chernila-rollback.tmp", ".gitignore", "spaces"] {
            assert_eq!(t(ignored), None, "{ignored}");
        }
    }
}
