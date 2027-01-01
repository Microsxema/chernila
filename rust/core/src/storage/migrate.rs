//! Миграция формата данных. Версия лежит в schema.json.
//!
//! Порядок: прочитать, посчитать изменения, показать отчёт (`dry_run`), снять снимок затронутых файлов,
//! записать всё группой с журналом отката. Повторный запуск ничего не меняет.
//! Неизвестные поля записей сохраняются: меняются только перечисленные поля.
use super::{read_optional, Writer};
use crate::repository::VERSION;
use crate::{Problem, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Папка со снимками перед миграцией; в .gitignore попадает автоматически.
pub const BACKUP: &str = ".chernila-backup";

/// Что сделал или сделает один шаг.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub title: &'static str,
    pub details: Vec<String>,
}

/// Отчёт о миграции: показывается до записи и сохраняется рядом со снимком.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub from: Option<u32>,
    pub to: u32,
    pub steps: Vec<Step>,
    /// Файлы, которые изменятся (относительные пути).
    pub files: Vec<String>,
    /// Папка снимка; есть только после записи.
    pub backup: Option<PathBuf>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn text(&self) -> String {
        let from = self.from.map_or("манифеста нет".to_owned(), |v| format!("версия {v}"));
        if self.is_empty() {
            return format!("Данные в актуальном формате: версия {}, миграция не нужна.\n", self.to);
        }
        let mut out = format!("Миграция данных: {from} → версия {}.\n", self.to);
        for step in &self.steps {
            out += &format!("\n• {}\n", step.title);
            for line in &step.details {
                out += &format!("    {line}\n");
            }
        }
        out += &format!("\nИзменятся файлы ({}): {}\n", self.files.len(), self.files.join(", "));
        if let Some(path) = &self.backup {
            out += &format!("Снимок прежних файлов: {}\n", path.display());
        }
        out
    }
}

struct Plan {
    report: Report,
    changes: Vec<(PathBuf, String)>,
}

/// Список из файла. Нет файла — `None`; нечитаемый или не список — ошибка: миграция отменяется целиком, версия не повышается.
fn read_array(path: &Path) -> Result<Option<Vec<Value>>> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let broken = || {
        Problem::new(format!(
            "Файл «{name}» повреждён: миграция отменена, данные не изменены. Восстановите файл из копии (git или .chernila-backup) и повторите"
        ))
    };
    let Some(text) = read_optional(path).map_err(|_| broken())? else { return Ok(None) };
    parse_array(&text).map(Some).ok_or_else(broken)
}

fn parse_array(text: &str) -> Option<Vec<Value>> {
    match serde_json::from_str::<Value>(text).ok()? {
        Value::Array(items) => Some(items),
        _ => None,
    }
}

fn has_data(root: &Path) -> bool {
    ["spaces.json", "projects.json", "servers.json", "tunnels.json", "work.json", "debts.json", "views.json", "spaces", "wishlist", "invoices"]
        .iter()
        .any(|name| root.join(name).exists())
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

/// Шаг 1: у каждого проекта появляется постоянный номер, а путь в домашней папке записывается как «~/…».
/// Путь и название можно менять, ссылки на проект остаются верными.
fn projects(root: &Path, changes: &mut Vec<(PathBuf, String)>) -> Result<Option<Step>> {
    let path = root.join("projects.json");
    let Some(mut rows) = read_array(&path)? else { return Ok(None) };
    let home = std::env::var("HOME").unwrap_or_default();
    let (mut numbered, mut portable) = (0, 0);
    for row in rows.iter_mut().filter_map(Value::as_object_mut) {
        if row.get("id").and_then(Value::as_str).is_none_or(str::is_empty) {
            row.insert("id".into(), crate::store::new_id().into());
            numbered += 1;
        }
        if let Some(short) = row.get("path").and_then(Value::as_str).and_then(|p| collapse_home(p, &home)) {
            row.insert("path".into(), short.into());
            portable += 1;
        }
    }
    if numbered + portable == 0 {
        return Ok(None);
    }
    changes.push((path, crate::store::to_text(&rows)?));
    let mut details = vec![format!("записей всего: {}", rows.len())];
    if numbered > 0 {
        details.push(format!("добавлен постоянный номер: {numbered}"));
    }
    if portable > 0 {
        details.push(format!("путь записан от домашней папки («~/…»): {portable}"));
    }
    Ok(Some(Step { title: "Проекты: постоянные номера и переносимые пути", details }))
}

/// Шаг 2: у каждого пространства есть файл колонок. Нет файла — были колонки по умолчанию, `[]` — пользователь убрал все.
/// После шага различие записано явно, и пустой список не принимают за отсутствие файла.
fn columns(root: &Path, changes: &mut Vec<(PathBuf, String)>) -> Result<Option<Step>> {
    let Some(spaces) = read_array(&root.join("spaces.json"))? else { return Ok(None) };
    let (mut created, mut empty) = (0, 0);
    for id in spaces.iter().filter_map(|s| s.get("id").and_then(Value::as_str)).filter(|id| !id.is_empty() && !id.contains('/') && *id != "..") {
        let path = root.join("spaces").join(id).join("columns.json");
        match read_array(&path)? {
            None => {
                changes.push((path, crate::store::to_text(&crate::store::board::default_columns())?));
                created += 1;
            }
            Some(list) if list.is_empty() => empty += 1,
            Some(_) => {}
        }
    }
    if created == 0 {
        return Ok(None);
    }
    let mut details = vec![format!("записан файл колонок по умолчанию: {created}")];
    if empty > 0 {
        details.push(format!("не тронуты пространства с намеренно пустым списком колонок: {empty}"));
    }
    Ok(Some(Step { title: "Колонки: отсутствие файла отличается от пустого списка", details }))
}

/// Шаг 3: выполненность хранится только в поле `done`. Раньше задачу в колонке «done» считали выполненной без флага.
/// Флаг ставится, колонка и остальные поля остаются как были.
fn completed(root: &Path, changes: &mut Vec<(PathBuf, String)>) -> Result<Option<Step>> {
    let Some(spaces) = read_array(&root.join("spaces.json"))? else { return Ok(None) };
    let (mut marked, mut touched) = (0, 0);
    for id in spaces.iter().filter_map(|s| s.get("id").and_then(Value::as_str)).filter(|id| !id.is_empty() && !id.contains('/') && *id != "..") {
        let path = root.join("spaces").join(id).join("tasks.json");
        let Some(mut rows) = read_array(&path)? else { continue };
        let mut here = 0;
        for row in rows.iter_mut().filter_map(Value::as_object_mut) {
            if row.get("column").and_then(Value::as_str) == Some("done") && row.get("done") != Some(&Value::Bool(true)) {
                row.insert("done".into(), true.into());
                here += 1;
            }
        }
        if here > 0 {
            changes.push((path, crate::store::to_text(&rows)?));
            marked += here;
            touched += 1;
        }
    }
    if marked == 0 {
        return Ok(None);
    }
    Ok(Some(Step {
        title: "Задачи: выполненность хранится в поле done",
        details: vec![format!("задач в колонке «done» без флага: {marked}, пространств: {touched}"), "колонки и положение задач не меняются".into()],
    }))
}

/// Манифест: версия и история миграций. Прочие поля, если они есть, остаются.
fn manifest(root: &Path, from: Option<u32>) -> Result<(PathBuf, String)> {
    let path = root.join("schema.json");
    let mut doc = match read_optional(&path)? {
        Some(text) => serde_json::from_str::<Value>(&text)?,
        None => json!({}),
    };
    let obj = doc.as_object_mut().ok_or_else(|| Problem::new("Повреждён манифест данных"))?;
    obj.insert("version".into(), VERSION.into());
    if from.is_some() || has_data(root) {
        let step = json!({"from": from, "to": VERSION, "at": chrono::Local::now().to_rfc3339()});
        match obj.entry("history").or_insert_with(|| json!([])) {
            Value::Array(list) => list.push(step),
            other => *other = json!([step]),
        }
    }
    Ok((path, crate::store::to_text(&doc)?))
}

fn plan(root: &Path) -> Result<Plan> {
    let from = stored_version(root)?;
    let mut report = Report { from, to: VERSION, steps: vec![], files: vec![], backup: None };
    if from == Some(VERSION) {
        return Ok(Plan { report, changes: vec![] });
    }
    let mut changes = Vec::new();
    // Папка без данных получает только манифест.
    if has_data(root) {
        report.steps.extend(projects(root, &mut changes)?);
        report.steps.extend(columns(root, &mut changes)?);
        report.steps.extend(completed(root, &mut changes)?);
    }
    changes.push(manifest(root, from)?);
    report.steps.push(Step {
        title: "Манифест schema.json", details: vec![format!("версия → {VERSION}, запись в истории миграций")]
    });
    report.files = changes.iter().map(|(p, _)| p.strip_prefix(root).unwrap_or(p).display().to_string()).collect();
    Ok(Plan { report, changes })
}

/// Что изменит миграция, без записи.
pub fn dry_run(root: &Path) -> Result<Report> {
    log::debug!("core:storage/migrate::dry_run({})", [crate::journal::arg("root", &root)].join(", "));
    Ok(plan(root)?.report)
}

/// Под блокировкой считает план, снимает снимок и записывает группой с откатом при сбое.
pub(super) fn run(writer: &Writer) -> Result<Report> {
    log::debug!("core:storage/migrate::run");
    let root = writer.root;
    let Plan { mut report, changes } = plan(root)?;
    if report.is_empty() {
        return Ok(report);
    }
    log::info!("data migration: {}", report.text().replace('\n', " | "));
    // Снимок нужен, только если есть что терять: у пустой папки нет прежних файлов.
    if has_data(root) {
        let name = format!("{}-v{}", chrono::Local::now().format("%Y%m%d-%H%M%S"), report.from.map_or("0".to_owned(), |v| v.to_string()));
        let folder = root.join(BACKUP).join(name);
        for (path, _) in &changes {
            if let Some(old) = read_optional(path)? {
                let target = folder.join(path.strip_prefix(root).map_err(|_| Problem::new("Файл вне папки данных"))?);
                super::replace(&target, old.as_bytes(), true)?;
            }
        }
        report.backup = Some(folder.clone());
        super::replace(&folder.join("REPORT.txt"), report.text().as_bytes(), true)?;
        ensure_ignored(root)?;
    }
    writer.commit(changes)?;
    log::info!("data migration finished: version {}", report.to);
    Ok(report)
}

/// Снимки не должны попасть в git вместе с данными.
fn ensure_ignored(root: &Path) -> Result<()> {
    let path = root.join(".gitignore");
    let Some(text) = read_optional(&path)? else { return Ok(()) };
    if text.lines().any(|l| l.trim().trim_end_matches('/') == BACKUP) {
        return Ok(());
    }
    let sep = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    super::replace(&path, format!("{text}{sep}{BACKUP}/\n").as_bytes(), false)
}

/// Для командной строки: без `apply` только отчёт, с ним — запись со снимком.
pub fn migrate(root: &Path, apply: bool) -> Result<Report> {
    log::debug!("core:storage/migrate::migrate({})", [crate::journal::arg("root", &root), crate::journal::arg("apply", &apply)].join(", "));
    if !apply {
        return dry_run(root);
    }
    fs::create_dir_all(root)?;
    run(&Writer::acquire(root)?)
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
