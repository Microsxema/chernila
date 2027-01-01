//! Черновики принадлежат конкретному каталогу данных и не попадают в Git.
//! Поток один. Очередь объединяет частые изменения одного документа.
use crate::app::App;
use gtk4::glib;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Condvar, LazyLock, Mutex},
};

#[derive(Default)]
struct Queue {
    pending: Mutex<HashMap<PathBuf, Option<Value>>>,
    wake: Condvar,
}
static QUEUE: LazyLock<Queue> = LazyLock::new(Queue::default);
static START: std::sync::Once = std::sync::Once::new();

fn persist(path: &Path, data: Option<&Value>) -> Result<(), String> {
    log::trace!("desk:drafts::persist({})", [chernila_core::journal::arg("path", &path)].join(", "));
    match data {
        Some(data) => chernila_core::files::save_json(path, data, true).map_err(|e| e.0),
        None => match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
    }
}
fn worker() {
    loop {
        let mut pending = QUEUE.pending.lock().unwrap();
        while pending.is_empty() {
            pending = QUEUE.wake.wait(pending).unwrap()
        }
        let path = pending.keys().next().unwrap().clone();
        let data = pending[&path].clone();
        drop(pending);
        if let Err(e) = persist(&path, data.as_ref()) {
            log::error!("could not write the draft: {e}")
        }
        let mut pending = QUEUE.pending.lock().unwrap();
        if pending.get(&path) == Some(&data) {
            pending.remove(&path);
        }
    }
}

#[derive(Clone)]
pub struct Draft(PathBuf);
impl Draft {
    fn at(dir: &Path, root: &Path, space: &str, kind: &str, id: &str) -> Self {
        log::trace!(
            "desk:drafts::at({})",
            [
                chernila_core::journal::arg("dir", &dir),
                chernila_core::journal::arg("root", &root),
                chernila_core::journal::arg("space", &space),
                chernila_core::journal::arg("kind", &kind),
                chernila_core::journal::arg("id", &id)
            ]
            .join(", ")
        );
        let key = json!([root.as_os_str().as_encoded_bytes(), space, kind, id]).to_string();
        let digest = glib::compute_checksum_for_string(glib::ChecksumType::Sha256, &key).unwrap();
        Self(dir.join(format!("{digest}.json")))
    }
    pub fn new(app: &App, space: &str, kind: &str, id: &str) -> Self {
        log::trace!(
            "desk:drafts::new({})",
            [chernila_core::journal::arg("space", &space), chernila_core::journal::arg("kind", &kind), chernila_core::journal::arg("id", &id)].join(", ")
        );
        Self::at(&chernila_core::journal::path().with_file_name("drafts"), app.backend.root(), space, kind, id)
    }
    pub fn read(&self) -> Option<Value> {
        let pending = QUEUE.pending.lock().unwrap();
        if let Some(value) = pending.get(&self.0) {
            return value.clone();
        }
        serde_json::from_slice(&fs::read(&self.0).ok()?).ok()
    }
    pub fn update(&self, data: Option<Value>) {
        log::debug!("desk:drafts::update");
        START.call_once(|| {
            std::thread::spawn(worker);
        });
        log::trace!("draft: {}", if data.is_some() { "being written" } else { "being removed" });
        QUEUE.pending.lock().unwrap().insert(self.0.clone(), data);
        QUEUE.wake.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_is_scoped_and_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(chernila_core::repository::operation_id());
        let at = |root: &str, space: &str, kind: &str| Draft::at(&dir, Path::new(root), space, kind, "../имя");
        let draft = at("desk", "a", "note");
        let value = json!({"text":"Черновик"});
        persist(&draft.0, Some(&value)).unwrap();
        assert_eq!(draft.0.parent(), Some(dir.as_path()));
        assert_eq!(fs::metadata(&draft.0).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(at("desk", "a", "note").read(), Some(value));
        for other in [at("other", "a", "note"), at("desk", "b", "note"), at("desk", "a", "task")] {
            assert_eq!(other.read(), None)
        }
        persist(&draft.0, None).unwrap();
        assert_eq!(draft.read(), None);
        fs::remove_dir(dir).unwrap();
    }
}
