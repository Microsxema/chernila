//! Те же проверки, что в tests/test_desk.py (без git): ядро на Rust обязано вести себя так же.

use chernila_core::store::{Obj, Store};
use chernila_core::text::*;
use chernila_core::Problem;
use chrono::NaiveDate;
use serde_json::{json, Value};

const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhWmMIQAAAABJRU5ErkJggg==";

fn fields(v: Value) -> Obj {
    v.as_object().unwrap().clone()
}

fn refused<T>(r: Result<T, Problem>) -> bool {
    r.is_err()
}

fn tags_of(items: &[Value], id: &str) -> Vec<Value> {
    items.iter().filter(|i| i["id"] == id).map(|i| i["tags"].clone()).collect()
}

#[test]
fn task_parsing() {
    let now = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap().and_hms_opt(15, 0, 0).unwrap();
    let p = parse_task("созвон завтра 15:00 #Сайт", now);
    assert_eq!((p.title.as_str(), p.tags, p.due.as_str()), ("созвон", vec!["сайт".to_string()], "2026-12-21T15:00"));
    assert_eq!(parse_task("отчёт 25.12", now).due, "2026-12-25");
    assert_eq!(parse_task("отчёт 5.01", now).due, "2027-01-05");
    let p = parse_task("версия 45.99 и 99:99", now);
    assert_eq!((p.title.as_str(), p.tags.len(), p.due.as_str()), ("версия 45.99 и 99:99", 0, ""));
    assert_eq!(parse_task("в пятницу послезавтра", now).due, "2026-12-22");
}

#[test]
fn money_and_numbers() {
    assert_eq!(money("5 000 ₽", "₽").unwrap(), (5000.0, "₽".into()));
    assert_eq!(money("30 $", "₽").unwrap(), (30.0, "$".into()));
    assert_eq!(money("12,5 €", "₽").unwrap(), (12.5, "€".into()));
    assert_eq!(money("20", "$").unwrap(), (20.0, "$".into()));
    assert!(refused(money("0", "₽")) && refused(money("abc", "₽")) && refused(money("5 монет", "₽")));
    assert_eq!(fmt_g(3000.0), "3000");
    assert_eq!(fmt_g(12.5), "12.5");
    assert_eq!(fmt_g(1500000.0), "1.5e+06");
    assert_eq!(fmt_g(0.0001), "0.0001");
    assert_eq!(norm_tags(&json!("#Сайт, срочно  сайт !!")), vec!["сайт", "срочно"]);
    assert_eq!(norm_tags(&json!(["#A", "a", "b c"])), vec!["a"]);
    assert_eq!(slug("Созвон: итоги!").unwrap(), "созвон-итоги");
    assert!(slug("!!!").is_none());
}

#[test]
fn store_flow() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    let task = desk.add_task(&space, "поправить корзину сегодня", None).unwrap();
    let tid = task["id"].as_str().unwrap().to_string();
    let ids = |s: &str| desk.columns(s).unwrap().iter().map(|c| c["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(&space), ["todo", "doing", "done"]);
    let cols = desk.columns(&space).unwrap();
    let mut more = cols.clone();
    more.push(json!({"name": "проверка"}));
    desk.set_columns(&space, &more).unwrap();
    let review = desk.columns(&space).unwrap().last().unwrap()["id"].as_str().unwrap().to_string();
    desk.update_task(&space, &tid, &fields(json!({"column": review}))).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["column"], review.as_str());
    desk.set_columns(&space, &cols).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["column"], "todo");
    let mut spaced = cols.clone();
    spaced.push(json!({"name": " "}));
    for bad in [cols[..2].to_vec(), cols[2..].to_vec(), spaced] {
        assert!(refused(desk.set_columns(&space, &bad)), "{bad:?}");
    }
    desk.add_pin(&space, "server", "deploy@host", "стенд").unwrap();
    assert_eq!(desk.pins(&space).unwrap()[0]["title"], "стенд");
    assert_eq!(desk.state(&space).unwrap()["pins"][0]["kind"], "server");
    assert!(refused(desk.add_pin(&space, "server", "deploy@host", "")) && refused(desk.add_pin(&space, "virus", "x", "")));
    let pin = desk.pins(&space).unwrap()[0]["id"].as_str().unwrap().to_string();
    desk.place(&space, &format!("pin:{pin}"), Some(&[1.into(), 2.into(), 3.into(), 4.into()])).unwrap();
    desk.remove_pin(&space, &pin).unwrap();
    assert!(desk.pins(&space).unwrap().is_empty() && !desk.canvas(&space).unwrap().keys().any(|k| k.starts_with("pin:")));
    desk.update_task(&space, &tid, &fields(json!({"column": "doing", "title": "корзина"}))).unwrap();
    let t = &desk.tasks(&space).unwrap()[0];
    assert_eq!((&t["column"], &t["title"]), (&json!("doing"), &json!("корзина")));
    assert!(refused(desk.add_task(&space, "  #только-тег ", None)));
    assert!(refused(desk.tasks("../..")));

    let first = desk.add_note(&space, "Созвон", "").unwrap();
    let second = desk.add_note(&space, "Созвон", "").unwrap();
    assert_eq!((first.as_str(), second.as_str()), ("созвон", "созвон-2"));
    assert!(refused(desk.save_note(&space, "../x", "y")));
    let image = desk.note_image(&space, PNG).unwrap();
    assert!(desk.file(&format!("spaces/{space}/notes/{image}")).unwrap().metadata().unwrap().len() > 0);
    assert!(refused(desk.file("../../etc/passwd")));
    assert!(refused(desk.note_image(&space, "IyEvYmluL3No")));

    let none = json!(null);
    let wish = desk.add_wish("Остров маяков", "nintendo", &json!(4599), Some(PNG), &json!("₽"), &none).unwrap();
    let wid = wish["id"].as_str().unwrap().to_string();
    desk.update_wish(&wid, None, &fields(json!({"state": "playing", "price": -5}))).unwrap();
    let w = &desk.wishes().unwrap()[0];
    assert_eq!((&w["state"], &w["price"], &w["currency"]), (&json!("playing"), &json!(0), &json!("₽")));
    desk.update_wish(&wid, None, &fields(json!({"price": "59.99", "currency": "$"}))).unwrap();
    let w = &desk.wishes().unwrap()[0];
    assert_eq!((&w["price"], &w["currency"]), (&json!(59.99), &json!("$")));
    desk.update_wish(&wid, None, &fields(json!({"price": "60", "currency": "usd"}))).unwrap();
    let w = &desk.wishes().unwrap()[0];
    assert_eq!((&w["price"], &w["currency"]), (&json!(60), &json!("$")));
    for bad in [json!({"currency": "монеты"}), json!({"price": "много"})] {
        assert!(refused(desk.update_wish(&wid, None, &fields(bad))));
    }
    desk.update_wish(&wid, None, &fields(json!({"price": 4599, "currency": "₽"}))).unwrap();

    // теги: один и тот же слой у задач, желаний, долгов, стикеров, заметок и зон
    desk.update_wish(&wid, None, &fields(json!({"tags": "#игры #сайт"}))).unwrap();
    assert_eq!(desk.wishes().unwrap()[0]["tags"], json!(["игры", "сайт"]));
    let debt = desk.add_debt("Леха", "1000", "out", "", "", &json!("#сайт")).unwrap();
    assert_eq!(tags_of(&desk.debts().unwrap(), &debt), [json!(["сайт"])]);
    desk.edit_debt(&debt, &fields(json!({"tags": "сайт, личное"}))).unwrap();
    assert_eq!(tags_of(&desk.debts().unwrap(), &debt), [json!(["сайт", "личное"])]);
    let tagged = desk.add_task(&space, "проверить #сайт", None).unwrap();
    let gid = tagged["id"].as_str().unwrap().to_string();
    desk.update_task(&space, &gid, &fields(json!({"tags": "сайт срочно"}))).unwrap();
    assert_eq!(tags_of(&desk.tasks(&space).unwrap(), &gid), [json!(["сайт", "срочно"])]);
    let sticker = desk.add_sticker(&space, "купить #сайт-хостинг и #сайт", None).unwrap();
    let note = desk.add_note(&space, "План", "делаем #сайт завтра, а #сайты потом").unwrap();
    desk.add_zone(&space, "Работа #сайт", None).unwrap();
    let z = desk.zones(&space).unwrap().pop().unwrap();
    assert_eq!((&z["title"], &z["tags"]), (&json!("Работа"), &json!(["сайт"])));
    let zone = z["id"].as_str().unwrap().to_string();
    desk.update_zone(&space, &zone, &fields(json!({"title": "Работа #сайт #срочно"}))).unwrap();
    assert_eq!(desk.zones(&space).unwrap().pop().unwrap()["tags"], json!(["сайт", "срочно"]));
    desk.update_zone(&space, &zone, &fields(json!({"title": "Работа #срочно"}))).unwrap(); // убранный из названия тег снимается
    assert_eq!(desk.zones(&space).unwrap().pop().unwrap()["tags"], json!(["срочно"]));
    desk.update_zone(&space, &zone, &fields(json!({"title": "Работа #сайт"}))).unwrap();
    assert!(refused(desk.tag_rename("два слова", "x")) && refused(desk.tag_rename("сайт", "")));
    let changed = desk.tag_rename("сайт", "проект").unwrap();
    assert!(changed >= 6, "{changed}");
    assert_eq!(desk.wishes().unwrap()[0]["tags"], json!(["игры", "проект"]));
    assert_eq!(tags_of(&desk.debts().unwrap(), &debt), [json!(["проект", "личное"])]);
    assert_eq!(tags_of(&desk.tasks(&space).unwrap(), &gid), [json!(["проект", "срочно"])]);
    let texts: Vec<_> = desk.stickers(&space).unwrap().iter().filter(|s| s["id"] == sticker.as_str()).map(|s| s["text"].clone()).collect();
    assert_eq!(texts, [json!("купить #сайт-хостинг и #проект")]);
    let body = desk.notes(&space).unwrap().into_iter().find(|n| n["name"] == note.as_str()).unwrap()["text"].as_str().unwrap().to_string();
    assert!(body.contains("#проект завтра, а #сайты потом"), "{body}");
    // слияние: перенос в уже существующий тег не плодит повторов
    desk.tag_rename("срочно", "проект").unwrap();
    assert_eq!(tags_of(&desk.tasks(&space).unwrap(), &gid), [json!(["проект"])]);
    desk.delete_debt(&debt).unwrap();
    desk.delete_task(&space, &gid).unwrap();
    desk.delete_sticker(&space, &sticker).unwrap();
    desk.delete_note(&space, &note).unwrap();
    desk.delete_zone(&space, &zone).unwrap();

    desk.place(&space, "tasks", Some(&[10.into(), (-5).into(), 700.into(), 300.into()])).unwrap();
    assert_eq!(desk.canvas(&space).unwrap()["tasks"], json!([10, 0, 700, 300]));
    desk.arrange(&space).unwrap();
    assert!(desk.canvas(&space).unwrap().is_empty());

    let tasks_file = tmp.path().join("data/spaces").join(&space).join("tasks.json");
    std::fs::write(&tasks_file, "{сломано").unwrap();
    assert!(desk.tasks(&space).unwrap().is_empty());
    let broken = std::fs::read_dir(tmp.path().join("data/spaces").join(&space))
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().ends_with(".broken"));
    assert!(broken);
    desk.add_task(&space, "после поломки", None).unwrap();
}

#[test]
fn debts() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let left = |desk: &Store| desk.debts().unwrap().iter().map(|d| d["left"].as_f64().unwrap()).collect::<Vec<_>>();
    let none = json!(null);
    let d1 = desk.add_debt("Иван", "5 000 ₽", "out", "на ремонт", "", &none).unwrap();
    let d2 = desk.add_debt("Анна", "30 $", "in", "", "", &none).unwrap();
    assert_eq!(left(&desk), [5000.0, 30.0]);
    assert_eq!(desk.debts().unwrap()[1]["currency"], "$");
    desk.pay_debt(&d1, "2000").unwrap();
    assert_eq!(left(&desk)[0], 3000.0);
    let err = desk.pay_debt(&d1, "9999").unwrap_err();
    assert_eq!(err.0, "Остаток меньше: 3000 ₽");
    assert!(refused(desk.add_debt("", "5", "out", "", "", &none)) && refused(desk.add_debt("x", "abc", "out", "", "", &none)));
    assert!(refused(desk.add_debt("x", "0", "out", "", "", &none)) && refused(desk.add_debt("x", "5", "out", "", "завтра", &none)));
    desk.pay_debt(&d1, "3000").unwrap();
    assert_eq!(left(&desk)[0], 0.0);
    desk.more_debt(&d2, "20").unwrap();
    assert_eq!(left(&desk)[1], 50.0);
    assert_eq!(desk.debts().unwrap()[1]["more"][0]["amount"], 20.0);
    desk.edit_debt(&d2, &fields(json!({"who": "Анна К", "amount": "45", "note": "книги", "due": "2027-02-01"}))).unwrap();
    let d = &desk.debts().unwrap()[1];
    assert_eq!((&d["who"], d["left"].as_f64(), &d["due"]), (&json!("Анна К"), Some(45.0), &json!("2027-02-01")));
    assert!(refused(desk.edit_debt(&d1, &fields(json!({"amount": "100"})))));
    assert!(refused(desk.edit_debt(&d2, &fields(json!({"who": ""})))) && refused(desk.more_debt(&d2, "0")));
    desk.delete_debt(&d2).unwrap();
    assert_eq!(desk.debts().unwrap().iter().map(|d| d["id"].as_str().unwrap().to_string()).collect::<Vec<_>>(), [d1]);
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(tmp.path().join("data/debts.json")).unwrap()).unwrap();
    assert!(saved[0].get("left").is_none());
}

#[test]
fn files_look_like_python_wrote_them() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let text = std::fs::read_to_string(tmp.path().join("data/spaces.json")).unwrap();
    assert!(text.starts_with("[\n {\n  \"id\": \""), "{text}");
    assert!(text.contains("\"name\": \"Личное\"") && text.ends_with("]\n"));
    let _ = desk;
}
