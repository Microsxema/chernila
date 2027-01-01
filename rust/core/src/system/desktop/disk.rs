//! Сколько места занимает домашняя папка и её кэши. Только читает: ничего не удаляет и не меняет.
//!
//! Размер считается как у `du`: по занятым блокам диска, а не по длине файла; жёсткие ссылки считаются
//! один раз, символические ссылки не раскрываются, чужие файловые системы (другие диски) пропускаются.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// Сколько самых больших записей показывать в каждом списке.
const TOP: usize = 12;

/// Папки внутри домашней, у которых показывается разбивка по содержимому: именно там копится кэш.
const EXPAND: [&str; 3] = [".cache", ".local/share", ".config"];

/// Места вне домашней папки, которые тоже занимают диск и которые можно прочитать без прав администратора.
const SYSTEM: [(&str, &str); 2] = [("кэш пакетов pacman", "/var/cache/pacman/pkg"), ("журнал systemd", "/var/log/journal")];

/// Место на разделе, где лежит путь: (всего, свободно) в байтах.
pub fn space(path: &Path) -> Option<(u64, u64)> {
    log::trace!("core:system/desktop/disk::space({})", [crate::journal::arg("path", &path)].join(", "));
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `c` — корректная C-строка, `st` — пустая структура нужного размера для записи ответа.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0).then(|| (st.f_blocks as u64 * st.f_frsize as u64, st.f_bavail as u64 * st.f_frsize as u64))
}

/// Идентификатор файла для учёта жёстких ссылок: (устройство, номер).
type Id = (u64, u64);

/// Занятое место папки или файла в байтах. Недоступное пропускается.
pub fn size_of(path: &Path, seen: &Mutex<HashSet<Id>>) -> u64 {
    log::trace!("core:system/desktop/disk::size_of({})", [crate::journal::arg("path", &path)].join(", "));
    let Ok(meta) = std::fs::symlink_metadata(path) else { return 0 };
    let device = meta.dev();
    let mut total = 0;
    let mut stack: Vec<PathBuf> = Vec::new();
    // сам корень считается отдельно, чтобы файл и папка шли одним путём
    total += own_size(&meta, seen);
    if meta.is_dir() {
        stack.push(path.to_path_buf());
    }
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            // чужой раздел (другой диск, сетевая папка) в размер не входит
            if meta.dev() != device {
                continue;
            }
            total += own_size(&meta, seen);
            if meta.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    total
}

/// Сколько занимает сам объект (без содержимого папки); жёсткая ссылка учитывается один раз.
fn own_size(meta: &std::fs::Metadata, seen: &Mutex<HashSet<Id>>) -> u64 {
    if meta.is_file() && meta.nlink() > 1 && !seen.lock().unwrap_or_else(|e| e.into_inner()).insert((meta.dev(), meta.ino())) {
        return 0;
    }
    meta.blocks() * 512
}

/// Размеры прямых потомков папки, самые большие первыми; считаются параллельно.
fn children(dir: &Path, seen: &Mutex<HashSet<Id>>) -> Vec<(String, u64)> {
    log::trace!("core:system/desktop/disk::children({})", [crate::journal::arg("dir", &dir)].join(", "));
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let next = Mutex::new(0usize);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let i = {
                    let mut n = next.lock().unwrap_or_else(|e| e.into_inner());
                    let i = *n;
                    *n += 1;
                    i
                };
                let Some(path) = paths.get(i) else { break };
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let bytes = size_of(path, seen);
                found.lock().unwrap_or_else(|e| e.into_inner()).push((name, bytes));
            });
        }
    });
    let mut list = found.into_inner().unwrap_or_default();
    list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    list
}

fn items(list: &[(String, u64)]) -> Vec<Value> {
    list.iter().take(TOP).map(|(name, bytes)| json!({"name": name, "bytes": bytes})).collect()
}

/// Полный отчёт: раздел, домашняя папка целиком, её крупнейшие записи, разбивка кэшей и системные места.
/// Считается долго (десятки секунд на большой папке), поэтому вызывать только в фоне.
pub fn report(home: &Path) -> Value {
    log::trace!("core:system/desktop/disk::report({})", [crate::journal::arg("home", &home)].join(", "));
    let started = Instant::now();
    let seen = Mutex::new(HashSet::new());
    let top = children(home, &seen);
    // отдельно считаем разбивку выбранных папок; их размер уже входит в `top`, поэтому здесь это второй проход,
    // но по спискам, которые в разы меньше всей домашней папки
    let groups: Vec<Value> = EXPAND
        .iter()
        .filter_map(|rel| {
            let path = home.join(rel);
            path.is_dir().then(|| {
                let inner = children(&path, &Mutex::new(HashSet::new()));
                let total: u64 = inner.iter().map(|(_, b)| b).sum();
                json!({"name": format!("~/{rel}"), "bytes": total, "items": items(&inner)})
            })
        })
        .collect();
    let system: Vec<Value> = SYSTEM
        .iter()
        .filter(|(_, path)| Path::new(path).is_dir())
        .map(|(name, path)| json!({"name": name, "path": path, "bytes": size_of(Path::new(path), &Mutex::new(HashSet::new()))}))
        .collect();
    let home_bytes: u64 = top.iter().map(|(_, b)| b).sum();
    let (total, free) = space(home).unwrap_or((0, 0));
    json!({
        "fs": {"total": total, "free": free},
        "home": home_bytes,
        "entries": items(&top),
        "groups": groups,
        "system": system,
        "seconds": started.elapsed().as_secs_f64(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_files_once_even_with_hard_links() {
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("a");
        std::fs::write(&big, vec![1u8; 100_000]).unwrap();
        let alone = size_of(dir.path(), &Mutex::new(HashSet::new()));
        std::fs::hard_link(&big, dir.path().join("b")).unwrap();
        let linked = size_of(dir.path(), &Mutex::new(HashSet::new()));
        assert!(alone >= 100_000, "размер папки не меньше содержимого: {alone}");
        assert_eq!(alone, linked, "жёсткая ссылка не должна удваивать размер");
    }

    #[test]
    fn symlinks_are_not_followed_and_nested_dirs_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("x/y");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("f"), vec![1u8; 50_000]).unwrap();
        let without = size_of(dir.path(), &Mutex::new(HashSet::new()));
        std::os::unix::fs::symlink(dir.path().join("x"), dir.path().join("loop")).unwrap();
        let with = size_of(dir.path(), &Mutex::new(HashSet::new()));
        assert!(without >= 50_000);
        assert!(with - without < 8192, "ссылка занимает только себя: {without} -> {with}");
    }

    #[test]
    fn report_lists_biggest_first_and_sums_home() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(home.path().join(".cache/big")).unwrap();
        std::fs::create_dir_all(home.path().join(".cache/small")).unwrap();
        std::fs::write(home.path().join(".cache/big/f"), vec![1u8; 300_000]).unwrap();
        std::fs::write(home.path().join(".cache/small/f"), vec![1u8; 10_000]).unwrap();
        let r = report(home.path());
        let group = &r["groups"][0];
        assert_eq!(group["name"], "~/.cache");
        assert_eq!(group["items"][0]["name"], "big");
        assert!(r["home"].as_u64().unwrap() >= 310_000);
        assert_eq!(r["entries"][0]["name"], ".cache");
    }

    /// Отчёт по настоящей домашней папке: `cargo test -p chernila-core real_home -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_home() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let r = report(&home);
        println!("{}", serde_json::to_string_pretty(&r).unwrap());
    }
}
