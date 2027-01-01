//! Миграция данных, постоянные номера проектов и защита от потери при сбоях.
use chernila_core::{api::Api, entity::EntityRef, migrate, store::Store, system::System};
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

/// Папка данных прежней версии: без постоянных номеров проектов, одно пространство без файла колонок, другое с пустым списком.
fn legacy() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    let home = std::env::var("HOME").unwrap();
    write(r, "schema.json", r#"{"version":1,"note":"поле будущего"}"#);
    write(r, "spaces.json", r#"[{"id":"a1","name":"Первое","extension":123},{"id":"b2","name":"Второе"}]"#);
    write(r, "spaces/a1/tasks.json", r#"[{"id":"t1","title":"Задача","column":"todo","own":"keep"}]"#);
    write(r, "spaces/b2/columns.json", "[]");
    write(r, "spaces/b2/tasks.json", "[]");
    let projects = json!([
        {"name":"Домашний","path":format!("{home}/work/x"),"tags":[],"space":"a1","custom":{"keep":true}},
        {"name":"Системный","path":"/srv/app","tags":["a"]}
    ]);
    write(r, "projects.json", &serde_json::to_string_pretty(&projects).unwrap());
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
    let dir = legacy();
    let before = snapshot(dir.path());
    let report = migrate::migrate(dir.path(), false).unwrap();
    assert_eq!((report.from, report.to), (Some(1), 3));
    assert_eq!(report.files, ["projects.json", "spaces/a1/columns.json", "schema.json"]);
    assert!(report.text().contains("Проекты") && report.text().contains("Колонки"));
    assert_eq!(snapshot(dir.path()), before);
}

#[test]
fn migration_keeps_unknown_fields_takes_a_snapshot_and_is_idempotent() {
    let dir = legacy();
    let r = dir.path();
    let before = snapshot(r);
    let report = migrate::migrate(r, true).unwrap();
    let backup = report.backup.clone().unwrap();
    // Снимок содержит прежние версии изменённых файлов и отчёт.
    assert_eq!(fs::read(backup.join("projects.json")).unwrap(), before.iter().find(|(n, _)| n == "projects.json").unwrap().1);
    assert!(fs::read_to_string(backup.join("REPORT.txt")).unwrap().contains("версия 1"));
    assert!(!backup.join("spaces/a1/columns.json").exists(), "нового файла в снимке быть не может");

    let projects = read_json(r, "projects.json");
    assert!(projects.as_array().unwrap().iter().all(|p| p["id"].as_str().is_some_and(|id| id.len() == 10)));
    assert_eq!(projects[0]["custom"], json!({"keep": true}));
    assert!(projects[0]["path"].as_str().unwrap().starts_with("~/"), "{projects}");
    assert_eq!(projects[1]["path"], "/srv/app");
    // Нет файла → колонки по умолчанию записаны. Пустой список остался пустым.
    assert_eq!(read_json(r, "spaces/a1/columns.json").as_array().unwrap().len(), 3);
    assert_eq!(fs::read_to_string(r.join("spaces/b2/columns.json")).unwrap(), "[]");
    // Остальное не тронуто, неизвестные поля манифеста и записей на месте.
    assert_eq!(fs::read(r.join("spaces.json")).unwrap(), before.iter().find(|(n, _)| n == "spaces.json").unwrap().1);
    let manifest = read_json(r, "schema.json");
    assert_eq!((manifest["version"].clone(), manifest["note"].clone()), (json!(3), json!("поле будущего")));
    assert_eq!(manifest["history"][0]["from"], 1);
    // Снимки не попадают в git.
    assert!(Store::new(r).is_ok());

    // Повторный запуск не меняет ни байта и не создаёт новый снимок.
    let after = snapshot(r);
    let again = migrate::migrate(r, true).unwrap();
    assert!(again.is_empty() && again.backup.is_none());
    assert_eq!(snapshot(r), after);
    Api::new(r).unwrap();
    assert_eq!(snapshot(r), after);
}

#[test]
fn failed_migration_restores_every_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = legacy();
    let r = dir.path();
    let before = snapshot(r);
    // Запись колонок не удастся: папка пространства закрыта на запись.
    let locked = r.join("spaces/a1");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
    let result = migrate::migrate(r, true);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    if result.is_ok() {
        // Запуск от имени администратора: права не проверяются, проверять нечего.
        eprintln!("пропущено: права записи не действуют");
        return;
    }
    let restored: Vec<_> = snapshot(r).into_iter().filter(|(n, _)| !n.starts_with(".chernila-backup") && !n.starts_with(".chernila-rollback")).collect();
    assert_eq!(restored, before);
    // После исправления причины миграция проходит.
    assert!(migrate::migrate(r, true).is_ok());
    assert_eq!(read_json(r, "schema.json")["version"], 3);
}

#[test]
fn empty_folder_gets_the_manifest_without_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let report = migrate::migrate(dir.path(), true).unwrap();
    assert_eq!(report.files, ["schema.json"]);
    assert!(report.backup.is_none() && !dir.path().join(".chernila-backup").exists());
    assert_eq!(read_json(dir.path(), "schema.json")["version"], 3);
}

#[test]
fn newer_or_broken_manifest_blocks_migration_and_keeps_files() {
    for text in [r#"{"version":9}"#, "bad", r#"{"nothing":1}"#] {
        let dir = legacy();
        write(dir.path(), "schema.json", text);
        let before = snapshot(dir.path());
        assert!(migrate::migrate(dir.path(), true).is_err(), "{text}");
        assert!(Api::new(dir.path()).is_err(), "{text}");
        assert_eq!(snapshot(dir.path()), before);
    }
}

#[test]
fn project_keeps_identity_unknown_fields_and_links_when_path_and_name_change() {
    let dir = legacy();
    let r = dir.path();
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

#[test]
fn version_two_data_gets_the_done_flag_without_moving_anything() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    write(r, "schema.json", r#"{"version":2}"#);
    write(r, "spaces.json", r#"[{"id":"a1","name":"Первое"}]"#);
    write(r, "spaces/a1/columns.json", r#"[{"id":"todo","name":"План"},{"id":"done","name":"Готово"}]"#);
    let tasks = r#"[{"id":"1","title":"Открыта","column":"todo"},{"id":"2","title":"Закрыта","column":"done","own":1},{"id":"3","title":"Уже с флагом","column":"done","done":true}]"#;
    write(r, "spaces/a1/tasks.json", tasks);
    let report = migrate::migrate(r, false).unwrap();
    assert_eq!(report.files, ["spaces/a1/tasks.json", "schema.json"]);
    assert_eq!(fs::read_to_string(r.join("spaces/a1/tasks.json")).unwrap(), tasks);
    migrate::migrate(r, true).unwrap();
    let rows = read_json(r, "spaces/a1/tasks.json");
    assert_eq!(rows[0].get("done"), None);
    assert_eq!((rows[1]["done"].clone(), rows[1]["column"].clone(), rows[1]["own"].clone()), (json!(true), json!("done"), json!(1)));
    assert_eq!(rows[2]["done"], true);
    assert_eq!(read_json(r, "spaces/a1/columns.json").as_array().unwrap().len(), 2);
    // До миграции колонка была признаком выполнения, после — достаточно флага: счётчик открытых прежний.
    assert_eq!(Store::new(r).unwrap().state("a1").unwrap()["spaces"][0]["open"], 1);
    assert!(migrate::migrate(r, true).unwrap().is_empty());
}

#[test]
fn damaged_file_cancels_the_whole_migration_and_the_version_stays() {
    for (name, broken) in
        [("spaces/a1/tasks.json", "{ сломано"), ("projects.json", r#"{"не":"список"}"#), ("spaces/b2/columns.json", "["), ("spaces.json", "{")]
    {
        let dir = legacy();
        let r = dir.path();
        write(r, name, broken);
        let before = snapshot(r);
        let error = migrate::migrate(r, true).unwrap_err();
        assert!(error.0.contains("миграция отменена"), "{name}: {error}");
        assert_eq!(snapshot(r), before, "{name}: ничего не меняется, снимка и повышения версии нет");
        assert!(!r.join(".chernila-backup").exists());
        assert!(migrate::dry_run(r).is_err(), "{name}");
        assert!(Api::new(r).is_err(), "{name}");
        // После восстановления файла миграция проходит.
        let fixed = match name {
            "projects.json" | "spaces/a1/tasks.json" | "spaces/b2/columns.json" => "[]",
            _ => r#"[{"id":"a1","name":"Первое"},{"id":"b2","name":"Второе"}]"#,
        };
        write(r, name, fixed);
        assert!(migrate::migrate(r, true).is_ok(), "{name}");
        assert_eq!(read_json(r, "schema.json")["version"], 3);
    }
}
