//! Порт хранилища. Ключи описывают данные, а не размещение на диске.
//! JSON и Markdown — текущий переносимый формат документов.
use crate::Result;
use std::time::SystemTime;

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum Key {
    Schema,
    Projects,
    Servers,
    Tunnels,
    Work,
    Invoice(String),
    Operation(uuid::Uuid),
    Spaces,
    Views,
    Tags,
    Wishes,
    Debts,
    Tasks(String),
    Columns(String),
    Pins(String),
    Canvas(String),
    Stickers(String),
    Zones(String),
    Note { space: String, name: String },
    Image { space: Option<String>, name: String },
}

pub trait Repository: Send + Sync {
    fn describe(&self, key: &Key) -> String {
        format!("{key:?}")
    }
    /// None означает отсутствие. Ошибка чтения не равна отсутствию.
    fn get(&self, key: &Key) -> Result<Option<Vec<u8>>>;
    fn notes(&self, space: &str) -> Result<Vec<(String, SystemTime)>>;
    /// До освобождения сессии никто другой не должен менять прочитанные документы.
    /// При оптимистической реализации конфликт должен завершать запись ошибкой.
    fn writer(&self) -> Result<Box<dyn WriteSession + '_>>;
}

pub trait WriteSession {
    fn put(&self, key: &Key, bytes: &[u8]) -> Result<()>;
    fn delete(&self, key: &Key) -> Result<()>;
    /// Вся группа документов должна быть восстановима при сбое.
    fn commit(&self, changes: Vec<(Key, String)>) -> Result<()>;
}

pub(crate) mod transaction;

pub fn operation_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Schema {
    version: u32,
}
pub const VERSION: u32 = 4;
pub fn check_version(repo: &dyn Repository) -> Result<bool> {
    let Some(bytes) = repo.get(&Key::Schema)? else { return Ok(false) };
    let schema: Schema = serde_json::from_slice(&bytes)?;
    if schema.version < VERSION {
        return Err(crate::Problem::new(format!("Данные версии {} устарели: откройте папку данных заново (старые данные будут удалены)", schema.version)));
    }
    if schema.version != VERSION {
        return Err(crate::Problem::new(format!("Неподдерживаемая версия данных {}", schema.version)));
    }
    Ok(true)
}
pub(crate) fn writer(repo: &dyn Repository) -> Result<Box<dyn WriteSession + '_>> {
    let writer = repo.writer()?;
    // Пустая папка сразу получает актуальный манифест; прежние данные переносит миграция при открытии.
    if !check_version(repo)? {
        writer.put(&Key::Schema, &serde_json::to_vec(&Schema { version: VERSION })?)?;
    }
    Ok(writer)
}
