//! Кнопки запуска проекта: у каждого проекта свой список (название, команда, в терминале ли); без своего списка — стандартные.

use crate::{proc, projects, Problem, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Command;

/// Сколько кнопок и какой длины может быть.
const MAX_ITEMS: usize = 24;
const MAX_TITLE: usize = 40;
const MAX_COMMAND: usize = 300;

/// Кнопка запуска: подпись, команда (`{path}` — папка проекта) и запуск в терминале.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Launcher {
    pub title: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub terminal: bool,
}

fn item(title: &str, command: &str, terminal: bool) -> Launcher {
    log::trace!(
        "core:system/project/launchers::item({})",
        [crate::journal::arg("title", &title), crate::journal::arg("command", &command), crate::journal::arg("terminal", &terminal)].join(", ")
    );
    Launcher { title: title.into(), command: command.into(), terminal }
}

/// Стандартный набор.
pub fn defaults() -> Vec<Launcher> {
    vec![
        item("WebStorm", "webstorm {path}", false),
        item("GoLand", "goland {path}", false),
        item("RustRover", "rustrover {path}", false),
        item("claude", "claude", true),
        item("claude resume", "claude --resume", true),
        item("codex", "codex", true),
        item("codex resume", "codex resume", true),
        item("терминал", "", true),
        item("файлы", "pcmanfm-qt {path}", false),
    ]
}

/// Дополнительные режимы доступны при настройке, стандартный набор проекта не меняется.
pub(crate) fn extra_options(defaults: &[Launcher]) -> Vec<Launcher> {
    [("claude", item("claude continue", "claude --continue", true)), ("codex", item("codex resume --last", "codex resume --last", true))]
        .into_iter()
        .filter_map(|(name, option)| defaults.iter().any(|launcher| launcher.title == name).then_some(option))
        .collect()
}

/// Первое слово команды: программа.
fn program(command: &str) -> Option<String> {
    log::trace!("core:system/project/launchers::program({})", [crate::journal::arg("command", &command)].join(", "));
    shlex::split(command).and_then(|w| w.into_iter().next())
}

/// Программа есть в системе (для пустой команды нужен терминал).
fn available(home: &Path, l: &Launcher) -> bool {
    log::trace!("core:system/project/launchers::available({})", [crate::journal::arg("home", &home)].join(", "));
    match program(&l.command) {
        Some(p) => projects::find(home, &p).is_some() && (!l.terminal || proc::which("terminator").is_some()),
        None => proc::which("terminator").is_some(),
    }
}

/// Действующий список проекта: свой как есть, иначе стандартный — только то, что установлено.
pub fn effective(own: Option<&[Launcher]>, home: &Path) -> Vec<Launcher> {
    log::trace!("core:system/project/launchers::effective({})", [crate::journal::arg("home", &home)].join(", "));
    match own {
        Some(list) => list.to_vec(),
        None => defaults().into_iter().filter(|l| available(home, l)).collect(),
    }
}

/// Проверить список перед записью в проект; возвращает его с обрезанными пробелами.
pub fn check(items: Vec<Launcher>) -> Result<Vec<Launcher>> {
    if items.len() > MAX_ITEMS {
        return Err(Problem::new(format!("Не больше {MAX_ITEMS} кнопок")));
    }
    let mut seen = std::collections::HashSet::new();
    let items: Vec<Launcher> =
        items.into_iter().map(|l| Launcher { title: l.title.trim().to_string(), command: l.command.trim().to_string(), terminal: l.terminal }).collect();
    for l in &items {
        if l.title.is_empty() || l.title.chars().count() > MAX_TITLE {
            return Err(Problem::new(format!("У кнопки нужно название, не длиннее {MAX_TITLE} знаков")));
        }
        if !seen.insert(l.title.clone()) {
            return Err(Problem::new(format!("Название «{}» повторяется", l.title)));
        }
        if l.command.chars().count() > MAX_COMMAND || (!l.command.is_empty() && shlex::split(&l.command).is_none_or(|w| w.is_empty())) {
            return Err(Problem::new(format!("Команда у «{}» записана неверно: проверьте кавычки", l.title)));
        }
        if l.command.is_empty() && !l.terminal {
            return Err(Problem::new(format!("У «{}» нет команды: пустая команда открывает только терминал", l.title)));
        }
    }
    Ok(items)
}

/// Запустить кнопку в папке проекта.
pub fn run(home: &Path, folder: &str, l: &Launcher) -> Result<()> {
    log::debug!("core:system/project/launchers::run({})", [crate::journal::arg("home", &home), crate::journal::arg("folder", &folder)].join(", "));
    if l.command.is_empty() {
        if proc::which("terminator").is_none() {
            return Err(Problem::new("Терминал не найден"));
        }
        projects::in_terminal(folder, None, &[]);
        return Ok(());
    }
    let quoted = shlex::try_quote(folder).map(|q| q.into_owned()).map_err(|_| Problem::new("В названии папки недопустимый знак"))?;
    let words = shlex::split(&l.command.replace("{path}", &quoted)).filter(|w| !w.is_empty()).ok_or_else(|| Problem::new("Команда записана неверно"))?;
    let found = projects::find(home, &words[0]).ok_or_else(|| Problem::new(format!("Программа не найдена: {}", words[0])))?;
    if l.terminal {
        if proc::which("terminator").is_none() {
            return Err(Problem::new("Терминал не найден"));
        }
        projects::in_terminal(folder, Some(&found), &words[1..]);
    } else {
        let _ = proc::detached(Command::new(&found).args(&words[1..]).current_dir(folder));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(t: &str, c: &str, term: bool) -> Launcher {
        Launcher { title: t.into(), command: c.into(), terminal: term }
    }

    #[test]
    fn list_is_checked_before_saving() {
        let ok = check(vec![item(" Редактор ", " code {path} ", false), item("claude", "claude", true), item("терминал", "", true)]).unwrap();
        assert_eq!(ok.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(), ["Редактор", "claude", "терминал"]);
        assert_eq!(ok[0].command, "code {path}");
        assert!(check(vec![item("a", "x", false), item("a", "y", false)]).is_err(), "повтор названия");
        assert!(check(vec![item("", "x", false)]).is_err(), "пустое название");
        assert!(check(vec![item("a", "x 'не закрыта", false)]).is_err(), "кавычка");
        assert!(check(vec![item("a", "", false)]).is_err(), "пустая команда без терминала");
    }

    #[test]
    fn own_list_wins_over_defaults() {
        let own = [item("мой", "code {path}", false)];
        assert_eq!(effective(Some(&own), Path::new("/нет")), own);
    }
}
