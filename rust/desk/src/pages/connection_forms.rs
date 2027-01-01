//! Встроенные формы серверов и туннелей: открываются под заголовком раздела, как форма проекта.
//! Набранное хранится в черновиках приложения, поэтому перерисовка страницы его не стирает.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{DropDown, StringList};
use serde_json::{json, Value};

use super::common::{dialog_head, error_line, field, form_grid, input, run_plain, submitter, sure, tag_text};
use crate::app::{button, column, label, row, text_of, App};

/// Виды туннелей для выбора в форме.
const KINDS: [(&str, &str); 3] = [("L", "-L  порт сервера к себе"), ("R", "-R  свой порт на сервер"), ("D", "-D  SOCKS-прокси")];

/// Черновики формы сервера: название, адрес, порт, назначение, теги, прежний адрес и название, воркспейс записи.
const SERVER_DRAFTS: [&str; 8] = ["sf-name", "sf-addr", "sf-port", "sf-note", "sf-tags", "sf-old", "sf-oldname", "sf-ws"];
/// Черновики формы туннеля.
const TUNNEL_DRAFTS: [&str; 10] = ["tf-name", "tf-note", "tf-server", "tf-port", "tf-host", "tf-rport", "tf-tags", "tf-kind", "tf-old", "tf-ws"];

/// Какая форма открыта: «server», «tunnel» или пусто.
pub(super) fn open_kind(app: &App) -> String {
    log::debug!("desk:pages/connection_forms::open_kind");
    app.flag("ssh-form")
}

fn set_drafts(app: &App, items: &[(&str, String)]) {
    let mut drafts = app.drafts.borrow_mut();
    for (key, value) in items {
        drafts.insert((*key).into(), value.clone());
    }
}

/// Закрыть форму и забыть набранное.
pub(super) fn close_form(app: &Rc<App>) {
    log::debug!("desk:pages/connection_forms::close_form");
    app.clear_drafts(&SERVER_DRAFTS);
    app.clear_drafts(&TUNNEL_DRAFTS);
    app.set_flag("ssh-form", "");
    app.redraw_page();
}

/// Сохранённый адрес без порта и порт отдельно: «user@host:2222» -> («user@host», «2222»); порта нет — 22.
fn split_port(server: &str) -> (String, String) {
    match server.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => (host.to_string(), port.to_string()),
        _ => (server.to_string(), "22".to_string()),
    }
}

/// Адрес для сохранения: порт 22 не дописывается; команда ssh и адрес с портом остаются как введены.
fn with_port(address: &str, port: &str) -> String {
    log::trace!(
        "desk:pages/connection_forms::with_port({})",
        [chernila_core::journal::arg("address", &address), chernila_core::journal::arg("port", &port)].join(", ")
    );
    let (address, port) = (address.trim(), port.trim());
    let has_port = address.rsplit_once(':').is_some_and(|(_, p)| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()));
    if port.is_empty() || port == "22" || has_port || address.contains(char::is_whitespace) {
        address.to_string()
    } else {
        format!("{address}:{port}")
    }
}

/// «localhost:5432» -> («localhost», «5432»).
fn split_target(target: &str) -> (String, String) {
    match target.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => (host.to_string(), port.to_string()),
        _ => (target.to_string(), String::new()),
    }
}

/// Адрес и порт назначения одной строкой; без адреса и без порта цель пуста.
fn join_target(host: &str, port: &str) -> String {
    log::trace!(
        "desk:pages/connection_forms::join_target({})",
        [chernila_core::journal::arg("host", &host), chernila_core::journal::arg("port", &port)].join(", ")
    );
    let (host, port) = (host.trim(), port.trim());
    if port.is_empty() {
        host.to_string()
    } else {
        format!("{host}:{port}")
    }
}

/// Кнопка «Удалить» со вторым нажатием.
fn delete_button(on_confirm: impl Fn() + 'static) -> gtk4::Button {
    let delete = sure("✕ Удалить", "Подтвердить удаление?", on_confirm);
    delete.add_css_class("debt-delete");
    delete
}

/// Нижняя строка формы: удаление и пояснение слева, «Отмена» и главное действие справа.
fn footer(app: &Rc<App>, hint: &str, delete: Option<gtk4::Button>, ok_text: &str, save: Rc<dyn Fn()>) -> gtk4::Box {
    log::trace!(
        "desk:pages/connection_forms::footer({})",
        [chernila_core::journal::arg("hint", &hint), chernila_core::journal::arg("ok_text", &ok_text)].join(", ")
    );
    let actions = row(8);
    if let Some(d) = delete {
        actions.append(&d);
    }
    let note = label(hint);
    note.add_css_class("muted");
    note.add_css_class("status-text");
    note.set_hexpand(true);
    note.set_xalign(0.0);
    actions.append(&note);
    let cancel = button("Отмена");
    cancel.add_css_class("outline");
    let a = app.clone();
    cancel.connect_clicked(move |_| close_form(&a));
    let ok = button(ok_text);
    ok.add_css_class("main");
    ok.connect_clicked(move |_| save());
    actions.append(&cancel);
    actions.append(&ok);
    actions
}

/// Карточка формы с заголовком и крестиком.
fn card(app: &Rc<App>, title: &str) -> gtk4::Box {
    log::trace!("desk:pages/connection_forms::card({})", [chernila_core::journal::arg("title", &title)].join(", "));
    let card = column(12);
    card.add_css_class("line");
    card.add_css_class("compose");
    let a = app.clone();
    card.append(&dialog_head(title, move || close_form(&a)));
    card
}

/// Кнопка «Добавить сервер»: открывает пустую форму или закрывает открытую.
pub(super) fn toggle_server_form(app: &Rc<App>, workspace: &str) {
    log::debug!("desk:pages/connection_forms::toggle_server_form({})", [chernila_core::journal::arg("workspace", &workspace)].join(", "));
    if open_kind(app) == "server" && app.draft("sf-old").is_empty() {
        close_form(app);
    } else {
        open_server_form(app, workspace, None);
    }
}

/// Открыть форму сервера: пустую для нового или заполненную для правки.
pub(super) fn open_server_form(app: &Rc<App>, workspace: &str, existing: Option<&Value>) {
    log::debug!("desk:pages/connection_forms::open_server_form({})", [chernila_core::journal::arg("workspace", &workspace)].join(", "));
    app.clear_drafts(&SERVER_DRAFTS);
    app.clear_drafts(&TUNNEL_DRAFTS);
    let value = |k: &str| existing.map(|s| text_of(s, k)).unwrap_or_default();
    let (host, port) = split_port(&value("server"));
    set_drafts(
        app,
        &[
            ("sf-name", value("name")),
            ("sf-addr", host),
            ("sf-port", port),
            ("sf-note", value("note")),
            ("sf-tags", existing.map(|s| tag_text(&s["tags"])).unwrap_or_default()),
            ("sf-old", value("server")),
            ("sf-oldname", value("name")),
            ("sf-ws", if existing.is_some() { value("workspace") } else { workspace.to_string() }),
        ],
    );
    app.set_flag("ssh-form", "server");
    app.set_flag("ssh-focus", "1");
    app.redraw_page();
}

/// Форма добавления или правки сервера: название, адрес, порт, назначение и теги.
pub(super) fn server_form(app: &Rc<App>) -> gtk4::Box {
    let editing = !app.draft("sf-old").is_empty();
    let card = card(app, if editing { "Редактирование сервера" } else { "Добавление сервера" });
    let error = error_line();
    let args = {
        let a = app.clone();
        move || {
            json!({"name": a.draft("sf-name"), "server": with_port(&a.draft("sf-addr"), &a.draft("sf-port")), "note": a.draft("sf-note"),
                "old": a.draft("sf-old"), "tags": a.draft("sf-tags"), "workspace": a.draft("sf-ws")})
        }
    };
    let save = submitter(app, &error, "server_save", args, close_form);
    let name = input(app, "sf-name", "например, production", Some(save.clone()));
    let addr = input(app, "sf-addr", "user@host или ssh -p 22 user@host", Some(save.clone()));
    let port = input(app, "sf-port", "22", Some(save.clone()));
    let note = input(app, "sf-note", "например, API · PostgreSQL", Some(save.clone()));
    let tags = input(app, "sf-tags", "#проект #клиент", Some(save.clone()));
    let grid = form_grid();
    grid.attach(&field("Название", &name), 0, 0, 2, 1);
    grid.attach(&field("Адрес", &addr), 0, 1, 1, 1);
    grid.attach(&field("Порт SSH", &port), 1, 1, 1, 1);
    grid.attach(&field("Назначение", &note), 0, 2, 1, 1);
    grid.attach(&field("Теги", &tags), 1, 2, 1, 1);
    card.append(&grid);
    card.append(&error);
    let delete = editing.then(|| {
        let a = app.clone();
        delete_button(move || {
            let args = json!({"server": a.draft("sf-old"), "name": a.draft("sf-oldname"), "workspace": a.draft("sf-ws")});
            close_form(&a);
            run_plain(&a, "server_remove", args, None);
        })
    });
    card.append(&footer(app, "SSH-подключение в этом пространстве", delete, if editing { "Сохранить" } else { "Добавить сервер" }, save));
    if app.flag("ssh-focus") == "1" {
        app.set_flag("ssh-focus", "");
        name.grab_focus();
    }
    card
}

/// Кнопка «Добавить туннель»: открывает пустую форму или закрывает открытую.
pub(super) fn toggle_tunnel_form(app: &Rc<App>, workspace: &str) {
    log::debug!("desk:pages/connection_forms::toggle_tunnel_form({})", [chernila_core::journal::arg("workspace", &workspace)].join(", "));
    if open_kind(app) == "tunnel" && app.draft("tf-old").is_empty() {
        close_form(app);
    } else {
        open_tunnel_form(app, workspace, None);
    }
}

/// Открыть форму туннеля: пустую для нового или заполненную для правки.
pub(super) fn open_tunnel_form(app: &Rc<App>, workspace: &str, existing: Option<&Value>) {
    log::debug!("desk:pages/connection_forms::open_tunnel_form({})", [chernila_core::journal::arg("workspace", &workspace)].join(", "));
    app.clear_drafts(&SERVER_DRAFTS);
    app.clear_drafts(&TUNNEL_DRAFTS);
    let value = |k: &str| existing.map(|t| text_of(t, k)).unwrap_or_default();
    let (host, port) = split_target(&value("target"));
    set_drafts(
        app,
        &[
            ("tf-name", value("name")),
            ("tf-note", value("note")),
            ("tf-server", value("server")),
            ("tf-port", value("port")),
            ("tf-host", host),
            ("tf-rport", port),
            ("tf-tags", existing.map(|t| tag_text(&t["tags"])).unwrap_or_default()),
            ("tf-kind", if existing.is_some() { value("kind") } else { "L".into() }),
            ("tf-old", value("id")),
            ("tf-ws", if existing.is_some() { value("workspace") } else { workspace.to_string() }),
        ],
    );
    app.set_flag("ssh-form", "tunnel");
    app.set_flag("ssh-focus", "1");
    app.redraw_page();
}

/// Форма добавления или правки туннеля: вид, сервер, порты и цель; вставленная команда ssh раскладывается по полям.
pub(super) fn tunnel_form(app: &Rc<App>) -> gtk4::Box {
    let editing = !app.draft("tf-old").is_empty();
    let card = card(app, if editing { "Редактирование туннеля" } else { "Добавление туннеля" });
    let error = error_line();
    let args = {
        let a = app.clone();
        move || {
            let kind = KINDS.iter().find(|(k, _)| *k == a.draft("tf-kind")).map_or("L", |(k, _)| *k);
            json!({"name": a.draft("tf-name"), "note": a.draft("tf-note"), "server": a.draft("tf-server"), "port": a.draft("tf-port"),
                "target": join_target(&a.draft("tf-host"), &a.draft("tf-rport")), "kind": kind, "old": a.draft("tf-old"),
                "tags": a.draft("tf-tags"), "workspace": a.draft("tf-ws")})
        }
    };
    let save = submitter(app, &error, "tunnel_save", args, close_form);
    let name = input(app, "tf-name", "название или команда ssh целиком", None);
    let note = input(app, "tf-note", "зачем нужен", Some(save.clone()));
    let server = input(app, "tf-server", "user@host", Some(save.clone()));
    let port = input(app, "tf-port", "например, 5433", Some(save.clone()));
    let host = input(app, "tf-host", "например, localhost", Some(save.clone()));
    let rport = input(app, "tf-rport", "например, 5432", Some(save.clone()));
    let tags = input(app, "tf-tags", "#проект #клиент", Some(save.clone()));
    let kind = DropDown::new(Some(StringList::new(&KINDS.iter().map(|(_, n)| *n).collect::<Vec<_>>())), gtk4::Expression::NONE);
    kind.set_selected(KINDS.iter().position(|(k, _)| *k == app.draft("tf-kind")).unwrap_or(0) as u32);
    let a = app.clone();
    kind.connect_selected_notify(move |d| {
        set_drafts(&a, &[("tf-kind", KINDS[d.selected() as usize].0.to_string())]);
    });
    // Enter в названии: вставленная команда ssh раскладывается по полям, иначе запись сохраняется
    {
        let (x, submit) = (app.clone(), save.clone());
        let (server, port, host, rport, kind, name2) = (server.clone(), port.clone(), host.clone(), rport.clone(), kind.clone(), name.clone());
        name.connect_activate(move |e| {
            let text = e.text().to_string();
            if !text.trim_start().starts_with("ssh") {
                submit();
                return;
            }
            let (server, port, host, rport, kind, name) = (server.clone(), port.clone(), host.clone(), rport.clone(), kind.clone(), name2.clone());
            x.call_bg("tunnel_parse", json!({"text": text}), move |app, done| match done {
                Ok(found) if !found.is_null() => {
                    let (target_host, target_port) = split_target(&text_of(&found, "target"));
                    server.set_text(&text_of(&found, "server"));
                    port.set_text(&text_of(&found, "port"));
                    host.set_text(&target_host);
                    rport.set_text(&target_port);
                    name.set_text(&format!("порт {}", text_of(&found, "port")));
                    kind.set_selected(KINDS.iter().position(|(k, _)| *k == text_of(&found, "kind")).unwrap_or(0) as u32);
                    if !text_of(&found, "skipped").is_empty() {
                        app.toast(&format!("{} не перенесены: пропишите в ~/.ssh/config", text_of(&found, "skipped")), true);
                    }
                }
                Ok(_) => {}
                Err(e) => app.fail(&e),
            });
        });
    }
    let grid = form_grid();
    grid.attach(&field("Название", &name), 0, 0, 1, 1);
    grid.attach(&field("Вид", &kind), 1, 0, 1, 1);
    grid.attach(&field("SSH пользователь@хост", &server), 0, 1, 1, 1);
    grid.attach(&field("Локальный порт", &port), 1, 1, 1, 1);
    grid.attach(&field("Удалённый адрес", &host), 0, 2, 1, 1);
    grid.attach(&field("Удалённый порт", &rport), 1, 2, 1, 1);
    grid.attach(&field("Назначение", &note), 0, 3, 1, 1);
    grid.attach(&field("Теги", &tags), 1, 3, 1, 1);
    card.append(&grid);
    card.append(&error);
    let delete = editing.then(|| {
        let a = app.clone();
        delete_button(move || {
            let args = json!({"id": a.draft("tf-old"), "workspace": a.draft("tf-ws")});
            close_form(&a);
            run_plain(&a, "tunnel_remove", args, None);
        })
    });
    card.append(&footer(app, "Локальный SSH-туннель", delete, if editing { "Сохранить" } else { "Добавить туннель" }, save));
    if app.flag("ssh-focus") == "1" {
        app.set_flag("ssh-focus", "");
        name.grab_focus();
    }
    card
}

#[cfg(test)]
mod tests {
    use super::{join_target, split_port, split_target, with_port};

    #[test]
    fn port_is_split_and_joined() {
        assert_eq!(split_port("dev@host:2222"), ("dev@host".into(), "2222".into()));
        assert_eq!(split_port("dev@host"), ("dev@host".into(), "22".into()));
        assert_eq!(with_port("dev@host", "2222"), "dev@host:2222");
        assert_eq!(with_port("dev@host", "22"), "dev@host");
        assert_eq!(with_port("dev@host", ""), "dev@host");
        assert_eq!(with_port("dev@host:2200", "2222"), "dev@host:2200");
        assert_eq!(with_port("ssh -p 2200 dev@host", "2222"), "ssh -p 2200 dev@host");
        assert_eq!(with_port(" dev@host ", "2200"), "dev@host:2200");
    }

    #[test]
    fn target_is_split_and_joined() {
        assert_eq!(split_target("localhost:5432"), ("localhost".into(), "5432".into()));
        assert_eq!(split_target("localhost"), ("localhost".into(), String::new()));
        assert_eq!(join_target("localhost", "5432"), "localhost:5432");
        assert_eq!(join_target(" db.local ", ""), "db.local");
        assert_eq!(join_target("", ""), "");
        assert_eq!(split_target(&join_target("db.local", "5432")), ("db.local".into(), "5432".into()));
    }
}
