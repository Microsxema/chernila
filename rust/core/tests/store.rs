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

/// В новом пространстве колонок нет; шаблон из трёх колонок записывается файлом, как при выборе шаблона.
fn template(root: &std::path::Path, space: &str) {
    let text = r#"[{"id":"todo","name":"к выполнению"},{"id":"doing","name":"в работе"},{"id":"done","name":"выполнено"}]"#;
    std::fs::write(root.join("spaces").join(space).join("columns.json"), text).unwrap();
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
    template(&tmp.path().join("data"), &space);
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
    assert!(refused(desk.set_columns(&space, &spaced)), "{spaced:?}");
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
    // описание, приоритет и проект; пустое значение стирает поле
    // проект хранится номером и должен существовать
    assert!(refused(desk.update_task(&space, &tid, &fields(json!({"project": "Api"})))));
    std::fs::write(tmp.path().join("data/projects.json"), r#"[{"id":"p-api","name":"Api","path":"/srv/api","tags":[]}]"#).unwrap();
    desk.update_task(&space, &tid, &fields(json!({"description": " Проверить доставку ", "priority": "high", "project": "Api"}))).unwrap();
    let t = &desk.tasks(&space).unwrap()[0];
    assert_eq!((&t["description"], &t["priority"], &t["project_id"]), (&json!("Проверить доставку"), &json!("high"), &json!("p-api")));
    assert!(refused(desk.update_task(&space, &tid, &fields(json!({"priority": "urgent"})))));
    desk.update_task(&space, &tid, &fields(json!({"description": "", "priority": ""}))).unwrap();
    let t = &desk.tasks(&space).unwrap()[0];
    assert!(t.get("description").is_none() && t.get("priority").is_none() && t["project_id"] == "p-api");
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
    assert!(desk.tasks(&space).is_err());
    assert!(desk.add_task(&space, "после поломки", None).is_err());
    assert_eq!(std::fs::read_to_string(&tasks_file).unwrap(), "{сломано");
    assert!(desk.state(&space).unwrap()["warnings"][0].as_str().unwrap().contains("tasks.json"));
    std::fs::write(&tasks_file, "[]").unwrap();
    desk.add_task(&space, "после восстановления", None).unwrap();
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
    desk.pay_debt_with(&d1, "1", "наличные").unwrap();
    assert_eq!(desk.debts().unwrap().iter().find(|d| d["id"] == d1.as_str()).unwrap()["paid"][0]["note"], "наличные");
    desk.pay_debt(&d1, "1999").unwrap();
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

#[test]
fn calendar_only_tasks_stay_off_the_board() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    template(&tmp.path().join("data"), &space);
    let task = desk.add_task(&space, "созвон", None).unwrap();
    let tid = task["id"].as_str().unwrap().to_string();
    desk.update_task(&space, &tid, &fields(json!({"column": "calendar", "due": "2026-12-29T15:00"}))).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["column"], "calendar");
    // правка колонок не возвращает запись календаря на доску
    let cols = desk.columns(&space).unwrap();
    desk.set_columns(&space, &cols).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["column"], "calendar");
    // чужую несуществующую колонку по-прежнему не принимаем
    desk.update_task(&space, &tid, &fields(json!({"column": "nope"}))).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["column"], "calendar");
    desk.update_task(&space, &tid, &fields(json!({"done": true}))).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["done"], true);
    desk.update_task(&space, &tid, &fields(json!({"done": false}))).unwrap();
    assert!(desk.tasks(&space).unwrap()[0].get("done").is_none());
    let all = desk.calendar().unwrap();
    assert_eq!(all["tasks"].as_array().unwrap().len(), 1);
    assert!(all["spaces"][0]["columns"].as_array().unwrap().len() >= 2);
}

#[test]
fn records_have_a_kind_and_keep_unknown_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    let task = desk.add_task(&space, "обсудить API", None).unwrap();
    let id = task["id"].as_str().unwrap().to_string();
    // у старой записи типа нет: это задача
    assert!(desk.tasks(&space).unwrap()[0].get("kind").is_none());
    desk.update_task(&space, &id, &fields(json!({"kind": "call", "due": "2026-12-30T12:00"}))).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["kind"], "call");
    assert_eq!(desk.calendar().unwrap()["tasks"][0]["kind"], "call");
    // неизвестное поле, записанное другой программой, сохраняется при правке
    let file = tmp.path().join("data").join("spaces").join(&space).join("tasks.json");
    let mut items: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    items[0]["extra"] = json!({"from": "другая программа"});
    std::fs::write(&file, serde_json::to_vec(&items).unwrap()).unwrap();
    desk.update_task(&space, &id, &fields(json!({"kind": "reminder"}))).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["kind"], "reminder");
    assert_eq!(desk.tasks(&space).unwrap()[0]["extra"]["from"], "другая программа");
    // неверный тип отвергается, «task» возвращает значение по умолчанию (поле не хранится)
    assert!(desk.update_task(&space, &id, &fields(json!({"kind": "meeting"}))).is_err());
    desk.update_task(&space, &id, &fields(json!({"kind": "task"}))).unwrap();
    assert!(desk.tasks(&space).unwrap()[0].get("kind").is_none());
}

#[test]
fn column_settings_are_saved_and_applied() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    template(&tmp.path().join("data"), &space);
    let mut cols = desk.columns(&space).unwrap();
    cols[0]["color"] = json!("#4385be");
    cols[0]["sort"] = json!("due");
    cols[0]["limit"] = json!(3);
    cols[0]["target"] = json!("doing");
    cols[1]["defaults"] = json!("#В-работе");
    cols[1]["reopen"] = json!(true);
    desk.set_columns(&space, &cols).unwrap();
    let saved = desk.columns(&space).unwrap();
    assert_eq!(saved[0]["color"], "#4385be");
    assert_eq!(saved[0]["sort"], "due");
    assert_eq!(saved[0]["limit"], 3);
    assert_eq!(saved[1]["reopen"], true);
    // неверные значения отвергаются
    cols[0]["sort"] = json!("random");
    assert!(desk.set_columns(&space, &cols).is_err());
    cols[0]["sort"] = json!("");
    cols[0]["color"] = json!("синий");
    assert!(desk.set_columns(&space, &cols).is_err());
    // дело, попавшее в колонку, получает её теги; завершённое переезжает в колонку-цель
    let task = desk.add_task(&space, "проверить", None).unwrap();
    let id = task["id"].as_str().unwrap().to_string();
    desk.update_task(&space, &id, &fields(json!({"done": true}))).unwrap();
    let moved = &desk.tasks(&space).unwrap()[0];
    assert_eq!(moved["column"], "doing");
    assert_eq!(moved["tags"], json!(["в-работе"]));
}

#[test]
fn repeating_task_moves_its_due_date_instead_of_finishing() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    let id = desk.add_task(&space, "оплатить аренду", None).unwrap()["id"].as_str().unwrap().to_string();
    assert!(desk.update_task(&space, &id, &fields(json!({"repeat": "hourly"}))).is_err());
    desk.update_task(&space, &id, &fields(json!({"repeat": "monthly", "due": "2020-01-31T09:30"}))).unwrap();
    desk.update_task(&space, &id, &fields(json!({"done": true}))).unwrap();
    let task = desk.tasks(&space).unwrap()[0].clone();
    // задача осталась открытой, срок ушёл в будущее, время то же
    assert!(task.get("done").is_none());
    let due = task["due"].as_str().unwrap();
    assert!(due.ends_with("T09:30"), "{due}");
    assert!(due[..10] > *chrono::Local::now().format("%Y-%m-%d").to_string().as_str());
    // без повтора завершение работает как раньше
    desk.update_task(&space, &id, &fields(json!({"repeat": ""}))).unwrap();
    desk.update_task(&space, &id, &fields(json!({"done": true}))).unwrap();
    assert_eq!(desk.tasks(&space).unwrap()[0]["done"], true);
}

#[test]
fn saved_views_and_queries() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    let a = desk.add_task(&space, "написать отчёт #работа", None).unwrap();
    desk.add_task(&space, "купить хлеб", None).unwrap();
    let id = a["id"].as_str().unwrap().to_string();
    desk.update_task(&space, &id, &fields(json!({"due": "2020-01-01", "kind": "call"}))).unwrap();
    assert_eq!(desk.query("").unwrap().len(), 2);
    assert_eq!(desk.query("#работа").unwrap().len(), 1);
    assert_eq!(desk.query("-#работа").unwrap().len(), 1);
    assert_eq!(desk.query("просрочено").unwrap().len(), 1);
    assert_eq!(desk.query("тип:созвон открытые").unwrap().len(), 1);
    assert_eq!(desk.query("без:срока").unwrap().len(), 1);
    assert_eq!(desk.query("отчёт").unwrap()[0]["id"], id.as_str());
    // выборка сохраняется, повтор названия обновляет запрос, удаление убирает
    let v = desk.save_view("Мои звонки", "тип:созвон").unwrap();
    desk.save_view("мои звонки", "тип:созвон открытые").unwrap();
    assert_eq!(desk.views().unwrap().len(), 1);
    assert_eq!(desk.views().unwrap()[0]["q"], "тип:созвон открытые");
    assert!(desk.save_view("  ", "x").is_err());
    desk.delete_view(v["id"].as_str().unwrap()).unwrap();
    assert!(desk.views().unwrap().is_empty());
}

#[test]
fn column_width_and_collapse_are_saved_and_validated() {
    let tmp = tempfile::tempdir().unwrap();
    let desk = Store::new(tmp.path().join("data")).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    desk.set_columns(&space, &[json!({"name":"Первая","width":320,"collapsed":true,"plugin":1}), json!({"name":"Вторая"})]).unwrap();
    let saved = desk.columns(&space).unwrap();
    assert_eq!((saved[0]["width"].clone(), saved[0]["collapsed"].clone()), (json!(320), json!(true)));
    assert!(saved[1].get("width").is_none() && saved[1].get("collapsed").is_none());
    for bad in [10, 5000] {
        let mut cols = saved.clone();
        cols[1]["width"] = json!(bad);
        assert!(refused(desk.set_columns(&space, &cols)), "{bad}");
    }
    // Снятый флаг и нулевая ширина не хранятся.
    let mut cols = saved.clone();
    cols[0]["collapsed"] = json!(false);
    cols[0]["width"] = json!(0);
    desk.set_columns(&space, &cols).unwrap();
    let after = desk.columns(&space).unwrap();
    assert!(after[0].get("width").is_none() && after[0].get("collapsed").is_none());
    assert_eq!(after[0]["plugin"], 1, "неизвестные поля колонки остаются");
}
