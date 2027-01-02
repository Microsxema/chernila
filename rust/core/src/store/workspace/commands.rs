use crate::api::{text, unit};
use crate::store::{Obj, Store};
use crate::Result;
use serde_json::Value;

pub(crate) fn add_space(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/workspace/commands::add_space");
    s.add_space(&text(a, "name")?)
}

pub(crate) fn rename_space(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/workspace/commands::rename_space");
    unit(s.rename_space(&text(a, "space")?, &text(a, "name")?))
}

pub(crate) fn color_space(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/workspace/commands::color_space");
    unit(s.color_space(&text(a, "space")?, &text(a, "color")?))
}

pub(crate) fn space_tags(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/workspace/commands::space_tags");
    unit(s.set_space_tags(&text(a, "space")?, a.get("tags").unwrap_or(&Value::Null)))
}

pub(crate) const REPLAYABLE: &[&str] = &["add_space"];
