//! Всё, что в «Рабочем столе» касается самой системы: проекты, серверы и туннели, часы и счета,
//! процессы, переключатели, трей, уведомления и сигналы о срочном.

use crate::api::{args_obj, need, opt, text, text_or};
use crate::store::{to_text_indent, Obj, Store};
use crate::text::{norm_tags, pystr, swap_in, tag_pair, to_int, truthy};
use crate::{controls, proc, processes, projects, servers, signals, tunnels, work};
use crate::{Problem, Result};
use chrono::{Local, NaiveDateTime};
use fancy_regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Файлы со списками, которые переезжают из старой папки ~/.config/chernila в папку стола (см. adopt).
const FILES: [&str; 4] = ["projects.json", "servers.json", "tunnels.json", "work.json"];
/// Ключ, программа, её аргументы.
const APPS: [(&str, &str, &[&str]); 6] = [
    ("webstorm", "webstorm", &[]),
    ("goland", "goland", &[]),
    ("claude", "claude", &[]),
    ("claude-resume", "claude", &["--resume"]),
    ("codex", "codex", &[]),
    ("codex-resume", "codex", &["resume"]),
];
/// Допустимые расширения файла-значка для трея.
const ICON_EXT: [&str; 3] = [".png", ".svg", ".xpm"];
/// Сколько уведомлений хранится в журнале трея.
const TRAY_LIMIT: usize = 100;

/// Читают долго и ничего не пишут — их можно выполнять без общей очереди.
pub const SLOW: [&str; 10] = ["servers", "server_check", "processes", "controls", "signals", "notifications", "tray_icons", "disk", "health", "updates"];
/// Имена команд, которые принимает `System::call` (остальные — в MORE_CALLS).
pub const CALLS: [&str; 43] = [
    "servers",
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
    "project_open",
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
const MORE_CALLS: [&str; 7] = ["control_slide", "media", "launch", "disk", "health", "updates", "unit_restart"];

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
    CALLS.contains(&method) || MORE_CALLS.contains(&method)
}

/// Системная часть ядра: проекты, серверы, туннели, учёт работы, процессы, переключатели, значки трея и уведомления. Всё приходит одним входом `call(метод, аргументы)`.
pub struct System {
    root: PathBuf,
    home: PathBuf,
    lock: Mutex<()>,
    errors: Mutex<HashMap<String, String>>, // туннель -> почему не включился
    sample: Mutex<(HashMap<u32, processes::Sample>, Instant)>,
    hot: AtomicU32,
}

/// Запустить программу и не ждать её; ошибки запуска не считаются ошибкой команды.
fn spawn(program: &str, args: &[&str]) {
    log::debug!("запуск программы: {program} {}", args.join(" ").chars().take(200).collect::<String>());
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
        adopt(&root, &home);
        System {
            root,
            home,
            lock: Mutex::new(()),
            errors: Mutex::new(HashMap::new()),
            sample: Mutex::new((processes::processes(), Instant::now())),
            hot: AtomicU32::new(0),
        }
    }

    /// Путь файла в папке данных.
    fn file(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// Единая точка входа: проверяет имя команды, берёт общий замок (кроме долгих только читающих команд из SLOW) и передаёт команду нужной группе: проекты, серверы, учёт работы, система.
    pub fn call(&self, method: &str, args: &Value) -> Result<Value> {
        if !knows(method) {
            return Err(Problem::new("Неизвестная команда"));
        }
        let a = args_obj(args);
        let _guard = if SLOW.contains(&method) { None } else { Some(self.lock.lock().unwrap_or_else(|e| e.into_inner())) };
        // каждая группа знает свои методы и отвечает `None` на чужие
        for group in [Self::call_projects, Self::call_servers, Self::call_work, Self::call_system] {
            if let Some(value) = group(self, method, &a)? {
                return Ok(value);
            }
        }
        Err(Problem::new("Неизвестная команда"))
    }

    /// Вызовы: проекты и задачи для агентов.
    fn call_projects(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        let s = |key: &str| text(a, key);
        let done = Ok(Value::Null);
        let value = match method {
            "projects" => Ok(self.projects()),
            "project_add" => self.project_add(&s("path")?, &text_or(a, "name", ""), &text_or(a, "space", "")),
            "project_remove" => {
                let path = s("path")?;
                let items: Vec<_> = projects::load(&self.file("projects.json")).into_iter().filter(|p| p.path != path).collect();
                projects::save(&self.file("projects.json"), &items)?; // сама папка остаётся
                done
            }
            "project_space" => {
                let (path, space) = (s("path")?, s("space")?);
                let mut items = projects::load(&self.file("projects.json"));
                items.iter_mut().filter(|p| p.path == path).for_each(|p| p.space = Some(space.clone()));
                projects::save(&self.file("projects.json"), &items)?;
                done
            }
            "project_tags" => {
                let (path, tags) = (s("path")?, norm_tags(need(a, "tags")?));
                let mut items = projects::load(&self.file("projects.json"));
                items.iter_mut().filter(|p| p.path == path).for_each(|p| p.tags = tags.clone());
                projects::save(&self.file("projects.json"), &items)?;
                done
            }
            "tag_rename_system" => Ok(self.tag_rename_system(&s("old")?, &s("new")?)?.into()),
            "project_open" => self.project_open(&s("path")?, &s("what")?),
            "ask" => self.ask(&s("who")?, &s("space")?, &s("task")?),
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    /// Вызовы: сервера и туннели.
    fn call_servers(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        let s = |key: &str| text(a, key);
        let done = Ok(Value::Null);
        let value = match method {
            "servers" => Ok(self.servers()),
            "server_save" => self.server_save(&s("name")?, &s("server")?, &text_or(a, "note", ""), &text_or(a, "old", ""), opt(a, "tags")),
            "server_hide" => self.server_hide(&s("server")?),
            "server_unhide" => {
                let server = s("server")?;
                let items: Vec<_> = servers::load(&self.file("servers.json")).into_iter().filter(|x| !(x.server == server && x.hidden)).collect();
                servers::save(&self.file("servers.json"), &items)?;
                done
            }
            "server_remove" => {
                let (server, name) = (s("server")?, s("name")?);
                let items: Vec<_> = servers::load(&self.file("servers.json")).into_iter().filter(|x| (&x.server, &x.name) != (&server, &name)).collect();
                servers::save(&self.file("servers.json"), &items)?;
                done
            }
            "server_check" => {
                let server = s("server")?;
                self.known(&server)?;
                let (state, text) = servers::check(&server);
                Ok(json!({"state": state, "text": text}))
            }
            "server_connect" => {
                let server = s("server")?;
                self.known(&server)?;
                servers::connect(&server);
                done
            }
            "tunnel_parse" => Ok(tunnels::parse(&s("text")?)
                .map(|p| json!({"kind": p.kind, "server": p.server, "port": p.port, "target": p.target, "skipped": p.skipped}))
                .unwrap_or(Value::Null)),
            "tunnel_save" => self.tunnel_save(a),
            "tunnel_remove" => {
                let id = s("id")?;
                tunnels::stop(&self.tunnel(&id)?);
                let items: Vec<_> = tunnels::load(&self.file("tunnels.json")).into_iter().filter(|t| t.id != id).collect();
                tunnels::save(&self.file("tunnels.json"), &items)?;
                done
            }
            "tunnel_toggle" => self.tunnel_toggle(&s("id")?),
            "tunnel_terminal" => self.tunnel_terminal(&s("id")?),
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    /// Вызовы: клиенты, часы и счета.
    fn call_work(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        let s = |key: &str| text(a, key);
        let done = Ok(Value::Null);
        let value = match method {
            "work" => Ok(self.work()),
            "client_add" => {
                let text = s("text")?;
                let client = self.change(|d| Ok(work::add_client(d, &text)))?;
                match client {
                    Some(c) => Ok(c["id"].clone()),
                    None => Err(Problem::new("Укажите название клиента и ставку в час, например «ООО Пример 2000 ₽»")),
                }
            }
            "client_remove" => {
                let client = s("client")?;
                self.change(|d| {
                    if d.entries.iter().any(|e| e["client"] == client.as_str()) {
                        return Err(Problem::new("У клиента есть часы: удаление отменено"));
                    }
                    d.clients.retain(|c| c["id"] != client.as_str());
                    Ok(())
                })?;
                done
            }
            "timer_start" => {
                let (client, note) = (s("client")?, text_or(a, "note", ""));
                self.change(|d| {
                    let c = client_of(d, &client)?;
                    work::start(d, &c, &note, now(), &[]);
                    Ok(())
                })?;
                done
            }
            "timer_stop" => {
                self.change(|d| {
                    work::stop(d, now());
                    Ok(())
                })?;
                done
            }
            "hours_log" => {
                let (client, text) = (s("client")?, s("text")?);
                self.change(|d| {
                    let c = client_of(d, &client)?;
                    if !work::log(d, &c, &text, now()) {
                        return Err(Problem::new("Начните с часов: «1.5 что сделано», «1:30» или «45м»"));
                    }
                    Ok(())
                })?;
                done
            }
            "entry_remove" => {
                let id = s("id")?;
                self.change(|d| {
                    d.entries.retain(|e| e["id"] != id.as_str() || truthy(&e["invoice"]));
                    Ok(())
                })?;
                done
            }
            "invoice" => {
                let (client, folder) = (s("client")?, self.file("invoices"));
                let made = self.change(|d| {
                    let c = client_of(d, &client)?;
                    work::invoice(d, &c, now(), &folder)
                })?;
                made.map(|m| m["file"].clone()).ok_or_else(|| Problem::new("Нет завершённых часов без счёта"))
            }
            "invoice_paid" => {
                let id = s("id")?;
                self.change(|d| {
                    for item in d.invoices.iter_mut().filter(|i| i["id"] == id.as_str()) {
                        item["paid"] = Local::now().format("%Y-%m-%d").to_string().into();
                    }
                    Ok(())
                })?;
                done
            }
            "invoice_cancel" => {
                let id = s("id")?;
                self.change(|d| {
                    work::cancel_invoice(d, &id);
                    Ok(())
                })?;
                done
            }
            "invoice_open" => self.invoice_open(&s("id")?),
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    /// Вызовы: процессы, переключатели, значки и уведомления.
    fn call_system(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        let s = |key: &str| text(a, key);
        let done = Ok(Value::Null);
        let value = match method {
            "processes" => self.processes(),
            "disk" => Ok(crate::disk::report(&self.home)),
            "health" => Ok(crate::health::report()),
            "updates" => Ok(crate::health::updates()),
            "unit_restart" => crate::health::restart_user_unit(&s("name")?).map(|_| Value::Null).map_err(Problem),
            "end_process" => self.end_process(&s("name")?),
            "monitor" => {
                let program = if proc::which("btop").is_some() { "btop" } else { "htop" };
                if proc::which("terminator").is_some() && proc::which(program).is_some() {
                    spawn("terminator", &["-x", program]);
                }
                done
            }
            "controls" => Ok(self.controls()),
            "control_toggle" => {
                let (name, on) = (s("name")?, truthy(need(a, "on")?));
                if let Some(t) = controls::TOGGLES.iter().find(|t| t.name == name) {
                    let command = if on { t.on } else { t.off };
                    controls::run(command[0], &command[1..]);
                }
                done
            }
            "control_slide" => {
                let (name, value) = (s("name")?, to_int(need(a, "value")?)?);
                if let Some(sl) = controls::SLIDERS.iter().find(|x| x.name == name) {
                    (sl.write)(value.min(100).max(sl.low));
                }
                done
            }
            "media" => {
                let action = s("action")?;
                if ["previous", "play-pause", "next"].contains(&action.as_str()) {
                    controls::run("playerctl", &[&action]);
                }
                done
            }
            "launch" => {
                let name = s("name")?;
                if let Some((_, start)) = controls::launchers(&self.home).iter().find(|(label, _)| *label == name) {
                    controls::start(start);
                }
                done
            }
            "tray_icons" => Ok(self.tray_icons()),
            "tray_icon_set" => self.tray_icon_set(&text_or(a, "id", ""), &s("icon")?),
            "tray_icon_reset" => self.tray_icon_reset(&s("id")?),
            "notifications" => self.notifications(),
            // общая очередь уже занята в `call`: второй раз её брать нельзя, иначе вызов зависнет
            "notification_remove" => {
                let n = to_int(need(a, "n")?)?;
                let mut tray = self.tray_read();
                tray["items"] = Value::Array(tray["items"].as_array().cloned().unwrap_or_default().into_iter().filter(|i| i["n"] != n).collect());
                self.tray_write(&tray)?;
                done
            }
            "notifications_clear" => {
                let mut tray = self.tray_read();
                tray["items"] = json!([]);
                self.tray_write(&tray)?;
                let _ = proc::run(Command::new("makoctl").args(["dismiss", "-a"]), Duration::from_secs(3));
                done
            }
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    // --- проекты ---

    /// Список проектов с приложениями, которыми их можно открыть (зависит от установленных программ).
    fn projects(&self) -> Value {
        let found: HashMap<&str, Option<PathBuf>> = ["webstorm", "goland", "claude", "codex"].iter().map(|n| (*n, projects::find(&self.home, n))).collect();
        let mut apps: Vec<&str> = APPS.iter().filter(|(_, program, _)| found[program].is_some()).map(|(key, _, _)| *key).collect();
        if proc::which("terminator").is_some() {
            apps.push("terminal");
        } else {
            apps.retain(|a| *a == "webstorm" || *a == "goland");
        }
        if proc::which("pcmanfm-qt").is_some() {
            apps.push("files");
        }
        let home = self.home.to_string_lossy().into_owned();
        let items: Vec<Value> = projects::load(&self.file("projects.json"))
            .into_iter()
            .map(|p| {
                let mut o = to_obj(&p);
                o.insert("short".into(), p.path.replacen(&home, "~", 1).into());
                o.insert("exists".into(), Path::new(&p.path).is_dir().into());
                Value::Object(o)
            })
            .collect();
        json!({"apps": apps, "items": items})
    }

    /// Добавить папку в проекты; при заданном пространстве сразу привязывает к нему.
    fn project_add(&self, path: &str, name: &str, space: &str) -> Result<Value> {
        let file = self.file("projects.json");
        let mut items = projects::load(&file);
        let error = projects::add(&file, &self.home, &mut items, path, name);
        if !error.is_empty() {
            return Err(Problem::new(error));
        }
        if !space.is_empty() {
            if let Some(last) = items.last_mut() {
                last.space = Some(space.to_string());
            }
            projects::save(&file, &items)?;
        }
        Ok(Value::Null)
    }

    /// Тег в проектах, серверах, туннелях, клиентах и часах (стол с задачами и заметками переименовывает хранилище).
    fn tag_rename_system(&self, old: &str, new: &str) -> Result<usize> {
        let (old, new) = tag_pair(old, new)?;
        let mut changed = 0;
        let mut items = projects::load(&self.file("projects.json"));
        let n = items.iter_mut().map(|p| swap_in(&mut p.tags, &old, &new)).filter(|hit| *hit).count();
        if n > 0 {
            projects::save(&self.file("projects.json"), &items)?;
            changed += n;
        }
        let mut items = servers::load(&self.file("servers.json"));
        let n = items.iter_mut().map(|p| swap_in(&mut p.tags, &old, &new)).filter(|hit| *hit).count();
        if n > 0 {
            servers::save(&self.file("servers.json"), &items)?;
            changed += n;
        }
        let mut items = tunnels::load(&self.file("tunnels.json"));
        let n = items.iter_mut().map(|p| swap_in(&mut p.tags, &old, &new)).filter(|hit| *hit).count();
        if n > 0 {
            tunnels::save(&self.file("tunnels.json"), &items)?;
            changed += n;
        }
        let counted = self.change(|d| {
            let mut n = 0;
            for client in d.clients.iter_mut().filter(|c| c["tag"] == old.as_str()) {
                client["tag"] = new.clone().into();
                n += 1;
            }
            Ok(n + crate::text::swap_tag(&mut d.entries, &old, &new))
        })?;
        Ok(changed + counted)
    }

    /// Открыть проект в терминале, файловом менеджере или IDE; папка должна быть в списке проектов.
    fn project_open(&self, path: &str, what: &str) -> Result<Value> {
        if !projects::load(&self.file("projects.json")).iter().any(|p| p.path == path) || !Path::new(path).is_dir() {
            return Err(Problem::new("Папка не найдена в проектах"));
        }
        match what {
            "terminal" => projects::in_terminal(path, None, &[]),
            "files" => spawn("pcmanfm-qt", &[path]),
            _ => {
                let (program, args) = APPS.iter().find(|(key, _, _)| *key == what).map(|(_, p, a)| (Some(*p), *a)).unwrap_or((None, &[]));
                let found = program.and_then(|p| projects::find(&self.home, p)).ok_or_else(|| Problem::new("Программа не найдена"))?;
                if program == Some("webstorm") || program == Some("goland") {
                    spawn(&found.to_string_lossy(), &[path]);
                } else {
                    projects::in_terminal(path, Some(&found), &args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
                }
            }
        }
        Ok(Value::Null)
    }

    /// Терминал с claude или codex и текстом дела — в папке проекта этого пространства.
    fn ask(&self, who: &str, space: &str, task: &str) -> Result<Value> {
        let store = Store::new(&self.root)?;
        let found = store.tasks(space)?.into_iter().find(|t| t["id"] == task);
        let program = if who == "claude" || who == "codex" { projects::find(&self.home, who) } else { None };
        let (Some(found), Some(program), Some(_)) = (found, program, proc::which("terminator")) else {
            return Err(Problem::new("Не удалось: нет задачи, программы или terminator"));
        };
        let folder = projects::load(&self.file("projects.json"))
            .into_iter()
            .find(|p| p.space.as_deref() == Some(space) && Path::new(&p.path).is_dir())
            .map(|p| p.path)
            .unwrap_or_else(|| self.root.join("spaces").join(space).to_string_lossy().into_owned());
        projects::in_terminal(&folder, Some(&program), &["--".to_string(), found["title"].as_str().unwrap_or("").to_string()]);
        Ok(Value::Null)
    }

    // --- серверы и туннели ---

    /// Серверы: свои (servers.json, без скрытых) плюс найденные в ~/.ssh/config.
    fn servers(&self) -> Value {
        let mine = servers::load(&self.file("servers.json"));
        let mut own: Vec<Obj> = mine
            .iter()
            .filter(|s| !s.hidden)
            .map(|s| {
                let mut o = to_obj(s);
                o.insert("own".into(), true.into());
                o
            })
            .collect();
        let known: HashSet<&str> = mine.iter().map(|s| s.server.as_str()).collect();
        let mut config: Vec<Obj> = servers::from_config(&self.home)
            .into_iter()
            .filter(|n| !known.contains(n.as_str()))
            .map(|n| {
                let mut o = Obj::new();
                o.insert("name".into(), n.clone().into());
                o.insert("note".into(), "из ~/.ssh/config".into());
                o.insert("server".into(), n.into());
                o.insert("own".into(), false.into());
                o
            })
            .collect();
        let hidden: Vec<Value> = mine.iter().filter(|s| s.hidden).map(|s| json!({"name": s.name, "server": s.server})).collect();
        let errors = self.errors.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let lines: Vec<Value> = tunnels::load(&self.file("tunnels.json"))
            .into_iter()
            .map(|t| {
                let (mut state, mut text) = tunnels::status(&t);
                if state == "off" {
                    if let Some(error) = errors.get(&t.id) {
                        (state, text) = ("error".into(), error.clone());
                    }
                }
                let mut o = to_obj(&t);
                o.insert("state".into(), state.into());
                o.insert("text".into(), text.into());
                o.insert("describe".into(), tunnels::describe(&t).into());
                o.insert("command".into(), tunnels::command(&t, &["-N".to_string()]).join(" ").into());
                Value::Object(o)
            })
            .collect();
        for s in own.iter_mut().chain(config.iter_mut()) {
            let server = s["server"].as_str().unwrap_or("").to_string();
            s.insert("command".into(), format!("ssh {}", servers::destination(&server)).into());
        }
        let all: Vec<Value> = own.into_iter().chain(config).map(Value::Object).collect();
        json!({"servers": all, "tunnels": lines, "hidden": hidden})
    }

    /// Сохранить сервер (адрес user@host, имя, заметка, теги); `old` — прежний адрес при переименовании.
    fn server_save(&self, name: &str, server: &str, note: &str, old: &str, tags: Option<&Value>) -> Result<Value> {
        let address = servers::address(server);
        if address.is_empty() {
            return Err(Problem::new("Адрес: user@host, user@host:2222 или команда ssh"));
        }
        let file = self.file("servers.json");
        let mut items = servers::load(&file);
        let at = items.iter().position(|s| s.server == old);
        // теги не заданы — остаются прежние
        let kept = at.map(|i| items[i].tags.clone()).unwrap_or_default();
        let item = servers::Server {
            name: if name.trim().is_empty() { address.clone() } else { name.trim().to_string() },
            server: address.clone(),
            note: note.trim().to_string(),
            tags: tags.map(norm_tags).unwrap_or(kept),
            hidden: false,
        };
        match at {
            None => {
                items.push(item);
                // правка имени из ~/.ssh/config: прежняя строка убирается из списка, сам файл не трогаем
                if !old.is_empty() && old != address && servers::from_config(&self.home).iter().any(|n| n == old) {
                    items.push(servers::Server { name: old.into(), note: String::new(), server: old.into(), tags: vec![], hidden: true });
                }
            }
            Some(i) => items[i] = item,
        }
        servers::save(&file, &items)?;
        Ok(Value::Null)
    }

    /// Убирает из списка хост из ~/.ssh/config; сам файл остаётся как был.
    fn server_hide(&self, server: &str) -> Result<Value> {
        if !servers::from_config(&self.home).iter().any(|n| n == server) {
            return Err(Problem::new("Такого хоста нет в ~/.ssh/config"));
        }
        let file = self.file("servers.json");
        let mut items: Vec<_> = servers::load(&file).into_iter().filter(|s| s.server != server).collect();
        items.push(servers::Server { name: server.into(), note: String::new(), server: server.into(), tags: vec![], hidden: true });
        servers::save(&file, &items)?;
        Ok(Value::Null)
    }

    /// Проверка, что сервер есть среди своих или в ssh-конфиге.
    fn known(&self, server: &str) -> Result<()> {
        let mine = servers::load(&self.file("servers.json"));
        if !mine.iter().any(|s| s.server == server) && !servers::from_config(&self.home).iter().any(|n| n == server) {
            return Err(Problem::new("Сервер не найден в списке"));
        }
        Ok(())
    }

    /// Туннель по ключу или ошибка «Туннель не найден».
    fn tunnel(&self, key: &str) -> Result<tunnels::Tunnel> {
        tunnels::load(&self.file("tunnels.json")).into_iter().find(|t| t.id == key).ok_or_else(|| Problem::new("Туннель не найден"))
    }

    /// Создать или изменить SSH-туннель (имя, заметка, вид, порт, сервер, цель, теги); при изменении работающий туннель останавливается, настройки проверяются до записи.
    fn tunnel_save(&self, a: &Obj) -> Result<Value> {
        let file = self.file("tunnels.json");
        let old = text_or(a, "old", "");
        let kind = text_or(a, "kind", "L");
        let before = tunnels::load(&file).into_iter().find(|t| t.id == old);
        let item = tunnels::Tunnel {
            id: if old.is_empty() { crate::store::new_id()[..8].to_string() } else { old.clone() },
            name: text(a, "name")?.trim().to_string(),
            note: text_or(a, "note", "").trim().to_string(),
            kind: kind.clone(),
            server: text(a, "server")?.trim().to_string(),
            port: pystr(need(a, "port")?).trim().to_string(),
            target: if kind == "D" { String::new() } else { text_or(a, "target", "").trim().to_string() },
            tags: opt(a, "tags").map(norm_tags).unwrap_or_else(|| before.map(|b| b.tags).unwrap_or_default()),
        };
        if !tunnels::KINDS.iter().any(|(k, _)| *k == kind) {
            return Err(Problem::new("Неизвестный вид туннеля"));
        }
        let error = tunnels::problem(&item);
        if !error.is_empty() {
            return Err(Problem::new(error));
        }
        let mut items = tunnels::load(&file);
        match items.iter().position(|t| t.id == item.id) {
            None => items.push(item),
            Some(i) => {
                tunnels::stop(&items[i]); // настройки изменились
                items[i] = item;
            }
        }
        tunnels::save(&file, &items)?;
        Ok(Value::Null)
    }

    /// Включить туннель или выключить, если он уже работает или ждёт; причина неудачного запуска запоминается.
    fn tunnel_toggle(&self, id: &str) -> Result<Value> {
        let t = self.tunnel(id)?;
        let mut errors = self.errors.lock().unwrap_or_else(|e| e.into_inner());
        errors.remove(id);
        if matches!(tunnels::status(&t).0.as_str(), "on" | "wait") {
            tunnels::stop(&t);
        } else {
            let error = tunnels::start(&t);
            if !error.is_empty() {
                errors.insert(id.to_string(), error);
            }
        }
        Ok(Value::Null)
    }

    /// Остановить туннель и открыть то же подключение в терминале, чтобы ввести пароль или подтвердить ключ вручную.
    fn tunnel_terminal(&self, id: &str) -> Result<Value> {
        let t = self.tunnel(id)?;
        tunnels::stop(&t);
        let mut options = tunnels::ssh_options();
        if let Some(at) = options.iter().position(|o| o == "BatchMode=yes") {
            options.drain(at - 1..=at);
        }
        if proc::which("terminator").is_some() {
            let command = tunnels::command(&t, &options);
            let mut args = vec!["-x"];
            args.extend(command.iter().map(String::as_str));
            spawn("terminator", &args);
        }
        Ok(Value::Null)
    }

    // --- часы и счета ---

    /// Учёт работы: клиенты с итогами, записи часов, счета.
    fn work(&self) -> Value {
        let data = work::load(&self.file("work.json"));
        let at = now();
        let spent = |e: &Value| work::clock(work::hours(e, at));
        let clients: Vec<Value> = data
            .clients
            .iter()
            .map(|c| {
                let mut o = c.as_object().cloned().unwrap_or_default();
                o.extend(work::totals(&data, c, at));
                o.insert("used".into(), data.entries.iter().any(|e| e["client"] == c["id"]).into());
                Value::Object(o)
            })
            .collect();
        let mut sorted: Vec<&Value> = data.entries.iter().collect();
        sorted.sort_by(|a, b| b["start"].as_str().cmp(&a["start"].as_str()));
        let entries: Vec<Value> = sorted
            .into_iter()
            .take(200)
            .map(|e| {
                let mut o = e.as_object().cloned().unwrap_or_default();
                o.insert("spent".into(), spent(e).into());
                Value::Object(o)
            })
            .collect();
        let running = work::running(&data).map(|e| {
            let mut o = e.as_object().cloned().unwrap_or_default();
            o.insert("spent".into(), spent(e).into());
            Value::Object(o)
        });
        json!({"clients": clients, "entries": entries, "invoices": data.invoices.iter().rev().collect::<Vec<_>>(), "running": running})
    }

    /// Прочитать work.json, применить действие и записать обратно.
    fn change<T>(&self, action: impl FnOnce(&mut work::Work) -> Result<T>) -> Result<T> {
        let file = self.file("work.json");
        let mut data = work::load(&file);
        let result = action(&mut data)?;
        work::save(&file, &data)?;
        Ok(result)
    }

    /// Открыть счёт; только свои .md-файлы из папок счетов, чужие пути отклоняются.
    fn invoice_open(&self, id: &str) -> Result<Value> {
        let data = work::load(&self.file("work.json"));
        let path = data.invoices.iter().find(|i| i["id"] == id).and_then(|b| b["file"].as_str()).map(PathBuf::from);
        // открываем только свои .md: список мог прийти из репозитория
        let allowed: Vec<PathBuf> = [self.file("invoices"), self.home.join("Documents/chernila-счета")].iter().filter_map(|p| p.canonicalize().ok()).collect();
        let ok = path.as_ref().is_some_and(|p| {
            p.extension().is_some_and(|e| e == "md")
                && p.is_file()
                && p.canonicalize().ok().and_then(|r| r.parent().map(Path::to_path_buf)).is_some_and(|d| allowed.contains(&d))
        });
        if !ok {
            return Err(Problem::new("Файл счёта не найден"));
        }
        spawn("xdg-open", &[&path.unwrap().to_string_lossy()]);
        Ok(Value::Null)
    }

    // --- процессы и переключатели ---

    /// Процессы, которые нельзя завершать из стола: сам стол и список processes::KEEP.
    fn keep(name: &str) -> bool {
        processes::KEEP.contains(&name) || name == "chernila-desk" || name.starts_with("WebKit")
        // WebKit — это сам стол
    }

    /// Процессы, сгруппированные по имени, с загрузкой процессора с прошлого замера; замер обновляется не чаще раза в секунду.
    fn processes(&self) -> Result<Value> {
        let current = processes::processes();
        let moment = Instant::now();
        let mut sample = self.sample.lock().unwrap_or_else(|e| e.into_inner());
        let seconds = moment.duration_since(sample.1).as_secs_f64();
        let mut groups = processes::summarize(&sample.0, &current, seconds);
        if seconds > 1.0 {
            *sample = (current, moment);
        }
        drop(sample);
        let meminfo = std::fs::read_to_string("/proc/meminfo")?;
        let info: HashMap<&str, u64> = meminfo
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once(':')?;
                Some((k, v.split_whitespace().next()?.parse::<u64>().ok()? * 1024))
            })
            .collect();
        let total = info.get("MemTotal").copied().unwrap_or(0);
        let used = total.saturating_sub(info.get("MemAvailable").copied().unwrap_or(0));
        let cpu = groups.iter().map(|g| g.cpu).sum::<f64>().min(100.0);
        groups.sort_by(|a, b| (b.cpu, b.memory).partial_cmp(&(a.cpu, a.memory)).unwrap_or(std::cmp::Ordering::Equal));
        let mut top = groups.clone();
        top.sort_by_key(|a| std::cmp::Reverse(a.memory));
        let mut chosen: Vec<&processes::Group> = Vec::new();
        for g in groups.iter().take(40).chain(top.iter().take(40)) {
            if !chosen.iter().any(|c| c.name == g.name) {
                chosen.push(g);
            }
        }
        let list: Vec<Value> =
            chosen.iter().map(|g| json!({"name": g.name, "cpu": g.cpu, "memory": g.memory, "count": g.pids.len(), "keep": Self::keep(&g.name)})).collect();
        Ok(json!({"cpu": cpu, "used": used, "total": total, "groups": list}))
    }

    /// Завершить все процессы с таким именем; защищённые (keep) завершать нельзя.
    fn end_process(&self, name: &str) -> Result<Value> {
        if Self::keep(name) {
            return Err(Problem::new("Эту программу удалить нельзя: без неё стол не работает"));
        }
        let pids: Vec<u32> = processes::processes().into_iter().filter(|(_, (n, _, _))| n == name).map(|(pid, _)| pid).collect();
        if pids.is_empty() {
            return Err(Problem::new("Уже завершено"));
        }
        processes::finish(name, &pids);
        Ok(Value::Null)
    }

    /// Состояния переключателей и ползунков и текущий трек плеера.
    fn controls(&self) -> Value {
        let playing = controls::output("playerctl", &["metadata", "--format", "{{title}}\n{{artist}}"]);
        let mut music: Vec<String> = playing.split('\n').map(String::from).collect();
        music.push(String::new());
        music.truncate(2);
        json!({
            "toggles": controls::TOGGLES.iter().map(|t| json!({"name": t.name, "on": (t.state)()})).collect::<Vec<_>>(),
            "sliders": controls::SLIDERS.iter().map(|s| json!({"name": s.name, "low": s.low, "value": (s.value)()})).collect::<Vec<_>>(),
            "music": music,
            "launchers": controls::launchers(&self.home).iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        })
    }

    // --- значки в панели (трее waybar): замены иконок лежат в отдельном файле, который подключён к конфигу waybar

    /// Файл замен значков трея для waybar: ~/.config/waybar/chernila-tray.jsonc.
    fn bar_file(&self) -> PathBuf {
        self.home.join(".config/waybar/chernila-tray.jsonc")
    }

    /// Прочитать замены значков из файла waybar (строки-комментарии отбрасываются).
    fn bar_read(&self) -> Vec<(String, String)> {
        let Ok(text) = std::fs::read_to_string(self.bar_file()) else { return vec![] };
        let body: String = text.split_inclusive('\n').filter(|l| !l.trim_start().starts_with("//")).collect();
        match serde_json::from_str::<Value>(&body).ok().and_then(|v| v["tray"]["icons"].as_object().cloned()) {
            Some(icons) => icons.iter().map(|(k, v)| (k.clone(), pystr(v))).collect(),
            None => vec![],
        }
    }

    /// Подключён ли этот файл в конфиге waybar.
    fn bar_included(&self) -> bool {
        std::fs::read_to_string(self.home.join(".config/waybar/config.jsonc")).is_ok_and(|t| t.contains("chernila-tray.jsonc"))
    }

    /// Записать замены значков в файл waybar; файл целиком принадлежит столу.
    fn bar_write(&self, icons: &[(String, String)]) -> Result<()> {
        let path = self.bar_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let map: Obj = icons.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))).collect();
        let body = to_text_indent(&json!({"tray": {"icons": map}}), b"    ")?;
        std::fs::write(
            &path,
            format!(
                "// chernila: замены значков в трее, файл переписывает «Рабочий стол» (Настройки → Значки в панели)\n{}",
                body.trim_end_matches('\n').to_string() + "\n"
            ),
        )?;
        log::info!("значки трея записаны: {} замен", icons.len());
        if self.bar_included() {
            let _ = proc::run(Command::new("pkill").args(["-SIGUSR2", "-x", "waybar"]), Duration::from_secs(3)); // waybar перечитывает конфиг
            log::debug!("waybar просили перечитать конфиг");
        }
        Ok(())
    }

    /// Вызвать `busctl --user` с ограничением в 3 секунды; пустая строка, если ответа нет.
    fn bus(args: &[&str]) -> String {
        let mut all = vec!["--user"];
        all.extend(args);
        match proc::run(Command::new("busctl").args(&all), Duration::from_secs(3)) {
            Ok(Some(out)) => out.stdout,
            Ok(None) | Err(_) => {
                log::warn!("busctl {}: нет ответа", args.iter().take(2).copied().collect::<Vec<_>>().join(" "));
                String::new()
            }
        }
    }

    /// Что сейчас лежит в трее: [{id, title, native}] (по данным StatusNotifier).
    fn bar_live(&self) -> Vec<Obj> {
        let listed = Self::bus(&[
            "get-property",
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
            "RegisteredStatusNotifierItems",
        ]);
        let mut found = Vec::new();
        for entry in QUOTED.captures_iter(&listed).flatten().map(|c| c[1].to_string()) {
            let (dest, rest) = entry.split_once('/').map(|(d, r)| (d.to_string(), r.to_string())).unwrap_or((entry.clone(), String::new()));
            let path = if rest.is_empty() { "/StatusNotifierItem".to_string() } else { format!("/{rest}") };
            let prop = |name: &str| {
                let out = Self::bus(&["get-property", &dest, &path, "org.kde.StatusNotifierItem", name]);
                LAST_QUOTED.captures(&out).ok().flatten().map(|c| c[1].to_string()).unwrap_or_default()
            };
            let (id, title, native) = (prop("Id"), prop("Title"), prop("IconName"));
            if !id.is_empty() {
                let mut o = Obj::new();
                o.insert("title".into(), if title.is_empty() { id.clone() } else { title }.into());
                o.insert("id".into(), id.into());
                o.insert("native".into(), native.into());
                found.push(o);
            }
        }
        // порядок полей как в Python: id, title, native
        found
            .into_iter()
            .map(|o| {
                let mut r = Obj::new();
                for k in ["id", "title", "native"] {
                    r.insert(k.into(), o[k].clone());
                }
                r
            })
            .collect()
    }

    /// Приложения в трее: запущенные сейчас и те, у кого есть замена значка; с заменой, признаком «запущено», библиотекой своих значков и сведениями о файле waybar.
    fn tray_icons(&self) -> Value {
        let own = self.bar_read();
        let live = self.bar_live();
        let seen: HashSet<String> = live.iter().map(|i| i["id"].as_str().unwrap_or("").to_string()).collect();
        let mut items: Vec<Value> = live
            .into_iter()
            .map(|mut item| {
                let id = item["id"].as_str().unwrap_or("").to_string();
                item.insert("icon".into(), own.iter().find(|(k, _)| *k == id).map(|(_, v)| v.clone()).unwrap_or_default().into());
                item.insert("running".into(), true.into());
                Value::Object(item)
            })
            .collect();
        items.extend(own.iter().filter(|(k, _)| !seen.contains(k)).map(|(k, v)| json!({"id": k, "title": k, "native": "", "icon": v, "running": false})));
        let folder = self.home.join(".config/sway/chernila/icons");
        let mut library: Vec<String> = std::fs::read_dir(&folder)
            .map(|r| {
                r.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| ICON_EXT.contains(&format!(".{}", x.to_string_lossy()).as_str())))
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        library.sort();
        json!({"items": items, "library": library, "included": self.bar_included(), "file": self.bar_file().to_string_lossy()})
    }

    /// Проверить значок: путь к файлу (png, svg, xpm) или имя из темы.
    fn icon_value(&self, icon: &str) -> Result<String> {
        let icon = icon.trim();
        if icon.is_empty() {
            return Err(Problem::new("Укажите файл с картинкой или имя иконки из темы"));
        }
        if icon.contains('/') || icon.starts_with('~') {
            let path = projects::abspath(icon, &self.home);
            let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
            if !path.is_file() || !ICON_EXT.contains(&ext.as_str()) {
                return Err(Problem::new("Нужен существующий файл .png, .svg или .xpm"));
            }
            return Ok(path.to_string_lossy().into_owned());
        }
        if !ICON_NAME.is_match(icon).unwrap_or(false) {
            return Err(Problem::new("Имя иконки: буквы, цифры, точка и дефис"));
        }
        Ok(icon.to_string())
    }

    /// Задать замену значка приложения в трее.
    fn tray_icon_set(&self, id: &str, icon: &str) -> Result<Value> {
        if !APP_ID.is_match(id).unwrap_or(false) {
            return Err(Problem::new("Неизвестное приложение"));
        }
        let value = self.icon_value(icon)?;
        let mut icons = self.bar_read();
        match icons.iter_mut().find(|(k, _)| k == id) {
            Some(entry) => entry.1 = value,
            None => icons.push((id.to_string(), value)),
        }
        self.bar_write(&icons)?;
        Ok(Value::Null)
    }

    /// Убрать замену значка приложения.
    fn tray_icon_reset(&self, id: &str) -> Result<Value> {
        let mut icons = self.bar_read();
        let before = icons.len();
        icons.retain(|(k, _)| k != id);
        if icons.len() != before {
            self.bar_write(&icons)?;
        }
        Ok(Value::Null)
    }

    // --- трей уведомлений: журнал того, что показал mako (у него самого история короткая и без времени)

    /// Файл журнала уведомлений рядом с конфигом стола.
    fn tray_file(&self) -> PathBuf {
        crate::config::config_file().with_file_name("notifications.json")
    }

    /// Список уведомлений от mako (`makoctl list` или `history`); пустой, если mako не отвечает.
    fn mako(command: &str) -> Vec<Value> {
        match proc::run(Command::new("makoctl").args([command, "-j"]), Duration::from_secs(3)) {
            Ok(Some(out)) => serde_json::from_str::<Value>(&out.stdout).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default(),
            _ => {
                log::warn!("makoctl {command}: нет ответа");
                vec![]
            }
        }
    }

    /// Прочитать журнал уведомлений; нет файла — пустой журнал.
    fn tray_read(&self) -> Value {
        match std::fs::read_to_string(self.tray_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            Some(v) if v.is_object() => v,
            _ => json!({"last": 0, "next": 1, "items": []}),
        }
    }

    /// Записать журнал уведомлений.
    fn tray_write(&self, tray: &Value) -> Result<()> {
        let path = self.tray_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, crate::config::to_text_spaced(tray)? + "\n")?;
        Ok(())
    }

    /// Дописать в свой журнал новые уведомления из mako (хранится TRAY_LIMIT последних) и вернуть журнал, новые сверху. Номер последнего учтённого запоминается; если mako перезапускали и нумерация пошла заново, счёт сбрасывается.
    fn notifications(&self) -> Result<Value> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut tray = self.tray_read();
        let first = !self.tray_file().exists();
        let mut seen: Vec<(i64, Value)> = Vec::new();
        for item in Self::mako("list").into_iter().chain(Self::mako("history")) {
            if let Some(id) = item["id"].as_i64() {
                seen.retain(|(i, _)| *i != id);
                seen.push((id, item));
            }
        }
        seen.sort_by_key(|(i, _)| *i);
        let newest = seen.last().map(|(i, _)| *i);
        if newest.is_some_and(|n| n < tray["last"].as_i64().unwrap_or(0)) {
            tray["last"] = 0.into(); // mako перезапускали: номера пошли заново
        }
        let last = tray["last"].as_i64().unwrap_or(0);
        let fresh: Vec<&Value> = seen.iter().filter(|(i, _)| *i > last).map(|(_, v)| v).collect();
        let when = if first { Value::Null } else { Local::now().format("%Y-%m-%dT%H:%M:%S").to_string().into() };
        let mut next = tray["next"].as_i64().unwrap_or(1);
        let mut items = tray["items"].as_array().cloned().unwrap_or_default();
        let field = |item: &Value, key: &str| item.get(key).filter(|v| truthy(v)).map(pystr).unwrap_or_default();
        for item in &fresh {
            items.push(json!({"n": next, "app": field(item, "app_name"), "summary": field(item, "summary"), "body": field(item, "body").trim(),
                              "urgency": field(item, "urgency"), "time": when}));
            next += 1;
        }
        if !fresh.is_empty() {
            tray["last"] = newest.unwrap_or(0).into();
            tray["next"] = next.into();
            let keep_from = items.len().saturating_sub(TRAY_LIMIT);
            tray["items"] = Value::Array(items.split_off(keep_from));
            self.tray_write(&tray)?;
        }
        Ok(json!({"items": tray["items"].as_array().cloned().unwrap_or_default().into_iter().rev().collect::<Vec<_>>()}))
    }

    // --- срочное ---

    /// board — дела всех пространств; возвращает [{level, key, title, why, kind, data}].
    pub fn signals(&self, board: &[Value]) -> Vec<Value> {
        let at = now();
        let mut state = signals::read_system(&self.home, &self.file("tunnels.json"));
        let temp_hot = state.temp.unwrap_or(0) >= 85;
        let count = if temp_hot {
            self.hot.fetch_add(1, Ordering::SeqCst) + 1
        } else {
            self.hot.store(0, Ordering::SeqCst);
            0
        };
        state.hot = count >= 6;
        state.work = work::load(&self.file("work.json"));
        // у дела без часа срок — конец дня
        let dated: Vec<Value> = board
            .iter()
            .filter(|t| truthy(&t["due"]))
            .map(|t| {
                let mut t = t.clone();
                let due = t["due"].as_str().unwrap_or("").to_string();
                t["due"] = if due.contains('T') { due } else { format!("{due}T23:59") }.into();
                t
            })
            .collect();
        signals::signals(&dated, &state, at)
            .into_iter()
            .map(|s| {
                let mut item = json!({"level": s.level, "key": s.key, "title": s.title, "why": s.why, "kind": s.kind.name()});
                if let signals::Kind::Task(t) = &s.kind {
                    item["data"] = json!({"space": t["space"], "id": t["id"]});
                }
                item
            })
            .collect()
    }
}

/// Клиент учёта работы по ключу или ошибка «Клиент не найден».
fn client_of(data: &work::Work, key: &str) -> Result<Value> {
    data.clients.iter().find(|c| c["id"] == key).cloned().ok_or_else(|| Problem::new("Клиент не найден"))
}

/// Копирует прежние списки в папку стола (один раз) и дальше работает с копиями.
pub fn adopt(root: &Path, home: &Path) {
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
    let mark = store.root.join(".imported-notes");
    if mark.exists() || !folder.is_dir() {
        return 0;
    }
    let Some(space) = store.spaces().ok().and_then(|s| s.first().and_then(|x| x["id"].as_str().map(String::from))) else { return 0 };
    let target = store.root.join("spaces").join(&space).join("notes");
    let mut files = Vec::new();
    /// Собрать рекурсивно все .md-файлы папки.
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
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
