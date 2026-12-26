//! Доска задач и окно правки задачи.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, glib, Align, DragSource, DropTarget, Entry, ScrolledWindow, StringList, Widget};
use serde_json::{json, Value};

use crate::app::{button, column, label, row, text_of, App};
use crate::shell::due_text;

/// Страница «Задачи»: кнопки режима правки колонок в строке записи и сама доска.
pub fn page(app: &Rc<App>) -> Widget {
    let page = column(8);
    // кнопки живут в строке записи, справа от поля, как на обзоре: отдельная строка доске не нужна
    let bar = row(6);
    bar.add_css_class("canvas-tools");
    if app.editing_columns.get() {
        let add = button("+ колонка");
        add.add_css_class("soft");
        let a = app.clone();
        add.connect_clicked(move |_| {
            let mut columns = a.data.borrow()["columns"].as_array().cloned().unwrap_or_default();
            columns.push(json!({"name": "новая"}));
            a.act("set_columns", a.in_space(json!({"columns": columns})));
        });
        bar.append(&add);
    }
    let toggle = button(if app.editing_columns.get() { "✓ закончить правку" } else { "✎ колонки" });
    toggle.add_css_class(if app.editing_columns.get() { "main" } else { "soft" });
    let a = app.clone();
    toggle.connect_clicked(move |_| {
        a.editing_columns.set(!a.editing_columns.get());
        a.render();
    });
    bar.append(&toggle);
    crate::pages::overview::drop_tools(app);
    app.quick_row.append(&bar);
    if app.editing_columns.get() {
        let hint = label("Правка колонок: название меняется в поле, стрелки переставляют колонки, «×» убирает колонку (задачи не удаляются)");
        hint.add_css_class("muted");
        hint.set_xalign(0.0);
        page.append(&hint);
    }
    page.append(&board(app));
    page.upcast()
}

/// Доска задач с колонками; в режиме правки колонки можно переименовывать, двигать, добавлять и удалять. Используется и на странице, и в карточке на обзоре.
pub(super) fn board(app: &Rc<App>) -> Widget {
    let edit = app.editing_columns.get();
    let data = app.data.borrow().clone();
    let columns = data["columns"].as_array().cloned().unwrap_or_default();
    let tasks = data["tasks"].as_array().cloned().unwrap_or_default();
    let boardbox = row(12);
    boardbox.set_homogeneous(true);
    boardbox.set_vexpand(true);
    let save = {
        let app = app.clone();
        move |next: Vec<Value>| {
            app.act("set_columns", app.in_space(json!({"columns": next})));
        }
    };
    for (i, c) in columns.iter().enumerate() {
        let id = text_of(c, "id");
        let mut mine: Vec<&Value> = tasks.iter().filter(|t| text_of(t, "column") == id).collect();
        mine.sort_by_key(|t| match text_of(t, "due") {
            d if d.is_empty() => "9".to_string(),
            d => d,
        });
        let col = column(0);
        col.add_css_class("column");
        if id == "done" {
            col.add_css_class("done");
        }
        if edit {
            col.add_css_class("editing");
            col.append(&column_head(c, i, (columns.len(), mine.len()), &columns, save.clone()));
        } else {
            let t = label(&format!("{} · {}", text_of(c, "name").to_uppercase(), mine.len()));
            t.add_css_class("column-title");
            col.append(&t);
        }
        let list = column(0);
        for t in mine {
            list.append(&card(app, t));
        }
        let scroll = ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
        col.append(&scroll);
        let drop = DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
        let target = col.clone();
        drop.connect_enter(move |_, _, _| {
            target.add_css_class("over");
            gdk::DragAction::MOVE
        });
        let target = col.clone();
        drop.connect_leave(move |_| target.remove_css_class("over"));
        let (a, target, id) = (app.clone(), col.clone(), id.clone());
        drop.connect_drop(move |_, value, _, _| {
            target.remove_css_class("over");
            let Ok(task) = value.get::<String>() else { return false };
            let (a, id) = (a.clone(), id.clone());
            // перестраивать доску посреди собственного сигнала нельзя
            glib::idle_add_local_once(move || {
                if a.data.borrow()["tasks"].as_array().is_some_and(|l| l.iter().any(|t| text_of(t, "id") == task && text_of(t, "column") != id)) {
                    a.act("update_task", a.in_space(json!({"task": task, "column": id})));
                }
            });
            true
        });
        col.add_controller(drop);
        boardbox.append(&col);
    }
    boardbox.upcast()
}

/// Заголовок колонки в режиме правки: название (сохраняется по Enter и при уходе из поля), «←» «→» меняют порядок, «×» удаляет со вторым нажатием; колонка «done» не удаляется.
fn column_head(c: &Value, i: usize, (count, tasks): (usize, usize), columns: &[Value], save: impl Fn(Vec<Value>) + Clone + 'static) -> gtk4::Box {
    let head = row(4);
    head.add_css_class("column-head");
    let name = Entry::builder().text(text_of(c, "name")).hexpand(true).placeholder_text("название колонки").build();
    name.add_css_class("column-name");
    let id = text_of(c, "id");
    // имя сохраняется по Enter и при уходе из поля, иначе набранное терялось при щелчке мимо
    let rename: Rc<dyn Fn(&Entry)> = {
        let (cols, s, old) = (columns.to_vec(), save.clone(), text_of(c, "name"));
        Rc::new(move |e| {
            let now = e.text().to_string();
            if now == old || now.trim().is_empty() {
                return;
            }
            s(cols
                .iter()
                .map(|x| {
                    if text_of(x, "id") == id {
                        let mut y = x.clone();
                        y["name"] = now.clone().into();
                        y
                    } else {
                        x.clone()
                    }
                })
                .collect());
        })
    };
    let r = rename.clone();
    name.connect_activate(move |e| r(e));
    let focus = gtk4::EventControllerFocus::new();
    let (r, e) = (rename, name.clone());
    focus.connect_leave(move |_| r(&e));
    name.add_controller(focus);
    head.append(&name);
    let n = label(&tasks.to_string());
    n.add_css_class("chip");
    n.set_tooltip_text(Some("задач в колонке"));
    head.append(&n);
    for (text, tip, to, ok) in [("←", "сдвинуть влево", i.wrapping_sub(1), i > 0), ("→", "сдвинуть вправо", i + 1, i + 1 < count)]
    {
        let b = tool_button(text, tip);
        b.set_sensitive(ok);
        let (cols, s) = (columns.to_vec(), save.clone());
        b.connect_clicked(move |_| {
            let mut next = cols.clone();
            next.swap(i, to);
            s(next);
        });
        head.append(&b);
    }
    if text_of(c, "id") == "done" {
        let ok = tool_button("✓", "колонка завершённых задач: удалить нельзя");
        ok.set_sensitive(false);
        head.append(&ok);
    } else {
        let drop = tool_button("×", "убрать колонку (второе нажатие подтверждает)");
        let (cols, s, id) = (columns.to_vec(), save, text_of(c, "id"));
        let armed = std::rc::Rc::new(std::cell::Cell::new(false));
        drop.connect_clicked(move |b| {
            if armed.get() {
                s(cols.iter().filter(|x| text_of(x, "id") != id).cloned().collect());
                return;
            }
            armed.set(true);
            b.set_label("убрать?");
            b.add_css_class("danger");
            let (b, armed) = (b.clone(), armed.clone());
            glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
                armed.set(false);
                b.set_label("×");
                b.remove_css_class("danger");
            });
        });
        head.append(&drop);
    }
    head
}

/// Маленькая кнопка заголовка колонки в режиме правки.
fn tool_button(text: &str, tip: &str) -> gtk4::Button {
    let b = button(text);
    b.add_css_class("cardbtn");
    b.set_tooltip_text(Some(tip));
    b
}

/// Карточка задачи: название, срок (просроченный подсвечивается, кроме выполненных) и теги; щелчок открывает правку, перетаскивание на другую колонку переносит задачу.
fn card(app: &Rc<App>, task: &Value) -> gtk4::Box {
    let node = column(0);
    node.add_css_class("task");
    let title = label(&text_of(task, "title"));
    title.add_css_class("task-title");
    node.append(&title);
    let (due, hot) = due_text(&text_of(task, "due"));
    let tags: Vec<String> = task["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect();
    let small = [due, tags.join(" ")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("  ");
    if !small.is_empty() {
        let l = label(&small);
        l.add_css_class("task-small");
        if hot && text_of(task, "column") != "done" {
            l.add_css_class("hot");
        }
        node.append(&l);
    }
    let id = text_of(task, "id");
    let source = DragSource::new();
    source.set_actions(gdk::DragAction::MOVE);
    let value = id.to_value();
    source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&value)));
    node.add_controller(source);
    let click = gtk4::GestureClick::new();
    let (a, t) = (app.clone(), task.clone());
    click.connect_released(move |_, _, _, _| {
        let (a, t) = (a.clone(), t.clone());
        glib::idle_add_local_once(move || edit(&a, &t));
    });
    node.add_controller(click);
    node
}

/// Окно правки задачи: название, колонка, срок («2026-12-31 18:00»), теги; удаление со вторым нажатием.
pub fn edit(app: &Rc<App>, task: &Value) {
    let data = app.data.borrow().clone();
    let columns = data["columns"].as_array().cloned().unwrap_or_default();
    let title = Entry::builder().text(text_of(task, "title")).build();
    let due = Entry::builder().text(text_of(task, "due").replace('T', " ")).placeholder_text("2026-12-31 18:00").build();
    let names: Vec<String> = columns.iter().map(|c| text_of(c, "name")).collect();
    let list = StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let place = gtk4::DropDown::new(Some(list), gtk4::Expression::NONE);
    place.set_selected(columns.iter().position(|c| text_of(c, "id") == text_of(task, "column")).unwrap_or(0) as u32);
    let tags = Entry::builder()
        .text(task["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect::<Vec<_>>().join(" "))
        .placeholder_text("теги: #проект #клиент")
        .build();
    let (a, task) = (app.clone(), task.clone());
    app.modal(move |b| {
        let field = |name: &str, w: &Widget| {
            let l = label(name);
            l.add_css_class("field-label");
            b.append(&l);
            b.append(w);
        };
        field("задача", title.upcast_ref());
        field("срок", due.upcast_ref());
        field("где", place.upcast_ref());
        field("теги", tags.upcast_ref());
        let ask = row(8);
        ask.set_halign(Align::End);
        for who in ["claude", "codex"] {
            let ob = button(&format!("отдать {who}"));
            let (a, t) = (a.clone(), task.clone());
            ob.connect_clicked(move |_| {
                a.close_modal();
                a.call_bg("ask", json!({"who": who, "space": a.space(), "task": t["id"]}), |app, done| {
                    if let Err(e) = done {
                        app.fail(&e);
                    }
                });
            });
            ask.append(&ob);
        }
        b.append(&ask);
        let buttons = row(8);
        buttons.set_halign(Align::End);
        let delete = button("удалить");
        let armed = Rc::new(std::cell::Cell::new(false));
        let (x, t) = (a.clone(), task.clone());
        delete.connect_clicked(move |d| {
            // удаление только со второго нажатия
            if armed.get() {
                x.close_modal();
                x.act("delete_task", x.in_space(json!({"task": t["id"]})));
                return;
            }
            armed.set(true);
            d.set_label("удалить?");
            let (d, armed) = (d.clone(), armed.clone());
            glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
                armed.set(false);
                d.set_label("удалить");
            });
        });
        let cancel = button("отмена");
        let x = a.clone();
        cancel.connect_clicked(move |_| x.close_modal());
        let save = button("сохранить");
        save.add_css_class("main");
        let (x, t, cols) = (a.clone(), task.clone(), columns.clone());
        save.connect_clicked(move |_| {
            x.close_modal();
            let words: Vec<String> = regex::Regex::new(r"[\p{L}\d_-]+").unwrap().find_iter(&tags.text()).map(|m| m.as_str().to_lowercase()).collect();
            let column = cols.get(place.selected() as usize).map(|c| text_of(c, "id")).unwrap_or_default();
            x.act(
                "update_task",
                x.in_space(json!({"task": t["id"], "title": title.text().to_string(), "column": column,
                "due": due.text().trim().replacen(' ', "T", 1), "tags": words})),
            );
        });
        buttons.append(&delete);
        buttons.append(&cancel);
        buttons.append(&save);
        b.append(&buttons);
    });
}
