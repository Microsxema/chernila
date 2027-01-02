//! Запись данных Store. Блокировка каталога охватывает чтение, изменение и запись.
//! Для нескольких файлов сохраняем прежние и ожидаемые версии до первой замены.
pub mod files;
mod local;
pub mod migrate;
use crate::{Problem, Result};
pub(crate) use local::LocalRepository;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

const JOURNAL: &str = ".chernila-rollback.tmp";

pub(crate) fn replace(path: &Path, bytes: &[u8], private: bool) -> Result<()> {
    log::debug!("core:storage::replace({})", [crate::journal::arg("path", &path), crate::journal::arg("private", &private)].join(", "));
    let dir = path.parent().ok_or_else(|| Problem::new("Не задана папка файла"))?;
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let mode = if private { 0o600 } else { fs::metadata(path).map(|m| m.permissions().mode() & 0o777).unwrap_or(0o644) };
    let mut file = OpenOptions::new().write(true).create_new(true).mode(mode).open(&temp)?;
    let result = (|| -> Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        File::open(dir)?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    log::trace!("core:storage::read_optional({})", [crate::journal::arg("path", &path)].join(", "));
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[derive(Serialize, Deserialize)]
struct Change {
    path: PathBuf,
    before: Option<String>,
    after: String,
}

impl Change {
    // Журнал лежит рядом с данными, поэтому проверяем и загруженные пути.
    fn target(&self, root: &Path) -> Result<PathBuf> {
        log::trace!("core:storage::target({})", [crate::journal::arg("root", &root)].join(", "));
        let mut path = root.to_owned();
        let invalid = || Problem::new("Недопустимый путь в журнале восстановления");
        for part in self.path.components() {
            let Component::Normal(name) = part else { return Err(invalid()) };
            path.push(name);
            if path.is_symlink() {
                return Err(invalid());
            }
        }
        let parts: Vec<_> = self.path.iter().map(|x| x.to_str().unwrap_or_default()).collect();
        match parts.as_slice() {
            [name] if name.strip_prefix(".op-").and_then(|s| s.strip_suffix(".tmp")).is_some_and(|s| uuid::Uuid::parse_str(s).is_ok()) => Ok(path),
            ["invoices", name] if name.ends_with(".md") => Ok(path),
            ["schema.json" | "spaces.json" | "views.json" | "tags.json" | "projects.json" | "work.json" | "servers.json" | "tunnels.json" | "debts.json"]
            | ["wishlist", "items.json"]
            | ["spaces", _, "tasks.json" | "columns.json" | "zones.json" | "stickers.json" | "pins.json" | "canvas.json"] => Ok(path),
            ["spaces", _, "notes", name] if name.ends_with(".md") => Ok(path),
            _ => Err(invalid()),
        }
    }
}

pub(super) struct Writer<'a> {
    root: &'a Path,
    dir: File,
}

impl<'a> Writer<'a> {
    pub(super) fn acquire(root: &'a Path) -> Result<Self> {
        log::trace!("core:storage::acquire({})", [crate::journal::arg("root", &root)].join(", "));
        let dir = File::open(root)?;
        dir.lock()?;
        let writer = Self { root, dir };
        if let Some(data) = read_optional(&root.join(JOURNAL))? {
            let changes: Vec<Change> = serde_json::from_str(&data)?;
            log::warn!("recovery journal found: unfinished group write, documents {}; rolling back", changes.len());
            writer.rollback(&changes)?;
        }
        Ok(writer)
    }

    fn finish(&self) -> Result<()> {
        fs::remove_file(self.root.join(JOURNAL))?;
        self.dir.sync_all()?;
        Ok(())
    }

    fn rollback(&self, changes: &[Change]) -> Result<()> {
        let mut pending = Vec::new();
        for change in changes {
            let path = change.target(self.root)?;
            let actual = read_optional(&path)?;
            if actual == change.before {
                continue;
            }
            if actual.as_deref() != Some(&change.after) {
                log::error!("recovery stopped: version conflict in {}", change.path.display());
                return Err(Problem::new(format!("Конфликт восстановления в {}. Журнал сохранён", change.path.display())));
            }
            pending.push((path, &change.before));
        }
        for (path, before) in pending {
            if let Some(text) = before {
                replace(&path, text.as_bytes(), true)?;
            } else {
                fs::remove_file(&path)?;
                File::open(path.parent().unwrap())?.sync_all()?;
            }
        }
        log::info!("recovery finished: documents rolled back {}", changes.len());
        self.finish()
    }

    pub(super) fn commit(&self, files: Vec<(PathBuf, String)>) -> Result<()> {
        log::debug!("core:storage::commit");
        let mut changes = Vec::new();
        for (path, after) in files {
            let relative = path.strip_prefix(self.root).map_err(|_| Problem::new("Файл вне папки данных"))?;
            let mut change = Change { path: relative.to_owned(), before: None, after };
            change.before = read_optional(&change.target(self.root)?)?;
            if change.before.as_ref() != Some(&change.after) {
                changes.push(change);
            }
        }
        if changes.is_empty() {
            return Ok(());
        }
        log::debug!("write: changed documents {}, {}", changes.len(), if changes.len() == 1 { "single file" } else { "group with rollback journal" });
        if let [change] = changes.as_slice() {
            return replace(&change.target(self.root)?, change.after.as_bytes(), true);
        }
        replace(&self.root.join(JOURNAL), &serde_json::to_vec(&changes)?, true)?;
        for change in &changes {
            let path = change.target(self.root)?;
            if let Err(e) = replace(&path, change.after.as_bytes(), true) {
                log::error!("group write interrupted at {}: {e}; rolling back", change.path.display());
                self.rollback(&changes)?;
                return Err(e);
            }
        }
        self.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn interrupted_batch_rolls_back_once_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let changes = vec![
            Change { path: "debts.json".into(), before: Some("[]".into()), after: "[{}]".into() },
            Change { path: "spaces/demo/columns.json".into(), before: None, after: "[]".into() },
            Change { path: "spaces/demo/tasks.json".into(), before: Some("[]".into()), after: "[{}]".into() },
        ];
        fs::create_dir_all(root.join("spaces/demo")).unwrap();
        fs::write(root.join("schema.json"), "{\"version\": 4}").unwrap();
        fs::write(root.join(JOURNAL), serde_json::to_vec(&changes).unwrap()).unwrap();
        fs::write(root.join("debts.json"), "[{}]").unwrap();
        fs::write(root.join("spaces/demo/columns.json"), "[]").unwrap();
        fs::write(root.join("spaces/demo/tasks.json"), "[]").unwrap();
        for _ in 0..2 {
            Store::new(root).unwrap();
            assert!(!root.join(JOURNAL).exists());
            assert!(!root.join("spaces/demo/columns.json").exists());
            assert_eq!(fs::read_to_string(root.join("debts.json")).unwrap(), "[]");
            assert_eq!(fs::read_to_string(root.join("spaces/demo/tasks.json")).unwrap(), "[]");
        }
    }

    #[test]
    fn recovery_refuses_conflicts_and_paths_outside_store() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("debts.json"), "updated").unwrap();
        for path in ["debts.json", "../debts.json", "/debts.json", ".git/config"] {
            let changes = [Change { path: path.into(), before: None, after: "[]".into() }];
            fs::write(root.join(JOURNAL), serde_json::to_vec(&changes).unwrap()).unwrap();
            assert!(Store::new(root).is_err());
            assert!(root.join(JOURNAL).exists());
            assert_eq!(fs::read_to_string(root.join("debts.json")).unwrap(), "updated");
        }
    }
}

/// Сколько хранятся квитанции повторяемых операций: повтор запроса приходит через секунды, а не через недели.
const RECEIPT_TTL: std::time::Duration = std::time::Duration::from_secs(14 * 24 * 3600);
/// Больше квитанций не держим, даже свежих: лишние старейшие удаляются.
const RECEIPT_MAX: usize = 2000;

/// Удаляет старые квитанции `.op-<uuid>.tmp` в корне данных; возвращает, сколько удалено.
/// Трогает только файлы с таким именем. Вызывается под блокировкой записи.
pub(crate) fn prune_receipts(root: &Path, now: std::time::SystemTime, ttl: std::time::Duration, max: usize) -> usize {
    log::trace!("core:storage::prune_receipts({})", [crate::journal::arg("root", &root)].join(", "));
    let Ok(entries) = fs::read_dir(root) else { return 0 };
    let mut receipts: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            name.to_str().and_then(|n| n.strip_prefix(".op-")).and_then(|n| n.strip_suffix(".tmp")).is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        })
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    receipts.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut removed = 0;
    for (index, (modified, path)) in receipts.iter().enumerate() {
        let old = now.duration_since(*modified).is_ok_and(|age| age > ttl);
        if (old || index >= max) && fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        log::info!("operation receipts removed: {removed}");
    }
    removed
}

#[cfg(test)]
mod receipt_tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn receipt(root: &Path, age_days: u64) -> PathBuf {
        let path = root.join(format!(".op-{}.tmp", uuid::Uuid::new_v4()));
        let file = File::create(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age_days * 24 * 3600)).unwrap();
        path
    }

    #[test]
    fn old_receipts_go_and_other_files_stay() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (fresh, old) = (receipt(root, 1), receipt(root, 30));
        let other = [root.join("spaces.json"), root.join(".op-не-квитанция.tmp"), root.join(".chernila-rollback.tmp")];
        for path in &other {
            fs::write(path, "x").unwrap();
        }
        assert_eq!(prune_receipts(root, SystemTime::now(), RECEIPT_TTL, RECEIPT_MAX), 1);
        assert!(fresh.exists() && !old.exists());
        assert!(other.iter().all(|p| p.exists()));
    }

    #[test]
    fn newest_receipts_are_kept_within_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let newest = receipt(dir.path(), 0);
        let older: Vec<_> = (1..=3).map(|d| receipt(dir.path(), d)).collect();
        assert_eq!(prune_receipts(dir.path(), SystemTime::now(), RECEIPT_TTL, 2), 2);
        assert!(newest.exists() && older[0].exists() && !older[1].exists() && !older[2].exists());
    }
}
