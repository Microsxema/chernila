//! Проекты: папки, открытие в программах и терминале.

use crate::files::*;
use crate::proc;
use crate::work::tags_in;
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Проект: название, папка, теги и необязательное пространство.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Project {
    pub name: String,
    pub path: String,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
}

/// Подпапки в обратном алфавитном порядке: новая версия node окажется первой.
fn sorted_dirs(pattern_dir: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(pattern_dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    dirs.sort();
    dirs.reverse();
    dirs
}

/// Где лежит программа: sway может не знать про nvm, Toolbox и ~/.local/bin.
pub fn find(home: &Path, name: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = proc::which(name).into_iter().collect();
    candidates.push(home.join(".local/bin").join(name));
    candidates.push(home.join(".local/share/JetBrains/Toolbox/scripts").join(name));
    candidates.push(PathBuf::from(format!("/opt/jetbrains/{name}/bin/{name}")));
    for base in [".config/nvm/versions/node", ".nvm/versions/node"] {
        candidates.extend(sorted_dirs(&home.join(base)).into_iter().map(|d| d.join("bin").join(name)));
    }
    candidates.into_iter().find(|p| proc::is_executable(p))
}

/// Терминал в папке проекта; с программой не закрывается сам, чтобы было видно ошибку.
/// codex из nvm — скрипт: ему нужен node из той же папки.
pub fn in_terminal(folder: &str, program: Option<&Path>, args: &[String]) {
    if proc::which("terminator").is_none() {
        return;
    }
    let mut command = Command::new("terminator");
    command.arg(format!("--working-directory={folder}"));
    if let Some(program) = program {
        command.args(["-x", "sh", "-c", "\"$@\"; printf \"\\nEnter — закрыть \"; read _", "sh"]).arg(program).args(args);
        let dir = program.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        command.env("PATH", format!("{dir}:{}", std::env::var("PATH").unwrap_or_default()));
    }
    let _ = proc::detached(&mut command);
}

/// Прочитать projects.json; записи без названия или папки отбрасываются.
pub fn load(path: &Path) -> Vec<Project> {
    load_items(path, |p| {
        Some(Some(Project {
            name: field(p, "name")?,
            path: field(p, "path")?,
            tags: string_list(p, "tags")?,
            space: p.get("space").filter(|s| crate::text::truthy(s)).map(crate::text::pystr),
        }))
    })
}

/// Записать projects.json.
pub fn save(path: &Path, items: &[Project]) -> crate::Result<()> {
    save_json(path, items, false)
}

/// Как `os.path.abspath`: без обращения к диску, `..` и `.` убираются.
pub fn abspath(text: &str, home: &Path) -> PathBuf {
    let expanded = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(text),
    };
    let full = if expanded.is_absolute() { expanded } else { std::env::current_dir().unwrap_or_default().join(expanded) };
    let mut out = PathBuf::from("/");
    for part in full.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(p) => out.push(p),
            _ => {}
        }
    }
    out
}

/// Добавляет папку. Пустая строка — получилось, иначе причина.
pub fn add(store: &Path, home: &Path, items: &mut Vec<Project>, text: &str, name: &str) -> String {
    let path = abspath(text.trim(), home);
    if text.trim().is_empty() || !path.is_dir() {
        return "такой папки нет".into();
    }
    let path_text = path.to_string_lossy().into_owned();
    if items.iter().any(|p| p.path == path_text) {
        return "эта папка уже есть".into();
    }
    let (name, tags) = tags_in(name);
    let base = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if !name.is_empty() {
        name
    } else if !base.is_empty() {
        base
    } else {
        path_text.clone()
    };
    items.push(Project { name, path: path_text, tags, space: None });
    match save(store, items) {
        Ok(()) => String::new(),
        Err(e) => e.0,
    }
}
