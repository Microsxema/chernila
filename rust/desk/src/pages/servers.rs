//! Серверы и туннели ssh.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{DropDown, StringList, Widget};
use serde_json::{json, Value};

use super::common::{input, live, run, run_plain, sure, tag_line, tag_text};
use crate::app::{button, column, label, row, text_of, App};

/// Виды туннелей для выбора в форме.
const KINDS: [(&str, &str); 3] = [("L", "-L  порт сервера к себе"), ("R", "-R  свой порт на сервер"), ("D", "-D  SOCKS-прокси")];

/// Страница «Сервера»: серверы и туннели с обновлением каждые 3 секунды.
pub fn page(app: &Rc<App>) -> Widget {
    live(app, "servers", "servers", 3, view)
}

/// Стилевой класс состояния туннеля: работает, подключается, ошибка, выключен.
fn state_class(state: &str) -> &'static str {
    match state {
        "on" => "on-state",
        "wait" => "wait-state",
        "error" => "error-state",
        _ => "off-state",
    }
}

/// Содержимое страницы: блок серверов и блок туннелей.
fn view(app: &Rc<App>, data: &Value) -> Widget {
    let page = column(16);
    page.append(&servers_block(app, data));
    page.append(&tunnels_block(app, data));
    page.upcast()
}

/// Заголовок блока с кнопкой добавления.
fn heading(text: &str, add_text: &str, on: impl Fn() + 'static) -> gtk4::Box {
    let head = row(8);
    let h = label(&text.to_uppercase());
    h.add_css_class("head4");
    h.set_hexpand(true);
    head.append(&h);
    let add = button(add_text);
    add.add_css_class("soft");
    add.connect_clicked(move |_| on());
    head.append(&add);
    head
}

/// Блок «Серверы»: список, добавление и правка («+ сервер»), а также убранные из ~/.ssh/config, которых можно вернуть.
fn servers_block(app: &Rc<App>, data: &Value) -> gtk4::Box {
    let block = column(8);
    block.add_css_class("block");
    let servers = data["servers"].as_array().cloned().unwrap_or_default();
    let hidden = data["hidden"].as_array().cloned().unwrap_or_default();
    let open = app.flag("server-open") == "1";
    let editing = app.flag("server-edit");
    let a = app.clone();
    block.append(&heading(&format!("сервера · {}", servers.len()), "+ сервер", move || {
        a.clear_drafts(&["sname", "saddr", "snote", "stags"]);
        a.set_flag("server-edit", "");
        a.set_flag("server-open", "1");
        a.redraw_page();
    }));
    if open {
        let save: Rc<dyn Fn()> = {
            let (a, editing) = (app.clone(), editing.clone());
            Rc::new(move || {
                let d = |k: &str| a.draft(k);
                let args = json!({"name": d("sname"), "server": d("saddr"), "note": d("snote"), "old": editing, "tags": d("stags")});
                run(&a, "server_save", args, None, |app, done| {
                    if done.is_some() {
                        app.set_flag("server-open", "");
                        app.set_flag("server-edit", "");
                        app.clear_drafts(&["sname", "saddr", "snote", "stags"]);
                    }
                });
            })
        };
        let form = column(8);
        form.add_css_class("line");
        let r = row(8);
        r.append(&input(app, "sname", "название", Some(save.clone())));
        r.append(&input(app, "saddr", "user@host или ssh -p 22 …", Some(save.clone())));
        r.append(&input(app, "snote", "описание", Some(save.clone())));
        form.append(&r);
        form.append(&input(app, "stags", "теги: #проект #клиент", Some(save.clone())));
        let acts = row(8);
        let ok = button("сохранить");
        ok.add_css_class("main");
        let s = save.clone();
        ok.connect_clicked(move |_| s());
        let cancel = button("отмена");
        let a = app.clone();
        cancel.connect_clicked(move |_| {
            a.set_flag("server-open", "");
            a.set_flag("server-edit", "");
            a.clear_drafts(&["sname", "saddr", "snote", "stags"]);
            a.redraw_page();
        });
        acts.append(&ok);
        acts.append(&cancel);
        form.append(&acts);
        block.append(&form);
    }
    for s in &servers {
        block.append(&server_row(app, s));
    }
    if servers.is_empty() && !open {
        let l = label("Серверов нет: нажмите «+ сервер».");
        l.add_css_class("muted");
        block.append(&l);
    }
    if !hidden.is_empty() {
        let shown = app.flag("show-hidden") == "1";
        let b = button(&if shown {
            "скрыть список убранных".to_string()
        } else {
            format!("убранные из ~/.ssh/config · {}", hidden.len())
        });
        b.add_css_class("soft");
        let a = app.clone();
        b.connect_clicked(move |_| {
            a.set_flag("show-hidden", if shown { "" } else { "1" });
            a.redraw_page();
        });
        block.append(&b);
        if shown {
            for s in &hidden {
                let line = row(8);
                line.add_css_class("line");
                let n = label(&text_of(s, "name"));
                n.set_hexpand(true);
                line.append(&n);
                let back = button("вернуть");
                back.add_css_class("soft");
                let (a, srv) = (app.clone(), text_of(s, "server"));
                back.connect_clicked(move |_| run_plain(&a, "server_unhide", json!({"server": srv}), None));
                line.append(&back);
                block.append(&line);
            }
        }
    }
    block
}

/// Строка сервера: название и адрес; кнопки «проверить» (доступ), «подключиться» (терминал с ssh), «туннель», «копировать» адрес, «изм.» и «убрать» (с подтверждением).
fn server_row(app: &Rc<App>, s: &Value) -> gtk4::Box {
    let addr = text_of(s, "server");
    let line = row(16);
    line.add_css_class("line");
    let left = column(2);
    left.set_hexpand(true);
    let title = row(8);
    let n = label(&text_of(s, "name"));
    n.add_css_class("line-title");
    title.append(&n);
    if addr != text_of(s, "name") {
        let a = label(&addr);
        a.add_css_class("muted");
        title.append(&a);
    }
    if let Some(t) = tag_line(app, &s["tags"]) {
        title.append(&t);
    }
    left.append(&title);
    let note_row = row(8);
    let note = label(&text_of(s, "note"));
    note.add_css_class("muted");
    note_row.append(&note);
    if let Some(check) = app.cache.borrow().get(&format!("check-{addr}")) {
        let c = label(&text_of(check, "text"));
        c.add_css_class(state_class(&text_of(check, "state")));
        note_row.append(&c);
    }
    left.append(&note_row);
    line.append(&left);
    let acts = row(6);
    acts.set_valign(gtk4::Align::Center);
    let connect = button("подключиться");
    connect.add_css_class("main");
    let (a, srv) = (app.clone(), addr.clone());
    connect.connect_clicked(move |_| run_plain(&a, "server_connect", json!({"server": srv}), None));
    acts.append(&connect);
    let check = button("проверить");
    let (a, srv) = (app.clone(), addr.clone());
    check.connect_clicked(move |_| {
        let key = format!("check-{srv}");
        a.cache.borrow_mut().insert(key.clone(), json!({"state": "wait", "text": "проверяю…"}));
        a.redraw_page();
        a.call_bg("server_check", json!({"server": srv}), move |app, done| {
            match done {
                Ok(v) => {
                    app.cache.borrow_mut().insert(key, v);
                }
                Err(e) => {
                    app.cache.borrow_mut().remove(&key);
                    app.fail(&e);
                }
            }
            if app.page_name() == "servers" {
                app.redraw_page();
            }
        });
    });
    acts.append(&check);
    let tunnel = button("туннель");
    let (a, srv) = (app.clone(), addr.clone());
    tunnel.connect_clicked(move |_| open_tunnel(&a, &[("tserver", srv.clone())], ""));
    acts.append(&tunnel);
    let copy = button("копировать");
    let (a, cmd) = (app.clone(), text_of(s, "command"));
    copy.connect_clicked(move |_| {
        a.copy_text(&cmd);
        a.toast("Скопировано", false);
    });
    acts.append(&copy);
    let edit = button("изм.");
    let (a, s2) = (app.clone(), s.clone());
    edit.connect_clicked(move |_| {
        a.clear_drafts(&["sname", "saddr", "snote", "stags"]);
        a.set_flag("server-open", "1");
        a.set_flag("server-edit", &text_of(&s2, "server"));
        let mut d = a.drafts.borrow_mut();
        d.insert("sname".into(), text_of(&s2, "name"));
        d.insert("saddr".into(), text_of(&s2, "server"));
        d.insert("snote".into(), if s2["own"].as_bool().unwrap_or(false) { text_of(&s2, "note") } else { String::new() });
        d.insert("stags".into(), tag_text(&s2["tags"]));
        drop(d);
        a.redraw_page();
    });
    acts.append(&edit);
    let (a, srv, name) = (app.clone(), addr.clone(), text_of(s, "name"));
    if s["own"].as_bool().unwrap_or(false) {
        acts.append(&sure("×", "удалить?", move || run_plain(&a, "server_remove", json!({"server": srv, "name": name}), None)));
    } else {
        acts.append(&sure("убрать", "убрать из списка?", move || run_plain(&a, "server_hide", json!({"server": srv}), None)));
    }
    line.append(&acts);
    line
}

/// Открыть форму туннеля (новый или правка); введённое запоминается в черновиках.
fn open_tunnel(app: &Rc<App>, values: &[(&str, String)], editing: &str) {
    app.clear_drafts(&["tname", "tnote", "tserver", "tport", "ttarget", "tkind", "ttags"]);
    app.set_flag("tunnel-open", "1");
    app.set_flag("tunnel-edit", editing);
    for (k, v) in values {
        app.drafts.borrow_mut().insert((*k).into(), v.clone());
    }
    app.redraw_page();
}

/// Закрыть форму туннеля и забыть черновики.
fn close_tunnel(app: &Rc<App>) {
    app.set_flag("tunnel-open", "");
    app.set_flag("tunnel-edit", "");
    app.clear_drafts(&["tname", "tnote", "tserver", "tport", "ttarget", "tkind", "ttags"]);
}

/// Блок «Туннели»: список и форма добавления.
fn tunnels_block(app: &Rc<App>, data: &Value) -> gtk4::Box {
    let block = column(8);
    block.add_css_class("block");
    let tunnels = data["tunnels"].as_array().cloned().unwrap_or_default();
    let open = app.flag("tunnel-open") == "1";
    let a = app.clone();
    block.append(&heading(&format!("туннели · {}", tunnels.len()), "+ туннель", move || open_tunnel(&a, &[], "")));
    if open {
        let editing = app.flag("tunnel-edit");
        let save: Rc<dyn Fn()> = {
            let (a, editing) = (app.clone(), editing.clone());
            Rc::new(move || {
                let d = |k: &str| a.draft(k);
                let kind = match d("tkind") {
                    k if k.is_empty() => "L".to_string(),
                    k => k,
                };
                let args = json!({"name": d("tname"), "note": d("tnote"), "server": d("tserver"), "port": d("tport"), "target": d("ttarget"), "kind": kind, "old": editing, "tags": d("ttags")});
                run(&a, "tunnel_save", args, None, |app, done| {
                    if done.is_some() {
                        close_tunnel(app);
                    }
                });
            })
        };
        let form = column(8);
        form.add_css_class("line");
        // вставленная целиком команда ssh раскладывается по полям
        let name = input(app, "tname", "название или команда ssh целиком", Some(save.clone()));
        let a = app.clone();
        name.connect_activate(move |e| {
            let text = e.text().to_string();
            if !text.trim_start().starts_with("ssh") {
                return;
            }
            a.call_bg("tunnel_parse", json!({"text": text}), |app, done| match done {
                Ok(found) if !found.is_null() => {
                    {
                        let mut d = app.drafts.borrow_mut();
                        d.insert("tkind".into(), text_of(&found, "kind"));
                        d.insert("tserver".into(), text_of(&found, "server"));
                        d.insert("tport".into(), text_of(&found, "port"));
                        d.insert("ttarget".into(), text_of(&found, "target"));
                        let n = format!("порт {}", text_of(&found, "port"));
                        d.insert("tname".into(), n);
                    }
                    if !text_of(&found, "skipped").is_empty() {
                        app.toast(&format!("{} не перенесены: пропишите в ~/.ssh/config", text_of(&found, "skipped")), true);
                    }
                    app.redraw_page();
                }
                Ok(_) => {}
                Err(e) => app.fail(&e),
            });
        });
        let r1 = row(8);
        r1.append(&name);
        r1.append(&input(app, "tnote", "описание: зачем нужен", Some(save.clone())));
        form.append(&r1);
        let r2 = row(8);
        let list = StringList::new(&KINDS.iter().map(|(_, n)| *n).collect::<Vec<_>>());
        let kind = DropDown::new(Some(list), gtk4::Expression::NONE);
        let current = app.draft("tkind");
        kind.set_selected(KINDS.iter().position(|(k, _)| *k == current).unwrap_or(0) as u32);
        let a = app.clone();
        kind.connect_selected_notify(move |d| {
            a.drafts.borrow_mut().insert("tkind".into(), KINDS[d.selected() as usize].0.into());
        });
        r2.append(&kind);
        r2.append(&input(app, "tserver", "сервер: user@host", Some(save.clone())));
        form.append(&r2);
        let r3 = row(8);
        r3.append(&input(app, "tport", "порт: 5433", Some(save.clone())));
        r3.append(&input(app, "ttarget", "куда: localhost:5432", Some(save.clone())));
        form.append(&r3);
        form.append(&input(app, "ttags", "теги: #проект #клиент", Some(save.clone())));
        let acts = row(8);
        let ok = button("сохранить");
        ok.add_css_class("main");
        let s = save.clone();
        ok.connect_clicked(move |_| s());
        let cancel = button("отмена");
        let a = app.clone();
        cancel.connect_clicked(move |_| {
            close_tunnel(&a);
            a.redraw_page();
        });
        acts.append(&ok);
        acts.append(&cancel);
        form.append(&acts);
        block.append(&form);
    }
    for t in &tunnels {
        block.append(&tunnel_row(app, t));
    }
    if tunnels.is_empty() && !open {
        let l = label("Пусто.");
        l.add_css_class("muted");
        block.append(&l);
    }
    block
}

/// Строка туннеля: состояние и описание; «включить»/«выключить», «в терминале» (ввести пароль вручную), «копировать» команду, «изм.» и удаление с подтверждением.
fn tunnel_row(app: &Rc<App>, t: &Value) -> gtk4::Box {
    let id = text_of(t, "id");
    let state = text_of(t, "state");
    let up = state == "on" || state == "wait";
    let line = row(16);
    line.add_css_class("line");
    let switch = gtk4::Switch::new();
    switch.set_active(up);
    switch.set_valign(gtk4::Align::Center);
    switch.set_tooltip_text(Some(if up { "выключить" } else { "включить" }));
    let (a, tid) = (app.clone(), id.clone());
    switch.connect_state_set(move |sw, want| {
        if want != (sw.state()) {
            run_plain(&a, "tunnel_toggle", json!({"id": tid}), None);
        }
        gtk4::glib::Propagation::Proceed
    });
    line.append(&switch);
    let left = column(2);
    left.set_hexpand(true);
    let head = row(8);
    let n = label(&text_of(t, "name"));
    n.add_css_class("line-title");
    head.append(&n);
    let d = label(&text_of(t, "describe"));
    d.add_css_class("muted");
    head.append(&d);
    if let Some(tg) = tag_line(app, &t["tags"]) {
        head.append(&tg);
    }
    left.append(&head);
    let sub = row(8);
    let note = label(&text_of(t, "note"));
    note.add_css_class("muted");
    sub.append(&note);
    let text = label(&text_of(t, "text"));
    text.add_css_class(state_class(&state));
    sub.append(&text);
    left.append(&sub);
    line.append(&left);
    let acts = row(6);
    acts.set_valign(gtk4::Align::Center);
    if state == "error" {
        let b = button("в терминале");
        let (a, tid) = (app.clone(), id.clone());
        b.connect_clicked(move |_| run_plain(&a, "tunnel_terminal", json!({"id": tid}), None));
        acts.append(&b);
    }
    let edit = button("изм.");
    let (a, t2) = (app.clone(), t.clone());
    edit.connect_clicked(move |_| {
        open_tunnel(
            &a,
            &[
                ("tname", text_of(&t2, "name")),
                ("tnote", text_of(&t2, "note")),
                ("tserver", text_of(&t2, "server")),
                ("tport", text_of(&t2, "port")),
                ("ttarget", text_of(&t2, "target")),
                ("tkind", text_of(&t2, "kind")),
                ("ttags", tag_text(&t2["tags"])),
            ],
            &text_of(&t2, "id"),
        );
    });
    acts.append(&edit);
    let copy = button("копировать");
    let (a, cmd) = (app.clone(), text_of(t, "command"));
    copy.connect_clicked(move |_| {
        a.copy_text(&cmd);
        a.toast("Скопировано", false);
    });
    acts.append(&copy);
    let (a, tid) = (app.clone(), id);
    acts.append(&sure("×", "удалить?", move || run_plain(&a, "tunnel_remove", json!({"id": tid}), None)));
    line.append(&acts);
    line
}
