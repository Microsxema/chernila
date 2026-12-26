//! Заметки: список, чтение markdown и правка.

use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gdk, glib, Align, ScrolledWindow, TextView, Widget, WrapMode};
use serde_json::{json, Value};

use crate::app::{button, column, label, row, text_of, App};
use crate::md;

/// Создать заметку «Новая заметка» и сразу открыть её на правку.
pub fn new_note(app: &Rc<App>) {
    if let Some(name) = app.act("add_note", app.in_space(json!({"title": "Новая заметка"}))) {
        *app.note_name.borrow_mut() = name.as_str().map(String::from);
        app.editing.set(true);
        app.show("notes");
    }
}

/// Страница «Заметки»: список слева и открытая заметка справа.
pub fn page(app: &Rc<App>) -> Widget {
    let data = app.data.borrow().clone();
    let notes = data["notes"].as_array().cloned().unwrap_or_default();
    let wanted = app.note_name.borrow().clone();
    let note = notes.iter().find(|n| Some(text_of(n, "name")) == wanted).or(notes.first()).cloned();
    *app.note_name.borrow_mut() = note.as_ref().map(|n| text_of(n, "name"));

    let list = column(2);
    let add = button("+ заметка");
    let a = app.clone();
    add.connect_clicked(move |_| new_note(&a));
    list.append(&add);
    for n in &notes {
        let b = button(&text_of(n, "title"));
        b.add_css_class("note-item");
        if note.as_ref().is_some_and(|c| c["name"] == n["name"]) {
            b.add_css_class("on");
        }
        if let Some(l) = b.child().and_then(|c| c.downcast::<gtk4::Label>().ok()) {
            l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        }
        let (a, name) = (app.clone(), text_of(n, "name"));
        b.connect_clicked(move |_| a.open_note(&name));
        list.append(&b);
    }
    let side = ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk4::PolicyType::Never).build();
    side.set_size_request(280, -1);
    side.add_css_class("panel-box");

    let view = column(10);
    view.add_css_class("panel-box");
    view.set_hexpand(true);
    match note {
        None => {
            let l = label("Заметок нет. Создайте через «+ заметка» или «!» в строке записи.");
            l.add_css_class("muted");
            view.append(&l);
        }
        Some(n) => view.append(&body(app, &n)),
    }
    let page = row(16);
    page.append(&side);
    page.append(&view);
    page.upcast()
}

/// Заметка: «читать» (оформление Markdown) или «править md»; правка сохраняется через 500 мс после последнего нажатия; есть вставка картинки из буфера и удаление.
fn body(app: &Rc<App>, note: &Value) -> gtk4::Box {
    let editing = app.editing.get();
    let space = app.space();
    let name = text_of(note, "name");
    let holder = column(10);
    let bar = row(6);
    bar.set_halign(Align::End);
    let mode = |text: &str, on: bool| {
        let b = button(text);
        if on {
            b.add_css_class("main");
        }
        b
    };
    let read = mode("читать", !editing);
    let a = app.clone();
    read.connect_clicked(move |_| {
        a.editing.set(false);
        a.flush();
        a.load(None);
    });
    let edit = mode("править md", editing);
    let a = app.clone();
    edit.connect_clicked(move |_| {
        a.editing.set(true);
        a.render();
    });
    let image = button("картинка из буфера");
    let a = app.clone();
    image.connect_clicked(move |_| insert_image(&a, None));
    let delete = button("удалить");
    let (a, n) = (app.clone(), note.clone());
    delete.connect_clicked(move |_| {
        let (a, n) = (a.clone(), n.clone());
        let a2 = a.clone();
        a2.modal(move |b| {
            b.append(&label(&format!("Удалить заметку «{}»?", text_of(&n, "title"))));
            let buttons = row(8);
            buttons.set_halign(Align::End);
            let cancel = button("отмена");
            let x = a.clone();
            cancel.connect_clicked(move |_| x.close_modal());
            let yes = button("удалить");
            yes.add_css_class("main");
            let (x, n) = (a.clone(), n.clone());
            yes.connect_clicked(move |_| {
                x.close_modal();
                *x.pending_note.borrow_mut() = None;
                x.act("delete_note", x.in_space(json!({"name": n["name"]})));
            });
            buttons.append(&cancel);
            buttons.append(&yes);
            b.append(&buttons);
        });
    });
    for b in [&read, &edit, &image, &delete] {
        bar.append(b);
    }
    holder.append(&bar);

    if editing {
        let text = TextView::new();
        text.set_wrap_mode(WrapMode::WordChar);
        text.set_left_margin(10);
        text.set_right_margin(10);
        text.set_top_margin(8);
        text.buffer().set_text(&text_of(note, "text"));
        let a = app.clone();
        let (sp, nm) = (space.clone(), name.clone());
        text.buffer().connect_changed(move |buf| {
            let all = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();
            *a.pending_note.borrow_mut() = Some(json!({"space": sp, "name": nm, "text": all}));
            if let Some(t) = a.save_timer.borrow_mut().take() {
                t.remove();
            }
            let a2 = a.clone();
            *a.save_timer.borrow_mut() = Some(glib::timeout_add_local_once(Duration::from_millis(500), move || {
                *a2.save_timer.borrow_mut() = None;
                a2.flush();
            }));
        });
        // обычная вставка текста остаётся; перехватываем только картинку
        let key = gtk4::EventControllerKey::new();
        key.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let a = app.clone();
        let t = text.clone();
        key.connect_key_pressed(move |_, k, _, mods| {
            if k == gdk::Key::v && mods.contains(gdk::ModifierType::CONTROL_MASK) {
                let formats = WidgetExt::display(&a.window).clipboard().formats();
                if formats.contain_mime_type("image/png") || formats.contain_mime_type("image/jpeg") {
                    let at = t.buffer().cursor_position();
                    insert_image(&a, Some(at));
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
        text.add_controller(key);
        let scroll = ScrolledWindow::builder().child(&text).vexpand(true).build();
        holder.append(&scroll);
    } else {
        let (a, n, sp) = (app.clone(), note.clone(), space.clone());
        let on_check: Rc<dyn Fn(usize)> = Rc::new(move |at| {
            let text = text_of(&n, "text");
            let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
            if let Some(line) = lines.get_mut(at) {
                *line = if line.contains("[ ]") { line.replacen("[ ]", "[x]", 1) } else { line.replacen("[x]", "[ ]", 1).replacen("[X]", "[ ]", 1) };
            }
            a.act("save_note", json!({"space": sp, "name": n["name"], "text": lines.join("\n")}));
        });
        let content = md::render(app, &text_of(note, "text"), Some(on_check), 900);
        content.set_margin_start(28);
        content.set_margin_end(28);
        let scroll = ScrolledWindow::builder().child(&content).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
        holder.append(&scroll);
    }
    holder
}

/// Вставка картинки из буфера в заметку; `at` — смещение курсора в символах.
pub fn insert_image(app: &Rc<App>, at: Option<i32>) {
    let Some(name) = app.note_name.borrow().clone() else { return app.toast("Сначала откройте заметку", true) };
    app.clipboard_image(move |app, image| {
        let Some(image) = image else { return app.toast("В буфере нет картинки", true) };
        insert_data(app, &name, image, at);
    });
}

/// Картинка (PNG/JPEG в base64) уходит в открытую заметку.
pub fn insert_data_open(app: &Rc<App>, image: String) {
    let Some(name) = app.note_name.borrow().clone() else { return app.toast("Сначала откройте заметку", true) };
    insert_data(app, &name, image, None);
}

/// Сохранить картинку в папку заметок (метод `note_image`) и вставить в текст заметки строку `![снимок](путь)` в позицию курсора (или в конец).
fn insert_data(app: &Rc<App>, name: &str, image: String, at: Option<i32>) {
    {
        let space = app.space();
        let path = match app.call("note_image", json!({"space": space, "data": image})) {
            Ok(p) => text_of(&json!({"p": p}), "p"),
            Err(e) => return app.fail(&e),
        };
        app.flush();
        app.load(None);
        let text =
            app.data.borrow()["notes"].as_array().and_then(|l| l.iter().find(|n| text_of(n, "name") == name).map(|n| text_of(n, "text"))).unwrap_or_default();
        let chars: Vec<char> = text.chars().collect();
        let at = at.map(|a| (a.max(0) as usize).min(chars.len())).unwrap_or(chars.len());
        let (head, tail): (String, String) = (chars[..at].iter().collect(), chars[at..].iter().collect());
        let full = format!("{head}\n![снимок]({path})\n{tail}");
        match app.call("save_note", json!({"space": space, "name": name, "text": full})) {
            Ok(_) => app.load(None),
            Err(e) => app.fail(&e),
        }
    }
}
