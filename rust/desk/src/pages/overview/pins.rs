//! Карточки на холсте: сервер, туннель, проект, контора и панели целиком.

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{glib, Align, Box as GBox, Switch, Widget};
use serde_json::{json, Value};

use crate::app::{button, column, label, row, text_of, App};
use crate::pages::system::size;

/// Какое чтение нужно карточке.
pub fn call_of(kind: &str) -> &'static str {
    log::trace!("desk:pages/overview/pins::call_of({})", [chernila_core::journal::arg("kind", &kind)].join(", "));
    match kind {
        "server" | "tunnel" | "servers" | "tunnels" => "servers",
        "project" | "projects" => "projects",
        "client" => "work",
        "system" => "processes",
        _ => "controls",
    }
}

/// Ключ кэша страницы для этого запроса.
fn key(method: &str) -> String {
    log::trace!("desk:pages/overview/pins::key({})", [chernila_core::journal::arg("method", &method)].join(", "));
    format!("pin:{method}")
}

/// Выполнить действие карточки в фоне, показать подсказку и обновить закреплённые карточки.
fn act(app: &Rc<App>, method: &str, args: Value, message: Option<&'static str>) {
    log::debug!(
        "desk:pages/overview/pins::act({})",
        [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", &args), chernila_core::journal::arg("message", &message)]
            .join(", ")
    );
    app.call_bg(method, args, move |app, done| {
        match done {
            Ok(_) => {
                if let Some(m) = message {
                    app.toast(m, false);
                }
            }
            Err(e) => app.fail(&e),
        }
        refresh(app);
        app.refresh_alerts();
    });
}

/// Мелкая приглушённая подпись.
fn small(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/overview/pins::small({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = label(text);
    l.add_css_class("muted");
    l
}

/// Маленькая кнопка в карточке; `main` делает её заметной.
fn tool(text: &str, main: bool, on: impl Fn() + 'static) -> gtk4::Button {
    log::trace!("desk:pages/overview/pins::tool({})", [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("main", &main)].join(", "));
    let b = button(text);
    b.add_css_class(if main { "main" } else { "soft" });
    b.add_css_class("mini");
    b.connect_clicked(move |_| on());
    b
}

/// Переключатель в карточке.
fn switch(on: bool, change: impl Fn() + 'static) -> Switch {
    log::trace!("desk:pages/overview/pins::switch({})", [chernila_core::journal::arg("on", &on)].join(", "));
    let s = Switch::new();
    s.set_active(on);
    s.set_valign(Align::Center);
    s.connect_state_set(move |_, _| {
        change();
        glib::Propagation::Proceed
    });
    s
}

/// Имя в строке: не переносится, а усекается.
fn short_name(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/overview/pins::short_name({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = gtk4::Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_hexpand(true);
    l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    l.set_max_width_chars(28);
    l.set_width_chars(10);
    l
}

/// Надпись «не найдено» для карточки, чей предмет уже удалён.
fn lost(what: &str) -> Widget {
    log::trace!("desk:pages/overview/pins::lost({})", [chernila_core::journal::arg("what", &what)].join(", "));
    small(&format!("{what} не найдено: удалите карточку (×).")).upcast()
}

/// Строка карточки: слева текст, справа действие.
fn item(left: &impl IsA<Widget>, right: &impl IsA<Widget>) -> GBox {
    let r = row(8);
    left.set_hexpand(true);
    r.append(left);
    r.append(right);
    r
}

/// Ряд с переносом, куда складываются кнопки.
fn wrap_row() -> gtk4::FlowBox {
    let f = gtk4::FlowBox::new();
    f.set_selection_mode(gtk4::SelectionMode::None);
    f.set_column_spacing(6);
    f.set_row_spacing(6);
    f.set_homogeneous(false);
    f
}

/// Ряд кнопок с переносом по строкам.
fn tools_row(items: Vec<gtk4::Button>) -> gtk4::FlowBox {
    let f = wrap_row();
    for b in items {
        f.append(&b);
    }
    f
}

/// Содержимое закреплённой карточки по её виду: сервер, туннель, проект, клиент или панель (серверы, туннели, проекты, система, переключатели).
fn view(app: &Rc<App>, pin: &Value, data: &Value) -> Widget {
    log::trace!(
        "desk:pages/overview/pins::view({})",
        [chernila_core::journal::arg_json("pin", pin), chernila_core::journal::arg_json("data", data)].join(", ")
    );
    let kind = text_of(pin, "kind");
    let reference = text_of(pin, "ref");
    let list = |k: &str| data[k].as_array().cloned().unwrap_or_default();
    let out = column(8);
    out.add_css_class("pin");
    match kind.as_str() {
        "server" => {
            let Some(s) = list("servers").into_iter().find(|s| text_of(s, "server") == reference) else { return lost("Сервера") };
            out.append(&small(&text_of(&s, "server")));
            if !text_of(&s, "note").is_empty() {
                out.append(&small(&text_of(&s, "note")));
            }
            let checked = app.cache.borrow().get(&format!("check-{reference}")).cloned();
            if let Some(c) = checked {
                let l = label(&text_of(&c, "text"));
                l.add_css_class(match text_of(&c, "state").as_str() {
                    "on" => "on-state",
                    "wait" => "wait-state",
                    "error" => "error-state",
                    _ => "off-state",
                });
                out.append(&l);
            }
            let (a, srv) = (app.clone(), reference.clone());
            let connect = tool("подключиться", true, move || act(&a, "server_connect", json!({"server": srv}), None));
            let (a, srv) = (app.clone(), reference.clone());
            let check = tool("проверить", false, move || {
                a.cache.borrow_mut().insert(format!("check-{srv}"), json!({"state": "wait", "text": "проверяю…"}));
                redraw(&a);
                let srv2 = srv.clone();
                a.call_bg("server_check", json!({"server": srv}), move |app, done| {
                    match done {
                        Ok(v) => {
                            app.cache.borrow_mut().insert(format!("check-{srv2}"), v);
                        }
                        Err(e) => {
                            app.cache.borrow_mut().remove(&format!("check-{srv2}"));
                            app.fail(&e);
                        }
                    }
                    redraw(app);
                });
            });
            let (a, cmd) = (app.clone(), text_of(&s, "command"));
            let copy = tool("копировать", false, move || {
                a.copy_text(&cmd);
                a.toast("Скопировано", false);
            });
            out.append(&tools_row(vec![connect, check, copy]));
        }
        "tunnel" => {
            let Some(t) = list("tunnels").into_iter().find(|t| text_of(t, "id") == reference) else { return lost("Туннеля") };
            let state = text_of(&t, "state");
            let up = state == "on" || state == "wait";
            let r = row(8);
            let (a, id) = (app.clone(), reference.clone());
            r.append(&switch(up, move || act(&a, "tunnel_toggle", json!({"id": id}), None)));
            let st = label(&text_of(&t, "text"));
            st.add_css_class(match state.as_str() {
                "on" => "on-state",
                "wait" => "wait-state",
                "error" => "error-state",
                _ => "off-state",
            });
            r.append(&st);
            out.append(&r);
            out.append(&small(&text_of(&t, "describe")));
            if !text_of(&t, "note").is_empty() {
                out.append(&small(&text_of(&t, "note")));
            }
            if state == "error" {
                let (a, id) = (app.clone(), reference.clone());
                out.append(&tools_row(vec![tool("в терминале", false, move || act(&a, "tunnel_terminal", json!({"id": id}), None))]));
            }
        }
        "servers" => {
            for s in list("servers") {
                let n = short_name(&text_of(&s, "name"));
                let (a, srv) = (app.clone(), text_of(&s, "server"));
                out.append(&item(&n, &tool("подключиться", false, move || act(&a, "server_connect", json!({"server": srv}), None))));
            }
        }
        "tunnels" => {
            let tunnels = list("tunnels");
            if tunnels.is_empty() {
                out.append(&small("Туннелей нет."));
            }
            for t in tunnels {
                let state = text_of(&t, "state");
                let (a, id) = (app.clone(), text_of(&t, "id"));
                let sw = switch(state == "on" || state == "wait", move || act(&a, "tunnel_toggle", json!({"id": id}), None));
                let r = row(8);
                r.append(&sw);
                r.append(&short_name(&text_of(&t, "name")));
                if state == "on" || state == "error" {
                    let st = label(if state == "on" { "работает" } else { "ошибка" });
                    st.add_css_class(if state == "on" { "on-state" } else { "error-state" });
                    r.append(&st);
                }
                out.append(&r);
            }
        }
        "project" => {
            let Some(p) = list("items").into_iter().find(|p| text_of(p, "path") == reference) else { return lost("Проекта") };
            out.append(&small(&text_of(&p, "short")));
            if p["exists"] == true {
                let apps: Vec<String> = p["apps"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
                let f = apps.into_iter().enumerate().map(|(i, what)| {
                    let (a, path, w) = (app.clone(), reference.clone(), what.clone());
                    tool(&what, i == 0, move || act(&a, "project_open", json!({"path": path, "what": w}), None))
                });
                out.append(&tools_row(f.collect()));
            } else {
                let l = label("папки больше нет");
                l.add_css_class("error-state");
                out.append(&l);
            }
        }
        "projects" => {
            for p in list("items") {
                let apps: Vec<String> = p["apps"].as_array().into_iter().flatten().take(3).filter_map(|a| a.as_str().map(String::from)).collect();
                let r = row(6);
                r.append(&short_name(&text_of(&p, "name")));
                for what in &apps {
                    let (a, path, w) = (app.clone(), text_of(&p, "path"), what.clone());
                    r.append(&tool(what, false, move || act(&a, "project_open", json!({"path": path, "what": w}), None)));
                }
                out.append(&r);
            }
        }
        "client" => {
            let Some(c) = list("clients").into_iter().find(|c| text_of(c, "id") == reference) else { return lost("Клиента") };
            let num = |k: &str| c[k].as_f64().unwrap_or(0.0);
            let cur = text_of(&c, "currency");
            let sum = |v: f64| crate::pages::wish::money(v, &cur);
            let hhmm = |h: f64| {
                let m = (h * 60.0).round() as i64;
                format!("{}:{:02}", m / 60, m % 60)
            };
            out.append(&label(&format!("этот месяц {} · {}", hhmm(num("month_hours")), sum(num("month_sum")))));
            out.append(&small(&format!("без счёта {} · ждём оплату {}", hhmm(num("open_hours")), sum(num("waiting")))));
            let running = &data["running"];
            let (a, id) = (app.clone(), reference.clone());
            if running.is_object() && text_of(running, "client") == reference {
                out.append(&tools_row(vec![tool(&format!("■ стоп  {}", text_of(running, "spent")), true, move || {
                    act(&a, "timer_stop", json!({}), None)
                })]));
            } else {
                out.append(&tools_row(vec![tool("▶ начать", true, move || act(&a, "timer_start", json!({"client": id, "note": ""}), None))]));
            }
        }
        "system" => {
            let f = |k: &str| data[k].as_f64().unwrap_or(0.0);
            let meter = |name: &str, share: f64, text: &str| {
                let c = column(2);
                let top = row(8);
                let n = label(name);
                n.set_hexpand(true);
                top.append(&n);
                top.append(&small(text));
                c.append(&top);
                let bar = gtk4::LevelBar::for_interval(0.0, 1.0);
                bar.add_css_class("meter");
                bar.set_value(share.clamp(0.0, 1.0));
                c.append(&bar);
                c
            };
            out.append(&meter("процессор", f("cpu") / 100.0, &format!("{:.0}%", f("cpu"))));
            out.append(&meter("память", f("used") / f("total").max(1.0), &format!("{} / {}", size(f("used")), size(f("total")))));
            let mut groups = list("groups");
            groups.sort_by(|a, b| b["cpu"].as_f64().partial_cmp(&a["cpu"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
            for g in groups.iter().take(6) {
                let count = g["count"].as_i64().unwrap_or(1);
                let n = short_name(&format!("{}{}", text_of(g, "name"), if count > 1 { format!("  ×{count}") } else { String::new() }));
                out.append(&item(&n, &small(&format!("{:.1}%", g["cpu"].as_f64().unwrap_or(0.0)))));
            }
        }
        _ => {
            for t in list("toggles").iter().take(6) {
                let (a, name) = (app.clone(), text_of(t, "name"));
                let sw = switch(t["on"].as_bool().unwrap_or(false), || {});
                sw.connect_state_set(move |_, on| {
                    act(&a, "control_toggle", json!({"name": name, "on": on}), None);
                    glib::Propagation::Proceed
                });
                out.append(&item(&short_name(&text_of(t, "name")), &sw));
            }
            let music: Vec<String> = list("music").iter().filter_map(|m| m.as_str().map(String::from)).collect();
            out.append(&small(music.first().map_or("ничего не воспроизводится", String::as_str)));
            let media = |sign: &str, action: &'static str| {
                let a = app.clone();
                tool(sign, false, move || act(&a, "media", json!({"action": action}), None))
            };
            out.append(&tools_row(vec![media("⏮", "previous"), media("⏯", "play-pause"), media("⏭", "next")]));
        }
    }
    out.upcast()
}

/// Заполнить карточку: сразу показывает прошлое чтение из кэша, потом обновляет свежим.
fn fill(app: &Rc<App>, root: &GBox, pin: &Value) {
    log::trace!("desk:pages/overview/pins::fill({})", [chernila_core::journal::arg_json("pin", pin)].join(", "));
    crate::app::clear(root);
    let cached = app.cache.borrow().get(&key(call_of(&text_of(pin, "kind")))).cloned();
    match cached {
        Some(data) => root.append(&view(app, pin, &data)),
        None => root.append(&small("Чтение…")),
    }
}

/// Тело карточки; обновляется само, пока холст на экране.
pub fn body(app: &Rc<App>, pin: &Value) -> Widget {
    log::trace!("desk:pages/overview/pins::body({})", [chernila_core::journal::arg_json("pin", pin)].join(", "));
    let root = column(0);
    fill(app, &root, pin);
    app.pin_roots.borrow_mut().push((root.downgrade(), pin.clone()));
    root.upcast()
}

/// Перерисовать карточки из того, что уже прочитано.
pub fn redraw(app: &Rc<App>) {
    let roots: Vec<(GBox, Value)> = app.pin_roots.borrow().iter().filter_map(|(w, p)| w.upgrade().map(|r| (r, p.clone()))).collect();
    for (root, pin) in roots {
        if root.root().is_some() {
            fill(app, &root, &pin);
        }
    }
}

/// Дочитать то, что нужно показанным карточкам.
pub fn refresh(app: &Rc<App>) {
    app.pin_roots.borrow_mut().retain(|(w, _)| w.upgrade().is_some_and(|r| r.root().is_some()));
    let methods: HashSet<&'static str> = app.pin_roots.borrow().iter().map(|(_, p)| call_of(&text_of(p, "kind"))).collect();
    for method in methods {
        app.call_bg(method, json!({}), move |app, done| {
            if let Ok(v) = done {
                app.cache.borrow_mut().insert(key(method), v);
                redraw(app);
            }
        });
    }
}

/// Раз в три секунды, пока холст виден и никто ничего не печатает.
pub fn keep_fresh(app: &Rc<App>, anchor: &impl IsA<Widget>) {
    let (weak, app) = (anchor.downgrade(), app.clone());
    glib::timeout_add_local(Duration::from_secs(3), move || {
        let Some(w) = weak.upgrade() else { return glib::ControlFlow::Break };
        let typing = w.root().and_then(|r| gtk4::prelude::RootExt::focus(&r)).is_some_and(|f| f.is::<gtk4::Text>() || f.is::<gtk4::TextView>());
        if w.is_mapped() && !typing && !app.modal_open() {
            refresh(&app);
        }
        glib::ControlFlow::Continue
    });
}
