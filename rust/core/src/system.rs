//! Всё, что в «Рабочем столе» касается самой системы: проекты, серверы и туннели, часы и счета,
//! процессы, переключатели, трей, уведомления и сигналы о срочном.

mod billing;
mod documents;
use crate::repository::{Key, Repository};
use std::sync::Arc;
mod connections;
mod desktop;
mod project;
use crate::api::{args_obj, need, opt, text, text_or};
use crate::proc;
use crate::store::{to_text_indent, Obj, Store};
use crate::text::{norm_tags, pystr, swap_in, tag_pair, to_int, truthy};
use crate::{Problem, Result};
pub use billing::work;
use chrono::{Local, NaiveDateTime};
pub use connections::{servers, tunnels};
pub use desktop::{controls, disk, health, processes, signals};
use fancy_regex::Regex;
pub use project::{launchers, projects};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Файлы со списками, которые переезжают из старой папки ~/.config/chernila в папку стола (см. adopt).
const FILES: [&str; 4] = ["projects.json", "servers.json", "tunnels.json", "work.json"];
/// Допустимые расширения файла-значка для трея.
const ICON_EXT: [&str; 3] = [".png", ".svg", ".xpm"];
/// Сколько уведомлений хранится в журнале трея.
const TRAY_LIMIT: usize = 100;

/// Читают долго и ничего не пишут — их можно выполнять без общей очереди.
pub const SLOW: [&str; 10] = ["servers", "server_check", "processes", "controls", "signals", "notifications", "tray_icons", "disk", "health", "updates"];
/// Имена команд, которые принимает `System::call` (остальные — в MORE_CALLS).
pub const CALLS: [&str; 48] = [
    "servers",
    "ssh_index",
    "server_check",
    "processes",
    "controls",
    "signals",
    "notifications",
    "tray_icons",
    "projects",
    "project_add",
    "project_remove",
    "project_space",
    "project_move",
    "project_open",
    "project_launchers_save",
    "project_launchers_reset",
    "server_save",
    "server_remove",
    "server_hide",
    "server_unhide",
    "server_connect",
    "tunnel_save",
    "tunnel_remove",
    "tunnel_toggle",
    "tunnel_terminal",
    "tunnel_parse",
    "project_tags",
    "project_edit",
    "tag_rename_system",
    "work",
    "client_add",
    "client_remove",
    "timer_start",
    "timer_stop",
    "hours_log",
    "entry_remove",
    "invoice",
    "invoice_paid",
    "invoice_cancel",
    "invoice_open",
    "notification_remove",
    "notifications_clear",
    "tray_icon_set",
    "tray_icon_reset",
    "end_process",
    "monitor",
    "ask",
    "control_toggle",
];
/// Остальные вызовы (не поместились в массив выше).
const MORE_CALLS: [&str; 9] = ["control_slide", "media", "launch", "disk", "health", "updates", "unit_restart", "reminders", "reminders_ack"];

/// После этих вызовов окно, открытое из поднятого стола, не должно остаться под ним.
pub const LOWERING: [&str; 7] = ["project_open", "ask", "server_connect", "tunnel_terminal", "invoice_open", "monitor", "launch"];

/// Любой текст в двойных кавычках (первый подходящий).
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]+)""#).unwrap());
/// Текст между первой и последней двойной кавычкой.
static LAST_QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""(.*)""#).unwrap());
/// Имя значка из темы: буквы, цифры, точка, дефис, подчёркивание.
static ICON_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A[\w.\-]+\z").unwrap());
/// Идентификатор приложения в трее: как имя значка, но допускаются пробелы.
static APP_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A[\w.\- ]+\z").unwrap());

/// Известна ли такая команда; неизвестные отклоняются до выполнения.
pub fn knows(method: &str) -> bool {
    log::trace!("core:system::knows({})", [crate::journal::arg("method", &method)].join(", "));
    CALLS.contains(&method) || MORE_CALLS.contains(&method)
}

/// Системная часть ядра: проекты, серверы, туннели, учёт работы, процессы, переключатели, значки трея и уведомления. Всё приходит одним входом `call(метод, аргументы)`.
#[derive(Clone)]
pub struct System {
    repository: Arc<dyn Repository>,
    root: PathBuf,
    home: PathBuf,
    lock: Arc<Mutex<()>>,
    errors: Arc<Mutex<HashMap<String, String>>>, // туннель -> почему не включился
    sample: Arc<Mutex<(HashMap<u32, processes::Sample>, Instant)>>,
    hot: Arc<AtomicU32>,
}

/// Запустить программу и не ждать её; ошибки запуска не считаются ошибкой команды.
fn spawn(program: &str, args: &[&str]) {
    log::debug!("starting program: {program} {}", args.join(" ").chars().take(200).collect::<String>());
    let _ = proc::detached(Command::new(program).args(args));
}

/// Любое значение, превращаемое в JSON-объект, как `Obj`; иначе пустой объект.
fn to_obj(value: impl serde::Serialize) -> Obj {
    match serde_json::to_value(value) {
        Ok(Value::Object(o)) => o,
        _ => Obj::new(),
    }
}

/// Текущее местное время без часового пояса.
fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

impl System {
    /// Создать `System` с папкой данных `root`; один раз подхватывает списки из старой папки (adopt).
    pub fn new(root: impl AsRef<Path>) -> System {
        let root = root.as_ref().to_path_buf();
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        // Открытие переносит данные прежней версии; при ошибке работаем с тем, что есть, и пишем причину в журнал.
        let repo = Arc::new(crate::storage::LocalRepository::open(&root).unwrap_or_else(|e| {
            log::warn!("data folder opened without migration: {e}");
            crate::storage::LocalRepository::at(&root)
        }));
        if crate::repository::check_version(repo.as_ref()).is_ok() {
            adopt(&root, &home);
        }
        Self::with_repository(root, repo)
    }
    pub fn with_repository(root: impl AsRef<Path>, repository: Arc<dyn Repository>) -> Self {
        let root = root.as_ref().to_owned();
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        System {
            repository,
            root,
            home,
            lock: Arc::new(Mutex::new(())),
            errors: Arc::new(Mutex::new(HashMap::new())),
            sample: Arc::new(Mutex::new((processes::processes(), Instant::now()))),
            hot: Arc::new(AtomicU32::new(0)),
        }
    }

    /// Путь файла в папке данных.
    fn file(&self, name: &str) -> PathBuf {
        log::trace!("core:system::file({})", [crate::journal::arg("name", &name)].join(", "));
        self.root.join(name)
    }

    /// Единая точка входа: проверяет имя команды, берёт общий замок (кроме долгих только читающих команд из SLOW) и передаёт команду нужной группе: проекты, серверы, учёт работы, система.
    pub fn call(&self, method: &str, args: &Value) -> Result<Value> {
        log::trace!("core:system::call({})", [crate::journal::arg("method", &method), crate::journal::arg_json("args", args)].join(", "));
        if !knows(method) {
            return Err(Problem::new("Неизвестная команда"));
        }
        let a = args_obj(args);
        let _guard = if SLOW.contains(&method) { None } else { Some(self.lock.lock().unwrap_or_else(|e| e.into_inner())) };
        if replayable(method) || [billing::WRITES, project::WRITES, connections::WRITES].iter().any(|group| group.contains(&method)) {
            return crate::repository::transaction::run(&self.repository, method, &a, |repository, args| {
                Self { repository, ..self.clone() }.dispatch(method, args)
            });
        }
        self.dispatch(method, &a)
    }
    fn dispatch(&self, method: &str, a: &Obj) -> Result<Value> {
        log::trace!("core:system::dispatch({})", [crate::journal::arg("method", &method)].join(", "));
        // каждая группа знает свои методы и отвечает `None` на чужие
        for group in [Self::call_projects, Self::call_servers, Self::call_work, Self::call_system] {
            if let Some(value) = group(self, method, a)? {
                return Ok(value);
            }
        }
        Err(Problem::new("Неизвестная команда"))
    }
}

/// Клиент учёта работы по ключу или ошибка «Клиент не найден».
fn project_launchers(value: &Value) -> Result<Vec<launchers::Launcher>> {
    log::trace!("core:system::project_launchers({})", [crate::journal::arg_json("value", value)].join(", "));
    let items = value.as_array().ok_or_else(|| Problem::new("Список кнопок записан неверно"))?;
    launchers::check(
        items
            .iter()
            .map(|v| launchers::Launcher {
                title: v["title"].as_str().unwrap_or("").into(),
                command: v["command"].as_str().unwrap_or("").into(),
                terminal: v["terminal"].as_bool().unwrap_or(false),
            })
            .collect(),
    )
}

fn client_of(data: &work::Work, key: &str) -> Result<Value> {
    log::trace!("core:system::client_of({})", [crate::journal::arg("key", &key)].join(", "));
    data.clients.iter().find(|c| c["id"] == key).cloned().ok_or_else(|| Problem::new("Клиент не найден"))
}

/// Копирует прежние списки в папку стола (один раз) и дальше работает с копиями.
pub fn adopt(root: &Path, home: &Path) {
    log::trace!("core:system::adopt({})", [crate::journal::arg("root", &root), crate::journal::arg("home", &home)].join(", "));
    let _ = std::fs::create_dir_all(root);
    let old = home.join(".config/chernila");
    for name in FILES {
        if old.join(name).is_file() && !root.join(name).exists() {
            let _ = std::fs::copy(old.join(name), root.join(name));
        }
    }
}

/// Заметки из ~/Notes (папки-«листы») в первое пространство. Только копирует и только один раз.
pub fn import_notes(store: &Store, folder: &Path) -> usize {
    log::debug!("core:system::import_notes({})", [crate::journal::arg("folder", &folder)].join(", "));
    let mark = store.root.join(".imported-notes");
    if mark.exists() || !folder.is_dir() {
        return 0;
    }
    let Some(space) = store.spaces().ok().and_then(|s| s.first().and_then(|x| x["id"].as_str().map(String::from))) else { return 0 };
    let target = store.root.join("spaces").join(&space).join("notes");
    let mut files = Vec::new();
    /// Собрать рекурсивно все .md-файлы папки.
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        log::trace!("core:system::walk({})", [crate::journal::arg("dir", &dir)].join(", "));
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out)
                } else if p.extension().is_some_and(|x| x == "md") {
                    out.push(p)
                }
            }
        }
    }
    walk(folder, &mut files);
    files.sort();
    let mut count = 0;
    for path in files {
        let rel = path.strip_prefix(folder).unwrap_or(&path);
        let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        if parts.iter().any(|p| p.starts_with('.')) {
            continue;
        }
        let Ok(mut body) = std::fs::read_to_string(&path) else { continue };
        if let Ok(images) = std::fs::read_dir(folder.join("images")) {
            for image in images.flatten().map(|e| e.path()).filter(|p| p.is_file()) {
                let name = image.file_name().unwrap().to_string_lossy().into_owned();
                if !body.contains(&name) {
                    continue;
                }
                let _ = std::fs::create_dir_all(target.join("img"));
                let safe = format!(
                    "old-{}",
                    name.chars().map(|c| if c.is_ascii() && (c.is_alphanumeric() || c == '.' || c == '-') { c } else { '-' }).collect::<String>()
                );
                let _ = std::fs::copy(&image, target.join("img").join(&safe));
                for link in [format!("../images/{name}"), format!("images/{name}"), name.clone()] {
                    body = body.replace(&format!("]({link})"), &format!("](img/{safe})"));
                }
            }
        }
        let stem = path.file_stem().unwrap().to_string_lossy().into_owned();
        let title = if parts.len() == 1 { stem } else { format!("{}: {stem}", parts[0]) };
        if store.add_note(&space, &title, &body).is_ok() {
            count += 1;
        }
    }
    let _ = std::fs::write(mark, "готово\n");
    count
}

pub(crate) fn replayable(method: &str) -> bool {
    log::trace!("core:system::replayable({})", [crate::journal::arg("method", &method)].join(", "));
    [billing::REPLAYABLE, project::REPLAYABLE, connections::REPLAYABLE].iter().any(|group| group.contains(&method))
}
