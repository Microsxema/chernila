//! Подсчёты и разбор строк. Те же проверки, что в tests/test_logic.py, плюс туннели.

use chernila_core::files::save_json;
use chernila_core::servers::{self, address, Server};
use chernila_core::tunnels::{self, parse, problem, Tunnel};
use chernila_core::work::*;
use chernila_core::{proc::Out, projects};
use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;

fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 19).unwrap().and_hms_opt(12, 0, 0).unwrap()
}

#[test]
fn client_and_hours() {
    let c = parse_client("Рога и копыта 30$ #рога");
    assert_eq!((c.name.as_str(), c.rate, c.currency.as_str(), c.tag.as_str()), ("Рога и копыта", 30.0, "$", "рога"));
    assert_eq!(parse_client("1С").name, "1С");
    let hours: Vec<Option<f64>> = ["1:30 а", "1,5", "45м", "3d модель", "30"].iter().map(|t| parse_hours(t).0).collect();
    assert_eq!(hours, [Some(1.5), Some(1.5), Some(0.75), None, None]);
    assert_eq!(parse_hours("1,5 созвон #сайт"), (Some(1.5), "созвон #сайт".to_string()));
    assert_eq!(parse_hours("25 лишнее").0, None);
    assert_eq!(money(4000.0, "₽"), "4 000 ₽");
    assert_eq!(money(1234567.5, "$"), "1 234 567.50 $");
    assert_eq!(money(950.0, "₽"), "950 ₽");
    assert_eq!(clock(1.5), "1:30");
}

#[test]
fn timer_and_invoice() {
    let tmp = tempfile::tempdir().unwrap();
    let mut data = Work::default();
    let client = add_client(&mut data, "Ромашка 2000").unwrap();
    start(&mut data, &client, "правки #сайт", now() - Duration::hours(3), &[]);
    start(&mut data, &client, "созвон", now() - Duration::hours(1), &[]); // первый таймер останавливается
    assert_eq!(data.entries.iter().filter(|e| e["end"] == "").count(), 1);
    assert_eq!(data.entries[0]["tags"], json!(["ромашка", "сайт"]));
    let bill = invoice(&mut data, &client, now(), &tmp.path().join("bills")).unwrap().unwrap();
    assert_eq!((bill["hours"].as_f64(), bill["sum"].as_f64()), (Some(2.0), Some(4000.0))); // идущий таймер не входит
    let text = std::fs::read_to_string(bill["file"].as_str().unwrap()).unwrap();
    assert!(text.contains("Итого: 2 ч — 4 000 ₽") && text.contains("| 19.12 | правки | 2 | 2 000 ₽ | 4 000 ₽ |"), "{text}");
    let store = tmp.path().join("work.json");
    save(&store, &data).unwrap();
    assert_eq!(load(&store), data);
    assert_eq!(std::fs::metadata(&store).unwrap().permissions().mode() & 0o777, 0o600);
    cancel_invoice(&mut data, bill["id"].as_str().unwrap());
    assert!(data.invoices.is_empty() && data.entries.iter().all(|e| e["invoice"] == ""));
    assert_eq!(totals(&data, &client, now())["waiting"], json!(0));
    assert!(log(&mut data, &client, "1.5 вёрстка", now()));
    assert!(!log(&mut data, &client, "вёрстка", now()));
    assert_eq!(name_of(&data, "нет"), "?");
}

#[test]
fn broken_file_is_set_aside() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("work.json");
    std::fs::write(&path, "{не json").unwrap();
    assert_eq!(load(&path), Work::default());
    assert!(tmp.path().join("work.broken").exists() && !path.exists());
}

#[test]
fn projects_get_tags() {
    let tmp = tempfile::tempdir().unwrap();
    let folder = tmp.path().join("shop");
    std::fs::create_dir(&folder).unwrap();
    let store = tmp.path().join("projects.json");
    let mut items = vec![];
    assert_eq!(projects::add(&store, tmp.path(), &mut items, folder.to_str().unwrap(), "магазин #ромашка"), "");
    assert_eq!(projects::load(&store)[0].tags, ["ромашка"]);
    assert_eq!(projects::add(&store, tmp.path(), &mut items, folder.to_str().unwrap(), ""), "эта папка уже есть");
    assert_eq!(projects::add(&store, tmp.path(), &mut items, "/нет/такой", ""), "такой папки нет");
    assert_eq!(projects::add(&store, tmp.path(), &mut items, "~/shop/../shop", "").as_str(), "эта папка уже есть");
}

#[test]
fn server_addresses() {
    assert_eq!(address("ssh -p 2222 user@host"), "user@host:2222");
    assert_eq!(address("-oProxyCommand=evil"), ""); // опция не станет адресом
    assert!(!address("ssh -o ProxyCommand=evil user@host").contains("Proxy"));
    assert_eq!(address("user@host:2222"), "user@host:2222");
    assert_eq!(address("ssh -p abc user@host"), "");
    assert_eq!(servers::destination("u@h:22"), "ssh://u@h:22");
    assert_eq!(servers::destination("u@h"), "u@h");
}

#[test]
fn servers_file() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(tmp.path().join(".ssh")).unwrap();
    std::fs::write(tmp.path().join(".ssh/config"), "Host stage prod\n  User x\nhost = db\nHost *.example\n").unwrap();
    assert_eq!(servers::from_config(tmp.path()), ["stage", "prod", "db"]);
    let path = servers::store_path(tmp.path());
    let items = vec![
        Server {
            name: "стенд".into(),
            note: String::new(),
            server: "deploy@stage.example.invalid".into(),
            tags: vec!["сайт".into()],
            workspace: "/example/work".into(),
            hidden: false,
        },
        Server { name: "x".into(), note: String::new(), server: "x".into(), tags: vec![], workspace: String::new(), hidden: true },
    ];
    servers::save(&path, &items).unwrap();
    assert_eq!(servers::load(&path), items);
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(!std::fs::read_to_string(&path).unwrap().ends_with('\n'));
    assert!(std::fs::read_to_string(&path).unwrap().contains("\"hidden\": true"));
    let (style, text) =
        servers::judge_check(&Out { code: 255, stdout: String::new(), stderr: "x\nPermission denied (publickey).".into() }, std::time::Duration::ZERO);
    assert_eq!((style.as_str(), text.as_str()), ("wait", "сервер отвечает, нужен пароль или другой ключ"));
}

#[test]
fn tunnels_parse_and_check() {
    let p = parse("ssh -N -L 5433:db.local:5432 -p 2222 deploy@stage.example.invalid").unwrap();
    assert_eq!((p.kind.as_str(), p.server.as_str(), p.port.as_str(), p.target.as_str()), ("L", "deploy@stage.example.invalid:2222", "5433", "db.local:5432"));
    let p = parse("ssh -D 1080 -i key.pem user@host").unwrap();
    assert_eq!((p.kind.as_str(), p.port.as_str(), p.target.as_str(), p.skipped.as_str()), ("D", "1080", "", "-i"));
    let p = parse("ssh -L 127.0.0.1:8080:web:80 h").unwrap();
    assert_eq!((p.port.as_str(), p.target.as_str()), ("8080", "web:80"));
    assert!(parse("ls -la").is_none() && parse("ssh host").is_none() && parse("ssh -L 80 host").is_none());
    let mut t = Tunnel {
        id: "a1".into(),
        name: "база".into(),
        note: String::new(),
        kind: "L".into(),
        server: "u@h".into(),
        port: "5433".into(),
        target: "db.local:5432".into(),
        tags: vec![],
        workspace: String::new(),
    };
    assert_eq!(problem(&t), "");
    assert_eq!(tunnels::command(&t, &["-N".to_string()]).join(" "), "ssh -N -L 5433:db.local:5432 -- u@h");
    assert_eq!(tunnels::describe(&t), "localhost:5433  →  db.local:5432  через u@h");
    t.target = "db.local".into();
    assert_eq!(problem(&t), "куда: host:port, например db.local:5432");
    t.target = "db.local:5432".into();
    t.port = "70000".into();
    assert_eq!(problem(&t), "порт: число от 1 до 65535");
    t.port = "5433".into();
    t.server = "-oProxy".into();
    assert!(problem(&t).starts_with("сервер"));
    t.server = "u@h".into();
    t.name.clear();
    assert_eq!(problem(&t), "нужно название");
    t.name = "база".into();
    let tmp = tempfile::tempdir().unwrap();
    let path = tunnels::store_path(tmp.path());
    tunnels::save(&path, &[t.clone()]).unwrap();
    assert_eq!(tunnels::load(&path), [t]);
    save_json(&path, &json!([{"id": "a"}]), true).unwrap(); // нет полей — файл откладывается
    assert!(tunnels::load(&path).is_empty() && tmp.path().join("tunnels.broken").exists());
}
