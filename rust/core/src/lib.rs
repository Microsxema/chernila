//! Ядро «Рабочего стола»: данные лежат обычными файлами в одной папке. Интерфейса здесь нет.
//!
//! Это перенос `desk/store.py`: формат файлов и сообщения об ошибках совпадают с Python-версией,
//! чтобы обе читали и писали одну и ту же папку.

pub mod api;
pub mod config;
pub mod controls;
pub mod disk;
pub mod files;
pub mod health;
pub mod journal;
pub mod proc;
pub mod processes;
pub mod projects;
pub mod servers;
pub mod signals;
pub mod store;
pub mod sync;
pub mod system;
pub mod text;
pub mod tunnels;
pub mod work;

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
