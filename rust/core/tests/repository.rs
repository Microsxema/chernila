//! Один набор сценариев для двух реализаций. Вторая не обращается к диску.
use chernila_core::{
    repository::{Key, Repository, WriteSession},
    store::Store,
    Result,
};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

#[derive(Default)]
struct Memory {
    reject_batch: std::sync::atomic::AtomicBool,
    documents: Mutex<HashMap<Key, Vec<u8>>>,
    writer: Mutex<()>,
}
struct Session<'a> {
    db: &'a Memory,
    _guard: MutexGuard<'a, ()>,
}

impl Repository for Memory {
    fn get(&self, key: &Key) -> Result<Option<Vec<u8>>> {
        Ok(self.documents.lock().unwrap().get(key).cloned())
    }
    fn notes(&self, id: &str) -> Result<Vec<(String, SystemTime)>> {
        Ok(self
            .documents
            .lock()
            .unwrap()
            .keys()
            .filter_map(|k| match k {
                Key::Note { space, name } if space == id => Some((name.clone(), SystemTime::UNIX_EPOCH)),
                _ => None,
            })
            .collect())
    }
    fn writer(&self) -> Result<Box<dyn WriteSession + '_>> {
        Ok(Box::new(Session { db: self, _guard: self.writer.lock().unwrap() }))
    }
}
impl WriteSession for Session<'_> {
    fn put(&self, key: &Key, bytes: &[u8]) -> Result<()> {
        self.db.documents.lock().unwrap().insert(key.clone(), bytes.to_vec());
        Ok(())
    }
    fn delete(&self, key: &Key) -> Result<()> {
        self.db.documents.lock().unwrap().remove(key);
        Ok(())
    }
    fn commit(&self, changes: Vec<(Key, String)>) -> Result<()> {
        if self.db.reject_batch.load(std::sync::atomic::Ordering::Relaxed) {
            assert_eq!(changes.len(), 2);
            return Err(chernila_core::Problem::new("Сбой записи группы"));
        }
        self.db.documents.lock().unwrap().extend(changes.into_iter().map(|(key, text)| (key, text.into_bytes())));
        Ok(())
    }
}

fn contract(open: impl Fn() -> Store) {
    let db = open();
    let space = db.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    let other = db.add_space("Проект").unwrap()["id"].as_str().unwrap().to_string();
    db.set_columns(&space, &[json!({"name":"План","defaults":"#поиск"}), json!({"name":"Готово"})]).unwrap();
    db.add_task(&space, "Тест", None).unwrap();
    db.add_task(&other, "Ещё #поиск", None).unwrap();
    let note = db.add_note(&other, "План", "").unwrap();
    db.save_note(&other, &note, "#поиск").unwrap();
    db.save_view("Проекты", "#новый").unwrap();
    assert_eq!(db.tag_rename("поиск", "новый").unwrap(), 3);
    drop(db);
    let db = open();
    assert_eq!(db.query(db.views().unwrap()[0]["q"].as_str().unwrap()).unwrap().len(), 2);
    assert_eq!(db.notes(&other).unwrap()[0]["text"], "#новый");
    db.delete_note(&other, &note).unwrap();
    assert!(db.notes(&other).unwrap().is_empty());
    assert_eq!(db.calendar().unwrap()["tasks"].as_array().unwrap().len(), 2);
}

#[test]
fn same_contract_without_files_or_git() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("no-files");
    let memory = Arc::new(Memory::default());
    contract(|| Store::with_repository(&path, memory.clone()).unwrap());
    assert!(!path.exists());
    contract(|| Store::new(temp.path().join("local")).unwrap());
}

#[test]
fn billing_connections_projects_and_invoices_are_portable() {
    use chernila_core::{repository::operation_id, system::System};
    let mem = Arc::new(Memory::default());
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("no-files");
    let db = Store::with_repository(&root, mem.clone()).unwrap();
    let space = db.spaces().unwrap()[0]["id"].clone();
    let open = || System::with_repository(&root, mem.clone());
    let sys = open();
    sys.call("project_add", &json!({"path":dir.path(),"space":space})).unwrap();
    sys.call("server_save", &json!({"name":"test","server":"stage.example.invalid","workspace":space})).unwrap();
    let client = sys.call("client_add", &json!({"text":"Пример 1000 ₽"})).unwrap();
    let log = json!({"client":client,"text":"1.5 работа","operation_id":operation_id()});
    sys.call("hours_log", &log).unwrap();
    let sys = open();
    sys.call("hours_log", &log).unwrap();
    let request = json!({"client":client,"operation_id":operation_id()});
    let file = sys.call("invoice", &request).unwrap();
    assert_eq!(open().call("invoice", &request).unwrap(), file);
    let work = sys.call("work", &json!({})).unwrap();
    assert_eq!(work["entries"].as_array().unwrap().len(), 1);
    assert_eq!(work["invoices"][0]["sum"], 1500.0);
    assert_eq!(sys.call("ssh_index", &json!({})).unwrap()["servers"][0]["workspace"], space);
    assert!(mem.get(&Key::Projects).unwrap().is_some());
    assert_eq!(mem.documents.lock().unwrap().keys().filter(|k| matches!(k, Key::Invoice(_))).count(), 1);
    assert!(!root.exists());
}

#[test]
fn rejected_project_batch_preserves_project_and_task() {
    let mem = Arc::new(Memory::default());
    let dir = tempfile::tempdir().unwrap();
    let db = Store::with_repository(dir.path(), mem.clone()).unwrap();
    let sys = chernila_core::system::System::with_repository(dir.path(), mem.clone());
    let sid = db.spaces().unwrap()[0]["id"].as_str().unwrap().to_owned();
    mem.writer().unwrap().put(&Key::Projects, br#"[{"id":"p1","name":"Demo","path":"~/demo","tags":[]}]"#).unwrap();
    let task = db.add_task(&sid, "Проверка", None).unwrap();
    db.update_task(&sid, task["id"].as_str().unwrap(), json!({"project_id":"p1"}).as_object().unwrap()).unwrap();
    let before = mem.documents.lock().unwrap().clone();
    mem.reject_batch.store(true, std::sync::atomic::Ordering::Relaxed);
    let error = sys.call("project_remove", &json!({"project_id":"p1"})).unwrap_err();
    assert!(error.to_string().contains("Сбой записи группы"));
    assert_eq!(*mem.documents.lock().unwrap(), before);
}
