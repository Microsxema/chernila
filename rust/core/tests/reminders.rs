//! Напоминания: несколько на задачу, отсрочка, однократная доставка после перезапуска, сна и смены часового пояса.
use chernila_core::{reminders, store::Store};
use chrono::NaiveDateTime;
use serde_json::{json, Value};

fn at(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M").unwrap()
}

/// Секунды Unix для местного момента при часовом поясе +7 (точное значение важно только для отсрочки).
fn unix(local: &str) -> i64 {
    at(local).and_utc().timestamp() - 7 * 3600
}

fn task(id: &str, due: &str, extra: Value) -> Value {
    let mut t = json!({"id": id, "title": format!("Задача {id}"), "space": "s", "due": due, "column": ""});
    t.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    t
}

/// Проход с отправкой: показанное сразу подтверждается.
fn tick_at(tasks: &[Value], ledger: &std::path::Path, local: &str, moment: i64) -> Vec<reminders::Reminder> {
    let found = reminders::due(tasks, ledger, at(local), moment).unwrap();
    let keys: Vec<String> = found.iter().flat_map(|r| r.keys.clone()).collect();
    reminders::acknowledge(ledger, &keys, moment).unwrap();
    found
}

fn tick(tasks: &[Value], ledger: &std::path::Path, now: &str) -> Vec<reminders::Reminder> {
    tick_at(tasks, ledger, now, unix(now))
}

#[test]
fn minutes_before_due_are_validated() {
    assert_eq!(reminders::parse_offsets(&json!("0, 15; 60 15")).unwrap(), Some(vec![60, 15, 0]));
    assert_eq!(reminders::parse_offsets(&json!([5, 1440])).unwrap(), Some(vec![1440, 5]));
    assert_eq!(reminders::parse_offsets(&json!("нет")).unwrap(), Some(vec![]));
    assert_eq!(reminders::parse_offsets(&json!("")).unwrap(), None);
    for bad in [json!("-5"), json!("час"), json!("100000"), json!("1 2 3 4 5 6 7"), json!({"a": 1}), json!([1.5])] {
        assert!(reminders::parse_offsets(&bad).is_err(), "{bad}");
    }
    assert_eq!(reminders::offsets(&json!({})), vec![0]);
    assert_eq!(reminders::offsets(&json!({"reminders": []})), Vec::<i64>::new());
}

#[test]
fn each_reminder_comes_once_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("reminders.json");
    let tasks = [task("a", "2099-01-10T12:00", json!({"reminders": [60, 0]}))];
    assert!(tick(&tasks, &ledger, "2099-01-10T10:00").is_empty(), "рано");
    // Первый запуск на компьютере: накопленное старше 10 минут молчит, свежее показывается.
    let first = tick(&tasks, &ledger, "2099-01-10T11:00");
    assert_eq!((first.len(), first[0].body.as_str(), first[0].urgent), (1, "до срока 1 ч", false));
    assert!(tick(&tasks, &ledger, "2099-01-10T11:01").is_empty(), "тот же ключ не повторяется, в том числе после перезапуска");
    let at_due = tick(&tasks, &ledger, "2099-01-10T12:00");
    assert_eq!((at_due.len(), at_due[0].body.as_str(), at_due[0].urgent), (1, "срок наступил", true));
    assert!(tick(&tasks, &ledger, "2099-01-10T12:05").is_empty());
    // Перенос срока включает напоминания заново.
    let moved = [task("a", "2099-01-11T12:00", json!({"reminders": [60, 0]}))];
    assert!(tick(&moved, &ledger, "2099-01-11T10:59").is_empty());
    assert_eq!(tick(&moved, &ledger, "2099-01-11T11:00").len(), 1);
}

#[test]
fn after_sleep_one_notification_per_task_and_old_ones_stay_silent() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("reminders.json");
    let tasks = [
        task("a", "2099-01-10T12:00", json!({"reminders": [120, 60, 0]})),
        task("old", "2099-01-05T09:00", json!({})),
        task("done", "2099-01-10T11:00", json!({"done": true})),
    ];
    // Заранее заводим файл отметок, чтобы запуск не считался первым.
    tick(&[], &ledger, "2099-01-10T08:00");
    std::fs::write(&ledger, "{}").unwrap();
    // Компьютер проспал с утра до 12:30.
    let woke = tick(&tasks, &ledger, "2099-01-10T12:30");
    assert_eq!(woke.len(), 1, "три напоминания об одной задаче — одно уведомление: {woke:?}");
    assert_eq!((woke[0].task.as_str(), woke[0].body.as_str()), ("a", "срок был в 12:00"));
    assert!(tick(&tasks, &ledger, "2099-01-10T12:31").is_empty());
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(&ledger).unwrap()).unwrap();
    assert!(saved.as_object().unwrap().keys().any(|k| k.starts_with("old|")), "давние напоминания помечены доставленными без показа");
}

#[test]
fn date_only_due_reminds_at_nine() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("r.json");
    let tasks = [task("a", "2099-01-10", json!({}))];
    assert!(tick(&tasks, &ledger, "2099-01-10T08:59").is_empty());
    assert_eq!(tick(&tasks, &ledger, "2099-01-10T09:00").len(), 1);
}

#[test]
fn timezone_change_does_not_repeat_a_delivered_reminder() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("r.json");
    let tasks = [task("a", "2099-01-10T12:00", json!({}))];
    assert_eq!(tick(&tasks, &ledger, "2099-01-10T12:00").len(), 1);
    // Переехали на 7 часов назад: местные часы показывают 05:00, затем снова 12:30.
    assert!(tick_at(&tasks, &ledger, "2099-01-10T05:00", unix("2099-01-10T12:00") + 60).is_empty());
    assert!(tick_at(&tasks, &ledger, "2099-01-10T12:30", unix("2099-01-10T12:00") + 7 * 3600).is_empty());
    // Не доставленное в прежнем поясе приходит по местным часам нового.
    let later = [task("b", "2099-01-10T15:00", json!({}))];
    assert!(tick_at(&later, &ledger, "2099-01-10T08:00", unix("2099-01-10T15:00") - 3600).is_empty());
    assert_eq!(tick_at(&later, &ledger, "2099-01-10T15:00", unix("2099-01-10T15:00") + 7 * 3600).len(), 1);
}

#[test]
fn snooze_silences_until_the_exact_moment_then_reminds_once() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("r.json");
    let until = chrono::DateTime::from_timestamp(unix("2099-01-10T12:30"), 0).unwrap().to_rfc3339();
    let tasks = [task("a", "2099-01-10T12:00", json!({"snooze_until": until}))];
    assert!(tick(&tasks, &ledger, "2099-01-10T12:00").is_empty(), "срок наступил, но отсрочка действует");
    assert!(tick(&tasks, &ledger, "2099-01-10T12:29").is_empty());
    let after = tick(&tasks, &ledger, "2099-01-10T12:30");
    assert_eq!(after.len(), 1);
    assert!(after[0].urgent);
    assert!(tick(&tasks, &ledger, "2099-01-10T12:45").is_empty());
}

#[test]
fn fields_are_saved_validated_and_reset_by_a_new_due() {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::new(dir.path()).unwrap();
    let space = db.spaces().unwrap()[0]["id"].as_str().unwrap().to_owned();
    let id = db.add_task(&space, "Созвон", None).unwrap()["id"].as_str().unwrap().to_owned();
    let file = dir.path().join("spaces").join(&space).join("tasks.json");
    let mut rows: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    rows[0]["plugin"] = json!(1);
    std::fs::write(&file, rows.to_string()).unwrap();
    let update = |patch: Value| db.update_task(&space, &id, patch.as_object().unwrap());
    let get = || db.tasks(&space).unwrap()[0].clone();
    update(json!({"due": "2099-01-10T12:00", "reminders": "15, 60"})).unwrap();
    assert_eq!(get()["reminders"], json!([60, 15]));
    assert!(update(json!({"reminders": "каждый час"})).is_err());
    assert_eq!(get()["reminders"], json!([60, 15]), "ошибка ничего не меняет");
    update(json!({"snooze": 30})).unwrap();
    let until = get()["snooze_until"].as_str().unwrap().to_owned();
    assert!(chrono::DateTime::parse_from_rfc3339(&until).unwrap().timestamp() > chrono::Utc::now().timestamp());
    for bad in [-1, 100_000] {
        assert!(update(json!({"snooze": bad})).is_err());
    }
    update(json!({"title": "Созвон 2"})).unwrap();
    assert_eq!(get()["snooze_until"], until.as_str(), "правка названия отсрочку не трогает");
    update(json!({"due": "2099-01-11T12:00"})).unwrap();
    assert!(get().get("snooze_until").is_none(), "новый срок снимает отсрочку");
    update(json!({"snooze": 10})).unwrap();
    update(json!({"snooze": 0})).unwrap();
    assert!(get().get("snooze_until").is_none());
    update(json!({"reminders": ""})).unwrap();
    assert!(get().get("reminders").is_none());
    update(json!({"reminders": "нет"})).unwrap();
    assert_eq!(get()["reminders"], json!([]));
    assert_eq!(get()["plugin"], 1);
    // Повтор: следующий срок включает напоминания заново, отсрочка не переносится.
    update(json!({"repeat": "daily", "due": "2099-01-10T12:00", "reminders": "0"})).unwrap();
    update(json!({"snooze": 30})).unwrap();
    update(json!({"done": true})).unwrap();
    assert!(get().get("snooze_until").is_none(), "закрытие повтора сдвигает срок и снимает отсрочку");
}

#[test]
fn a_reminder_that_was_not_delivered_comes_back_until_acknowledged() {
    let dir = tempfile::tempdir().unwrap();
    let ledger = dir.path().join("r.json");
    let tasks = [task("a", "2099-01-10T12:00", json!({}))];
    tick(&[], &ledger, "2099-01-10T08:00");
    let now = at("2099-01-10T12:00");
    // Уведомление не ушло: подтверждения нет, напоминание возвращается снова и снова.
    for _ in 0..3 {
        assert_eq!(reminders::due(&tasks, &ledger, now, unix("2099-01-10T12:00")).unwrap().len(), 1);
    }
    let found = reminders::due(&tasks, &ledger, now, unix("2099-01-10T12:00")).unwrap();
    let keys = found[0].keys.clone();
    reminders::acknowledge(&ledger, &keys, unix("2099-01-10T12:00")).unwrap();
    assert!(reminders::due(&tasks, &ledger, now, unix("2099-01-10T12:00")).unwrap().is_empty());
    // Подтверждение повторно не вредит и работает после перезапуска (отметки лежат в файле).
    reminders::acknowledge(&ledger, &keys, unix("2099-01-10T12:00")).unwrap();
    assert!(reminders::due(&tasks, &ledger, now, unix("2099-01-10T12:05")).unwrap().is_empty());
}
