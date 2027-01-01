//! Доменная логика, хранилище и интеграции рабочего стола без GTK.
pub mod api;
pub mod config;
pub mod entity;
pub use storage::files;
pub use storage::migrate;
pub mod journal;
pub mod proc;
pub mod reminders;
pub mod repository;
mod storage;
pub mod store;
pub mod sync;
pub mod system;
// Обратная совместимость для инструментов и клиентов ядра.
pub use system::{controls, disk, health, launchers, processes, projects, servers, signals, tunnels, work};
pub mod text;

use std::fmt;

/// Ошибка, текст которой показывается человеку.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem(pub String);

impl Problem {
    /// Ошибка с понятным пользователю текстом.
    pub fn new(text: impl Into<String>) -> Self {
        Problem(text.into())
    }
}

impl fmt::Display for Problem {
    /// Показывается именно этот текст.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Problem {}

impl From<std::io::Error> for Problem {
    /// Ошибка файла: «Файл: …».
    fn from(e: std::io::Error) -> Self {
        Problem(format!("Файл: {e}"))
    }
}

impl From<serde_json::Error> for Problem {
    /// Ошибка JSON: «Данные: …».
    fn from(e: serde_json::Error) -> Self {
        Problem(format!("Данные: {e}"))
    }
}

/// Результат с понятной ошибкой Problem.
pub type Result<T> = std::result::Result<T, Problem>;
