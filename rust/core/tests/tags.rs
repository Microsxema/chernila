//! Реестр тегов, теги по умолчанию у пространства и теги, унаследованные от проекта.
use chernila_core::{api::Api, store::Store};
use serde_json::json;
use std::fs;

fn store() -> (tempfile::TempDir, Store, String) {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::new(dir.path()).unwrap();
    let space = db.spaces().unwrap()[0]["id"].as_str().unwrap().to_owned();
    (dir, db, space)
}

#[test]
fn registry_keeps_descriptions_sorted_and_validates_names() {
    let (dir, db, _) = store();
    db.tag_save("#Бэкенд", "Серверная часть").unwrap();
    db.tag_save("api", "").unwrap();
    db.tag_save("api", "Внешний интерфейс").unwrap();
    let names: Vec<_> = db.tag_registry().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["api", "бэкенд"]);
    assert_eq!(db.tag_registry().unwrap()[0]["description"], "Внешний интерфейс");
    assert!(db.tag_save("два слова", "").is_err());
    assert!(db.tag_save("", "").is_err());
    assert!(db.tag_save("длинный", &"я".repeat(201)).is_err());
    db.tag_delete("api").unwrap();
    assert_eq!(db.tag_registry().unwrap().len(), 1);
    assert!(dir.path().join("tags.json").exists());
    // те же действия через общий вход: его же использует будущий MCP
    let api = Api::new(dir.path()).unwrap();
    api.call("tag_save", &json!({"name": "mcp", "description": "Для ассистента"})).unwrap();
    assert_eq!(api.call("tags", &json!({})).unwrap().as_array().unwrap().len(), 2);
}

#[test]
fn rename_moves_the_registry_entry_and_merges_descriptions() {
    let (_dir, db, space) = store();
    db.tag_save("старый", "Описание старого").unwrap();
    db.tag_save("новый", "").unwrap();
    let task = db.add_task(&space, "Дело #старый", None).unwrap();
    db.tag_rename("старый", "новый").unwrap();
    let registry = db.tag_registry().unwrap();
    assert_eq!(registry.len(), 1);
    assert_eq!((registry[0]["name"].as_str(), registry[0]["description"].as_str()), (Some("новый"), Some("Описание старого")));
    let all = db.tasks(&space).unwrap();
    let tags = &all.iter().find(|t| t["id"] == task["id"]).unwrap()["tags"];
    assert_eq!(tags, &json!(["новый"]));
    // переименование без слияния переносит запись
    db.tag_rename("новый", "третий").unwrap();
    assert_eq!(db.tag_registry().unwrap()[0]["name"], "третий");
}

#[test]
fn space_default_tags_go_to_new_records_and_follow_a_rename() {
    let (dir, db, space) = store();
    let api = Api::new(dir.path()).unwrap();
    api.call("space_tags", &json!({"space": space, "tags": "#работа, Клиент работа"})).unwrap();
    assert_eq!(db.space_tags(&space).unwrap(), ["работа", "клиент"]);
    let task = db.add_task(&space, "Дело #срочно", None).unwrap();
    assert_eq!(task["tags"], json!(["срочно", "работа", "клиент"]));
    db.tag_rename("работа", "проекты").unwrap();
    assert_eq!(db.space_tags(&space).unwrap(), ["проекты", "клиент"]);
    assert!(api.call("space_tags", &json!({"space": "нет", "tags": "x"})).is_err());
    api.call("space_tags", &json!({"space": space, "tags": ""})).unwrap();
    assert!(db.space_tags(&space).unwrap().is_empty());
    assert!(db.tag_registry().unwrap().is_empty());
}

#[test]
fn project_tags_are_inherited_by_its_tasks_and_found_by_queries() {
    let (dir, db, space) = store();
    fs::write(dir.path().join("projects.json"), r#"[{"id":"p1","name":"Demo.Catalog","path":"/srv/demo-catalog","tags":["backend","api"]}]"#).unwrap();
    let own = json!({"project": "Demo.Catalog"});
    db.add_task_with(&space, "Своя #api", None, own.as_object().unwrap()).unwrap();
    db.add_task(&space, "Чужая", None).unwrap();
    let row = db.board().unwrap().into_iter().find(|t| t["title"] == "Своя").unwrap();
    // свой тег не дублируется среди унаследованных, в файле унаследованных нет
    assert_eq!(row["inherited_tags"], json!(["backend"]));
    assert!(db.tasks(&space).unwrap().iter().all(|t| t.get("inherited_tags").is_none()));
    let found = |q: &str| db.query(q).unwrap().iter().map(|t| t["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(found("#backend"), ["Своя"]);
    assert_eq!(found("#api"), ["Своя"]);
    assert_eq!(found("-#backend"), ["Чужая"]);
    assert_eq!(found("backend"), ["Своя"]);
}
