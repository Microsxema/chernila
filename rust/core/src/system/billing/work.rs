//! Фриланс: конторы, часы и счета. Только данные и подсчёты.
//!
//! Связующая нить — тег конторы (#ромашка): по нему находятся её дела, папки, стикеры и заметки.
//! Всё лежит в work.json (права 600) и в репозиторий не попадает.

use crate::files::save_json;
use crate::store::{new_id as long_id, Obj};
use crate::text::{fmt_g, round2};
use crate::Result;
use chrono::{Duration, NaiveDateTime};
use fancy_regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

macro_rules! re {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}

// #тег в тексте: слово после «#», перед которым пробел или начало строки.
re!(TAG, r"(?<!\S)#([\w-]+)");
// То же, но целиком вместе с «#» (чтобы вырезать теги из текста).
re!(TAG_ANY, r"(?<!\S)#[\w-]+");
// Ставка в конце строки: число, необязательная валюта и «/ч» («2000 ₽», «15 $/ч»).
re!(RATE, r"(?i)(?<!\S)(\d+(?:[.,]\d+)?)\s*(₽|руб|р|\$|usd|€|eur|₸|тг|₴|грн)?(?:/ч)?\z");
// Время «ч:мм» в начале строки.
re!(CLOCK, r"\A(\d{1,2}):([0-5]\d)(?=\s|\z)");
re!(DECIMAL, r"\A(\d+(?:[.,]\d+)?)\s*(мин|м|ч)?(?=\s|\z)");
re!(SLUG_BAD, r"[^\w-]+");

/// Привести написанную валюту (р, руб, usd, тг, грн…) к знаку ₽ $ € ₸ ₴; неизвестная — пустая строка.
pub fn currency_of(written: &str) -> &'static str {
    log::trace!("core:system/billing/work::currency_of({})", [crate::journal::arg("written", &written)].join(", "));
    match written {
        "₽" | "р" | "руб" => "₽",
        "$" | "usd" => "$",
        "€" | "eur" => "€",
        "₸" | "тг" => "₸",
        "₴" | "грн" => "₴",
        _ => "",
    }
}

/// Всё содержимое work.json: клиенты, записи времени и счета.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize, Default)]
#[serde(default)]
pub struct Work {
    pub clients: Vec<Value>,
    pub entries: Vec<Value>,
    pub invoices: Vec<Value>,
}

/// Прочитать work.json; нет файла — пустые данные; испорченный файл откладывается в «.broken».
pub fn load(path: &Path) -> Work {
    log::debug!("core:system/billing/work::load({})", [crate::journal::arg("path", &path)].join(", "));
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Work::default(),
        Err(_) => return aside(path),
    };
    let Ok(Value::Object(data)) = serde_json::from_str::<Value>(&text) else { return aside(path) };
    let list = |key: &str| match data.get(key) {
        None => Some(Vec::new()),
        Some(Value::Array(a)) => Some(a.clone()),
        _ => None,
    };
    match (list("clients"), list("entries"), list("invoices")) {
        (Some(clients), Some(entries), Some(invoices)) => Work { clients, entries, invoices },
        _ => aside(path),
    }
}

/// Отложить испорченный файл в сторону и вернуть пустые данные.
fn aside(path: &Path) -> Work {
    log::trace!("core:system/billing/work::aside({})", [crate::journal::arg("path", &path)].join(", "));
    let _ = fs::rename(path, path.with_extension("broken"));
    Work::default()
}

/// Записать work.json.
pub fn save(path: &Path, data: &Work) -> Result<()> {
    log::debug!("core:system/billing/work::save({})", [crate::journal::arg("path", &path)].join(", "));
    save_json(path, data, true)
}

/// Короткий номер записи: 8 символов.
pub fn new_id() -> String {
    long_id()[..8].to_string()
}

/// Имя, пригодное для имени файла: строчные буквы, всё лишнее заменено дефисами.
pub fn slug(name: &str) -> String {
    log::trace!("core:system/billing/work::slug({})", [crate::journal::arg("name", &name)].join(", "));
    SLUG_BAD.replace_all(&name.to_lowercase(), "-").trim_matches('-').to_string()
}

/// Текст без тегов и сами теги.
pub fn tags_in(text: &str) -> (String, Vec<String>) {
    let tags = TAG.captures_iter(text).flatten().map(|c| c[1].to_lowercase()).collect();
    (crate::text::squash(&TAG_ANY.replace_all(text, "")), tags)
}

/// Разобранная строка клиента: название, ставка в час, валюта и тег.
#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub name: String,
    pub rate: f64,
    pub currency: String,
    pub tag: String,
}

/// «Ромашка 2000 ₽ #ромашка» -> название, ставка в час, валюта, тег. Всё, кроме названия, по желанию.
pub fn parse_client(text: &str) -> Client {
    log::trace!("core:system/billing/work::parse_client({})", [crate::journal::arg("text", &text)].join(", "));
    let (mut text, tags) = tags_in(text);
    let (mut rate, mut currency) = (0.0, String::new());
    if let Some(m) = RATE.captures(&text).ok().flatten() {
        let all = m.get(0).unwrap();
        if all.start() > 0 {
            rate = m[1].replace(',', ".").parse().unwrap_or(0.0);
            currency = currency_of(&m.get(2).map(|g| g.as_str().to_lowercase()).unwrap_or_default()).to_string();
            text = text[..all.start()].trim().to_string();
        }
    }
    let name = text.replace('/', "-").trim_start_matches('.').trim().to_string();
    let tag = tags.first().cloned().unwrap_or_else(|| slug(&name));
    Client { name, rate, currency, tag }
}

/// Строковое поле записи или пустая строка.
fn get_str<'a>(v: &'a Value, key: &str) -> &'a str {
    log::trace!("core:system/billing/work::get_str({})", [crate::journal::arg_json("v", v), crate::journal::arg("key", &key)].join(", "));
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Новая контора или новая ставка у существующей. Возвращает её или None.
pub fn add_client(data: &mut Work, text: &str) -> Option<Value> {
    log::debug!("core:system/billing/work::add_client({})", [crate::journal::arg("text", &text)].join(", "));
    let new = parse_client(text);
    if new.name.is_empty() || new.tag.is_empty() {
        return None;
    }
    for client in data.clients.iter_mut() {
        if get_str(client, "name").to_lowercase() == new.name.to_lowercase() {
            if new.rate != 0.0 {
                client["rate"] = new.rate.into();
                if !new.currency.is_empty() {
                    client["currency"] = new.currency.clone().into();
                }
            }
            return Some(client.clone());
        }
    }
    let currency = if new.currency.is_empty() { "₽".to_string() } else { new.currency.clone() };
    let client = json!({"name": new.name, "rate": new.rate, "currency": currency, "tag": new.tag, "id": new_id()});
    data.clients.push(client.clone());
    Some(client)
}

/// «1:30 правки», «1,5 созвон», «45м» -> (часы, остаток). Часы None, если числа в начале нет.
pub fn parse_hours(text: &str) -> (Option<f64>, String) {
    let text = text.trim();
    let (value, end) = if let Some(m) = CLOCK.captures(text).ok().flatten() {
        (m[1].parse::<f64>().unwrap_or(0.0) + m[2].parse::<f64>().unwrap_or(0.0) / 60.0, m.get(0).unwrap().end())
    } else if let Some(m) = DECIMAL.captures(text).ok().flatten() {
        let unit = m.get(2).map(|g| g.as_str()).unwrap_or("");
        let divisor = if unit == "м" || unit == "мин" { 60.0 } else { 1.0 };
        (m[1].replace(',', ".").parse::<f64>().unwrap_or(0.0) / divisor, m.get(0).unwrap().end())
    } else {
        return (None, text.to_string());
    };
    if !(value > 0.0 && value <= 24.0) {
        return (None, text.to_string());
    }
    (Some(value), text[end..].trim().to_string())
}

/// Время в виде строки «ГГГГ-ММ-ДДTЧЧ:ММ:СС», как оно хранится в файле.
pub fn stamp(when: NaiveDateTime) -> String {
    when.format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// Прочитать такую строку (секунды необязательны).
pub fn parse_stamp(text: &str) -> Option<NaiveDateTime> {
    log::trace!("core:system/billing/work::parse_stamp({})", [crate::journal::arg("text", &text)].join(", "));
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S").or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M")).ok()
}

/// Запись с идущим таймером: у неё нет времени окончания.
pub fn running(data: &Work) -> Option<&Value> {
    data.entries.iter().find(|e| get_str(e, "end").is_empty())
}

/// Длительность записи в часах; незаконченная считается до `now`.
pub fn hours(entry: &Value, now: NaiveDateTime) -> f64 {
    log::trace!("core:system/billing/work::hours({})", [crate::journal::arg_json("entry", entry)].join(", "));
    let end = parse_stamp(get_str(entry, "end")).unwrap_or(now);
    let start = parse_stamp(get_str(entry, "start")).unwrap_or(now);
    ((end - start).num_milliseconds() as f64 / 1000.0).max(0.0) / 3600.0
}

/// Часы дробным числом в «ч:мм».
pub fn clock(value: f64) -> String {
    log::trace!("core:system/billing/work::clock({})", [crate::journal::arg("value", &value)].join(", "));
    let minutes = (value * 60.0 + 0.5) as i64;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

/// 1234.5 -> «1 234.50» без «.00» в конце, затем валюта.
pub fn money(value: f64, currency: &str) -> String {
    log::trace!("core:system/billing/work::money({})", [crate::journal::arg("value", &value), crate::journal::arg("currency", &currency)].join(", "));
    let fixed = format!("{:.2}", value.abs());
    let (whole, cents) = fixed.split_once('.').unwrap();
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(ch);
    }
    let text = format!("{}{grouped}.{cents}", if value < 0.0 { "-" } else { "" });
    format!("{} {currency}", text.strip_suffix(".00").unwrap_or(&text))
}

/// Новая запись времени: заметка без тегов, теги (свои, переданные и тег клиента), ставка клиента на этот момент.
fn entry_for(client: &Value, note: &str, start: NaiveDateTime, end: Option<NaiveDateTime>, extra_tags: &[String]) -> Value {
    log::trace!(
        "core:system/billing/work::entry_for({})",
        [crate::journal::arg_json("client", client), crate::journal::arg("note", &note), crate::journal::arg("extra_tags", &extra_tags)].join(", ")
    );
    let (note, tags) = tags_in(note);
    let mut all: BTreeSet<String> = tags.into_iter().chain(extra_tags.iter().cloned()).collect();
    all.insert(get_str(client, "tag").to_string());
    json!({"id": new_id(), "client": client["id"], "start": stamp(start), "end": end.map(stamp).unwrap_or_default(),
           "note": note, "tags": all.into_iter().collect::<Vec<_>>(), "rate": client["rate"], "invoice": ""})
}

/// Остановить идущий таймер.
pub fn stop(data: &mut Work, now: NaiveDateTime) {
    log::debug!("core:system/billing/work::stop");
    if let Some(entry) = data.entries.iter_mut().find(|e| get_str(e, "end").is_empty()) {
        entry["end"] = stamp(now).into();
    }
}

/// Запустить таймер; предыдущий останавливается, идти может только один.
pub fn start(data: &mut Work, client: &Value, note: &str, now: NaiveDateTime, extra_tags: &[String]) {
    log::debug!(
        "core:system/billing/work::start({})",
        [crate::journal::arg_json("client", client), crate::journal::arg("note", &note), crate::journal::arg("extra_tags", &extra_tags)].join(", ")
    );
    stop(data, now); // идёт только один таймер
    data.entries.push(entry_for(client, note, now, None, extra_tags));
}

/// Часы задним числом: «1.5 что сделано #тег».
pub fn log(data: &mut Work, client: &Value, text: &str, now: NaiveDateTime) -> bool {
    log::debug!("core:system/billing/work::log({})", [crate::journal::arg_json("client", client), crate::journal::arg("text", &text)].join(", "));
    let (value, note) = parse_hours(text);
    let Some(value) = value else { return false };
    let begin = now - Duration::milliseconds((value * 3_600_000.0).round() as i64);
    data.entries.push(entry_for(client, &note, begin, Some(now), &[]));
    true
}

/// Сумма как в Python: у пустого набора это целый 0.
fn total(values: impl Iterator<Item = f64>) -> Value {
    let all: Vec<f64> = values.collect();
    if all.is_empty() {
        Value::from(0)
    } else {
        Value::from(all.iter().sum::<f64>())
    }
}

/// Итоги по клиенту: часы и сумма за текущий месяц, часы и сумма по ещё не выставленным в счёт записям, сумма неоплаченных счетов («waiting»).
pub fn totals(data: &Work, client: &Value, now: NaiveDateTime) -> Obj {
    log::trace!("core:system/billing/work::totals({})", [crate::journal::arg_json("client", client)].join(", "));
    let mine: Vec<&Value> = data.entries.iter().filter(|e| e["client"] == client["id"]).collect();
    let month_key = now.format("%Y-%m").to_string();
    let month: Vec<&&Value> = mine.iter().filter(|e| get_str(e, "start").chars().take(7).collect::<String>() == month_key).collect();
    let open: Vec<&&Value> = mine.iter().filter(|e| !crate::text::truthy(&e["invoice"])).collect();
    let rate = |e: &Value| e["rate"].as_f64().unwrap_or(0.0);
    let mut out = Obj::new();
    out.insert("month_hours".into(), total(month.iter().map(|e| hours(e, now))));
    out.insert("month_sum".into(), total(month.iter().map(|e| hours(e, now) * rate(e))));
    out.insert("open_hours".into(), total(open.iter().map(|e| hours(e, now))));
    out.insert("open_sum".into(), total(open.iter().map(|e| hours(e, now) * rate(e))));
    out.insert(
        "waiting".into(),
        total(data.invoices.iter().filter(|i| i["client"] == client["id"] && !crate::text::truthy(&i["paid"])).map(|i| i["sum"].as_f64().unwrap_or(0.0))),
    );
    out
}

/// Собирает все невыставленные часы в счёт (markdown-файл). None, если выставлять нечего.
pub fn invoice(data: &mut Work, client: &Value, now: NaiveDateTime, folder: &Path) -> Result<Option<Value>> {
    log::debug!("core:system/billing/work::invoice({})", [crate::journal::arg_json("client", client), crate::journal::arg("folder", &folder)].join(", "));
    invoice_with(data, client, now, folder, |name, text| {
        fs::create_dir_all(folder)?;
        fs::write(folder.join(name), text)?;
        Ok(())
    })
}
pub(crate) fn invoice_with(
    data: &mut Work,
    client: &Value,
    now: NaiveDateTime,
    folder: &Path,
    write: impl FnOnce(&str, &str) -> Result<()>,
) -> Result<Option<Value>> {
    let mut chosen: Vec<usize> = (0..data.entries.len())
        .filter(|&i| {
            let e = &data.entries[i];
            e["client"] == client["id"] && !get_str(e, "end").is_empty() && !crate::text::truthy(&e["invoice"])
        })
        .collect();
    if chosen.is_empty() {
        return Ok(None);
    }
    chosen.sort_by(|&a, &b| get_str(&data.entries[a], "start").cmp(get_str(&data.entries[b], "start")));
    let currency = get_str(client, "currency").to_string();
    let (mut total_hours, mut total_sum, mut lines) = (0.0, 0.0, Vec::new());
    for &i in &chosen {
        let e = &data.entries[i];
        let value = round2(hours(e, now));
        let rate = e["rate"].as_f64().unwrap_or(0.0);
        let cost = round2(value * rate);
        total_hours += value;
        total_sum += cost;
        let what = if get_str(e, "note").is_empty() { "работа".to_string() } else { get_str(e, "note").replace('|', "/") };
        let start: Vec<char> = get_str(e, "start").chars().collect();
        let day: String = start.iter().skip(8).take(2).collect();
        let month: String = start.iter().skip(5).take(2).collect();
        lines.push(format!("| {day}.{month} | {what} | {} | {} | {} |", fmt_g(value), money(rate, &currency), money(cost, &currency)));
    }

    let key = new_id();
    let name = format!("{}-{}-{}.md", now.format("%Y-%m-%d"), get_str(client, "tag"), &key[..4]);
    if name.contains('/') {
        return Err(crate::Problem::new("Недопустимое имя счёта"));
    }
    let path = folder.join(&name);
    let mut text = vec![
        format!("# Счёт от {} — {}", now.format("%d.%m.%Y"), get_str(client, "name")),
        String::new(),
        "| дата | работа | часы | ставка | сумма |".to_string(),
        "|---|---|---:|---:|---:|".to_string(),
    ];
    text.extend(lines);
    text.push(String::new());
    text.push(format!("**Итого: {} ч — {}**", fmt_g(round2(total_hours)), money(round2(total_sum), &currency)));
    text.push(String::new());
    write(&name, &text.join("\n"))?;
    for i in chosen {
        data.entries[i]["invoice"] = key.clone().into();
    }
    let bill = json!({"id": key, "client": client["id"], "date": now.date().format("%Y-%m-%d").to_string(), "hours": round2(total_hours),
                      "sum": round2(total_sum), "currency": currency, "paid": "", "file": path.to_string_lossy()});
    data.invoices.push(bill.clone());
    Ok(Some(bill))
}

/// Отменить счёт: он удаляется, а его записи снова становятся «не выставленными».
pub fn cancel_invoice(data: &mut Work, key: &str) {
    log::trace!("core:system/billing/work::cancel_invoice({})", [crate::journal::arg("key", &key)].join(", "));
    data.invoices.retain(|i| get_str(i, "id") != key);
    for e in data.entries.iter_mut() {
        if get_str(e, "invoice") == key {
            e["invoice"] = "".into();
        }
    }
}

/// Название клиента по ключу; «?», если не найден.
pub fn name_of(data: &Work, key: &str) -> String {
    log::trace!("core:system/billing/work::name_of({})", [crate::journal::arg("key", &key)].join(", "));
    data.clients.iter().find(|c| get_str(c, "id") == key).map(|c| get_str(c, "name").to_string()).unwrap_or_else(|| "?".into())
}
