//! Общий календарь: деньги и часы показываются по своим датам и не меняют документы.
use chernila_core::store::Store;
use serde_json::{json, Value};
use std::fs;

fn kinds(events: &[Value]) -> Vec<(String, String)> {
    events.iter().map(|e| (e["kind"].as_str().unwrap().to_owned(), e["date"].as_str().unwrap().to_owned())).collect()
}

#[test]
fn money_and_hours_keep_their_own_dates() {
    let dir = tempfile::tempdir().unwrap();
    let db = Store::new(dir.path()).unwrap();
    let debt = db.add_debt("Поставщик", "1000 ₽", "out", "", "2099-02-10", &Value::Null).unwrap();
    db.add_debt("Без срока", "5 $", "out", "", "", &Value::Null).unwrap();
    db.pay_debt(&debt, "100").unwrap();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let work = json!({
        "clients": [{"id": "c1", "name": "Заказчик", "rate": 10.0}],
        "invoices": [
            {"id": "i1", "client": "c1", "date": "2099-03-01", "sum": 500.0, "currency": "₽", "paid": "2099-03-20"},
            {"id": "i2", "client": "c1", "date": "2099-04-01", "sum": 70.0, "currency": "₽", "paid": ""}],
        "entries": [
            {"id": "e1", "client": "c1", "start": "2099-03-05T09:00:00", "end": "2099-03-05T10:30:00"},
            {"id": "e2", "client": "c1", "start": "2099-03-05T12:00:00", "end": "2099-03-05T12:30:00"},
            {"id": "e3", "client": "c1", "start": "2099-03-06T09:00:00", "end": ""}]
    });
    fs::write(dir.path().join("work.json"), work.to_string()).unwrap();
    let before = fs::read(dir.path().join("work.json")).unwrap();

    let events = db.calendar().unwrap()["money"].as_array().unwrap().clone();
    let found = kinds(&events);
    // Срок долга и платёж — разные события; дата счёта и дата оплаты тоже.
    for want in [
        ("debt_due", "2099-02-10"),
        ("debt_payment", today.as_str()),
        ("invoice", "2099-03-01"),
        ("invoice_paid", "2099-03-20"),
        ("invoice", "2099-04-01"),
        ("hours", "2099-03-05"),
    ] {
        assert!(found.contains(&(want.0.into(), want.1.into())), "{want:?} в {found:?}");
    }
    assert_eq!(found.iter().filter(|(k, _)| k == "invoice_paid").count(), 1, "неоплаченный счёт не получает дату оплаты");
    assert_eq!(found.iter().filter(|(k, _)| k == "debt_due").count(), 1, "долг без срока в календаре не появляется");
    assert_eq!(found.iter().filter(|(k, _)| k == "hours").count(), 1, "идущая запись времени не учитывается");
    let hours = events.iter().find(|e| e["kind"] == "hours").unwrap();
    assert_eq!(hours["amount"], 2.0, "1,5 + 0,5 часа за день");
    assert_eq!(events.iter().find(|e| e["kind"] == "debt_due").unwrap()["amount"], 900.0, "в сроке остаток долга");
    assert_eq!(
        found,
        {
            let mut sorted = found.clone();
            sorted.sort_by(|a, b| a.1.cmp(&b.1));
            sorted
        },
        "события идут по датам"
    );
    assert_eq!(fs::read(dir.path().join("work.json")).unwrap(), before);

    // Повреждённый work.json не ломает календарь.
    fs::write(dir.path().join("work.json"), "{ сломано").unwrap();
    let after = db.calendar().unwrap();
    assert!(after["money"].as_array().unwrap().iter().all(|e| e["kind"].as_str().unwrap().starts_with("debt")));
    assert_eq!(fs::read_to_string(dir.path().join("work.json")).unwrap(), "{ сломано");
}
