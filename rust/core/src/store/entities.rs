use super::*;
use crate::entity::{EntityKind, EntityRef};

impl Store {
    /// Удалённая цель не уничтожает ссылку. Клиент получает null.
    pub fn resolve(&self, target: &EntityRef) -> Result<Option<Value>> {
        use EntityKind::*;
        target.validate()?;
        let space = target.space.as_ref().map(|s| s.as_str()).unwrap_or_default();
        let mut field = "id";
        let rows = match target.kind {
            Space => self.spaces()?,
            Task => self.tasks(space)?,
            Column => self.columns(space)?,
            Note => {
                field = "name";
                self.notes(space)?
            }
            Sticker => self.stickers(space)?,
            Zone => self.zones(space)?,
            Pin => self.pins(space)?,
            Wish => self.wishes()?,
            Debt => self.debts()?,
            View => self.views()?,
            Project => self.list(&Key::Projects)?,
            Server => {
                field = "server";
                self.list(&Key::Servers)?
            }
            Tunnel => self.list(&Key::Tunnels)?,
            Client | Entry | Invoice => {
                let key = match target.kind {
                    Client => "clients",
                    Entry => "entries",
                    _ => "invoices",
                };
                let mut work = self.map(&Key::Work)?;
                serde_json::from_value(work.remove(key).unwrap_or(json!([])))?
            }
        };
        Ok(rows.into_iter().find(|row| {
            // Проект ищется по постоянному номеру; путь годится только для записей, у которых номера ещё нет.
            (row[field] == target.id.as_str() || target.kind == Project && row.get("id").is_none() && row["path"] == target.id.as_str())
                && match target.kind {
                    Server | Tunnel => row["workspace"].as_str().unwrap_or_default() == space,
                    Project if target.space.is_some() => row["space"] == space,
                    _ => true,
                }
        }))
    }
}

pub(crate) fn resolve(s: &Store, a: &Obj) -> Result<Value> {
    let target = serde_json::from_value(crate::api::need(a, "target")?.clone())?;
    Ok(s.resolve(&target)?.unwrap_or(Value::Null))
}
