//! «Рабочий стол» на GTK4: окно под окнами. Данные и логика — в chernila-core.
mod app;
mod md;
mod media;
mod pages;
mod shell;

use std::sync::Arc;
use std::time::{Duration, Instant};

use chernila_core::api::Api;
use chernila_core::system::System;
use chernila_core::{config, journal};
use gtk4::prelude::*;
use gtk4::{gdk, glib, Application, ApplicationWindow};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

fn build(app: &Application, window_mode: bool) {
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
    let api = Arc::new(Api::new(&root).expect("папка данных не открылась"));
    let system = Arc::new(System::new(&root));
    let desk = shell::new(&win, api, system, !window_mode);
    if let Ok(start) = std::env::var("CHERNILA_START") {
        *desk.page.borrow_mut() = start; // для проверок: открыть сразу нужную страницу
    }
    desk.load(None);
    desk.refresh_alerts();
    {
        let store = desk.api.clone();
        std::thread::Builder::new().name("миниатюры".into()).spawn(move || media::warm(&store.store)).ok();
    }

    let key = gtk4::EventControllerKey::new();
    key.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let d = desk.clone();
    key.connect_key_pressed(move |_, k, _, mods| {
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
        if k == gdk::Key::v && mods.contains(gdk::ModifierType::CONTROL_MASK) && !typing && d.page_name() == "wish" {
            pages::paste_wish(&d);
            return glib::Propagation::Stop;
        }
        if k == gdk::Key::k && mods.contains(gdk::ModifierType::CONTROL_MASK) {
            d.show("search");
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(key);

    if !window_mode {
        watch_signals(desk.clone());
        watch_sway(desk.clone());
    }
    win.present();
}

/// Сигналы приходят отдельному потоку (маска выставлена в main до запуска потоков GTK) и передаются в главный цикл.
fn watch_signals(desk: std::rc::Rc<app::App>) {
    let (tx, rx) = async_channel::unbounded::<i32>();
    std::thread::Builder::new().name("сигналы".into()).spawn(move || unsafe {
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
    }).ok();
    glib::spawn_future_local(async move {
        while let Ok(signal) = rx.recv().await {
            match signal {
                libc::SIGUSR2 => desk.toggle(),
                libc::SIGHUP => {
                    if !desk.raised.get() {
                        desk.toggle();
                    }
                    desk.show("search");
                }
                _ => desk.load(None),
            }
        }
    });
}

/// Поднятый стол не должен застревать: другой рабочий стол или новое окно его опускают.
fn watch_sway(desk: std::rc::Rc<app::App>) {
    let (tx, rx) = async_channel::unbounded::<String>();
    std::thread::Builder::new().name("sway".into()).spawn(move || {
        use std::io::BufRead;
        use std::process::{Command, Stdio};
        let Ok(mut child) = Command::new("swaymsg").args(["-r", "-m", "-t", "subscribe", r#"["workspace","window"]"#]).stdout(Stdio::piped()).spawn() else { return };
        for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
            if tx.send_blocking(line).is_err() {
                break;
            }
        }
    }).ok();
    glib::spawn_future_local(async move {
        while let Ok(line) = rx.recv().await {
            let Ok(event) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
            let change = event["change"].as_str().unwrap_or("");
            if (event.get("current").is_some() && change == "focus") || change == "new" || (change == "focus" && desk.raised_at.get().elapsed() > Duration::from_secs(1)) {
                desk.lower();
            }
        }
    });
}

impl app::App {
    pub fn toggle(&self) {
        if !self.layer {
            return;
        }
        let raised = !self.raised.get();
        self.raised.set(raised);
        self.raised_at.set(Instant::now());
        self.window.set_layer(if raised { Layer::Top } else { Layer::Bottom });
        // поверх окон клавиатура целиком у стола, иначе Esc уходит в окно под ним
        self.window.set_keyboard_mode(if raised { KeyboardMode::Exclusive } else { KeyboardMode::OnDemand });
        log::info!("стол {}", if raised { "поднят" } else { "опущен" });
    }

    pub fn lower(&self) {
        if self.raised.get() {
            self.toggle();
        }
    }
}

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
    let window_mode = args.iter().any(|a| a == "--window");
    journal::setup(config::settings().get("debug") == Some(&serde_json::Value::Bool(true)));
    // слой под окнами нужен один
    let _lock = if window_mode {
        None
    } else {
        let path = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()).unwrap_or_else(|| "/tmp".into())).join("chernila-app.lock");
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
