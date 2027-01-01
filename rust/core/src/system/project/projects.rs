//! Проекты: папки, открытие в программах и терминале.

use crate::files::*;
use crate::work::tags_in;
use crate::{proc, Problem, Result};
use serde::Serialize;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Проект: название, папка, теги и необязательное пространство.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Project {
    /// Постоянный номер: путь и название меняются, ссылки на проект остаются верными.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    pub path: String,
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// Свои кнопки запуска; без них действует стандартный набор.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub launchers: Option<Vec<crate::launchers::Launcher>>,
}

/// Подпапки в обратном алфавитном порядке: новая версия node окажется первой.
fn sorted_dirs(pattern_dir: &Path) -> Vec<PathBuf> {
    log::trace!("core:system/project/projects::sorted_dirs({})", [crate::journal::arg("pattern_dir", &pattern_dir)].join(", "));
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(pattern_dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    dirs.sort();
    dirs.reverse();
    dirs
}

/// Где лежит программа: sway может не знать про nvm, Toolbox и ~/.local/bin.
pub fn find(home: &Path, name: &str) -> Option<PathBuf> {
    log::trace!("core:system/project/projects::find({})", [crate::journal::arg("home", &home), crate::journal::arg("name", &name)].join(", "));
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
    log::trace!("core:system/project/projects::in_terminal({})", [crate::journal::arg("folder", &folder), crate::journal::arg("args", &args)].join(", "));
    if proc::which("terminator").is_none() {
        return;
    }
    let mut command = Command::new("terminator");
    command.arg(format!("--working-directory={folder}"));
    if let Some(program) = program {
        // при уже запущенном terminator команда уходит ему через DBus и склеивается в одну строку: кавычки теряются
        // и sh получает «-c» без аргумента; без DBus аргументы доходят как есть
        command.arg("--no-dbus");
        command.args(["-x", "sh", "-c", "\"$@\"; printf \"\\nEnter — закрыть \"; read _", "sh"]).arg(program).args(args);
        let dir = program.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        command.env("PATH", format!("{dir}:{}", std::env::var("PATH").unwrap_or_default()));
    }
    let _ = proc::detached(&mut command);
}

/// Прочитать projects.json; записи без названия или папки отбрасываются.
pub fn load(path: &Path) -> Vec<Project> {
    log::debug!("core:system/project/projects::load({})", [crate::journal::arg("path", &path)].join(", "));
    load_items(path, decode)
}
pub(crate) fn decode(p: &serde_json::Value) -> Option<Option<Project>> {
    Some(Some(Project {
        id: p.get("id").and_then(serde_json::Value::as_str).filter(|id| !id.is_empty()).map(str::to_owned),
        name: field(p, "name")?,
        path: field(p, "path")?,
        tags: string_list(p, "tags")?,
        space: p.get("space").filter(|s| crate::text::truthy(s)).map(crate::text::pystr),
        launchers: p.get("launchers").and_then(|l| serde_json::from_value(l.clone()).ok()),
    }))
}

/// Сдвинуть проект на место выше или ниже среди проектов того же пространства; true, если порядок изменился.
pub fn shift(items: &mut [Project], path: &str, down: bool) -> bool {
    log::trace!("core:system/project/projects::shift({})", [crate::journal::arg("path", &path), crate::journal::arg("down", &down)].join(", "));
    let Some(at) = items.iter().position(|p| p.path == path) else { return false };
    let same = |p: &Project| p.space == items[at].space;
    let other = if down { (at + 1..items.len()).find(|&i| same(&items[i])) } else { (0..at).rev().find(|&i| same(&items[i])) };
    match other {
        Some(i) => {
            items.swap(at, i);
            true
        }
        None => false,
    }
}

/// Записать projects.json.
pub fn save(path: &Path, items: &[Project]) -> crate::Result<()> {
    log::debug!("core:system/project/projects::save({})", [crate::journal::arg("path", &path)].join(", "));
    save_json(path, items, false)
}

/// Как `os.path.abspath`: без обращения к диску, `..` и `.` убираются.
pub fn abspath(text: &str, home: &Path) -> PathBuf {
    log::trace!("core:system/project/projects::abspath({})", [crate::journal::arg("text", &text), crate::journal::arg("home", &home)].join(", "));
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

/// Подготовить запись для существующей папки, которой ещё нет в списке.
pub(crate) fn new_project(home: &Path, items: &[Project], text: &str, name: &str) -> Result<Project> {
    log::trace!(
        "core:system/project/projects::new_project({})",
        [crate::journal::arg("home", &home), crate::journal::arg("text", &text), crate::journal::arg("name", &name)].join(", ")
    );
    let path = abspath(text.trim(), home);
    if text.trim().is_empty() || !path.is_dir() {
        return Err(Problem::new("такой папки нет"));
    }
    let path_text = path.to_string_lossy().into_owned();
    if items.iter().any(|p| p.path == path_text) {
        return Err(Problem::new("эта папка уже есть"));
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
    Ok(Project { id: Some(crate::store::new_id()), name, path: path_text, tags, space: None, launchers: None })
}

/// Добавляет папку. Пустая строка — получилось, иначе причина.
pub fn add(store: &Path, home: &Path, items: &mut Vec<Project>, text: &str, name: &str) -> String {
    log::debug!(
        "core:system/project/projects::add({})",
        [crate::journal::arg("store", &store), crate::journal::arg("home", &home), crate::journal::arg("text", &text), crate::journal::arg("name", &name)]
            .join(", ")
    );
    let result = new_project(home, items, text, name).and_then(|project| {
        items.push(project);
        save(store, items)
    });
    result.err().map_or_else(String::new, |error| error.0)
}

#[cfg(test)]
mod shift_tests {
    use super::*;

    fn item(name: &str, space: &str) -> Project {
        Project { id: None, name: name.into(), path: format!("/{name}"), tags: vec![], space: Some(space.into()), launchers: None }
    }

    #[test]
    fn project_moves_among_its_own_space_only() {
        let mut v = vec![item("a", "x"), item("b", "y"), item("c", "x"), item("d", "x")];
        assert!(shift(&mut v, "/c", false));
        assert_eq!(v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["c", "b", "a", "d"]);
        assert!(!shift(&mut v, "/c", false), "выше некуда");
        assert!(shift(&mut v, "/a", true));
        assert_eq!(v.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["c", "b", "d", "a"]);
        assert!(!shift(&mut v, "/a", true) && !shift(&mut v, "/нет", true));
    }
}

/// Текущая ветка git-репозитория в папке проекта: читается из `.git/HEAD`, без запуска git.
/// Для worktree и подмодулей `.git` — файл со ссылкой `gitdir:`; в detached HEAD показывается короткий хеш.
pub fn branch(dir: &Path) -> Option<String> {
    let mark = dir.join(".git");
    let git_dir = if mark.is_dir() {
        mark
    } else {
        let link = std::fs::read_to_string(&mark).ok()?;
        let target = link.trim().strip_prefix("gitdir:")?.trim();
        let target = Path::new(target);
        if target.is_absolute() {
            target.to_path_buf()
        } else {
            dir.join(target)
        }
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    match head.strip_prefix("ref: ") {
        Some(name) => Some(name.strip_prefix("refs/heads/").unwrap_or(name).to_string()),
        None if head.len() >= 7 && head.chars().all(|c| c.is_ascii_hexdigit()) => Some(head[..7].to_string()),
        None => None,
    }
}

#[cfg(test)]
mod branch_tests {
    use super::*;

    #[test]
    fn reads_branch_from_head() {
        let dir = std::env::temp_dir().join(format!("chernila-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        assert_eq!(branch(&dir), None);
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/feature/messages\n").unwrap();
        assert_eq!(branch(&dir).as_deref(), Some("feature/messages"));
        std::fs::write(dir.join(".git/HEAD"), "0123456789abcdef0123456789abcdef01234567\n").unwrap();
        assert_eq!(branch(&dir).as_deref(), Some("0123456"));
        // worktree: .git — файл со ссылкой на настоящую папку
        let tree = dir.join("tree");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real/HEAD"), "ref: refs/heads/develop\n").unwrap();
        std::fs::write(tree.join(".git"), format!("gitdir: {}\n", dir.join("real").display())).unwrap();
        assert_eq!(branch(&tree).as_deref(), Some("develop"));
        assert_eq!(branch(&dir.join("нет")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
