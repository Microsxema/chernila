//! Деньги и часы на общем календаре. У каждого события своя дата: срок долга, платёж,
//! дата счёта и дата его оплаты — разные события. Здесь только чтение, документы не меняются.
use super::*;

/// Событие календаря: вид, день, подпись, сумма и ссылка на запись.
fn event(kind: &str, date: &str, title: String, amount: Value, currency: &str, target: (&str, &str)) -> Value {
    json!({"kind": kind, "date": date, "title": title, "amount": amount, "currency": currency, "ref": {"kind": target.0, "id": target.1}})
}

fn day_of(text: &str) -> Option<&str> {
    let day = text.get(..10)?;
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok().map(|_| day)
}

impl Store {
    /// События денег и часов по их датам. Повреждённый документ не мешает календарю: его события просто не показываются.
    pub fn money_events(&self) -> Vec<Value> {
        log::trace!("core:store/money::money_events");
        let mut events = Vec::new();
        for debt in self.debts().unwrap_or_default() {
            let (who, id) = (text_of(&debt, "who"), id_of(&debt));
            let currency = text_of(&debt, "currency");
            let left = debt["left"].as_f64().unwrap_or(0.0);
            let owed_to_me = text_of(&debt, "direction") == "in";
            if let (Some(due), true) = (day_of(&text_of(&debt, "due")).map(str::to_owned), left > 0.0) {
                let title = if owed_to_me { format!("Мне должны: {who}") } else { format!("Вернуть: {who}") };
                events.push(event("debt_due", &due, title, left.into(), &currency, ("debt", id)));
            }
            for payment in debt["paid"].as_array().into_iter().flatten() {
                if let Some(date) = day_of(&text_of(payment, "date")) {
                    let title = if owed_to_me { format!("Возврат: {who}") } else { format!("Платёж: {who}") };
                    events.push(event("debt_payment", date, title, payment["amount"].clone(), &currency, ("debt", id)));
                }
            }
        }
        let work = self.map(&Key::Work).unwrap_or_default();
        let list = |key: &str| work.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let clients = list("clients");
        let client =
            |id: &Value| clients.iter().find(|c| &c["id"] == id).map(|c| text_of(c, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| "клиент".into());
        for invoice in list("invoices") {
            let (name, id) = (client(&invoice["client"]), id_of(&invoice).to_owned());
            let currency = text_of(&invoice, "currency");
            if let Some(date) = day_of(&text_of(&invoice, "date")) {
                events.push(event("invoice", date, format!("Счёт: {name}"), invoice["sum"].clone(), &currency, ("invoice", &id)));
            }
            // Оплата — отдельное событие на свою дату, а не отметка на дне счёта.
            if let Some(date) = invoice["paid"].as_str().and_then(day_of) {
                events.push(event("invoice_paid", date, format!("Оплачен счёт: {name}"), invoice["sum"].clone(), &currency, ("invoice", &id)));
            }
        }
        // Часы: по клиенту и дню начала записи, только завершённые.
        let mut hours: Vec<(String, Value, f64)> = Vec::new();
        for entry in list("entries") {
            let parse = |key: &str| {
                chrono::NaiveDateTime::parse_from_str(&text_of(&entry, key), "%Y-%m-%dT%H:%M:%S")
                    .or_else(|_| chrono::NaiveDateTime::parse_from_str(&text_of(&entry, key), "%Y-%m-%dT%H:%M"))
            };
            let (Ok(start), Ok(end)) = (parse("start"), parse("end")) else { continue };
            let spent = (end - start).num_seconds().max(0) as f64 / 3600.0;
            let day = start.format("%Y-%m-%d").to_string();
            match hours.iter_mut().find(|(d, c, _)| *d == day && *c == entry["client"]) {
                Some(row) => row.2 += spent,
                None => hours.push((day, entry["client"].clone(), spent)),
            }
        }
        for (day, who, spent) in hours {
            let spent = (spent * 100.0).round() / 100.0;
            events.push(event("hours", &day, format!("Часы: {}", client(&who)), spent.into(), "ч", ("client", who.as_str().unwrap_or(""))));
        }
        events.sort_by_key(|e| text_of(e, "date"));
        events
    }
}
