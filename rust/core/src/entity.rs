//! Ссылки совместимы с существующими строковыми ключами, включая короткие номера счетов.
use crate::{Problem, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct EntityId(String);

impl TryFrom<String> for EntityId {
    type Error = String;
    fn try_from(value: String) -> std::result::Result<Self, String> {
        log::trace!("core:entity::try_from({})", [crate::journal::arg("value", &value)].join(", "));
        if value.trim().is_empty() || value.chars().any(char::is_control) || matches!(value.as_str(), "." | "..") {
            return Err("Недопустимый идентификатор".into());
        }
        Ok(Self(value))
    }
}
impl EntityId {
    pub fn generate() -> Self {
        Self(crate::store::new_id())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Space,
    Task,
    Column,
    Note,
    Sticker,
    Zone,
    Pin,
    Wish,
    Debt,
    View,
    Project,
    Server,
    Tunnel,
    Client,
    Entry,
    Invoice,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityRef {
    pub kind: EntityKind,
    pub id: EntityId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<EntityId>,
}
impl EntityRef {
    pub fn validate(&self) -> Result<()> {
        use EntityKind::*;
        let local = matches!(self.kind, Task | Column | Note | Sticker | Zone | Pin);
        if local && self.space.is_none() || self.space.is_some() && !local && !matches!(self.kind, Server | Tunnel | Project) {
            return Err(Problem::new("Проверьте пространство ссылки"));
        }
        Ok(())
    }
}
