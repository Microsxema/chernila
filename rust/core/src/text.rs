//! Разбор текста: дела, суммы, теги. Без обращения к файлам.

use crate::{Problem, Result};
use chrono::{Datelike, Duration, NaiveDateTime};
use fancy_regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

macro_rules! re {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).unwrap());
    };
}

// Слова «сегодня», «завтра», «послезавтра» в тексте задачи.
re!(WORD, r"(?i)(?<!\S)(сегодня|завтра|послезавтра)(?!\S)");
re!(DATE, r"(?<!\S)(\d{1,2})\.(\d{1,2})(?!\S)");
re!(CLOCK, r"(?<!\S)(\d{1,2}):(\d{2})(?!\S)");
re!(MONEY, r"\A\s*(\d[\d\s]*(?:[.,]\d{1,2})?)\s*([^\d\s]*)\s*\z");
re!(INLINE_TAG, r"(?<!\S)#[\w-]+");
re!(INLINE_TAG_FOUND, r"(?<!\S)#([\w-]+)");
re!(ONE_WORD, r"\A[\w-]+\z");
re!(SLUG_BAD, r"[^\w-]+");
re!(ISO_DAY, r"\A\d{4}-\d{2}-\d{2}\z");

/// Разобранная строка дела.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub title: String,
    pub tags: Vec<String>,
    pub due: String,
}

/// Строка в одно слово-разделитель: «a  b » -> «a b».
pub fn squash(text: &str) -> String {
    log::trace!("core:text::squash({})", [crate::journal::arg("text", &text)].join(", "));
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// «встреча завтра 15:00 #проект» -> название, теги, срок.
pub fn parse_task(text: &str, now: NaiveDateTime) -> Parsed {
    log::trace!("core:text::parse_task({})", [crate::journal::arg("text", &text)].join(", "));
    let (mut text, tags) = split_tags(text);
    let mut day: Option<NaiveDateTime> = None;
    let word = WORD.captures(&text).ok().flatten().map(|c| {
        let all = c.get(0).unwrap();
        (all.start(), all.end(), c[1].to_lowercase())
    });
    if let Some((start, end, name)) = &word {
        let shift = ["сегодня", "завтра", "послезавтра"].iter().position(|w| w == name).unwrap_or(0);
        day = Some(now + Duration::days(shift as i64));
        text.replace_range(*start..*end, "");
    }
    if word.is_none() {
        let date = DATE.captures(&text).ok().flatten().map(|c| {
            let all = c.get(0).unwrap();
            (all.start(), all.end(), c[1].parse::<u32>().unwrap_or(0), c[2].parse::<u32>().unwrap_or(0))
        });
        if let Some((start, end, d, m)) = date {
            // «45.99» — не дата, остаётся в названии
            let found = chrono::NaiveDate::from_ymd_opt(now.year(), m, d).map(|x| x.and_time(now.time()));
            let found = found.and_then(|dt| if dt < now - Duration::days(180) { dt.with_year(dt.year() + 1) } else { Some(dt) });
            if let Some(dt) = found {
                day = Some(dt);
                text.replace_range(start..end, "");
            }
        }
    }
    let mut due = day.map(|d| d.date().format("%Y-%m-%d").to_string()).unwrap_or_default();
    let clock = CLOCK.captures(&text).ok().flatten().map(|c| {
        let all = c.get(0).unwrap();
        (all.start(), all.end(), c[1].parse::<u32>().unwrap_or(99), c[2].parse::<u32>().unwrap_or(99), c[2].to_string())
    });
    if let Some((start, end, h, m, minutes)) = clock {
        if h < 24 && m < 60 {
            due = format!("{}T{:02}:{}", day.unwrap_or(now).date().format("%Y-%m-%d"), h, minutes);
            text.replace_range(start..end, "");
        }
    }
    Parsed { title: squash(&text), tags, due }
}

/// Знак валюты по написанию; None — написание неизвестно.
pub fn currency_symbol(key: &str) -> Option<&'static str> {
    log::trace!("core:text::currency_symbol({})", [crate::journal::arg("key", &key)].join(", "));
    Some(match key {
        "" | "₽" | "р" | "руб" | "руб." | "rub" => "₽",
        "$" | "usd" => "$",
        "€" | "eur" => "€",
        _ => return None,
    })
}

/// Как Python `round(x, 2)`: по точному двоичному значению.
pub fn round2(x: f64) -> f64 {
    log::trace!("core:text::round2({})", [crate::journal::arg("x", &x)].join(", "));
    format!("{x:.2}").parse().unwrap_or(x)
}

/// «5000», «1 500 ₽», «30$», «12,5 €» -> (число, знак валюты).
pub fn money(text: &str, default: &str) -> Result<(f64, String)> {
    log::trace!("core:text::money({})", [crate::journal::arg("text", &text), crate::journal::arg("default", &default)].join(", "));
    let bad = || Problem::new("Сумма: число и валюта, например «5000 ₽» или «30 $»");
    let caps = MONEY.captures(text).ok().flatten().ok_or_else(bad)?;
    let written = caps[2].to_lowercase();
    let symbol = currency_symbol(&written).ok_or_else(bad)?;
    let digits: String = caps[1].chars().filter(|c| !c.is_whitespace()).collect::<String>().replace(',', ".");
    let value = round2(digits.parse::<f64>().map_err(|_| bad())?);
    if value <= 0.0 {
        return Err(Problem::new("Сумма должна быть больше нуля"));
    }
    Ok((value, if caps[2].is_empty() { default.to_string() } else { symbol.to_string() }))
}

/// Как Python `str(x)` для значений JSON.
pub fn pystr(v: &Value) -> String {
    log::trace!("core:text::pystr({})", [crate::journal::arg_json("v", v)].join(", "));
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        other => other.to_string(),
    }
}

/// Как Python `bool(x)`.
pub fn truthy(v: &Value) -> bool {
    log::trace!("core:text::truthy({})", [crate::journal::arg_json("v", v)].join(", "));
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Как Python `int(x)` для числа или строки с числом.
pub fn to_int(v: &Value) -> Result<i64> {
    log::trace!("core:text::to_int({})", [crate::journal::arg_json("v", v)].join(", "));
    let bad = || Problem::new("Нужно целое число");
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).ok_or_else(bad),
        Value::String(s) => s.trim().parse::<i64>().map_err(|_| bad()),
        Value::Bool(b) => Ok(*b as i64),
        _ => Err(bad()),
    }
}

/// Как Python `format(x, "g")`.
pub fn fmt_g(x: f64) -> String {
    log::trace!("core:text::fmt_g({})", [crate::journal::arg("x", &x)].join(", "));
    if x == 0.0 {
        return "0".into();
    }
    let sci = format!("{x:.5e}");
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() };
    if !(-4..6).contains(&exp) {
        return format!("{}e{}{:02}", trim(mantissa), if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    trim(&format!("{:.*}", (5 - exp) as usize, x))
}

/// «#проект, клиент» или список -> ["проект", "клиент"]: без решётки, в нижнем регистре, без повторов.
pub fn norm_tags(value: &Value) -> Vec<String> {
    log::trace!("core:text::norm_tags({})", [crate::journal::arg_json("value", value)].join(", "));
    let items: Vec<String> = match value {
        Value::String(s) => s.split(|c: char| c.is_whitespace() || c == ',').map(String::from).collect(),
        Value::Array(a) => a.iter().map(pystr).collect(),
        _ => Vec::new(),
    };
    let mut found: Vec<String> = Vec::new();
    for tag in items {
        let tag = tag.trim().trim_start_matches('#').to_lowercase();
        if ONE_WORD.is_match(&tag).unwrap_or(false) && !found.contains(&tag) {
            found.push(tag);
        }
    }
    found.truncate(12);
    found
}

/// Теги как массив JSON.
pub fn tags_value(tags: Vec<String>) -> Value {
    log::trace!("core:text::tags_value({})", [crate::journal::arg("tags", &tags)].join(", "));
    Value::Array(tags.into_iter().map(Value::String).collect())
}

/// Текст без #тегов и сами теги.
pub fn split_tags(text: &str) -> (String, Vec<String>) {
    let bare = INLINE_TAG.replace_all(text, "");
    let found: Vec<Value> = INLINE_TAG_FOUND.captures_iter(text).filter_map(|c| c.ok()).map(|c| Value::String(c[1].to_string())).collect();
    (squash(&bare), norm_tags(&Value::Array(found)))
}

/// Два тега для переименования: каждый — одно слово.
pub fn tag_pair(old: &str, new: &str) -> Result<(String, String)> {
    log::trace!("core:text::tag_pair({})", [crate::journal::arg("old", &old), crate::journal::arg("new", &new)].join(", "));
    let (old, new) = (norm_tags(&Value::from(old)), norm_tags(&Value::from(new)));
    if old.len() != 1 || new.len() != 1 {
        return Err(Problem::new("Тег — одно слово: буквы, цифры, дефис"));
    }
    Ok((old[0].clone(), new[0].clone()))
}

/// Заменяет тег в поле tags у записей, где он есть; сливает с уже стоящим. Возвращает, сколько записей изменено.
pub fn swap_tag(items: &mut [Value], old: &str, new: &str) -> usize {
    log::trace!("core:text::swap_tag({})", [crate::journal::arg("old", &old), crate::journal::arg("new", &new)].join(", "));
    let mut changed = 0;
    for item in items.iter_mut() {
        let Some(tags) = item.get("tags").and_then(Value::as_array) else { continue };
        if !tags.iter().any(|t| t.as_str() == Some(old)) {
            continue;
        }
        let mut result: Vec<Value> = Vec::new();
        for t in tags {
            let t = if t.as_str() == Some(old) { Value::from(new) } else { t.clone() };
            if !result.contains(&t) {
                result.push(t);
            }
        }
        item["tags"] = Value::Array(result);
        changed += 1;
    }
    changed
}

/// Цена желания: неотрицательное число, копейки и центы допустимы; целое хранится целым.
pub fn price(value: &Value) -> Result<Value> {
    log::trace!("core:text::price({})", [crate::journal::arg_json("value", value)].join(", "));
    let bad = || Problem::new("Цена — число");
    let raw = match value {
        Value::Null => 0.0,
        Value::Bool(b) => *b as i64 as f64,
        Value::Number(n) => n.as_f64().ok_or_else(bad)?,
        Value::String(s) if s.is_empty() => 0.0,
        Value::String(s) => s.trim().parse::<f64>().map_err(|_| bad())?,
        _ => return Err(bad()),
    };
    if !raw.is_finite() {
        return Err(bad());
    }
    let number = round2(raw.max(0.0));
    Ok(if number == number.trunc() { Value::from(number as i64) } else { Value::from(number) })
}

/// Знак валюты для записи желания.
pub fn currency(value: &Value) -> Result<String> {
    log::trace!("core:text::currency({})", [crate::journal::arg_json("value", value)].join(", "));
    let key = if truthy(value) { pystr(value).to_lowercase() } else { "₽".to_string() };
    currency_symbol(&key).map(String::from).ok_or_else(|| Problem::new("Валюта: ₽, $ или €"))
}

/// Имя файла из названия: буквы, цифры, дефисы; не длиннее 120 байт.
pub fn slug(title: &str) -> Option<String> {
    log::trace!("core:text::slug({})", [crate::journal::arg("title", &title)].join(", "));
    let replaced = SLUG_BAD.replace_all(&title.to_lowercase(), "-").into_owned();
    let trimmed = replaced.trim_matches(|c| c == '-' || c == '_');
    let mut end = trimmed.len().min(120);
    while !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    let cut = &trimmed[..end];
    (!cut.is_empty()).then(|| cut.to_string())
}

/// Дата вида ГГГГ-ММ-ДД.
pub fn is_iso_day(text: &str) -> bool {
    log::trace!("core:text::is_iso_day({})", [crate::journal::arg("text", &text)].join(", "));
    ISO_DAY.is_match(text).unwrap_or(false)
}

/// Одно слово из букв, цифр, «_» и «-».
pub fn is_one_word(text: &str) -> bool {
    log::trace!("core:text::is_one_word({})", [crate::journal::arg("text", &text)].join(", "));
    ONE_WORD.is_match(text).unwrap_or(false)
}

/// Регулярка для тега в тексте: «#тег» не внутри слова и не часть более длинного тега.
pub fn inline_tag(old: &str) -> Regex {
    log::trace!("core:text::inline_tag({})", [crate::journal::arg("old", &old)].join(", "));
    Regex::new(&format!(r"(?i)(?<!\S)#{}(?![\w-])", fancy_regex::escape(old))).unwrap()
}

/// Заменяет тег в списке строк; сливает с уже стоящим. Истина, если список изменился.
pub fn swap_in(tags: &mut Vec<String>, old: &str, new: &str) -> bool {
    log::trace!("core:text::swap_in({})", [crate::journal::arg("old", &old), crate::journal::arg("new", &new)].join(", "));
    if !tags.iter().any(|t| t == old) {
        return false;
    }
    let mut result: Vec<String> = Vec::new();
    for t in tags.iter() {
        let t = if t == old { new.to_string() } else { t.clone() };
        if !result.contains(&t) {
            result.push(t);
        }
    }
    *tags = result;
    true
}
