//! Системные вызовы стола через `System::call`. Отдельный файл: тест меняет HOME.

use chernila_core::store::Store;
use chernila_core::system::{self, System};
use serde_json::{json, Value};

fn refused(r: chernila_core::Result<Value>) -> bool {
    r.is_err()
}

#[test]
fn system_calls() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().canonicalize().unwrap();
    std::env::set_var("HOME", &home);
    std::env::remove_var("DESK_DATA");
    let root = home.join("Desk");
    let store = Store::new(&root).unwrap();
    let space = store.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    let s = System::new(&root);
    assert!(system::knows("tray_icons") && system::knows("media") && !system::knows("rm"));
    assert!(refused(s.call("rm", &json!({}))));

    // проекты
    let folder = home.join("shop");
    std::fs::create_dir(&folder).unwrap();
    s.call("project_add", &json!({"path": folder, "name": "магазин #ромашка", "tags": "РОМАШКА, #витрина", "space": space})).unwrap();
    assert!(refused(s.call("project_add", &json!({"path": "/нет/такой"}))));
    // папка из общего списка без пространства привязывается к текущему; повтор и чужая — отказ
    let other = home.join("blog");
    std::fs::create_dir(&other).unwrap();
    let launchers = json!([
        {"title": "WebStorm", "command": "webstorm {path}", "terminal": false},
        {"title": "claude continue", "command": "claude --continue", "terminal": true},
        {"title": "codex resume --last", "command": "codex resume --last", "terminal": true}
    ]);
    assert!(refused(s.call("project_add", &json!({"path": other, "launchers": [{"title": "Без команды"}]}))));
    assert_eq!(s.call("projects", &json!({})).unwrap()["items"].as_array().unwrap().len(), 1);
    s.call("project_add", &json!({"path": other, "launchers": launchers})).unwrap();
    s.call("project_add", &json!({"path": other, "space": space, "tags": "#публикация"})).unwrap();
    assert!(refused(s.call("project_add", &json!({"path": other.to_str().unwrap(), "space": space}))));
    assert!(refused(s.call("project_add", &json!({"path": other.to_str().unwrap(), "space": "чужое"}))));
    let list = s.call("projects", &json!({})).unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 2, "{list}");
    let list = s.call("projects", &json!({})).unwrap();
    assert_eq!(list["items"][0]["tags"], json!(["ромашка", "витрина"]));
    assert_eq!(list["items"][0]["short"], "~/shop");
    assert_eq!(list["items"][0]["exists"], true);
    assert_eq!(list["items"][0]["space"], space.as_str());
    assert!(refused(s.call("project_open", &json!({"path": "/etc", "what": "терминал"}))));

    // правка проекта: название, теги и папка; занятая папка и неизвестный проект — отказ; кнопки меняются только по запросу
    let moved = home.join("shop2");
    std::fs::create_dir(&moved).unwrap();
    let shop_path = folder.to_str().unwrap();
    s.call("project_edit", &json!({"path": shop_path, "name": "Магазин", "tags": "#витрина #новое", "new_path": moved.to_str().unwrap()})).unwrap();
    let list = s.call("projects", &json!({})).unwrap();
    let edited = list["items"].as_array().unwrap().iter().find(|p| p["path"] == moved.to_str().unwrap()).expect("проект переехал").clone();
    assert_eq!(edited["name"], "Магазин");
    assert_eq!(edited["tags"], json!(["витрина", "новое"]));
    assert!(refused(s.call("project_edit", &json!({"path": moved.to_str().unwrap(), "new_path": other.to_str().unwrap()}))));
    assert!(refused(s.call("project_edit", &json!({"path": "/нет/такого"}))));
    s.call("project_edit", &json!({"path": moved.to_str().unwrap(), "new_path": shop_path, "name": "магазин #ромашка", "tags": "РОМАШКА, #витрина"})).unwrap();

    // кнопки запуска у каждого проекта свои; без своих — стандартные
    let shop = folder.to_str().unwrap();
    let blog = other.to_str().unwrap();
    let find = |list: &Value, path: &str| list["items"].as_array().unwrap().iter().find(|p| p["path"] == path).unwrap().clone();
    assert_eq!(find(&s.call("projects", &json!({})).unwrap(), shop)["custom"], false);
    s.call(
        "project_launchers_save",
        &json!({"path": shop, "items": [{"title": "Редактор", "command": "code {path}", "terminal": false}, {"title": "claude", "command": "claude", "terminal": true}]}),
    )
    .unwrap();
    let list = s.call("projects", &json!({})).unwrap();
    assert_eq!(find(&list, shop)["apps"], json!(["Редактор", "claude"]));
    assert_eq!(find(&list, shop)["custom"], true);
    assert_eq!(find(&list, blog)["launchers"], launchers, "набор другого проекта сохранён при добавлении");
    assert_eq!(find(&list, blog)["tags"], json!(["публикация"]));
    assert!(refused(s.call(
        "project_launchers_save",
        &json!({"path": shop, "items": [{"title": "a", "command": "x", "terminal": false}, {"title": "a", "command": "y", "terminal": false}]})
    )));
    assert!(refused(s.call("project_launchers_save", &json!({"path": "/нет/такого", "items": []}))));
    assert!(refused(s.call("project_open", &json!({"path": shop, "what": "нет такой"}))));
    assert!(refused(s.call("project_open", &json!({"path": shop, "what": "Редактор"}))), "программы code нет в песочнице");
    s.call("project_launchers_reset", &json!({"path": shop})).unwrap();
    assert_eq!(find(&s.call("projects", &json!({})).unwrap(), shop)["custom"], false);

    // серверы
    assert!(refused(s.call("server_save", &json!({"name": "x", "server": "-oProxyCommand=evil"}))));
    s.call("server_save", &json!({"name": "стенд", "server": "ssh -p 2222 deploy@stage.example.invalid", "tags": "#сайт стенд"})).unwrap();
    let list = s.call("servers", &json!({})).unwrap();
    assert_eq!(list["servers"][0]["server"], "deploy@stage.example.invalid:2222");
    assert_eq!(list["servers"][0]["tags"], json!(["сайт", "стенд"]));
    assert_eq!(list["servers"][0]["command"], "ssh ssh://deploy@stage.example.invalid:2222");
    assert!(refused(s.call("server_check", &json!({"server": "нет@такого"}))));
    std::fs::create_dir(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/config"), "Host auto.example.invalid\n  User example\n").unwrap();
    assert_eq!(s.call("servers", &json!({})).unwrap()["servers"].as_array().unwrap().len(), 1);
    let address = "shared.example.invalid";
    for (workspace, name) in [(shop, "Сервер A"), (blog, "Сервер B")] {
        assert_eq!(s.call("servers", &json!({"workspace": workspace})).unwrap()["servers"], json!([]));
        s.call("server_save", &json!({"workspace": workspace, "name": name, "server": address})).unwrap();
        assert_eq!(s.call("servers", &json!({"workspace": workspace})).unwrap()["servers"][0]["name"], name);
    }
    assert!(refused(s.call("server_save", &json!({"workspace": "/no-project", "name": "X", "server": address}))));
    assert!(refused(s.call("server_save", &json!({"workspace": shop, "name": "Дубликат", "server": address}))));
    s.call("server_remove", &json!({"workspace": shop, "name": "Сервер A", "server": address})).unwrap();
    assert_eq!(s.call("servers", &json!({"workspace": shop})).unwrap()["servers"], json!([]));
    assert_eq!(s.call("servers", &json!({"workspace": blog})).unwrap()["servers"][0]["name"], "Сервер B");

    // туннели
    let parsed = s.call("tunnel_parse", &json!({"text": "ssh -L 5433:db.local:5432 deploy@stage.example.invalid"})).unwrap();
    assert_eq!((parsed["port"].clone(), parsed["target"].clone()), (json!("5433"), json!("db.local:5432")));
    assert!(s.call("tunnel_parse", &json!({"text": "ls"})).unwrap().is_null());
    assert!(refused(s.call("tunnel_save", &json!({"name": "база", "server": "u@h", "port": "99999", "target": "db:1"}))));
    s.call("tunnel_save", &json!({"name": "база", "server": "u@h", "port": 5433, "kind": "L", "target": "db.local:5432", "tags": "сайт"})).unwrap();
    s.call("tunnel_save", &json!({"workspace": shop, "name": "Туннель A", "server": address, "port": 15432, "kind": "L", "target": "db.local:5432"})).unwrap();
    let tunnel = s.call("servers", &json!({"workspace": shop})).unwrap()["tunnels"][0]["id"].clone();
    assert_eq!(s.call("servers", &json!({"workspace": blog})).unwrap()["tunnels"], json!([]));
    assert!(refused(s.call("tunnel_remove", &json!({"workspace": blog, "id": tunnel}))));
    assert!(refused(s.call("tunnel_save", &json!({"workspace": blog, "old": tunnel, "name": "Чужой", "server": address, "port": 15433}))));
    assert_eq!(s.call("servers", &json!({"workspace": shop})).unwrap()["tunnels"][0]["name"], "Туннель A");
    let indexed = s.call("ssh_index", &json!({})).unwrap();
    assert_eq!(indexed["servers"].as_array().unwrap().len(), 2);
    assert!(indexed["tunnels"].as_array().unwrap().iter().any(|t| t["workspace"] == shop && t["id"] == tunnel));

    // серверы и туннели принадлежат пространству: свои записи видны только в нём, старые (по папке проекта) — в пространстве проекта
    let second = Store::new(&root).unwrap().add_space("Второе").unwrap()["id"].as_str().unwrap().to_string();
    let docs = home.join("docs");
    std::fs::create_dir(&docs).unwrap();
    s.call("project_add", &json!({"path": docs, "name": "docs", "space": second})).unwrap();
    let names = |space: &str, field: &str| -> Vec<String> {
        let list = s.call("servers", &json!({"space": space})).unwrap();
        list[field].as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_string()).collect()
    };
    s.call("server_save", &json!({"workspace": space, "name": "в первом", "server": "one@example.invalid"})).unwrap();
    s.call("server_save", &json!({"workspace": second, "name": "во втором", "server": "one@example.invalid"})).unwrap();
    s.call("server_save", &json!({"workspace": docs, "name": "старый", "server": "old@example.invalid"})).unwrap();
    assert!(names(&space, "servers").contains(&"в первом".to_string()));
    assert!(!names(&space, "servers").iter().any(|n| n == "во втором" || n == "старый"));
    assert_eq!(names(&second, "servers"), ["во втором", "старый"]);
    s.call("tunnel_save", &json!({"workspace": second, "name": "туннель второго", "server": "u@h", "port": 5440, "kind": "L", "target": "db:1"})).unwrap();
    assert_eq!(names(&second, "tunnels"), ["туннель второго"]);
    assert!(names(&space, "tunnels").iter().all(|n| n != "туннель второго"));
    assert!(refused(s.call("server_save", &json!({"workspace": "нет-такого", "name": "X", "server": "x@example.invalid"}))));

    // часы и счета
    let client = s.call("client_add", &json!({"text": "Ромашка 2000 #ромашка"})).unwrap();
    assert!(refused(s.call("client_add", &json!({"text": "   "}))));
    s.call("hours_log", &json!({"client": client, "text": "1.5 правки"})).unwrap();
    assert!(refused(s.call("hours_log", &json!({"client": client, "text": "правки"}))));
    s.call("timer_start", &json!({"client": client, "note": "созвон"})).unwrap();
    let work = s.call("work", &json!({})).unwrap();
    assert_eq!(work["running"]["note"], "созвон");
    assert_eq!(work["clients"][0]["open_hours"].as_f64().map(|h| (h * 10.0).round()), Some(15.0));
    s.call("timer_stop", &json!({})).unwrap();
    let file = s.call("invoice", &json!({"client": client})).unwrap();
    assert!(std::fs::read_to_string(file.as_str().unwrap()).unwrap().contains("Итого: 1.5 ч — 3 000 ₽"));
    assert!(refused(s.call("invoice", &json!({"client": client}))));
    // в данных путь к счёту записан от домашней папки, при чтении раскрывается обратно
    let stored = std::fs::read_to_string(root.join("work.json")).unwrap();
    assert!(stored.contains("\"file\": \"~/") && !stored.contains(home.to_str().unwrap()), "{stored}");
    let reopened = System::new(&root);
    assert!(reopened.call("work", &json!({})).is_ok());
    assert!(refused(s.call("client_remove", &json!({"client": client}))));

    // теги в системной части
    assert_eq!(s.call("tag_rename_system", &json!({"old": "сайт", "new": "проект"})).unwrap(), 2);
    assert_eq!(s.call("servers", &json!({})).unwrap()["servers"][0]["tags"], json!(["проект", "стенд"]));
    assert_eq!(s.call("tag_rename_system", &json!({"old": "ромашка", "new": "цветы"})).unwrap().as_i64(), Some(4)); // проект, клиент и две записи часов

    // процессы: свои, без чужих; сам стол защищён
    let p = s.call("processes", &json!({})).unwrap();
    assert!(p["total"].as_u64().unwrap() > 0 && !p["groups"].as_array().unwrap().is_empty());
    assert!(refused(s.call("end_process", &json!({"name": "sway"}))));
    assert!(refused(s.call("end_process", &json!({"name": "нет-такой-программы"}))));

    // переключатели: неизвестное имя ничего не делает, ответ имеет нужный вид
    s.call("control_slide", &json!({"name": "нет", "value": 5})).unwrap();
    let c = s.call("controls", &json!({})).unwrap();
    assert_eq!(c["toggles"].as_array().unwrap().len(), 6);
    assert_eq!(c["sliders"][0]["name"], "Звук");
    assert_eq!(c["music"].as_array().unwrap().len(), 2);

    // значки трея: замена записывается в файл, пути проверяются
    assert!(refused(s.call("tray_icon_set", &json!({"id": "x/../y", "icon": "foo"}))));
    assert!(refused(s.call("tray_icon_set", &json!({"id": "app", "icon": "/нет/файла.png"}))));
    s.call("tray_icon_set", &json!({"id": "app", "icon": "my-icon"})).unwrap();
    let text = std::fs::read_to_string(home.join(".config/waybar/chernila-tray.jsonc")).unwrap();
    assert!(text.starts_with("// chernila:") && text.contains("        \"app\": \"my-icon\""), "{text}");
    assert_eq!(s.call("tray_icons", &json!({})).unwrap()["items"].as_array().unwrap().iter().filter(|i| i["id"] == "app").count(), 1);
    s.call("tray_icon_reset", &json!({"id": "app"})).unwrap();

    // сигналы: просроченное дело — красное
    store.add_task(&space, "сдать отчёт сегодня 08:00", Some(chrono::Local::now().naive_local() - chrono::Duration::days(1))).unwrap();
    let board = store.board().unwrap();
    let found = s.signals(&board);
    assert!(found.iter().any(|f| f["kind"] == "task" && f["level"] == 2 && f["data"]["space"] == space.as_str()), "{found:?}");
}
