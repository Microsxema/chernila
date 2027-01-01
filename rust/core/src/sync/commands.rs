use super::Sync;
use crate::api::{text, text_or};
use crate::store::Obj;
use crate::Result;
use serde_json::Value;
pub(crate) fn push(sync: &Sync, _: &Obj) -> Result<Value> {
    log::debug!("core:sync/commands::push");
    Ok(sync.push()?.into())
}

pub(crate) fn pull(sync: &Sync, _: &Obj) -> Result<Value> {
    log::debug!("core:sync/commands::pull");
    Ok(sync.pull()?.into())
}

pub(crate) fn status(sync: &Sync, _: &Obj) -> Result<Value> {
    sync.status()
}

pub(crate) fn set_author(sync: &Sync, a: &Obj) -> Result<Value> {
    log::debug!("core:sync/commands::set_author");
    sync.set_author(&text_or(a, "name", ""), &text_or(a, "email", ""))?;
    Ok(Value::Null)
}

pub(crate) fn set_remote(sync: &Sync, a: &Obj) -> Result<Value> {
    log::debug!("core:sync/commands::set_remote");
    sync.set_remote(&text(a, "url")?)?;
    Ok(Value::Null)
}
