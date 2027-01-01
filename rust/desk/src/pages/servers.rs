//! Серверы и туннели ssh: две таблицы пространства. Записи принадлежат пространству и в других не видны;
//! добавление и правка идут во встроенных формах (connection_forms), команда и SSH — в окнах.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Widget};
use serde_json::{json, Value};

use super::common::{dialog_head, live_with_args, run_plain};
use super::connection_forms as forms;
use super::records::{command_button, menu_button, section_add, section_head, Grid};
use crate::app::{button, column, label, row, text_of, App};

/// Страница «Сервера»: таблицы серверов и туннелей текущего пространства; в других пространствах этих записей нет.
pub fn page(app: &Rc<App>) -> Widget {
    let space = app.space();
    live_with_args(app, format!("ssh:{space}"), "servers", json!({"space": space}), 3, view)
}

/// Стилевой класс состояния: работает, подключается, ошибка, выключен.
fn state_class(state: &str) -> &'static str {
    log::trace!("desk:pages/servers::state_class({})", [chernila_core::journal::arg("state", &state)].join(", "));
    match state {
        "on" => "on-state",
        "wait" => "wait-state",
        "error" => "error-state",
        _ => "off-state",
    }
}

/// Подпись пустой таблицы.
fn empty(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/servers::empty({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = label(text);
    l.add_css_class("muted");
    l.set_xalign(0.0);
    l
}

/// «только что», «5 мин назад», «2 ч назад» по метке времени в секундах.
fn ago(at: i64) -> String {
    log::trace!("desk:pages/servers::ago({})", [chernila_core::journal::arg("at", &at)].join(", "));
    let secs = (chrono::Local::now().timestamp() - at).max(0);
    match secs {
        0..=59 => "только что".to_string(),
        60..=3599 => format!("{} мин назад", secs / 60),
        _ => format!("{} ч назад", secs / 3600),
    }
}

/// Содержимое страницы: секции серверов и туннелей на общей сетке колонок.
fn view(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/servers::view({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let page = column(0);
    let workspace = text_of(data, "workspace");
    let adding = !workspace.is_empty();
    let servers = data["servers"].as_array().cloned().unwrap_or_default();
    let tunnels = data["tunnels"].as_array().cloned().unwrap_or_default();
    // адрес и «проброс» одной ширины в обеих таблицах
    let grid = Grid::new().adaptive(app);

    let head = section_head("Сервера", servers.len());
    if adding {
        let (a, ws) = (app.clone(), workspace.clone());
        head.append(&section_add("Добавить сервер", move || forms::toggle_server_form(&a, &ws)));
    }
    page.append(&head);
    // правка открывается на месте самой записи, добавление - над таблицей
    let editing_server = forms::open_kind(app) == "server" && !app.draft("sf-old").is_empty();
    if forms::open_kind(app) == "server" && !editing_server {
        page.append(&forms::server_form(app));
    }
    if servers.is_empty() {
        if forms::open_kind(app) != "server" {
            page.append(&empty("Серверов пока нет."));
        }
    } else {
        let table = grid.surface();
        table.append(&grid.head(&["Сервер", "Адрес SSH", "Назначение"], "Статус"));
        for s in &servers {
            if editing_server && text_of(s, "server") == app.draft("sf-old") && text_of(s, "name") == app.draft("sf-oldname") {
                table.append(&forms::server_form(app));
            } else {
                table.append(&server_row(app, &grid, s));
            }
        }
        page.append(&table);
    }

    let head = section_head("Туннели", tunnels.len());
    head.add_css_class("next-section");
    if adding {
        let (a, ws) = (app.clone(), workspace.clone());
        head.append(&section_add("Добавить туннель", move || forms::toggle_tunnel_form(&a, &ws)));
    }
    page.append(&head);
    let editing_tunnel = forms::open_kind(app) == "tunnel" && !app.draft("tf-old").is_empty();
    if forms::open_kind(app) == "tunnel" && !editing_tunnel {
        page.append(&forms::tunnel_form(app));
    }
    if tunnels.is_empty() {
        if forms::open_kind(app) != "tunnel" {
            page.append(&empty("Туннелей пока нет."));
        }
    } else {
        let table = grid.surface();
        table.append(&grid.head(&["Туннель", "Адрес SSH", "Проброс"], ""));
        for t in &tunnels {
            if editing_tunnel && text_of(t, "id") == app.draft("tf-old") {
                table.append(&forms::tunnel_form(app));
            } else {
                table.append(&tunnel_row(app, &grid, t));
            }
        }
        page.append(&table);
    }
    page.upcast()
}

/// Проверить доступ к серверу и показать результат в строке (кэш держит последнюю проверку).
fn check_server(app: &Rc<App>, addr: &str, workspace: &str) {
    log::trace!(
        "desk:pages/servers::check_server({})",
        [chernila_core::journal::arg("addr", &addr), chernila_core::journal::arg("workspace", &workspace)].join(", ")
    );
    let key = format!("ssh-check:{workspace}\0{addr}");
    app.cache.borrow_mut().insert(key.clone(), json!({"state": "wait", "text": "проверяю…"}));
    app.redraw_page();
    let page_name = app.page_name();
    app.call_bg("server_check", json!({"server": addr, "workspace": workspace}), move |app, done| {
        match done {
            Ok(mut v) => {
                v["at"] = json!(chrono::Local::now().timestamp());
                app.cache.borrow_mut().insert(key, v);
            }
            Err(e) => {
                app.cache.borrow_mut().remove(&key);
                app.fail(&e);
            }
        }
        if app.page_name() == page_name {
            app.redraw_page();
        }
    });
}

/// Строка сервера: название и адрес, назначение (и проект), статус проверки, «SSH» и правка.
fn server_row(app: &Rc<App>, grid: &Grid, s: &Value) -> gtk4::Box {
    log::trace!("desk:pages/servers::server_row({})", [chernila_core::journal::arg_json("s", s)].join(", "));
    let addr = text_of(s, "server");
    let workspace = text_of(s, "workspace");

    let name = label(&text_of(s, "name"));
    name.add_css_class("record-name");
    name.set_xalign(0.0);
    let address = label(&addr);
    address.add_css_class("record-sub");
    address.set_xalign(0.0);
    let text = text_of(s, "note");
    let note = label(if text.is_empty() { "—" } else { &text });
    note.add_css_class("record-sub");
    note.set_xalign(0.0);

    // статус: последняя проверка; щелчок проверяет заново
    let check = app.cache.borrow().get(&format!("ssh-check:{workspace}\0{addr}")).cloned();
    let state = check.as_ref().map(|c| text_of(c, "state"));
    let (shown, class) = match state.as_deref() {
        Some("on") => ("Работает", "on-state"),
        Some("wait") => ("Проверяю…", "off-state"),
        Some(_) => ("Недоступен", "off-state"),
        None => ("Проверить", "check-state"),
    };
    let status = gtk4::Button::new();
    status.add_css_class("flat");
    let caption = label(&format!("● {shown}"));
    caption.add_css_class(class);
    caption.add_css_class("status-text");
    status.set_child(Some(&caption));
    status.set_halign(Align::Start);
    status.set_tooltip_text(Some(&match check.as_ref().and_then(|c| c["at"].as_i64()) {
        Some(at) => format!("Проверено {}; щелчок проверит заново", ago(at)),
        None => "Проверить доступ".to_string(),
    }));
    let (app2, srv, ws) = (app.clone(), addr.clone(), workspace.clone());
    status.connect_clicked(move |_| check_server(&app2, &srv, &ws));

    let acts = row(8);
    let ssh = command_button(crate::icons::TERMINAL, "SSH");
    let (app2, s2) = (app.clone(), s.clone());
    ssh.connect_clicked(move |_| ssh_dialog(&app2, &s2));
    acts.append(&ssh);
    let (app2, s2) = (app.clone(), s.clone());
    acts.append(&menu_button(&format!("Изменить {}", text_of(s, "name")), move || forms::open_server_form(&app2, "", Some(&s2))));
    grid.line("rec-row", &[name.upcast_ref(), address.upcast_ref(), note.upcast_ref()], status.upcast_ref(), &acts)
}

/// Окно «название · SSH»: команда, копирование и подключение в терминале.
fn ssh_dialog(app: &Rc<App>, s: &Value) {
    log::trace!("desk:pages/servers::ssh_dialog({})", [chernila_core::journal::arg_json("s", s)].join(", "));
    let (a, s) = (app.clone(), s.clone());
    app.modal(move |panel| {
        let x = a.clone();
        panel.append(&dialog_head(&format!("{} · SSH", text_of(&s, "name")), move || x.close_modal()));
        let command = text_of(&s, "command");
        let code = label(&command);
        code.add_css_class("code-box");
        code.set_xalign(0.0);
        code.set_selectable(true);
        panel.append(&code);
        let hint = label("Подключение откроется в терминале. Пароль не хранится.");
        hint.add_css_class("muted");
        hint.set_xalign(0.0);
        panel.append(&hint);
        let actions = row(8);
        actions.set_halign(Align::End);
        let copy = button("Копировать команду");
        let (x, cmd) = (a.clone(), command);
        copy.connect_clicked(move |_| {
            x.copy_text(&cmd);
            x.toast("Скопировано", false);
        });
        let connect = button("Подключиться");
        connect.add_css_class("main");
        let (x, addr, ws) = (a.clone(), text_of(&s, "server"), text_of(&s, "workspace"));
        connect.connect_clicked(move |_| {
            x.close_modal();
            run_plain(&x, "server_connect", json!({"server": addr, "workspace": ws}), None);
        });
        actions.append(&copy);
        actions.append(&connect);
        panel.append(&actions);
    });
}

/// Строка туннеля: состояние и название, проброс, сервер, «Команда» и правка.
fn tunnel_row(app: &Rc<App>, grid: &Grid, t: &Value) -> gtk4::Box {
    log::trace!("desk:pages/servers::tunnel_row({})", [chernila_core::journal::arg_json("t", t)].join(", "));
    let state = text_of(t, "state");
    let name = row(8);
    let dot = label("●");
    dot.add_css_class(state_class(&state));
    dot.set_tooltip_text(Some(&text_of(t, "text")));
    let n = label(&text_of(t, "name"));
    n.add_css_class("record-name");
    name.append(&dot);
    name.append(&n);

    // обычный туннель коротко («порт → куда»), остальные видом словами
    let flow = label(&if text_of(t, "kind") == "L" { format!("{} → {}", text_of(t, "port"), text_of(t, "target")) } else { text_of(t, "describe") });
    flow.add_css_class("record-sub");
    flow.set_xalign(0.0);
    flow.set_wrap(true);
    let server = label(&text_of(t, "server"));
    server.add_css_class("record-sub");
    server.set_xalign(0.0);

    let acts = row(8);
    let command = command_button(crate::icons::TERMINAL, "Команда");
    let (a, t2) = (app.clone(), t.clone());
    command.connect_clicked(move |_| command_dialog(&a, &t2));
    acts.append(&command);
    let (a, t2) = (app.clone(), t.clone());
    acts.append(&menu_button(&format!("Изменить {}", text_of(t, "name")), move || forms::open_tunnel_form(&a, "", Some(&t2))));
    grid.line("rec-row", &[name.upcast_ref(), server.upcast_ref(), flow.upcast_ref()], gtk4::Box::new(gtk4::Orientation::Horizontal, 0).upcast_ref(), &acts)
}

/// Окно «Команда» туннеля: команда ssh, копирование, запуск и остановка, вход в терминале при ошибке.
fn command_dialog(app: &Rc<App>, t: &Value) {
    log::trace!("desk:pages/servers::command_dialog({})", [chernila_core::journal::arg_json("t", t)].join(", "));
    let (a, t) = (app.clone(), t.clone());
    app.modal(move |panel| {
        let x = a.clone();
        panel.append(&dialog_head(&text_of(&t, "name"), move || x.close_modal()));
        let command = text_of(&t, "command");
        let code = label(&command);
        code.add_css_class("code-box");
        code.set_xalign(0.0);
        code.set_wrap(true);
        code.set_selectable(true);
        panel.append(&code);
        let state = text_of(&t, "state");
        let up = state == "on" || state == "wait";
        let status = label(&text_of(&t, "text"));
        status.add_css_class(state_class(&state));
        status.set_xalign(0.0);
        panel.append(&status);
        let hint = label("Команда локального SSH-туннеля. Пароль не хранится.");
        hint.add_css_class("muted");
        hint.set_xalign(0.0);
        panel.append(&hint);
        let actions = row(8);
        actions.set_halign(Align::End);
        let copy = button("Копировать команду");
        let (x, cmd) = (a.clone(), command);
        copy.connect_clicked(move |_| {
            x.copy_text(&cmd);
            x.toast("Скопировано", false);
        });
        actions.append(&copy);
        let (id, ws) = (text_of(&t, "id"), text_of(&t, "workspace"));
        if state == "error" {
            let terminal = button("В терминале");
            let (x, id, ws) = (a.clone(), id.clone(), ws.clone());
            terminal.connect_clicked(move |_| {
                x.close_modal();
                run_plain(&x, "tunnel_terminal", json!({"id": id, "workspace": ws}), None);
            });
            actions.append(&terminal);
        }
        let toggle = button(if up { "Выключить" } else { "Включить" });
        toggle.add_css_class("main");
        let x = a.clone();
        toggle.connect_clicked(move |_| {
            x.close_modal();
            run_plain(&x, "tunnel_toggle", json!({"id": id, "workspace": ws}), None);
        });
        actions.append(&toggle);
        panel.append(&actions);
    });
}
