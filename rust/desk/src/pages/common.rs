//! Общее для страниц: живое чтение, поля с черновиками, действия.

use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{glib, Entry, ScrolledWindow, Widget};
use serde_json::Value;

use crate::app::{button, clear, column, label, App};

/// Функция, которая рисует страницу по прочитанным данным.
pub type View = fn(&Rc<App>, &Value) -> Widget;

/// Страница сразу рисует то, что помнит, и дочитывает свежее.
pub fn live(app: &Rc<App>, name: &'static str, method: &'static str, every: u32, view: View) -> Widget {
    let holder = column(0);
    holder.set_vexpand(true);
    let scroll = ScrolledWindow::builder().child(&holder).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    let draw: Rc<dyn Fn()> = {
        let (app, holder) = (app.clone(), holder.clone());
        Rc::new(move || {
            clear(&holder);
            match app.cache.borrow().get(name) {
                Some(v) => holder.append(&view(&app, v)),
                None => holder.append(&label("Чтение…")),
            }
        })
    };
    draw();
    let fetch: Rc<dyn Fn()> = {
        let (a, h, s) = (app.clone(), holder.clone(), scroll.clone());
        Rc::new(move || {
            let (h, s, draw) = (h.clone(), s.clone(), draw.clone());
            let a2 = a.clone();
            a.call_bg(method, serde_json::json!({}), move |app, done| match done {
                Ok(v) => {
                    a2.cache.borrow_mut().insert(name.into(), v);
                    // пока в странице печатают, она не перестраивается
                    let typing = h.root().and_then(|r| gtk4::prelude::RootExt::focus(&r)).is_some_and(|f| f.is::<gtk4::Text>() && f.is_ancestor(&h));
                    if h.is_mapped() && !typing {
                        let at = s.vadjustment().value();
                        draw();
                        let adj = s.vadjustment();
                        glib::idle_add_local_once(move || adj.set_value(at));
                    }
                }
                Err(e) => app.fail(&e),
            });
        })
    };
    fetch();
    if every > 0 {
        let (weak, app) = (holder.downgrade(), app.clone());
        glib::timeout_add_local(Duration::from_secs(every as u64), move || {
            let Some(h) = weak.upgrade() else { return glib::ControlFlow::Break };
            let busy = app.modal_open() || !app.flag("armed").is_empty();
            if h.is_mapped() && !busy {
                fetch();
            }
            glib::ControlFlow::Continue
        });
    }
    scroll.upcast()
}

/// Поле, набранное в которое живёт в черновиках.
pub fn input(app: &Rc<App>, key: &str, placeholder: &str, on_enter: Option<Rc<dyn Fn()>>) -> Entry {
    let e = Entry::builder().text(app.draft(key)).placeholder_text(placeholder).hexpand(true).build();
    let (a, k) = (app.clone(), key.to_string());
    e.connect_changed(move |e| {
        a.drafts.borrow_mut().insert(k.clone(), e.text().to_string());
    });
    if let Some(f) = on_enter {
        e.connect_activate(move |_| f());
    }
    e
}

/// Действие, перерисовка страницы и срочное; `then(успех)` — что делать дальше.
pub fn run(app: &Rc<App>, method: &str, args: Value, message: Option<&'static str>, then: impl FnOnce(&Rc<App>, Option<Value>) + 'static) {
    app.call_bg(method, args, move |app, done| match done {
        Ok(v) => {
            if let Some(m) = message {
                app.toast(m, false);
            }
            then(app, Some(v));
            app.redraw_page();
            app.refresh_alerts();
        }
        Err(e) => {
            app.fail(&e);
            then(app, None);
        }
    });
}

/// Выполнить действие и показать подсказку; перерисовка не нужна.
pub fn run_plain(app: &Rc<App>, method: &str, args: Value, message: Option<&'static str>) {
    run(app, method, args, message, |_, _| {});
}

/// Опасное срабатывает со второго нажатия.
pub fn sure(text: &str, question: &str, action: impl Fn() + 'static) -> gtk4::Button {
    let b = button(text);
    let (text, question) = (text.to_string(), question.to_string());
    b.connect_clicked(move |b| {
        if b.label().as_deref() == Some(question.as_str()) {
            return action();
        }
        b.set_label(&question);
        let (b, text) = (b.clone(), text.clone());
        glib::timeout_add_local_once(Duration::from_secs(3), move || b.set_label(&text));
    });
    b
}

/// Дата ГГГГ-ММ-ДД в виде «ДД.ММ».
pub fn short(iso: &str) -> String {
    format!("{}.{}", iso.get(8..10).unwrap_or(""), iso.get(5..7).unwrap_or(""))
}

/// Теги из строки: слова и #слова.
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in regex::Regex::new(r"[\p{L}\d_-]+").unwrap().find_iter(text) {
        let t = m.as_str().to_lowercase();
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Теги массивом в строку «#один #два».
pub fn tag_text(tags: &Value) -> String {
    tags.as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect::<Vec<_>>().join(" ")
}

/// Теги карточки: щелчок по тегу открывает поиск по нему.
pub fn tag_line(app: &Rc<App>, tags: &Value) -> Option<gtk4::Box> {
    let list: Vec<&str> = tags.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if list.is_empty() {
        return None;
    }
    let line = crate::app::row(4);
    for t in list {
        let b = button(&format!("#{t}"));
        b.add_css_class("tagchip");
        let (a, q) = (app.clone(), format!("#{t}"));
        b.connect_clicked(move |_| {
            a.set_flag("q", &q);
            a.show("search");
        });
        line.append(&b);
    }
    Some(line)
}
