use crate::api::{list, text, unit, without};
use crate::store::{Obj, Store};
use crate::Result;
use serde_json::Value;

pub(crate) fn add_task(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/board/commands::add_task");
    s.add_task_with(&text(a, "space")?, &text(a, "text")?, None, a)
}

pub(crate) fn update_task(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/board/commands::update_task");
    unit(s.update_task(&text(a, "space")?, &text(a, "task")?, &without(a, &["space", "task"])))
}

pub(crate) fn delete_task(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/board/commands::delete_task");
    unit(s.delete_task(&text(a, "space")?, &text(a, "task")?))
}

pub(crate) fn set_columns(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/board/commands::set_columns");
    unit(s.set_columns_checked(&text(a, "space")?, &list(a.get("columns")).unwrap_or_default(), a.get("expected")))
}

pub(crate) const REPLAYABLE: &[&str] = &["add_task"];
