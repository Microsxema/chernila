//! Окно, веб-интерфейс и мост: то, что в Python-версии делает app.py.

use crate::{runtime, thumbs};
use base64::Engine;
use chernila_core::api::{Api, SLOW};
use chernila_core::system::{self, System};
use chernila_core::{config, journal, Problem};
use gio::prelude::*;
use gtk::prelude::*;
use gtk_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use serde_json::{json, Value};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use javascriptcore::ValueExt;
use webkit2gtk::{
    NavigationPolicyDecisionExt, PolicyDecisionExt, URIRequestExt, LoadEvent, NavigationPolicyDecision, PolicyDecisionType, URISchemeRequestExt, UserContentManager, UserContentManagerExt, WebContext,
    WebContextExt, WebView, WebViewExt,
};

enum Msg {
    Lower,
    Script(String),
    Sway(String),
}

/// Где лежат файлы интерфейса: $CHERNILA_UI или папка рядом с установленным столом.
fn ui_dir() -> PathBuf {
    std::env::var_os("CHERNILA_UI")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config/sway/chernila/desk-app/ui"))
}

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("html") => "text/html",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() + 0 && i + 2 <= bytes.len() - 1 + 0 {
            if let Ok(v) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// desk://app/… — файлы интерфейса, desk://data/… — картинки из папки данных,
/// desk://thumb/<ширина>/… — их уменьшенные копии.
fn locate(api: &Api, uri: &str) -> Result<PathBuf, Problem> {
    let missing = || Problem::new("нет");
    let rest = uri.strip_prefix("desk://").ok_or_else(missing)?;
    let (host, path) = rest.split_once('/').ok_or_else(missing)?;
    let path = percent_decode(path.split(['?', '#']).next().unwrap_or(""));
    let is_image = |p: &str| [".png", ".jpg", ".gif", ".webp"].iter().any(|e| p.to_lowercase().ends_with(e));
    match host {
        "app" if [".html", ".js", ".css"].iter().any(|e| path.ends_with(e)) => {
            let base = ui_dir().canonicalize().map_err(|_| missing())?;
            let file = base.join(&path).canonicalize().map_err(|_| missing())?;
            if file.starts_with(&base) { Ok(file) } else { Err(missing()) } // наружу из папки интерфейса не выходим
        }
        "data" if is_image(&path) => api.store.file(&path),
        "thumb" if is_image(&path) => {
            let (width, rest) = path.split_once('/').ok_or_else(missing)?;
            thumbs::thumb(&api.store, width.parse().map_err(|_| missing())?, rest)
        }
        _ => Err(missing()),
    }
}

pub struct Desk {
    api: Arc<Api>,
    system: Arc<System>,
    notified: Arc<Mutex<HashSet<String>>>,
    window: gtk::Window,
    view: WebView,
    sender: glib::Sender<Msg>,
    raised: Cell<bool>,
    raised_at: Cell<Instant>,
    layer: bool,
    test: bool,
}

pub fn run(root: PathBuf, window_mode: bool, test_script: Option<String>, lock: Option<std::fs::File>) {
    // пока стол не готов, поиск и переключение не должны его убить
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        libc::signal(libc::SIGUSR2, libc::SIG_IGN);
    }
    gtk::init().expect("GTK не запустился");
    let api = match Api::new(&root) {
        Ok(api) => Arc::new(api),
        Err(e) => {
            log::error!("папка данных не открылась: {e}");
            eprintln!("Папка данных не открылась: {e}");
            return;
        }
    };
    let system = Arc::new(System::new(&root));
    let (sender, receiver) = glib::MainContext::channel::<Msg>(glib::Priority::DEFAULT);

    let context = WebContext::new_ephemeral();
    {
        let api = api.clone();
        context.register_uri_scheme("desk", move |request| {
            let uri = request.uri().map(|u| u.to_string()).unwrap_or_default();
            match locate(&api, &uri).and_then(|p| std::fs::read(&p).map(|d| (p, d)).map_err(|e| Problem::new(e.to_string()))) {
                Ok((path, data)) => {
                    let len = data.len() as i64;
                    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_owned(data));
                    request.finish(&stream, len, Some(mime(&path)));
                }
                Err(_) => request.finish_error(&mut glib::Error::new(gio::IOErrorEnum::NotFound, "нет такого файла")),
            }
        });
    }
    let manager = UserContentManager::new();
    manager.register_script_message_handler("desk");
    let view = WebView::builder().web_context(&context).user_content_manager(&manager).build();
    view.set_background_color(&gdk::RGBA::new(0.11, 0.106, 0.102, 1.0));
    view.connect_context_menu(|_, _, _, _| true);
    view.connect_decide_policy(|_, decision, kind| {
        if kind == PolicyDecisionType::Response {
            return false;
        }
        let uri = decision.clone().downcast::<NavigationPolicyDecision>().ok().and_then(|d| d.navigation_action()).and_then(|a| a.request()).and_then(|r| r.uri());
        if uri.is_some_and(|u| u.starts_with("desk://app/")) {
            return false;
        }
        decision.ignore(); // наружу из стола не уходим
        true
    });
    view.connect_web_process_terminated(|_, why| log::error!("веб-процесс завершился: {why:?}"));
    view.connect_load_failed(|_, _, uri, error| {
        log::error!("не загрузилось {uri}: {error}");
        false
    });

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("Рабочий стол");
    let layer = !window_mode;
    if window_mode {
        window.set_default_size(1600, 1000);
        window.connect_destroy(|_| gtk::main_quit());
    } else {
        window.init_layer_shell();
        window.set_namespace("chernila-desk");
        window.set_layer(Layer::Bottom);
        for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
            window.set_anchor(edge, true);
        }
        window.set_keyboard_mode(KeyboardMode::OnDemand);
    }
    let desk = Rc::new(Desk {
        api: api.clone(),
        system,
        notified: Arc::new(Mutex::new(HashSet::new())),
        window: window.clone(),
        view: view.clone(),
        sender: sender.clone(),
        raised: Cell::new(false),
        raised_at: Cell::new(Instant::now()),
        layer,
        test: test_script.is_some(),
    });
    {
        let desk = desk.clone();
        receiver.attach(None, move |msg| {
            match msg {
                Msg::Lower => desk.lower(),
                Msg::Script(code) => desk.script_now(&code),
                Msg::Sway(line) => desk.left(&line),
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let desk = desk.clone();
        manager.connect_script_message_received(Some("desk"), move |_, result| {
            if let Some(text) = result.js_value().map(|v| v.to_str().to_string()) {
                desk.received(&text);
            }
        });
    }
    if layer {
        // SIGUSR1 занят самим WebKit (сборка мусора)
        let d = desk.clone();
        glib::unix_signal_add_local(libc::SIGUSR2, move || {
            d.toggle();
            glib::ControlFlow::Continue
        });
        let d = desk.clone();
        glib::unix_signal_add_local(libc::SIGHUP, move || {
            d.search();
            glib::ControlFlow::Continue
        });
        let d = desk.clone();
        glib::unix_signal_add_local(libc::SIGWINCH, move || {
            log::debug!("сигнал: перечитать холст");
            d.script("window.desk && window.desk.reload()");
            glib::ControlFlow::Continue
        });
        let tx = sender.clone();
        std::thread::Builder::new().name("sway".into()).spawn(move || watch(tx)).ok();
    }
    {
        let api = api.clone();
        std::thread::Builder::new().name("thumbs".into()).spawn(move || thumbs::warm(&api.store)).ok();
    }
    system::import_notes(&api.store, &PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Notes"));
    view.set_zoom_level(config::settings().get("zoom").and_then(Value::as_f64).unwrap_or(1.0));
    window.add(&view);
    window.show_all();
    if let Some(script) = test_script {
        let source = std::fs::read_to_string(&script).unwrap_or_default();
        view.connect_load_changed(move |v, event| {
            if event == LoadEvent::Finished {
                v.run_javascript(&source, None::<&gio::Cancellable>, |_| {});
            }
        });
        view.connect_title_notify(|v| {
            let title = v.title().map(|t| t.to_string()).unwrap_or_default();
            if title.starts_with("test:") {
                println!("{title}");
                if !title.starts_with("test:shot:") {
                    gtk::main_quit();
                }
            }
        });
    }
    view.load_uri("desk://app/index.html");
    if let Some(mut file) = lock {
        use std::io::Write;
        let _ = file.set_len(0);
        let _ = write!(file, "{}", std::process::id());
        let _ = file.flush();
        std::mem::forget(file); // замок держится, пока жив процесс
    }
    gtk::main();
}

/// Поднятый стол не должен застревать: другой рабочий стол или новое окно его опускают.
fn watch(tx: glib::Sender<Msg>) {
    let Ok(mut child) = Command::new("swaymsg").args(["-r", "-m", "-t", "subscribe", r#"["workspace","window"]"#]).stdout(Stdio::piped()).spawn() else { return };
    use std::io::BufRead;
    for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
        if tx.send(Msg::Sway(line)).is_err() {
            break;
        }
    }
}

impl Desk {
    fn script_now(&self, code: &str) {
        self.view.run_javascript(code, None::<&gio::Cancellable>, |_| {});
    }

    /// Выполнить скрипт на странице (из любого места главного потока).
    fn script(&self, code: &str) {
        let _ = self.sender.send(Msg::Script(code.to_string()));
    }

    fn toggle(&self) {
        let raised = !self.raised.get();
        self.raised.set(raised);
        self.raised_at.set(Instant::now());
        self.window.set_layer(if raised { Layer::Top } else { Layer::Bottom });
        // поверх окон клавиатура целиком у стола, иначе Esc уходит в окно под ним
        self.window.set_keyboard_mode(if raised { KeyboardMode::Exclusive } else { KeyboardMode::OnDemand });
        if raised {
            self.view.grab_focus();
        }
        self.script(&format!("window.desk && window.desk.raised({raised})"));
        log::info!("стол {}", if raised { "поднят" } else { "опущен" });
    }

    fn lower(&self) {
        if self.raised.get() {
            self.toggle();
        }
    }

    fn search(&self) {
        log::info!("сигнал: поиск");
        if !self.raised.get() {
            self.toggle();
        }
        self.script("window.desk && window.desk.search()");
    }

    /// Событие sway: сразу после подъёма sway может вернуть фокус прежнему окну — это не уход.
    fn left(&self, line: &str) {
        let Ok(event) = serde_json::from_str::<Value>(line) else { return };
        let change = event["change"].as_str().unwrap_or("");
        if (event.get("current").is_some() && change == "focus") || change == "new" || (change == "focus" && self.raised_at.get().elapsed() > Duration::from_secs(1)) {
            self.lower();
        }
    }

    fn received(self: &Rc<Self>, text: &str) {
        let Ok(message) = serde_json::from_str::<Value>(text) else { return };
        let number = message["id"].as_i64().unwrap_or(0);
        let method = message["method"].as_str().unwrap_or("").to_string();
        let args = message.get("args").filter(|a| !a.is_null()).cloned().unwrap_or_else(|| json!({}));
        if SLOW.contains(&method.as_str()) || system::knows(&method) || method == "signals" {
            // git и проверки системы могут думать долго
            let (api, system, notified, tx, test) = (self.api.clone(), self.system.clone(), self.notified.clone(), self.sender.clone(), self.test);
            std::thread::Builder::new().name("запрос".into()).spawn(move || {
                let reply = answer(&number, &method, &args, || {
                    if method == "signals" {
                        signals_call(&api, &system, &notified, test)
                    } else if system::knows(&method) {
                        system.call(&method, &args)
                    } else {
                        api.call(&method, &args)
                    }
                });
                let _ = tx.send(Msg::Script(reply));
                if system::LOWERING.contains(&method.as_str()) {
                    let _ = tx.send(Msg::Lower); // окно, открытое из поднятого стола, не должно остаться под ним
                }
            }).ok();
        } else {
            let reply = answer(&number, &method, &args, || self.call(&method, &args));
            self.script_now(&reply);
        }
    }

    /// Вызовы, которым нужно окно или буфер обмена; остальное отвечает ядро.
    fn call(&self, method: &str, args: &Value) -> Result<Value, Problem> {
        let text = |key: &str| args.get(key).and_then(Value::as_str).unwrap_or("").to_string();
        match method {
            "log_copy" => {
                let lines = args.get("lines").and_then(Value::as_i64).unwrap_or(300);
                let body = journal::read(lines, args.get("level").and_then(Value::as_str).unwrap_or("debug"), &text("query"))["text"].as_str().unwrap_or("").to_string();
                pipe_to("wl-copy", &body);
                Ok(json!(body.lines().count()))
            }
            "set_setting" => {
                let done = self.api.call(method, args)?;
                self.view.set_zoom_level(config::settings().get("zoom").and_then(Value::as_f64).unwrap_or(1.0));
                Ok(done)
            }
            "set_folder" => {
                config::move_data(&self.api.store.root, &text("path"))?;
                glib::timeout_add_local_once(Duration::from_millis(600), restart);
                Ok(Value::Null)
            }
            "clipboard" => {
                let Some(image) = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).wait_for_image() else { return Ok(Value::Null) };
                Ok(match image.save_to_bufferv("png", &[]) {
                    Ok(data) => base64::engine::general_purpose::STANDARD.encode(data).into(),
                    Err(_) => Value::Null,
                })
            }
            "copy" => {
                gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD).set_text(&text("text"));
                Ok(Value::Null)
            }
            "open" => {
                let url = text("url");
                if !(url.starts_with("https://") || url.starts_with("http://")) {
                    return Err(Problem::new("Допустимы только ссылки http и https"));
                }
                let _ = chernila_core::proc::detached(Command::new("xdg-open").arg(&url));
                Ok(Value::Null)
            }
            "lower" => {
                self.lower();
                Ok(Value::Null)
            }
            "choose_folder" => Ok(self.choose_folder().map(Value::from).unwrap_or(Value::Null)),
            _ if Api::knows(method) => self.api.call(method, args),
            _ => Err(Problem::new(format!("Пока не перенесено в Rust: {method}"))),
        }
    }

    fn choose_folder(&self) -> Option<String> {
        let dialog = gtk::FileChooserDialog::with_buttons(Some("Папка проекта"), None::<&gtk::Window>, gtk::FileChooserAction::SelectFolder,
                                                          &[("Отмена", gtk::ResponseType::Cancel), ("Выбрать", gtk::ResponseType::Ok)]);
        dialog.set_current_folder(std::env::var_os("HOME").unwrap_or_default());
        self.lower(); // окно выбора не должно оказаться под столом
        let path = if dialog.run() == gtk::ResponseType::Ok { dialog.filename().map(|p| p.to_string_lossy().into_owned()) } else { None };
        dialog.close();
        path
    }
}

/// Срочное для значка и уведомлений; поверх окон — только то, что нельзя пропустить.
fn signals_call(api: &Api, system: &System, notified: &Mutex<HashSet<String>>, test: bool) -> Result<Value, Problem> {
    let found = system.signals(&api.store.board()?);
    let loud = config::settings().get("notify") != Some(&Value::Bool(false));
    let mut seen = notified.lock().unwrap_or_else(|e| e.into_inner());
    for item in &found {
        let key = item["key"].as_str().unwrap_or("").to_string();
        let kind = item["kind"].as_str().unwrap_or("");
        if loud && item["level"] == 2 && ["battery", "disk", "task"].contains(&kind) && !seen.contains(&key) && !test && chernila_core::proc::which("notify-send").is_some() {
            seen.insert(key);
            let _ = chernila_core::proc::detached(Command::new("notify-send").args(["-u", "critical", "--", item["title"].as_str().unwrap_or(""), item["why"].as_str().unwrap_or("")]));
        }
    }
    let keys: HashSet<String> = found.iter().filter_map(|i| i["key"].as_str().map(String::from)).collect();
    seen.retain(|k| keys.contains(k));
    Ok(Value::Array(found))
}

/// Ответ интерфейсу: скрипт, который вызовет `window.deskReply`; время и отказы идут в журнал.
fn answer(number: &i64, method: &str, args: &Value, call: impl FnOnce() -> Result<Value, Problem>) -> String {
    let started = Instant::now();
    let reply = match call() {
        Ok(value) => {
            let ms = started.elapsed().as_millis();
            if method != "log" {
                if journal::debugging() {
                    log::debug!("запрос {method} {} → {ms} мс, {}", journal::brief(args, 60), journal::size(&value));
                }
                if ms > 500 {
                    log::warn!("медленный запрос {method}: {ms} мс");
                }
            }
            json!({"ok": value})
        }
        Err(e) => {
            log::warn!("запрос {method} {} → отказ: {e}", if journal::debugging() { journal::brief(args, 60) } else { String::new() });
            json!({"error": e.0})
        }
    };
    format!("window.deskReply({number}, {reply})")
}

fn pipe_to(program: &str, text: &str) {
    use std::io::Write;
    if let Ok(mut child) = Command::new(program).stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

fn restart() {
    use std::os::unix::process::CommandExt;
    if let Ok(exe) = std::env::current_exe() {
        let error = Command::new(exe).args(std::env::args().skip(1)).exec();
        log::error!("не перезапустился: {error}");
    }
}

/// Снимок выделенной области становится стикером; работает и без запущенного стола.
pub fn shot(root: &Path) {
    let message = (|| -> Result<&'static str, String> {
        let area = Command::new("slurp").output().map_err(|e| e.to_string())?;
        if !area.status.success() {
            return Ok(""); // выделение отменили
        }
        let image = Command::new("grim").args(["-g", String::from_utf8_lossy(&area.stdout).trim(), "-"]).output().map_err(|e| e.to_string())?;
        if !image.status.success() {
            return Err("grim не снял экран".into());
        }
        let store = chernila_core::store::Store::new(root).map_err(|e| e.0)?;
        let spaces: Vec<String> = store.spaces().map_err(|e| e.0)?.iter().map(|s| s["id"].as_str().unwrap_or("").to_string()).collect();
        let current = std::fs::read_to_string(runtime("space")).unwrap_or_default();
        let space = if spaces.contains(&current) { current } else { spaces[0].clone() };
        store.add_sticker(&space, "", Some(&base64::engine::general_purpose::STANDARD.encode(&image.stdout))).map_err(|e| e.0)?;
        Ok("Снимок лежит на холсте")
    })();
    let text = match message {
        Ok("") => return,
        Ok(done) => done.to_string(),
        Err(e) => format!("Снимок не получился: {e}"),
    };
    let _ = Command::new("notify-send").args(["--", "Рабочий стол", &text]).spawn();
    if let Some(pid) = std::fs::read_to_string(runtime("app.lock")).ok().and_then(|t| t.trim().parse::<i32>().ok()) {
        let alive = std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains("chernila-desk"));
        if alive {
            unsafe { libc::kill(pid, libc::SIGWINCH) }; // перечитать холст
        }
    }
}
