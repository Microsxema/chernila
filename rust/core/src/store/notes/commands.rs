use crate::api::{text, text_or, unit};
use crate::store::{Obj, Store};
use crate::Result;
use serde_json::Value;

pub(crate) fn add_note(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/notes/commands::add_note");
    Ok(s.add_note(&text(a, "space")?, &text(a, "title")?, &text_or(a, "body", ""))?.into())
}

pub(crate) fn save_note(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/notes/commands::save_note");
    unit(s.save_note_checked(&text(a, "space")?, &text(a, "name")?, &text(a, "text")?, a.get("expected").and_then(Value::as_str)))
}

pub(crate) fn delete_note(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/notes/commands::delete_note");
    unit(s.delete_note(&text(a, "space")?, &text(a, "name")?))
}

pub(crate) fn note_image(s: &Store, a: &Obj) -> Result<Value> {
    Ok(s.note_image(&text(a, "space")?, &text(a, "data")?)?.into())
}

pub(crate) const REPLAYABLE: &[&str] = &["add_note"];
