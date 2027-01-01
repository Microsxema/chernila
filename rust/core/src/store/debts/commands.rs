use crate::api::{text, text_or, unit, without};
use crate::store::{Obj, Store};
use crate::Result;
use serde_json::{json, Value};

pub(crate) fn debts(s: &Store, _: &Obj) -> Result<Value> {
    Ok(Value::Array(s.debts()?))
}

pub(crate) fn add_debt(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/debts/commands::add_debt");
    Ok(s.add_debt(
        &text_or(a, "who", ""),
        &text_or(a, "amount", ""),
        &text_or(a, "direction", "out"),
        &text_or(a, "note", ""),
        &text_or(a, "due", ""),
        a.get("tags").unwrap_or(&json!("")),
    )?
    .into())
}

pub(crate) fn pay_debt(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/debts/commands::pay_debt");
    unit(s.pay_debt_with(&text(a, "debt")?, &text_or(a, "amount", ""), &text_or(a, "note", "")))
}

pub(crate) fn more_debt(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/debts/commands::more_debt");
    unit(s.more_debt_with(&text(a, "debt")?, &text_or(a, "amount", ""), &text_or(a, "note", "")))
}

pub(crate) fn edit_debt(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/debts/commands::edit_debt");
    unit(s.edit_debt(&text(a, "debt")?, &without(a, &["debt"])))
}

pub(crate) fn delete_debt(s: &Store, a: &Obj) -> Result<Value> {
    log::debug!("core:store/debts/commands::delete_debt");
    unit(s.delete_debt(&text(a, "debt")?))
}

pub(crate) const REPLAYABLE: &[&str] = &["add_debt", "pay_debt", "more_debt"];
