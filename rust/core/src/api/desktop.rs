//! Адаптеры чтения состояния, Git, настроек и журнала.
use super::*;

pub(super) fn state(api: &Api, a: &Obj) -> Result<Value> {
    let spaces = api.store.spaces()?;
    let wanted = a.get("space").and_then(Value::as_str).unwrap_or("");
    let space = if spaces.iter().any(|x| x["id"] == wanted) {
        wanted.to_string()
    } else {
        spaces.first().and_then(|s| s["id"].as_str()).ok_or_else(|| Problem::new("Нет доступных пространств"))?.to_string()
    };
    let _ = std::fs::write(runtime("space"), &space); // сюда лягут снимки по Super+Print
    api.store.state(&space)
}

pub(super) fn calendar(api: &Api, _: &Obj) -> Result<Value> {
    api.store.calendar()
}

pub(super) fn log(_: &Api, a: &Obj) -> Result<Value> {
    log::debug!("core:api/desktop::log");
    journal::write(&text_or(a, "level", "info"), "ui", &text_or(a, "text", ""));
    Ok(Value::Null)
}

pub(super) fn log_read(_: &Api, a: &Obj) -> Result<Value> {
    log::trace!("core:api/desktop::log_read");
    Ok(journal::read(a.get("lines").and_then(Value::as_i64).unwrap_or(300), &text_or(a, "level", "debug"), &text_or(a, "query", "")))
}

pub(super) fn log_clear(_: &Api, _: &Obj) -> Result<Value> {
    log::debug!("core:api/desktop::log_clear");
    journal::clear();
    Ok(Value::Null)
}

pub(super) fn settings(_: &Api, _: &Obj) -> Result<Value> {
    let mut all = config::settings();
    all.insert("colors".into(), json!(COLORS));
    all.insert("zooms".into(), json!(ZOOMS));
    Ok(Value::Object(all))
}

pub(super) fn set_setting(_: &Api, a: &Obj) -> Result<Value> {
    log::debug!("core:api/desktop::set_setting");
    let key = text_or(a, "key", "");
    let value = a.get("value").cloned().unwrap_or(Value::Null);
    if !["notify", "zoom", "stream", "debug"].contains(&key.as_str()) {
        return Err(Problem::new("Неизвестная настройка"));
    }
    config::save_setting(&key, &value)?;
    if key == "debug" {
        journal::set_debug(truthy(&value));
    } else {
        log::info!("setting {key} = {}", pystr(&value));
    }
    Ok(Value::Null)
}
