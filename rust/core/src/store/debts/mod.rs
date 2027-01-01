mod model;
use model::Debt;
pub(crate) mod commands;
use super::*;

impl Store {
    // --- долги: кому я должен и кто должен мне, общие для всех пространств

    /// Долги (debts.json); у старых записей без тегов добавляется пустой список.
    pub fn debts(&self) -> Result<Vec<Value>> {
        let mut items = self.list(&Key::Debts)?;
        for item in items.iter_mut() {
            if item.get("tags").is_none() {
                set(item, "tags", json!([]));
            }
            let debt = <Debt as serde::Deserialize>::deserialize(&*item)?;
            set(item, "left", debt.left().into());
        }
        Ok(items)
    }

    /// Сохранить долги; вычисляемое поле «left» (остаток) в файл не пишется.
    fn save_debts(&self, writer: &dyn WriteSession, items: &[Value]) -> Result<()> {
        log::debug!("core:store/debts::save_debts({})", [crate::journal::arg("items", &items)].join(", "));
        self.write(writer, &Key::Debts, &Self::stored_debts(items))
    }

    pub(super) fn stored_debts(items: &[Value]) -> Vec<Value> {
        log::trace!("core:store/debts::stored_debts({})", [crate::journal::arg("items", &items)].join(", "));
        items
            .iter()
            .map(|d| match d {
                Value::Object(o) => Value::Object(o.iter().filter(|(k, _)| k.as_str() != "left").map(|(k, v)| (k.clone(), v.clone())).collect()),
                other => other.clone(),
            })
            .collect()
    }

    /// Добавить долг: с кем, сумма с валютой, направление, заметка, срок, теги.
    pub fn add_debt(&self, who: &str, amount: &str, direction: &str, note: &str, due: &str, tags: &Value) -> Result<String> {
        log::debug!(
            "core:store/debts::add_debt({})",
            [
                crate::journal::arg("who", &who),
                crate::journal::arg("amount", &amount),
                crate::journal::arg("direction", &direction),
                crate::journal::arg("note", &note),
                crate::journal::arg("due", &due),
                crate::journal::arg_json("tags", tags)
            ]
            .join(", ")
        );
        let writer = self.writer()?;
        let who = squash(who);
        if who.is_empty() {
            return Err(Problem::new("Укажите, с кем долг"));
        }
        let (value, cur) = money(amount, "₽")?;
        if !due.is_empty() && !is_iso_day(due) {
            return Err(Problem::new("Срок вернуть: дата вида 2027-01-31"));
        }
        let id = new_id();
        let item = json!({"id": id, "who": who, "amount": value, "currency": cur,
            "direction": if direction == "in" { "in" } else { "out" }, "note": note.trim(),
            "date": today(), "due": due, "tags": tags_value(norm_tags(tags)), "paid": []});
        let mut items = self.debts()?;
        items.push(item);
        self.save_debts(writer.as_ref(), &items)?;
        Ok(id)
    }

    /// Позиция долга в списке или ошибка «Долг не найден».
    fn debt_index(items: &[Value], debt: &str) -> Result<usize> {
        log::trace!("core:store/debts::debt_index({})", [crate::journal::arg("items", &items), crate::journal::arg("debt", &debt)].join(", "));
        items.iter().position(|d| id_of(d) == debt).ok_or_else(|| Problem::new("Долг не найден"))
    }

    /// Записать платёж по долгу (дата и сумма в «paid»); платёж больше остатка — ошибка.
    pub fn pay_debt(&self, debt: &str, amount: &str) -> Result<()> {
        log::debug!("core:store/debts::pay_debt({})", [crate::journal::arg("debt", &debt), crate::journal::arg("amount", &amount)].join(", "));
        self.pay_debt_with(debt, amount, "")
    }

    /// То же с примечанием к платежу (необязательным).
    pub fn pay_debt_with(&self, debt: &str, amount: &str, note: &str) -> Result<()> {
        log::debug!(
            "core:store/debts::pay_debt_with({})",
            [crate::journal::arg("debt", &debt), crate::journal::arg("amount", &amount), crate::journal::arg("note", &note)].join(", ")
        );
        self.change_debt(debt, amount, note, false)
    }

    /// Занял (или одолжил) ещё: сумма долга растёт, прибавка остаётся в истории.
    pub fn more_debt(&self, debt: &str, amount: &str) -> Result<()> {
        log::debug!("core:store/debts::more_debt({})", [crate::journal::arg("debt", &debt), crate::journal::arg("amount", &amount)].join(", "));
        self.more_debt_with(debt, amount, "")
    }

    /// То же с примечанием к прибавке (необязательным).
    pub fn more_debt_with(&self, debt: &str, amount: &str, note: &str) -> Result<()> {
        log::debug!(
            "core:store/debts::more_debt_with({})",
            [crate::journal::arg("debt", &debt), crate::journal::arg("amount", &amount), crate::journal::arg("note", &note)].join(", ")
        );
        self.change_debt(debt, amount, note, true)
    }
    fn change_debt(&self, debt: &str, amount: &str, note: &str, increase: bool) -> Result<()> {
        log::trace!(
            "core:store/debts::change_debt({})",
            [
                crate::journal::arg("debt", &debt),
                crate::journal::arg("amount", &amount),
                crate::journal::arg("note", &note),
                crate::journal::arg("increase", &increase)
            ]
            .join(", ")
        );
        let writer = self.writer()?;
        let mut items = self.list(&Key::Debts)?;
        let at = Self::debt_index(&items, debt)?;
        let mut record: Debt = serde_json::from_value(items[at].take())?;
        record.change(amount, note, increase)?;
        items[at] = serde_json::to_value(record)?;
        self.save_debts(writer.as_ref(), &items)
    }

    /// Изменить долг: с кем, сумма (не меньше уже возвращённого), заметка, срок, теги.
    pub fn edit_debt(&self, debt: &str, fields: &Obj) -> Result<()> {
        log::debug!("core:store/debts::edit_debt({})", [crate::journal::arg("debt", &debt)].join(", "));
        let writer = self.writer()?;
        let mut items = self.debts()?;
        let at = Self::debt_index(&items, debt)?;
        let item = &mut items[at];
        if let Some(who) = given(fields, "who") {
            let who = squash(&pystr(who));
            if who.is_empty() {
                return Err(Problem::new("Укажите, с кем долг"));
            }
            set(item, "who", who.into());
        }
        if let Some(amount) = given(fields, "amount").filter(|a| a.as_str() != Some("")) {
            let (value, cur) = money(&pystr(amount), &text_of(item, "currency"))?;
            let returned = item["amount"].as_f64().unwrap_or(0.0) - item["left"].as_f64().unwrap_or(0.0);
            if value + 0.005 < returned {
                return Err(Problem::new("Сумма меньше уже возвращённого"));
            }
            set(item, "amount", value.into());
            set(item, "currency", cur.into());
        }
        if let Some(note) = given(fields, "note") {
            set(item, "note", pystr(note).trim().into());
        }
        if let Some(due) = given(fields, "due") {
            if truthy(due) && !is_iso_day(&pystr(due)) {
                return Err(Problem::new("Срок вернуть: дата вида 2027-01-31"));
            }
            set(item, "due", due.clone());
        }
        if let Some(direction) = given(fields, "direction") {
            set(item, "direction", if pystr(direction) == "in" { "in" } else { "out" }.into());
        }
        if let Some(tags) = given(fields, "tags") {
            set(item, "tags", tags_value(norm_tags(tags)));
        }
        self.save_debts(writer.as_ref(), &items)
    }

    /// Удалить долг.
    pub fn delete_debt(&self, debt: &str) -> Result<()> {
        log::debug!("core:store/debts::delete_debt({})", [crate::journal::arg("debt", &debt)].join(", "));
        let writer = self.writer()?;
        let items: Vec<Value> = self.debts()?.into_iter().filter(|d| id_of(d) != debt).collect();
        self.save_debts(writer.as_ref(), &items)
    }
}
