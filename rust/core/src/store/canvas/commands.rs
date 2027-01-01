use crate::api::{list, opt, text, text_or, unit, without};
use crate::store::{Obj, Store};
use crate::text::pystr;
use crate::Result;
use serde_json::Value;

pub(crate) fn place(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::place");
    let area = list(opt(a, "box"));

    unit(s.place(&text(a, "space")?, &text(a, "card")?, area.as_deref()))
}

pub(crate) fn arrange(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::arrange");
    unit(s.arrange(&text(a, "space")?))
}

pub(crate) fn add_sticker(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::add_sticker");
    let image = opt(a, "image").map(pystr);
    Ok(s.add_sticker(&text(a, "space")?, &text_or(a, "text", ""), image.as_deref())?.into())
}

pub(crate) fn update_sticker(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::update_sticker");
    let (text_arg, color) = (opt(a, "text").map(pystr), opt(a, "color").map(crate::text::to_int).transpose()?);

    unit(s.update_sticker(&text(a, "space")?, &text(a, "sticker")?, text_arg.as_deref(), color))
}

pub(crate) fn delete_sticker(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::delete_sticker");
    unit(s.delete_sticker(&text(a, "space")?, &text(a, "sticker")?))
}

pub(crate) fn add_zone(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::add_zone");
    let area = list(opt(a, "box"));

    unit(s.add_zone(&text(a, "space")?, &text(a, "title")?, area.as_deref()))
}

pub(crate) fn update_zone(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::update_zone");
    unit(s.update_zone(&text(a, "space")?, &text(a, "zone")?, &without(a, &["space", "zone"])))
}

pub(crate) fn delete_zone(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::delete_zone");
    unit(s.delete_zone(&text(a, "space")?, &text(a, "zone")?))
}

pub(crate) fn add_pin(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::add_pin");
    unit(s.add_pin(&text(a, "space")?, &text(a, "kind")?, &text_or(a, "ref", ""), &text_or(a, "title", "")))
}

pub(crate) fn remove_pin(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/canvas/commands::remove_pin");
    unit(s.remove_pin(&text(a, "space")?, &text(a, "pin")?))
}

pub(crate) const REPLAYABLE: &[&str] = &["add_sticker", "add_pin", "add_zone"];
