//! Контракт старых файлов и одинаковое поведение формы, календаря и доски.
use chernila_core::store::Store;
use serde_json::{json, Value};
use std::fs;
use tempfile::TempDir;

fn fixture() -> (TempDir, Store, String) {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::new(dir.path()).unwrap();
    let space = db.spaces().unwrap()[0]["id"].as_str().unwrap().to_owned();
    // Новое пространство без колонок; для большинства проверок нужен шаблон из трёх колонок.
    assert!(db.columns(&space).unwrap().is_empty());
    let template = r#"[{"id":"todo","name":"к выполнению"},{"id":"doing","name":"в работе"},{"id":"done","name":"выполнено"}]"#;
    fs::write(dir.path().join("spaces").join(&space).join("columns.json"), template).unwrap();
    (dir, db, space)
}

#[test]
fn new_space_has_no_columns_and_tasks_live_outside_them() {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::new(dir.path()).unwrap();
    let space = db.spaces().unwrap()[0]["id"].as_str().unwrap().to_owned();
    assert!(db.columns(&space).unwrap().is_empty());
    let task = db.add_task(&space, "Без доски", None).unwrap();
    assert_eq!(task["column"], "");
    db.update_task(&space, task["id"].as_str().unwrap(), json!({"done":true}).as_object().unwrap()).unwrap();
    assert_eq!(db.tasks(&space).unwrap()[0]["done"], true);
    assert_eq!(db.state(&space).unwrap()["spaces"][0]["open"], 0);
    // Колонки появляются по выбору; пустой список остаётся пустым и не заменяется шаблоном.
    db.set_columns(&space, &[json!({"name":"Идеи"}), json!({"name":"Сделано"})]).unwrap();
    let cols = db.columns(&space).unwrap();
    assert_eq!(cols.len(), 2);
    assert_eq!(db.tasks(&space).unwrap()[0]["column"], cols[0]["id"], "задача без колонки переезжает в первую");
    db.set_columns(&space, &[]).unwrap();
    assert!(db.columns(&space).unwrap().is_empty());
    assert_eq!(db.tasks(&space).unwrap()[0]["column"], "");
}

#[test]
fn editor_and_checkbox_advance_the_same_occurrence() {
    let (_dir, db, space) = fixture();
    for patch in [json!({"done":true}), json!({"done":true,"due":"2099-01-10T12:30","repeat":"daily","column":"todo","tags":[]})] {
        let t = db.add_task(&space, "Повтор", None).unwrap();
        let id = t["id"].as_str().unwrap();
        db.update_task(&space, id, json!({"due":"2099-01-10T12:30","repeat":"daily"}).as_object().unwrap()).unwrap();
        db.update_task(&space, id, patch.as_object().unwrap()).unwrap();
        let tasks = db.tasks(&space).unwrap();
        let current = tasks.last().unwrap();
        assert_eq!(current["due"], "2099-01-11T12:30");
        assert_ne!(current["done"], true);
    }
}

#[test]
fn legacy_board_preserves_extensions_and_return_column_across_restart() {
    let (dir, db, space) = fixture();
    let folder = dir.path().join("spaces").join(&space);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("columns.json"),r##"[{"id":"todo","name":"План","plugin":{"v":1}},{"id":"calls","name":"Созвоны","target":"done","reopen":true,"defaults":"#звонок"},{"id":"done","name":"Готово"}]"##).unwrap();
    fs::write(folder.join("tasks.json"), r#"[{"id":"x","title":"Встреча","column":"todo","plugin":[1,2]}]"#).unwrap();
    let mut cols = db.columns(&space).unwrap();
    cols[0] = json!({"id":"todo","name":"Планы"});
    db.set_columns(&space, &cols).unwrap();
    assert_eq!(db.columns(&space).unwrap()[0]["plugin"]["v"], 1);
    let update = |patch: Value| db.update_task(&space, "x", patch.as_object().unwrap()).unwrap();
    update(json!({"column":"calls","tags":["клиент"],"done":false}));
    assert_eq!(db.tasks(&space).unwrap()[0]["tags"], json!(["клиент", "звонок"]));
    update(json!({"done":true}));
    assert_eq!(db.tasks(&space).unwrap()[0]["column"], "done");
    let reopened = Store::new(dir.path()).unwrap();
    reopened.update_task(&space, "x", json!({"done":false}).as_object().unwrap()).unwrap();
    let t = &reopened.tasks(&space).unwrap()[0];
    assert_eq!(t["column"], "calls");
    assert_ne!(t["done"], true);
    assert_eq!(t["plugin"], json!([1, 2]));
}

#[test]
fn moving_between_columns_never_changes_completion() {
    let (_dir, db, space) = fixture();
    let t = db.add_task(&space, "Проверка", None).unwrap();
    let id = t["id"].as_str().unwrap();
    let update = |patch: Value| db.update_task(&space, id, patch.as_object().unwrap()).unwrap();
    let state = || db.tasks(&space).unwrap()[0].clone();
    update(json!({"column":"done"}));
    assert_eq!((state()["column"].clone(), state()["done"].clone()), (json!("done"), Value::Null), "колонка «done» ничего не значит");
    update(json!({"done":true}));
    assert_eq!(state()["column"], "done", "флажок оставляет задачу на месте");
    update(json!({"column":"todo"}));
    assert_eq!((state()["column"].clone(), state()["done"].clone()), (json!("todo"), json!(true)));
    update(json!({"done":false}));
    assert_eq!((state()["column"].clone(), state().get("done").cloned()), (json!("todo"), None));
}

#[test]
fn stale_snapshots_do_not_replace_user_edits() {
    let (_dir, db, space) = fixture();
    let task = db.add_task(&space, "Исходная", None).unwrap();
    let id = task["id"].as_str().unwrap();
    let patch = json!({"expected":task,"title":"Правка"});
    db.update_task(&space, id, patch.as_object().unwrap()).unwrap();
    let stale = json!({"expected":task,"title":"Другая правка"});
    assert!(db.update_task(&space, id, stale.as_object().unwrap()).is_err());
    assert_eq!(db.tasks(&space).unwrap()[0]["title"], "Правка");
    let mut cols = db.columns(&space).unwrap();
    let original = json!(cols);
    cols[0]["name"] = json!("Новое название");
    db.set_columns_checked(&space, &cols, Some(&original)).unwrap();
    assert!(db.set_columns_checked(&space, original.as_array().unwrap(), Some(&original)).is_err());
    assert_eq!(db.columns(&space).unwrap(), cols);
}

#[test]
fn creation_uses_only_destination_defaults_and_validates_before_writing() {
    let (_dir, db, space) = fixture();
    let mut cols = db.columns(&space).unwrap();
    cols[0]["defaults"] = json!("#план");
    cols[1]["defaults"] = json!("#код");
    db.set_columns(&space, &cols).unwrap();
    assert_eq!(db.add_task(&space, "Запись", None).unwrap()["tags"], json!(["план"]));
    let add = |fields: Value| db.add_task_with(&space, "Запись", None, fields.as_object().unwrap());
    assert_eq!(add(json!({"column":"doing","tags":["rust"]})).unwrap()["tags"], json!(["rust", "код"]));
    assert_eq!(add(json!({"column":"calendar","kind":"reminder"})).unwrap()["tags"], json!([]));
    assert!(add(json!({"due":"2026-02-31"})).is_err());
    assert!(add(json!({"column":"deleted"})).is_err());
    assert_eq!(db.tasks(&space).unwrap().len(), 3);
}

#[test]
fn concurrent_store_instances_keep_all_tasks() {
    let (dir, db, space) = fixture();
    let gate = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        for i in 0..4 {
            let (gate, space, root) = (&gate, &space, dir.path());
            scope.spawn(move || {
                let client = Store::new(root).unwrap();
                gate.wait();
                for j in 0..4 {
                    client.add_task(space, &format!("Запись {i}-{j}"), None).unwrap();
                }
            });
        }
    });
    let tasks = db.tasks(&space).unwrap();
    assert_eq!(tasks.len(), 16);
    assert_eq!(tasks.iter().map(|t| t["id"].as_str().unwrap()).collect::<std::collections::HashSet<_>>().len(), 16);
}

#[test]
fn damaged_space_does_not_break_other_spaces_or_partially_rename_tags() {
    let (dir, db, space) = fixture();
    db.add_task(&space, "Первая #план", None).unwrap();
    let other = db.add_space("Второе").unwrap();
    let other = other["id"].as_str().unwrap();
    db.add_task(other, "Вторая #план", None).unwrap();
    let path = dir.path().join("spaces").join(other).join("tasks.json");
    for invalid in [b"{}".as_slice(), b"[", b"\xff"] {
        fs::write(&path, invalid).unwrap();
        assert!(db.tag_rename("план", "другое").is_err());
        let state = db.state(&space).unwrap();
        assert_eq!(state["tasks"][0]["tags"], json!(["план"]));
        assert_eq!(state["warnings"].as_array().unwrap().len(), 1);
        assert_eq!(fs::read(&path).unwrap(), invalid);
    }
}

#[test]
fn broken_space_index_is_not_reinitialized() {
    let (dir, _db, _space) = fixture();
    let path = dir.path().join("spaces.json");
    fs::write(&path, "{").unwrap();
    assert!(Store::new(dir.path()).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "{");
}

#[test]
fn completing_an_already_closed_task_does_not_run_the_next_columns_rule() {
    let (_dir, db, space) = fixture();
    let mut cols = db.columns(&space).unwrap();
    cols[0]["target"] = json!("doing");
    cols[1]["target"] = json!("done");
    db.set_columns(&space, &cols).unwrap();
    let t = db.add_task(&space, "Встреча", None).unwrap();
    let id = t["id"].as_str().unwrap();
    for _ in 0..2 {
        db.update_task(&space, id, json!({"done":true}).as_object().unwrap()).unwrap();
        assert_eq!(db.tasks(&space).unwrap()[0]["column"], "doing");
    }
    db.update_task(&space, id, json!({"done":false}).as_object().unwrap()).unwrap();
    let current = &db.tasks(&space).unwrap()[0];
    assert_eq!(current["column"], "doing");
    assert_ne!(current["done"], true);
}

#[test]
fn task_can_be_moved_to_no_column_and_to_calendar_only() {
    let (_dir, store, space) = fixture();
    let task = store.add_task(&space, "Задача", None).unwrap();
    let id = task["id"].as_str().unwrap().to_owned();
    for (column, expected) in [("", ""), ("calendar", "calendar")] {
        let mut fields = serde_json::Map::new();
        fields.insert("column".into(), column.into());
        store.update_task(&space, &id, &fields).unwrap();
        let now = store.tasks(&space).unwrap().into_iter().find(|t| t["id"] == id.as_str()).unwrap();
        assert_eq!(now["column"], expected);
    }
}

#[test]
fn project_is_stored_by_id_and_named_on_read() {
    let (dir, db, space) = fixture();
    let projects = dir.path().join("projects.json");
    fs::write(&projects, r#"[{"id":"p1","name":"Demo.Catalog","path":"/srv/demo-catalog","tags":[]},{"name":"Без номера","path":"/srv/x","tags":[]}]"#)
        .unwrap();
    // название без учёта регистра сводится к номеру; в файле только номер
    let fields = json!({"project": "demo.catalog"});
    let task = db.add_task_with(&space, "Задача", None, fields.as_object().unwrap()).unwrap();
    assert_eq!(task["project_id"], "p1");
    assert!(task.get("project").is_none());
    let stored = &db.tasks(&space).unwrap()[0];
    assert_eq!(stored["project_id"], "p1");
    assert!(stored.get("project").is_none());
    // чтение добавляет название, доска и состояние одинаковы
    assert_eq!(db.board().unwrap()[0]["project"], "Demo.Catalog");
    assert_eq!(db.state(&space).unwrap()["tasks"][0]["project"], "Demo.Catalog");
    // переименование проекта видно сразу, задача не менялась
    fs::write(&projects, r#"[{"id":"p1","name":"Новое имя","path":"/srv/demo-catalog","tags":[]}]"#).unwrap();
    assert_eq!(db.board().unwrap()[0]["project"], "Новое имя");
    // снимок «expected» с названием проекта не считается изменением
    let snapshot = db.board().unwrap()[0].clone();
    let mut expected = snapshot.as_object().unwrap().clone();
    for key in ["space", "sheet"] {
        expected.shift_remove(key);
    }
    let id = task["id"].as_str().unwrap();
    db.update_task(&space, id, json!({"expected": expected, "title": "Новое название"}).as_object().unwrap()).unwrap();
    // неизвестный проект и проект без номера — ошибка, задача не меняется
    for bad in [json!({"project_id": "нет"}), json!({"project": "Нет такого"}), json!({"project": "Без номера"})] {
        assert!(db.update_task(&space, id, bad.as_object().unwrap()).is_err(), "{bad}");
    }
    assert_eq!(db.tasks(&space).unwrap()[0]["project_id"], "p1");
    // удалённый проект: номер остаётся, названия нет; пустое значение снимает проект
    fs::write(&projects, "[]").unwrap();
    assert!(db.board().unwrap()[0].get("project").is_none());
    db.update_task(&space, id, json!({"project_id": ""}).as_object().unwrap()).unwrap();
    assert!(db.tasks(&space).unwrap()[0].get("project_id").is_none());
}

#[test]
fn removing_project_releases_tasks_across_spaces_and_rejects_stale_ids() {
    let (dir, db, space) = fixture();
    let other = db.add_space("Другое").unwrap()["id"].as_str().unwrap().to_owned();
    let sys = chernila_core::system::System::new(dir.path());
    let file = dir.path().join("projects.json");
    let keep = json!({"id":"p2","name":"Два","path":"~/demo","tags":[],"extra":42});
    fs::write(&file, json!([{"id":"p1","name":"Один","path":"/srv/a","tags":[]}, keep]).to_string()).unwrap();
    for sid in [&space, &other] {
        for id in ["p1", "p2"] {
            let task = db.add_task(sid, id, None).unwrap();
            db.update_task(sid, task["id"].as_str().unwrap(), json!({"project_id":id}).as_object().unwrap()).unwrap();
        }
    }
    let remove = || sys.call("project_remove", &json!({"project_id":"p1"}));
    let broken = dir.path().join("spaces").join(&other).join("tasks.json");
    let original = fs::read(&broken).unwrap();
    let before = db.tasks(&space).unwrap();
    let projects = fs::read(&file).unwrap();
    fs::write(&broken, "[").unwrap();
    assert!(remove().is_err());
    assert_eq!(fs::read(&file).unwrap(), projects);
    assert_eq!(db.tasks(&space).unwrap(), before);
    fs::write(&broken, original).unwrap();
    remove().unwrap();
    assert!(remove().is_err());
    assert!(sys.call("project_remove", &json!({"path":"~/demo"})).is_err());
    assert_eq!(serde_json::from_slice::<Value>(&fs::read(file).unwrap()).unwrap(), json!([keep]));
    for sid in [&space, &other] {
        let tasks = db.tasks(sid).unwrap();
        assert_eq!(tasks.len(), 2);
        assert!(tasks.iter().find(|t| t["title"] == "p1").unwrap().get("project_id").is_none());
        assert_eq!(tasks.iter().find(|t| t["title"] == "p2").unwrap()["project_id"], "p2");
    }
}
