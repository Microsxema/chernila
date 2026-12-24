//! Настройки и переезд папки данных. Отдельный файл: тест меняет HOME, а он общий на процесс.

use chernila_core::config::*;
use chernila_core::store::Store;
use serde_json::json;
use std::fs;

#[test]
fn settings_and_move() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    std::env::set_var("HOME", &base);
    std::env::remove_var("DESK_DATA");
    assert_eq!(data_root(), base.join("Desk"));
    Store::new(base.join("Desk")).unwrap().add_space("второе").unwrap();
    fs::create_dir(base.join("чужая")).unwrap();
    fs::write(base.join("чужая/секрет"), "x").unwrap();
    let inner = base.join("Desk/внутри");
    for bad in ["", base.to_str().unwrap(), base.join("чужая").to_str().unwrap(), inner.to_str().unwrap()] {
        assert!(move_data(&base.join("Desk"), bad).is_err(), "{bad}");
    }
    let moved = move_data(&base.join("Desk"), "~/новая").unwrap();
    assert_eq!(data_root(), moved);
    assert_eq!(Store::new(&moved).unwrap().spaces().unwrap().len(), 2);
    assert!(base.join("Desk/spaces.json").exists());
    assert_eq!(settings()["notify"], json!(true));
    assert_eq!(settings()["zoom"], json!(1.0));
    save_setting("zoom", &json!(1.15)).unwrap();
    save_setting("notify", &json!(false)).unwrap();
    assert_eq!(data_root(), moved);
    assert_eq!((settings()["zoom"].clone(), settings()["notify"].clone()), (json!(1.15), json!(false)));
    assert!(save_setting("zoom", &json!("9")).is_err() && save_setting("shell", &json!("x")).is_err());
    // файл читается Python так же: «, » и «: » без переносов
    let raw = fs::read_to_string(config_file()).unwrap();
    assert!(raw.starts_with("{\"notify\": false, \"zoom\": 1.15, \"stream\": false, \"debug\": false, \"data\": \"") && raw.ends_with("}\n"), "{raw}");

    let first = Store::new(&moved).unwrap().spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    let desk = Store::new(&moved).unwrap();
    desk.color_space(&first, "#4385be").unwrap();
    assert_eq!(desk.spaces().unwrap()[0]["color"], "#4385be");
    assert!(desk.color_space(&first, "red").is_err());
}
