//! «Выборки»: дела всех пространств по строке запроса, готовые фильтры и сохранённые выборки.

use std::cell::Cell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Widget};
use serde_json::json;

use super::common::input;
use super::records::section_head;
use crate::app::{button, column, label, row, text_of, App};

/// Готовые фильтры: название и запрос.
const PRESETS: [(&str, &str); 6] = [
    ("Сегодня", "открытые сегодня"),
    ("Завтра", "открытые завтра"),
    ("Просрочено", "просрочено"),
    ("Неделя", "открытые неделя"),
    ("Без срока", "открытые без:срока"),
    ("Все записи", ""),
];

const QUERY: &str = "vw-q";
const NAME: &str = "vw-name";

/// Текущий запрос; пока его не меняли, показываются дела на сегодня.
fn current(app: &App) -> String {
    match app.drafts.borrow().get(QUERY) {
        Some(q) => q.clone(),
        None => PRESETS[0].1.to_string(),
    }
}

fn set_query(app: &Rc<App>, q: &str) {
    log::debug!("desk:pages/views::set_query({})", [chernila_core::journal::arg("q", &q)].join(", "));
    app.drafts.borrow_mut().insert(QUERY.into(), q.into());
    app.redraw_page();
}

/// Наполнить список результатов делами по запросу. Служба отвечает в фоне; ответ на устаревший запрос отбрасывается.
fn fill(app: &Rc<App>, list: &gtk4::Box, count: &gtk4::Label, q: &str, latest: &Rc<Cell<u64>>) {
    log::trace!("desk:pages/views::fill({})", [chernila_core::journal::arg("q", &q)].join(", "));
    let ask = latest.get() + 1;
    log::trace!("views: query #{ask}, chars in the line {}", q.chars().count());
    latest.set(ask);
    let (list, count, latest) = (list.clone(), count.clone(), latest.clone());
    app.call_bg("query", json!({"q": q}), move |app, done| {
        if latest.get() != ask {
            return;
        }
        match done {
            Ok(found) => show(app, &list, &count, found.as_array().cloned().unwrap_or_default()),
            Err(e) => app.fail(&e),
        }
    });
}

fn show(app: &Rc<App>, list: &gtk4::Box, count: &gtk4::Label, found: Vec<serde_json::Value>) {
    while let Some(c) = list.first_child() {
        list.remove(&c);
    }
    count.set_text(&found.len().to_string());
    if found.is_empty() {
        let none = label("Нет записей");
        none.add_css_class("muted");
        none.set_xalign(0.0);
        list.append(&none);
    }
    for t in found.iter().take(200) {
        list.append(&super::calendar::card(app, t));
    }
}

pub fn page(app: &Rc<App>) -> Widget {
    let q = current(app);
    let page = column(10);

    // заголовок и сохранение текущего запроса
    let head = row(8);
    let title = section_head("Все пространства", 0);
    let count = title.last_child().and_then(|w| w.downcast::<gtk4::Label>().ok());
    title.set_hexpand(true);
    head.append(&title);
    let name = input(app, NAME, "Название выборки", None);
    name.set_hexpand(false);
    name.set_width_chars(20);
    name.set_valign(Align::Center);
    head.append(&name);
    let save = button("Сохранить выборку");
    save.add_css_class("outline");
    let a = app.clone();
    save.connect_clicked(move |_| {
        let (name, q) = (a.draft(NAME), current(&a));
        a.act_then("save_view", json!({"name": name, "q": q}), |a, _| {
            a.clear_drafts(&[NAME]);
            a.redraw_page();
        });
    });
    head.append(&save);
    page.append(&head);

    // готовые фильтры
    let presets = row(6);
    for (caption, query) in PRESETS {
        let b = button(caption);
        b.add_css_class(if q == query { "main" } else { "ghost" });
        let a = app.clone();
        b.connect_clicked(move |_| set_query(&a, query));
        presets.append(&b);
    }
    page.append(&presets);

    // сохранённые выборки
    let views = app.call("views", json!({})).unwrap_or_else(|_| json!([]));
    let views = views.as_array().cloned().unwrap_or_default();
    if !views.is_empty() {
        let saved = row(6);
        for v in &views {
            let b = button(&text_of(v, "name"));
            b.add_css_class(if q == text_of(v, "q") { "main" } else { "outline" });
            let (a, query) = (app.clone(), text_of(v, "q"));
            b.connect_clicked(move |_| set_query(&a, &query));
            saved.append(&b);
            let x = button("×");
            x.add_css_class("ghost");
            x.set_tooltip_text(Some("Удалить выборку"));
            let (a, id) = (app.clone(), text_of(v, "id"));
            x.connect_clicked(move |_| {
                a.act_then("delete_view", json!({"view": id}), |a, _| a.redraw_page());
            });
            saved.append(&x);
        }
        page.append(&saved);
    }

    // строка запроса
    let list = column(0);
    let latest = Rc::new(Cell::new(0));
    let counter = count.unwrap_or_else(|| label(""));
    let line = row(8);
    let entry = gtk4::Entry::builder().text(&q).placeholder_text("сегодня #работа -#ожидание").hexpand(true).build();
    let (a, l, c, n) = (app.clone(), list.clone(), counter.clone(), latest.clone());
    entry.connect_changed(move |e| {
        a.drafts.borrow_mut().insert(QUERY.into(), e.text().to_string());
        fill(&a, &l, &c, &e.text(), &n);
    });
    line.append(&entry);
    let clear = button("Очистить");
    clear.add_css_class("outline");
    let a = app.clone();
    clear.connect_clicked(move |_| set_query(&a, ""));
    line.append(&clear);
    page.append(&line);
    let hint = label("Фильтры можно сочетать · тип:задача · проект:Имя · пространство:Личное · #тег · -#тег · выполнено · просрочено · дата:2026-12-31");
    hint.add_css_class("muted");
    hint.set_xalign(0.0);
    page.append(&hint);

    fill(app, &list, &counter, &q, &latest);
    let scroll = gtk4::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    page.append(&scroll);
    page.upcast()
}
