//! «Рабочий стол» на GTK4: окно под окнами. Данные и логика — в chernila-core.
mod app;
mod drafts;
mod extras;
mod highlight;
mod icons;
mod loadstat;
mod mask;
mod math;
mod md;
mod media;
mod pages;
mod procstat;
mod shell;
mod state;
mod swaykeys;

use std::sync::Arc;
use std::time::{Duration, Instant};

use chernila_backend::Client;
use chernila_core::{config, journal};
use gtk4::prelude::*;
use gtk4::{gdk, glib, Application, ApplicationWindow};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// Создать главное окно стола: слой layer-shell под окнами на весь экран (в режиме `--window` обычное окно), стили, `App`, горячие сигналы и вспомогательные части.
fn build(app: &Application, window_mode: bool) {
    log::trace!("desk:main::build({})", [chernila_core::journal::arg("window_mode", &window_mode)].join(", "));
    let win = ApplicationWindow::new(app);
    win.add_css_class("desk");
    win.set_title(Some("Рабочий стол"));
    if window_mode {
        win.set_default_size(1600, 1000);
    } else {
        win.init_layer_shell();
        win.set_layer(Layer::Bottom);
        win.set_keyboard_mode(KeyboardMode::OnDemand);
        win.set_namespace(Some("chernila-desk"));
        for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
            win.set_anchor(edge, true);
        }
    }
    let css = gtk4::CssProvider::new();
    css.load_from_data(include_str!("style.css"));
    gtk4::style_context_add_provider_for_display(&gdk::Display::default().unwrap(), &css, gtk4::STYLE_PROVIDER_PRIORITY_USER + 1);

    let root = config::data_root();
    let backend = match std::env::current_exe().map_err(|e| e.to_string()).and_then(|path| {
        let client = Client::new(path.with_file_name("chernila-backend"), &root);
        client.call("ready", &serde_json::Value::Null)?;
        Ok(client)
    }) {
        Ok(client) => Arc::new(client),
        Err(e) => {
            log::error!("could not open the data store: {e}");
            let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
            panel.set_halign(gtk4::Align::Center);
            panel.set_valign(gtk4::Align::Center);
            panel.append(&gtk4::Label::new(Some(&format!("Не удалось открыть хранилище\n{e}"))));
            let retry = gtk4::Button::with_label("Повторить");
            let (app, old) = (app.clone(), win.clone());
            retry.connect_clicked(move |_| {
                build(&app, window_mode);
                old.close();
            });
            panel.append(&retry);
            win.set_child(Some(&panel));
            win.present();
            return;
        }
    };
    let desk = shell::new(&win, backend, !window_mode);
    if let Ok(start) = std::env::var("CHERNILA_START") {
        *desk.page.borrow_mut() = start; // для проверок: открыть сразу нужную страницу
    }
    desk.load_now(None);
    desk.refresh_alerts();
    {
        let wishes = desk.data.borrow()["wishes"].clone();
        std::thread::Builder::new().name("миниатюры".into()).spawn(move || media::warm(&root, &wishes)).ok();
    }

    let key = gtk4::EventControllerKey::new();
    key.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let d = desk.clone();
    key.connect_key_pressed(move |_, k, keycode, mods| {
        if k == gdk::Key::Escape {
            if d.modal_open() {
                d.close_modal();
            } else if d.page_name() == "search" {
                let back = d.back.borrow().clone();
                d.show(&back);
            }
            d.lower();
            return glib::Propagation::Stop;
        }
        let typing = gtk4::prelude::RootExt::focus(&d.window).is_some_and(|f| f.is::<gtk4::Text>() || f.is::<gtk4::TextView>());
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        // по месту клавиши, чтобы работало и в русской раскладке (коды evdev + 8)
        let is = |letter: gdk::Key, code: u32| k.to_lower() == letter || keycode == code;
        if ctrl && mods.contains(gdk::ModifierType::SHIFT_MASK) && is(gdk::Key::s, 39) {
            extras::toggle_stream(&d);
            return glib::Propagation::Stop;
        }
        if ctrl && is(gdk::Key::v, 55) && !d.modal_open() {
            match d.page_name().as_str() {
                "wish" if !typing => {
                    pages::paste_wish(&d);
                    return glib::Propagation::Stop;
                }
                "overview" if !typing => {
                    d.clipboard_image(|app, image| match image {
                        Some(i) => {
                            app.act("add_sticker", app.in_space(serde_json::json!({"image": i})));
                        }
                        None => app.toast("В буфере нет картинки", true),
                    });
                    return glib::Propagation::Stop;
                }
                // в редакторе обычная вставка текста остаётся; перехватываем только картинку
                "notes" if d.note_name.borrow().is_some() => {
                    let formats = gtk4::prelude::WidgetExt::display(&d.window).clipboard().formats();
                    if formats.contain_mime_type("image/png") || formats.contain_mime_type("image/jpeg") {
                        pages::insert_image(&d);
                        return glib::Propagation::Stop;
                    }
                }
                _ => {}
            }
        }
        if ctrl && is(gdk::Key::k, 45) {
            d.show("search");
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(key);
    let drop = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let d = desk.clone();
    drop.connect_drop(move |_, value, _, _| {
        let Ok(list) = value.get::<gdk::FileList>() else { return false };
        let files = list.files().iter().filter_map(|f| f.path()).collect();
        let d = d.clone();
        glib::idle_add_local_once(move || extras::drop_files(&d, files));
        true
    });
    win.add_controller(drop);
    extras::start(&desk);
    procstat::start();
    loadstat::start();

    if !window_mode {
        watch_signals(desk.clone());
        watch_data(desk.clone());
        watch_sway(desk.clone());
    }
    win.present();
}

/// События об изменениях папки данных: читаются в фоне, обработка идёт в главном цикле. При обрыве поток открывается заново.
pub(crate) fn watch_data(desk: std::rc::Rc<app::App>) {
    let backend = desk.backend.clone();
    glib::spawn_future_local(async move {
        loop {
            let b = backend.clone();
            let opened = gtk4::gio::spawn_blocking(move || b.events()).await;
            log::debug!("events: stream {}", if matches!(opened, Ok(Ok(_))) { "opened" } else { "did not open, retry in 3 s" });
            let Ok(Ok(mut events)) = opened else {
                glib::timeout_future(std::time::Duration::from_secs(3)).await;
                continue;
            };
            loop {
                let step = gtk4::gio::spawn_blocking(move || (events.wait(), events)).await;
                let Ok((batch, back)) = step else { break };
                events = back;
                match batch {
                    Ok(topics) => desk.on_events(&topics),
                    Err(e) => {
                        log::warn!("events: stream broken ({e}), reopening");
                        break;
                    }
                }
            }
            glib::timeout_future(std::time::Duration::from_secs(3)).await;
        }
    });
}

/// Сигналы приходят отдельному потоку (маска выставлена в main до запуска потоков GTK) и передаются в главный цикл.
fn watch_signals(desk: std::rc::Rc<app::App>) {
    let (tx, rx) = async_channel::unbounded::<i32>();
    std::thread::Builder::new()
        .name("сигналы".into())
        .spawn(move || unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            for s in [libc::SIGUSR2, libc::SIGHUP, libc::SIGWINCH] {
                libc::sigaddset(&mut set, s);
            }
            loop {
                let mut got = 0;
                if libc::sigwait(&set, &mut got) == 0 && tx.send_blocking(got).is_err() {
                    break;
                }
            }
        })
        .ok();
    glib::spawn_future_local(async move {
        while let Ok(signal) = rx.recv().await {
            match signal {
                libc::SIGUSR2 => {
                    log::debug!("signal SIGUSR2: toggle the desk");
                    desk.toggle()
                }
                libc::SIGHUP => {
                    log::debug!("signal SIGHUP: open search");
                    if !desk.raised.get() {
                        desk.toggle();
                    }
                    desk.show("search");
                }
                _ => {
                    log::debug!("signal SIGWINCH: reloading data");
                    desk.load(None)
                }
            }
        }
    });
}

/// Поднятый стол не должен застревать: другой рабочий стол или новое окно его опускают.
fn watch_sway(desk: std::rc::Rc<app::App>) {
    let (tx, rx) = async_channel::unbounded::<String>();
    std::thread::Builder::new()
        .name("sway".into())
        .spawn(move || {
            use std::io::BufRead;
            use std::process::{Command, Stdio};
            let Ok(mut child) = Command::new("swaymsg").args(["-r", "-m", "-t", "subscribe", r#"["workspace","window"]"#]).stdout(Stdio::piped()).spawn()
            else {
                return;
            };
            for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
                if tx.send_blocking(line).is_err() {
                    break;
                }
            }
        })
        .ok();
    glib::spawn_future_local(async move {
        while let Ok(line) = rx.recv().await {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let change = event["change"].as_str().unwrap_or("");
            let on_workspace = event.get("current").is_some();
            let switched = on_workspace && change == "focus" && event["current"]["name"] != event["old"]["name"];
            let other_window = !on_workspace && change == "focus" && desk.raised_at.get().elapsed() > Duration::from_secs(1);
            if switched || change == "new" || other_window {
                if desk.raised.get() {
                    log::info!("desk lowered by a sway event: {} {}", if event.get("current").is_some() { "workspace" } else { "window" }, change);
                }
                desk.lower();
            }
        }
    });
}

impl app::App {
    /// Поднять стол над окнами или опустить под них; клавиатура при подъёме целиком у стола.
    pub fn toggle(self: &std::rc::Rc<Self>) {
        log::debug!("desk:main::toggle");
        if !self.layer {
            return;
        }
        let raised = !self.raised.get();
        self.raised.set(raised);
        self.raised_at.set(Instant::now());
        self.window.set_layer(if raised { Layer::Top } else { Layer::Bottom });
        // поверх окон клавиатура целиком у стола, иначе Esc уходит в окно под ним
        self.window.set_keyboard_mode(if raised { KeyboardMode::Exclusive } else { KeyboardMode::OnDemand });
        // ветка git у проектов могла смениться, пока стол был опущен: список перечитывается при подъёме, без постоянного опроса
        if raised && self.page_name() == "projects" {
            self.redraw_page();
        }
        log::info!("desk {}", if raised { "raised" } else { "lowered" });
    }

    /// Опустить стол, если он поднят.
    pub fn lower(self: &std::rc::Rc<Self>) {
        if self.raised.get() {
            self.toggle();
        }
    }
}

/// Вход: блокирует сигналы, кроме одного потока; `--shot` делает снимок области; `--window` — обычное окно; второй экземпляр завершается, пока работает первый (замок на файле в $XDG_RUNTIME_DIR).
fn main() -> glib::ExitCode {
    // сигналы стола ловит один поток; у остальных они заблокированы
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for s in [libc::SIGUSR2, libc::SIGHUP, libc::SIGWINCH] {
            libc::sigaddset(&mut set, s);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
    }
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--shot") {
        extras::shot(&config::data_root());
        return glib::ExitCode::SUCCESS;
    }
    let window_mode = args.iter().any(|a| a == "--window");
    journal::setup(config::settings().get("debug") == Some(&serde_json::Value::Bool(true)));
    // слой под окнами нужен один
    let _lock = if window_mode {
        None
    } else {
        let path =
            std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()).unwrap_or_else(|| "/tmp".into())).join("chernila-app.lock");
        match std::fs::OpenOptions::new().create(true).append(true).read(true).open(path) {
            Ok(f) if f.try_lock().is_ok() => {
                use std::io::Write;
                let mut g = &f;
                let _ = f.set_len(0);
                let _ = write!(g, "{}", std::process::id());
                Some(f)
            }
            _ => return glib::ExitCode::SUCCESS,
        }
    };
    let application = Application::builder().application_id("local.chernila.desk").flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
    application.connect_activate(move |a| build(a, window_mode));
    application.run_with_args::<&str>(&[])
}
