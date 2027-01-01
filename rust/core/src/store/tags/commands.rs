use crate::api::text;
use crate::store::{Obj, Store};
use crate::Result;
use serde_json::Value;

pub(crate) fn tag_rename(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/tags/commands::tag_rename");
    Ok(s.tag_rename(&text(a, "old")?, &text(a, "new")?)?.into())
}
