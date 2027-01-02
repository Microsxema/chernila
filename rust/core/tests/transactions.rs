use chernila_core::{api::Api, repository::operation_id, system::System};
use serde_json::json;
use std::fs;

#[test]
fn payment_is_applied_once_across_clients_restart_and_retry() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Api::new(dir.path()).unwrap();
    let debt = open().call("add_debt", &json!({"who":"Пример","amount":"100"})).unwrap();
    let id = operation_id();
    let args = json!({"debt":debt,"amount":"25","operation_id":id});
    std::thread::scope(|scope| {
        for _ in 0..5 {
            scope.spawn(|| open().call("pay_debt", &args).unwrap());
        }
    });
    let api = open();
    api.call("pay_debt", &args).unwrap();
    assert_eq!(api.store.debts().unwrap()[0]["left"], 75.0);
    let mut changed = args.clone();
    changed["amount"] = "30".into();
    assert!(api.call("pay_debt", &changed).is_err());
    assert!(api.call("more_debt", &args).is_err());
    changed["operation_id"] = operation_id().into();
    changed["amount"] = "300".into();
    assert!(api.call("pay_debt", &changed).is_err());
    changed["amount"] = "25".into();
    api.call("pay_debt", &changed).unwrap();
    assert_eq!(api.store.debts().unwrap()[0]["left"], 50.0);
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(fs::metadata(dir.path().join(format!(".op-{id}.tmp"))).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn current_data_keeps_its_bytes_and_future_version_blocks_existing_writers() {
    let dir = tempfile::tempdir().unwrap();
    let spaces = dir.path().join("spaces.json");
    let schema = dir.path().join("schema.json");
    fs::write(&schema, r#"{"version":4}"#).unwrap();
    fs::write(&spaces, r#"[{"id":"s","name":"A","extension":123}]"#).unwrap();
    let before = fs::read(&spaces).unwrap();
    let api = Api::new(dir.path()).unwrap();
    assert_eq!(fs::read(&spaces).unwrap(), before);
    let manifest: serde_json::Value = serde_json::from_str(&fs::read_to_string(&schema).unwrap()).unwrap();
    assert_eq!(manifest["version"], 4);
    let sys = System::new(dir.path());
    for value in [r#"{"version":500}"#, "bad"] {
        fs::write(&schema, value).unwrap();
        assert!(Api::new(dir.path()).is_err());
        assert!(api.store.add_space("B").is_err());
        assert!(sys.call("client_add", &json!({"text":"Пример 2000"})).is_err());
        assert_eq!(fs::read(&spaces).unwrap(), before);
        assert_eq!(fs::read_to_string(&schema).unwrap(), value);
    }
}

#[test]
fn cross_workspace_links_and_note_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let api = Api::new(dir.path()).unwrap();
    let first = api.store.spaces().unwrap()[0]["id"].clone();
    let second = api.store.add_space("B").unwrap()["id"].clone();
    let request = json!({"space":second,"title":"Документ","operation_id":operation_id()});
    let name = api.call("add_note", &request).unwrap();
    assert_eq!(api.call("add_note", &request).unwrap(), name);
    let target = json!({"kind":"note","space":second,"id":name});
    let create = json!({"space":first,"text":"Тест","links":[target],"operation_id":operation_id()});
    let task = api.call("add_task", &create).unwrap();
    assert_eq!(api.call("add_task", &create).unwrap(), task);
    assert_eq!(task["links"][0], target);
    assert_eq!(api.call("resolve", &json!({"target":target})).unwrap()["name"], name);
    for bad in [json!({"kind":"task","id":"1"}), json!({"kind":"debt","space":"a","id":"1"}), json!({"kind":"space","id":""})] {
        assert!(api.call("add_task", &json!({"space":first,"text":"Ошибка","links":[bad]})).is_err());
    }
    assert_eq!(api.store.tasks(first.as_str().unwrap()).unwrap().len(), 1);
    assert!(api.call("save_note", &json!({"space":second,"name":name,"text":"новый","expected":"устарел"})).is_err());
    assert_eq!(api.call("resolve", &json!({"target":target})).unwrap()["text"], "# Документ\n\n");
}

#[test]
fn invalid_receipt_cannot_partially_commit() {
    let dir = tempfile::tempdir().unwrap();
    let api = Api::new(dir.path()).unwrap();
    let id = operation_id();
    let key = dir.path().join(format!(".op-{id}.tmp"));
    fs::write(&key, "invalid").unwrap();
    assert!(api.call("add_space", &json!({"name":"X","operation_id":id})).is_err());
    assert_eq!(api.store.spaces().unwrap().len(), 1);
    assert!(api.call("add_space", &json!({"name":"X","operation_id":"../path"})).is_err());
}
