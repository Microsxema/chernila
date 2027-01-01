use crate::api::{opt, text, text_or, unit, without};
use crate::store::{Obj, Store};
use crate::text::pystr;
use crate::Result;
use serde_json::{json, Value};

pub(crate) fn add_wish(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/wishlist/commands::add_wish");
    let image = opt(a, "image").map(pystr);

    s.add_wish(
        &text_or(a, "title", ""),
        &text_or(a, "kind", "thing"),
        a.get("price").unwrap_or(&json!(0)),
        image.as_deref(),
        a.get("currency").unwrap_or(&json!("₽")),
        a.get("tags").unwrap_or(&json!("")),
    )
}

pub(crate) fn update_wish(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/wishlist/commands::update_wish");
    let image = opt(a, "image").map(pystr);

    unit(s.update_wish(&text(a, "wish")?, image.as_deref(), &without(a, &["wish", "image"])))
}

pub(crate) fn delete_wish(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/wishlist/commands::delete_wish");
    unit(s.delete_wish(&text(a, "wish")?))
}

pub(crate) const REPLAYABLE: &[&str] = &["add_wish"];
