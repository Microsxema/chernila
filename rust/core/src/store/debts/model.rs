use super::*;
use crate::entity::EntityId;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) struct Payment {
    pub amount: f64,
    #[serde(default)]
    date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    #[serde(flatten)]
    extra: Obj,
}
impl Payment {
    pub fn new(amount: f64, note: &str) -> Self {
        log::trace!("core:store/debts/model::new({})", [crate::journal::arg("amount", &amount), crate::journal::arg("note", &note)].join(", "));
        Self { amount, date: today(), note: note.trim().chars().take(200).collect(), extra: Obj::new() }
    }
}
#[derive(Serialize, Deserialize)]
pub(super) struct Debt {
    pub id: EntityId,
    pub amount: f64,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub paid: Vec<Payment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Payment>,
    #[serde(flatten)]
    extra: Obj,
}
impl Debt {
    pub fn left(&self) -> f64 {
        round2(self.amount - self.paid.iter().map(|p| p.amount).sum::<f64>())
    }
    pub fn change(&mut self, amount: &str, note: &str, increase: bool) -> Result<()> {
        log::trace!(
            "core:store/debts/model::change({})",
            [crate::journal::arg("amount", &amount), crate::journal::arg("note", &note), crate::journal::arg("increase", &increase)].join(", ")
        );
        let (value, _) = money(amount, &self.currency)?;
        if !value.is_finite() || !(self.amount + value).is_finite() {
            return Err(Problem::new("Недопустимая сумма"));
        }
        let payment = Payment::new(value, note);
        if increase {
            self.amount = round2(self.amount + value);
            self.more.push(payment);
        } else {
            let left = self.left();
            if value > left + 0.005 {
                return Err(Problem::new(format!("Остаток меньше: {} {}", fmt_g(left), self.currency)));
            }
            self.paid.push(payment)
        }
        Ok(())
    }
}
