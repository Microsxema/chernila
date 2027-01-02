use crate::api::{text, unit};
use crate::store::{Obj, Store};
use crate::Result;
use serde_json::Value;

pub(crate) fn tag_rename(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/tags/commands::tag_rename");
    Ok(s.tag_rename(&text(a, "old")?, &text(a, "new")?)?.into())
}

pub(crate) fn tags(s: &Store, _a: &Obj) -> Result<Value> {
    log::debug!("core:store/tags/commands::tags");
    Ok(Value::Array(s.tag_registry()?))
}

pub(crate) fn tag_save(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/tags/commands::tag_save");
    s.tag_save(&text(a, "name")?, &text(a, "description").unwrap_or_default())
}

pub(crate) fn tag_delete(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/tags/commands::tag_delete");
    unit(s.tag_delete(&text(a, "name")?))
}
