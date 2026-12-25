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
    s.call("project_add", &json!({"path": folder.to_str().unwrap(), "name": "магазин #ромашка", "space": space})).unwrap();
    assert!(refused(s.call("project_add", &json!({"path": "/нет/такой"}))));
    let list = s.call("projects", &json!({})).unwrap();
    assert_eq!(list["items"][0]["tags"], json!(["ромашка"]));
    assert_eq!(list["items"][0]["short"], "~/shop");
    assert_eq!(list["items"][0]["exists"], true);
    assert_eq!(list["items"][0]["space"], space.as_str());
    assert!(refused(s.call("project_open", &json!({"path": "/etc", "what": "terminal"}))));

    // серверы
    assert!(refused(s.call("server_save", &json!({"name": "x", "server": "-oProxyCommand=evil"}))));
    s.call("server_save", &json!({"name": "стенд", "server": "ssh -p 2222 deploy@stage.example.invalid", "tags": "#сайт стенд"})).unwrap();
    let list = s.call("servers", &json!({})).unwrap();
    assert_eq!(list["servers"][0]["server"], "deploy@stage.example.invalid:2222");
    assert_eq!(list["servers"][0]["tags"], json!(["сайт", "стенд"]));
    assert_eq!(list["servers"][0]["command"], "ssh ssh://deploy@stage.example.invalid:2222");
    assert!(refused(s.call("server_check", &json!({"server": "нет@такого"}))));

    // туннели
    let parsed = s.call("tunnel_parse", &json!({"text": "ssh -L 5433:db.local:5432 deploy@stage.example.invalid"})).unwrap();
    assert_eq!((parsed["port"].clone(), parsed["target"].clone()), (json!("5433"), json!("db.local:5432")));
    assert!(s.call("tunnel_parse", &json!({"text": "ls"})).unwrap().is_null());
    assert!(refused(s.call("tunnel_save", &json!({"name": "база", "server": "u@h", "port": "99999", "target": "db:1"}))));
    s.call("tunnel_save", &json!({"name": "база", "server": "u@h", "port": 5433, "kind": "L", "target": "db.local:5432", "tags": "сайт"})).unwrap();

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
