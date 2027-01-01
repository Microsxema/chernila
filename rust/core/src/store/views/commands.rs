use crate::api::{text, text_or, unit};
use crate::store::{Obj, Store};
use crate::Result;
use serde_json::Value;

pub(crate) fn views(s: &Store, _: &Obj) -> Result<Value> {
    Ok(Value::Array(s.views()?))
}

pub(crate) fn save_view(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/views/commands::save_view");
    s.save_view(&text(a, "name")?, &text_or(a, "q", ""))
}

pub(crate) fn delete_view(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/views/commands::delete_view");
    unit(s.delete_view(&text(a, "view")?))
}

pub(crate) fn query(s: &Store, a: &Obj) -> Result<Value> {
    Ok(Value::Array(s.query(&text_or(a, "q", ""))?))
}
