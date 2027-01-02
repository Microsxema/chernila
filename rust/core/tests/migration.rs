//! Смена версии формата (старые данные удаляются без копии), постоянные номера проектов и защита от потери при сбоях.
use chernila_core::{api::Api, entity::EntityRef, migrate, system::System};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read_json(root: &Path, name: &str) -> Value {
    serde_json::from_str(&fs::read_to_string(root.join(name)).unwrap()).unwrap()
}

/// Папка данных прежней версии: два пространства, проект с непонятным полем, файл вне списка стола.
fn legacy(version: u32) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    write(r, "schema.json", &format!(r#"{{"version":{version}}}"#));
    write(r, "spaces.json", r#"[{"id":"a1","name":"Первое"},{"id":"b2","name":"Второе"}]"#);
    write(r, "spaces/a1/tasks.json", r#"[{"id":"t1","title":"Задача","column":"todo","project":"Старый"}]"#);
    write(r, "spaces/b2/columns.json", "[]");
    write(r, "projects.json", r#"[{"name":"Старый","path":"/srv/app","tags":[]}]"#);
    write(r, "wishlist/items.json", "[]");
    write(r, ".op-0b1c2d3e-0000-4000-8000-000000000000.tmp", "{}");
    write(r, "заметки-вне-стола.txt", "это не файл стола");
    dir
}

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.strip_prefix(root).unwrap().display().to_string(), fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

#[test]
fn report_comes_first_and_changes_nothing() {
    let dir = legacy(3);
    let before = snapshot(dir.path());
    let report = migrate::migrate(dir.path(), false).unwrap();
    assert_eq!((report.from, report.to), (Some(3), 4));
    assert!(report.files.contains(&"spaces".to_owned()) && report.files.contains(&"projects.json".to_owned()));
    assert!(report.text().contains("удалены без копии"));
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn older_data_is_deleted_without_a_copy_and_the_folder_gets_the_new_manifest() {
    for version in [1, 2, 3] {
        let dir = legacy(version);
        let r = dir.path();
        Api::new(r).unwrap();
        assert_eq!(read_json(r, "schema.json"), json!({"version": 4}));
        assert!(!r.join("projects.json").exists(), "версия {version}: projects.json остался");
        assert!(!r.join("spaces/a1").exists() && !r.join("spaces/b2").exists(), "версия {version}: старые пространства остались");
        let names: Vec<String> = read_json(r, "spaces.json").as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_owned()).collect();
        assert!(!names.contains(&"Первое".to_owned()) && !names.contains(&"Второе".to_owned()), "версия {version}: {names:?}");
        assert!(!r.join(".chernila-backup").exists(), "снимок не делается");
        assert!(fs::read_dir(r).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".op-")));
        // чужие файлы не трогаются
        assert_eq!(fs::read_to_string(r.join("заметки-вне-стола.txt")).unwrap(), "это не файл стола");
    }
}

#[test]
fn current_data_is_not_touched_and_a_second_open_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    let api = Api::new(r).unwrap();
    let space = api.store.spaces().unwrap()[0]["id"].as_str().unwrap().to_owned();
    api.store.add_task(&space, "Задача", None).unwrap();
    let before = snapshot(r);
    assert!(migrate::migrate(r, false).unwrap().is_empty());
    Api::new(r).unwrap();
    assert_eq!(snapshot(r), before);
}

#[test]
fn empty_folder_gets_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let report = migrate::migrate(dir.path(), true).unwrap();
    assert!(report.is_empty());
    assert_eq!(read_json(dir.path(), "schema.json"), json!({"version": 4}));
}

#[test]
fn newer_or_broken_manifest_blocks_opening_and_keeps_files() {
    for text in [r#"{"version":99}"#, r#"{"version":"x"}"#, "{ сломано"] {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "schema.json", text);
        write(dir.path(), "spaces.json", r#"[{"id":"a1","name":"Первое"}]"#);
        let before = snapshot(dir.path());
        assert!(migrate::migrate(dir.path(), true).is_err(), "{text}");
        assert_eq!(snapshot(dir.path()), before);
    }
}

#[test]
fn project_keeps_identity_unknown_fields_and_links_when_path_and_name_change() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    write(r, "schema.json", r#"{"version":4}"#);
    write(r, "spaces.json", r#"[{"id":"a1","name":"Первое"}]"#);
    write(r, "projects.json", r#"[{"id":"h1","name":"Домашний","path":"/srv/app","tags":[],"space":"a1","custom":{"keep":true}}]"#);
    let api = Api::new(r).unwrap();
    let sys = System::new(r);
    let target = tempfile::tempdir().unwrap();
    let moved = tempfile::tempdir().unwrap();
    sys.call("project_add", &json!({"path": target.path().to_str().unwrap(), "name": "Новый", "space": "a1"})).unwrap();
    let id = |name: &str| read_json(r, "projects.json").as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()["id"].as_str().unwrap().to_owned();
    let id_new = id("Новый");
    let id_home = id("Домашний");
    sys.call("project_edit", &json!({"path": target.path().to_str().unwrap(), "name": "Переименован", "new_path": moved.path().to_str().unwrap()})).unwrap();
    assert_eq!(id("Переименован"), id_new);
    // Запись, добавленная вручную, не теряет свои поля после правки соседней.
    let home_row = read_json(r, "projects.json").as_array().unwrap().iter().find(|p| p["id"] == id_home.as_str()).cloned().unwrap();
    assert_eq!(home_row["custom"], json!({"keep": true}));
    // Ссылка по постоянному номеру находит проект после смены имени и папки.
    let link = |id: &str| -> EntityRef { serde_json::from_value(json!({"kind":"project","id":id})).unwrap() };
    let found = api.store.resolve(&link(&id_new)).unwrap().unwrap();
    assert_eq!(found["name"], "Переименован");
    assert!(api.store.resolve(&link("нет-такого")).unwrap().is_none());
    // Путь не угадывает проект: у записи есть номер, значит по пути её не найти.
    assert!(api.store.resolve(&link(moved.path().to_str().unwrap())).unwrap().is_none());
}

#[test]
fn many_writers_do_not_lose_updates_and_broken_json_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    let space = Api::new(r).unwrap().store.spaces().unwrap()[0]["id"].as_str().unwrap().to_owned();
    std::thread::scope(|scope| {
        for worker in 0..8 {
            let (space, r) = (&space, r);
            scope.spawn(move || {
                let api = Api::new(r).unwrap();
                for n in 0..15 {
                    api.call("add_task", &json!({"space": space, "text": format!("задача {worker}-{n}")})).unwrap();
                }
            });
        }
    });
    let api = Api::new(r).unwrap();
    assert_eq!(api.store.tasks(&space).unwrap().len(), 120);
    // Повреждённый документ не затирается новой записью.
    let file = r.join("spaces").join(&space).join("tasks.json");
    fs::write(&file, "{ сломано").unwrap();
    assert!(api.call("add_task", &json!({"space": space, "text": "ещё"})).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{ сломано");
}
