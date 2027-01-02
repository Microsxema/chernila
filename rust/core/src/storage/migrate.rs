//! Смена версии формата. Версия лежит в schema.json.
//!
//! Данные прежней версии не переносятся: при открытии папки они удаляются, и папка получает манифест актуальной версии.
//! Снимка нет, вернуть удалённое нельзя. Удаляются только файлы самого стола (список в `OWNED`); остальные файлы и `.git` не трогаются.
//! Манифест новее известного или повреждённый блокирует открытие: файлы не меняются.
use super::{read_optional, Writer};
use crate::repository::VERSION;
use crate::{Problem, Result};
use serde_json::Value;
use std::fs;
use std::path::Path;

/// Файлы и папки стола: только их удаляет сброс прежней версии.
const OWNED: [&str; 12] = [
    "schema.json",
    "spaces.json",
    "projects.json",
    "servers.json",
    "tunnels.json",
    "work.json",
    "debts.json",
    "views.json",
    "tags.json",
    "spaces",
    "wishlist",
    "invoices",
];

/// Что сделает открытие папки: прежняя версия (`None` — манифеста нет, но данные есть) и что будет удалено.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub from: Option<u32>,
    pub to: u32,
    /// Удаляемые файлы и папки (относительные пути).
    pub files: Vec<String>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn text(&self) -> String {
        if self.is_empty() {
            return format!("Данные в актуальном формате: версия {}.\n", self.to);
        }
        let from = self.from.map_or("манифеста нет".to_owned(), |v| format!("версия {v}"));
        format!("Данные прежнего формата ({from}) будут удалены без копии, формат станет версией {}.\nУдаляется: {}\n", self.to, self.files.join(", "))
    }
}

/// Версия данных: None — манифеста нет. Непонятный или более новый манифест — ошибка.
fn stored_version(root: &Path) -> Result<Option<u32>> {
    let Some(text) = read_optional(&root.join("schema.json"))? else { return Ok(None) };
    let value: Value = serde_json::from_str(&text)?;
    let version = value.get("version").and_then(Value::as_u64).and_then(|v| u32::try_from(v).ok()).ok_or_else(|| Problem::new("Неизвестная версия данных"))?;
    if version > VERSION {
        return Err(Problem::new(format!("Неподдерживаемая версия данных {version}")));
    }
    Ok(Some(version))
}

/// Что удалит открытие папки: ничего, если версия актуальна или папка пуста.
pub fn dry_run(root: &Path) -> Result<Report> {
    log::debug!("core:storage/migrate::dry_run({})", [crate::journal::arg("root", &root)].join(", "));
    let from = stored_version(root)?;
    let mut files = Vec::new();
    if from != Some(VERSION) {
        files = OWNED.iter().filter(|name| root.join(name).exists()).map(|name| (*name).to_owned()).collect();
        // квитанции операций и маркер импорта тоже принадлежат столу
        files.extend(receipts(root));
        // манифест сам по себе, без данных, сбросом не считается
        if files == ["schema.json"] {
            files.clear();
        }
    }
    Ok(Report { from, to: VERSION, files })
}

/// Квитанции `.op-<uuid>.tmp` и маркер `.imported-notes` в корне.
fn receipts(root: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(root)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with(".op-") && n.ends_with(".tmp") || n == ".imported-notes")
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

/// Под блокировкой: прежняя версия удаляется, папка получает манифест актуальной версии.
pub(super) fn run(writer: &Writer) -> Result<Report> {
    log::debug!("core:storage/migrate::run");
    let root = writer.root;
    let report = dry_run(root)?;
    if !report.is_empty() {
        log::warn!("data of an older format is deleted without a copy: {}", report.text().replace('\n', " | "));
        for name in &report.files {
            let path = root.join(name);
            if path.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
        }
    }
    if report.from != Some(VERSION) {
        writer.commit(vec![(root.join("schema.json"), format!("{{\n  \"version\": {VERSION}\n}}\n"))])?;
    }
    Ok(report)
}

/// Для проверок и тестов: без `apply` только отчёт, с ним — сброс прежней версии.
pub fn migrate(root: &Path, apply: bool) -> Result<Report> {
    log::debug!("core:storage/migrate::migrate({})", [crate::journal::arg("root", &root), crate::journal::arg("apply", &apply)].join(", "));
    if !apply {
        return dry_run(root);
    }
    fs::create_dir_all(root)?;
    run(&Writer::acquire(root)?)
}

/// «/home/user/a» → «~/a». Остальные пути не меняются.
pub fn collapse_home(path: &str, home: &str) -> Option<String> {
    let home = home.trim_end_matches('/');
    let rest = path.strip_prefix(home)?;
    (!home.is_empty() && rest.starts_with('/') && rest.len() > 1).then(|| format!("~{rest}"))
}

/// «~/a» → «/home/user/a». Остальные пути не меняются.
pub fn expand_home(path: &str, home: &str) -> String {
    match path.strip_prefix("~/") {
        Some(rest) if !home.is_empty() => format!("{}/{rest}", home.trim_end_matches('/')),
        _ => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_prefix_is_collapsed_and_expanded() {
        assert_eq!(collapse_home("/home/a/proj", "/home/a").as_deref(), Some("~/proj"));
        assert_eq!(collapse_home("/home/ab/proj", "/home/a"), None);
        assert_eq!(collapse_home("/home/a", "/home/a"), None);
        assert_eq!(collapse_home("/srv/x", ""), None);
        assert_eq!(expand_home("~/proj", "/home/a"), "/home/a/proj");
        assert_eq!(expand_home("/srv/x", "/home/a"), "/srv/x");
        assert_eq!(expand_home("~/proj", ""), "~/proj");
    }
}
