//! Заметки: список, чтение markdown и правка.

use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gdk, glib, Align, ScrolledWindow, TextView, Widget, WrapMode};
use serde_json::{json, Value};

use super::records::{section_add, section_head};
use crate::app::{button, column, label, row, text_of, App};
use crate::md;

/// Создать заметку «Новая заметка» и сразу открыть её на правку.
pub fn new_note(app: &Rc<App>) {
    app.act_then("add_note", app.in_space(json!({"title": "Новая заметка"})), |app, name| {
        *app.note_name.borrow_mut() = name.as_str().map(String::from);
        app.editing.set(true);
        app.show("notes");
    });
}

/// Страница «Заметки»: создание первой заметки или список с открытой заметкой.
/// Ширина окна, при которой список заметок и сама заметка не помещаются рядом.
const NARROW_NOTES: i32 = 1100;

pub fn page(app: &Rc<App>) -> Widget {
    let data = app.data.borrow().clone();
    let notes = data["notes"].as_array().cloned().unwrap_or_default();
    let wanted = app.note_name.borrow().clone();
    let note = notes.iter().find(|n| Some(text_of(n, "name")) == wanted).or(notes.first());
    *app.note_name.borrow_mut() = note.map(|n| text_of(n, "name"));

    let Some(note) = note else {
        let empty = column(0);
        empty.set_valign(Align::Start);
        let head = section_head("Заметки", 0);
        let a = app.clone();
        head.append(&section_add("Новая заметка", move || new_note(&a)));
        empty.append(&head);
        let a = app.clone();
        empty.append(&super::common::empty_state(
            "Заметок пока нет",
            Some(super::common::EmptyAction {
                icon: Some(crate::icons::ADD), label: "Новая заметка".into(), on_click: Box::new(move || new_note(&a))
            }),
        ));
        return empty.upcast();
    };

    let list = column(2);
    let caption = label("MARKDOWN");
    caption.add_css_class("field-caption");
    caption.set_xalign(0.0);
    caption.set_margin_start(8);
    caption.set_margin_bottom(6);
    list.append(&caption);
    for n in &notes {
        let b = gtk4::Button::new();
        b.add_css_class("note-item");
        if note["name"] == n["name"] {
            b.add_css_class("on");
        }
        let item = column(3);
        let title = label(&text_of(n, "title"));
        title.set_xalign(0.0);
        title.set_wrap(false);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        let date = label(&changed_date(n));
        date.add_css_class("muted");
        date.add_css_class("note-date");
        date.set_xalign(0.0);
        item.append(&title);
        item.append(&date);
        b.set_child(Some(&item));
        let (a, name) = (app.clone(), text_of(n, "name"));
        b.connect_clicked(move |_| a.open_note(&name));
        list.append(&b);
    }
    // в узком окне список лежит над заметкой: рядом они не помещаются и выталкивают страницу за край окна
    let narrow = app.window.width() < NARROW_NOTES;
    let side = ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk4::PolicyType::Never).build();
    if narrow {
        side.set_size_request(-1, 150);
    } else {
        side.set_size_request(280, -1);
    }
    side.add_css_class("panel-box");

    let view = column(10);
    view.add_css_class("panel-box");
    view.set_hexpand(true);
    view.append(&body(app, note));
    let body = if narrow { column(12) } else { row(16) };
    view.set_vexpand(true);
    body.append(&side);
    body.append(&view);
    // заголовок со счётчиком и «＋» над списком и заметкой
    let page = column(0);
    let head = section_head("Заметки", notes.len());
    let a = app.clone();
    head.append(&section_add("Новая заметка", move || new_note(&a)));
    page.append(&head);
    page.append(&body);
    page.upcast()
}

/// Дата последнего изменения заметки «ДД.ММ.ГГГГ».
fn changed_date(note: &Value) -> String {
    log::trace!("desk:pages/notes::changed_date({})", [chernila_core::journal::arg_json("note", note)].join(", "));
    let seconds = note["changed"].as_i64().unwrap_or(0);
    chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.with_timezone(&chrono::Local).format("%d.%m.%Y").to_string()).unwrap_or_default()
}

/// Оформленный текст заметки: галочки списка дел записываются обратно в файл.
fn rendered(app: &Rc<App>, note: &Value, text: &str) -> gtk4::Box {
    log::trace!("desk:pages/notes::rendered({})", [chernila_core::journal::arg_json("note", note), chernila_core::journal::arg("text", &text)].join(", "));
    let (a, n, sp) = (app.clone(), note.clone(), app.space());
    let on_check: Rc<dyn Fn(usize)> = Rc::new(move |at| {
        let text = text_of(&n, "text");
        let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
        if let Some(line) = lines.get_mut(at) {
            *line = if line.contains("[ ]") { line.replacen("[ ]", "[x]", 1) } else { line.replacen("[x]", "[ ]", 1).replacen("[X]", "[ ]", 1) };
        }
        a.act("save_note", json!({"space": sp, "name": n["name"], "text": lines.join("\n")}));
    });
    md::render(app, text, Some(on_check), 900)
}

/// Заметка: «Читать» (оформление Markdown) или «Править MD» (исходник слева, оформление справа); правка сохраняется через 500 мс после последнего нажатия; есть вставка картинки из буфера и удаление.
fn body(app: &Rc<App>, note: &Value) -> gtk4::Box {
    log::trace!("desk:pages/notes::body({})", [chernila_core::journal::arg_json("note", note)].join(", "));
    let editing = app.editing.get();
    let space = app.space();
    let name = text_of(note, "name");
    let holder = column(10);

    // панель: имя файла слева, режимы и действия справа
    let bar = row(6);
    let file = label(&format!("{name}.md"));
    file.add_css_class("muted");
    file.set_hexpand(true);
    file.set_xalign(0.0);
    file.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
    bar.append(&file);
    let mode = |text: &str, on: bool| {
        let b = button(text);
        b.add_css_class("mode");
        if on {
            b.add_css_class("on");
        }
        b
    };
    let read = mode("Читать", !editing);
    let a = app.clone();
    read.connect_clicked(move |_| {
        a.editing.set(false);
        a.flush();
        a.load(None);
    });
    let edit = mode("Править MD", editing);
    let a = app.clone();
    edit.connect_clicked(move |_| {
        a.editing.set(true);
        a.render();
    });
    let narrow = app.window.width() < NARROW_NOTES;
    let image = crate::icons::icon_button(crate::icons::ADD, if narrow { "" } else { "Картинка из буфера" });
    image.add_css_class("mode");
    image.set_tooltip_text(Some("Вставить картинку из буфера обмена"));
    image.update_property(&[gtk4::accessible::Property::Label("Картинка из буфера")]);
    let a = app.clone();
    image.connect_clicked(move |_| insert_image(&a, None));
    let (a, n) = (app.clone(), name.clone());
    let delete = super::common::sure("Удалить", "Удалить заметку?", move || {
        *a.pending_note.borrow_mut() = None;
        let n2 = n.clone();
        a.act_then("delete_note", a.in_space(json!({"name": n})), move |a, _| crate::drafts::Draft::new(a, &a.space(), "note", &n2).update(None));
    });
    delete.add_css_class("mode");
    delete.add_css_class("debt-delete");
    for b in [&read, &edit, &image, &delete] {
        bar.append(b);
    }
    holder.append(&bar);
    let draft = crate::drafts::Draft::new(app, &space, "note", &name);
    let stored = draft.read().filter(|v| v["text"].is_string() && v["text"] != note["text"]);
    let saved = stored.as_ref().map(|v| text_of(v, "text"));
    if let Some(copy) = &saved {
        let recovery = if app.window.width() < 1000 { column(4) } else { row(8) };
        let hint = label("Несохранённый черновик");
        hint.set_xalign(0.0);
        holder.append(&hint);
        delete.set_sensitive(false);
        edit.set_sensitive(false);
        image.set_sensitive(false);
        if stored.as_ref().is_some_and(|v| v["expected"] == note["text"]) {
            let restore = button("Восстановить");
            let (a, d, request) = (app.clone(), draft.clone(), app.in_space(json!({"name":name,"text":copy,"expected":note["text"]})));
            restore.connect_clicked(move |_| {
                let d = d.clone();
                a.act_then("save_note", request.clone(), move |_, _| d.update(None));
            });
            recovery.append(&restore);
        }
        let recover = button("Сохранить копию");
        let discard = button("Удалить черновик");
        let (a, d, body, title) = (app.clone(), draft.clone(), copy.clone(), format!("{name} — черновик"));
        recover.connect_clicked(move |_| {
            let d = d.clone();
            a.act_then("add_note", a.in_space(json!({"title":title,"body":body})), move |a, key| {
                d.update(None);
                *a.note_name.borrow_mut() = key.as_str().map(String::from);
                a.render();
            });
        });
        let (a, d) = (app.clone(), draft.clone());
        discard.connect_clicked(move |_| {
            d.update(None);
            a.pending_note.borrow_mut().take();
            a.load(None);
        });
        recovery.append(&recover);
        recovery.append(&discard);
        holder.append(&recovery);
    }
    let recovering = saved.is_some();
    let contents = saved.unwrap_or_else(|| text_of(note, "text"));

    if editing && !recovering {
        let text = TextView::new();
        text.set_wrap_mode(WrapMode::WordChar);
        text.set_left_margin(10);
        text.set_right_margin(10);
        text.set_top_margin(8);
        text.add_css_class("note-source");
        text.buffer().set_text(&contents);

        // оформление справа обновляется вслед за набором
        let preview = column(0);
        preview.set_margin_start(16);
        preview.set_margin_end(16);
        preview.append(&rendered(app, note, &contents));
        let preview_timer: Rc<std::cell::RefCell<Option<glib::SourceId>>> = Rc::default();

        let a = app.clone();
        let (sp, nm) = (space.clone(), name.clone());
        let (view, source) = (preview.clone(), note.clone());
        text.buffer().connect_changed(move |buf| {
            let all = buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string();

            let data = a.data.borrow();
            let expected = data["notes"].as_array().and_then(|notes| notes.iter().find(|n| n["name"] == nm)).map(|n| text_of(n, "text")).unwrap_or_default();
            draft.update(Some(json!({"text":all,"expected":expected})));
            *a.pending_note.borrow_mut() = Some(json!({"space":sp,"name":nm,"text":all,"expected":expected}));
            if let Some(t) = a.save_timer.borrow_mut().take() {
                t.remove();
            }
            let a2 = a.clone();
            *a.save_timer.borrow_mut() = Some(glib::timeout_add_local_once(Duration::from_millis(500), move || {
                *a2.save_timer.borrow_mut() = None;
                a2.flush();
            }));
            if let Some(t) = preview_timer.borrow_mut().take() {
                t.remove();
            }
            let (a3, view, source, timer) = (a.clone(), view.clone(), source.clone(), preview_timer.clone());
            *preview_timer.borrow_mut() = Some(glib::timeout_add_local_once(Duration::from_millis(250), move || {
                *timer.borrow_mut() = None;
                crate::app::clear(&view);
                view.append(&rendered(&a3, &source, &all));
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
        let source_box = ScrolledWindow::builder().child(&text).vexpand(true).hexpand(true).build();
        source_box.add_css_class("note-source-box");
        let preview_box = ScrolledWindow::builder().child(&preview).vexpand(true).hexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
        let split = row(0);
        split.set_homogeneous(true);
        split.set_vexpand(true);
        split.append(&source_box);
        split.append(&preview_box);
        holder.append(&split);
        let hint = label("Исходник .md · сохраняется сам");
        hint.add_css_class("muted");
        hint.set_xalign(0.0);
        holder.append(&hint);
    } else {
        let content = if recovering { md::render(app, &contents, None, 900) } else { rendered(app, note, &contents) };
        content.set_margin_start(28);
        content.set_margin_end(28);
        let scroll = ScrolledWindow::builder().child(&content).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
        holder.append(&scroll);
    }
    holder
}

/// Вставка картинки из буфера в заметку; `at` — смещение курсора в символах.
pub fn insert_image(app: &Rc<App>, at: Option<i32>) {
    log::debug!("desk:pages/notes::insert_image");
    let Some(name) = app.note_name.borrow().clone() else { return app.toast("Сначала откройте заметку", true) };
    app.clipboard_image(move |app, image| {
        let Some(image) = image else { return app.toast("В буфере нет картинки", true) };
        insert_data(app, &name, image, at);
    });
}

/// Картинка (PNG/JPEG в base64) уходит в открытую заметку.
pub fn insert_data_open(app: &Rc<App>, image: String) {
    log::debug!("desk:pages/notes::insert_data_open({})", [chernila_core::journal::arg("image", &image)].join(", "));
    let Some(name) = app.note_name.borrow().clone() else { return app.toast("Сначала откройте заметку", true) };
    insert_data(app, &name, image, None);
}

/// Сохранить картинку в папку заметок (метод `note_image`) и вставить в текст заметки строку `![снимок](путь)` в позицию курсора (или в конец).
fn insert_data(app: &Rc<App>, name: &str, image: String, at: Option<i32>) {
    log::debug!("desk:pages/notes::insert_data({})", [chernila_core::journal::arg("name", &name), chernila_core::journal::arg("image", &image)].join(", "));
    let space = app.space();
    let name = name.to_string();
    app.call_bg("note_image", json!({"space": space, "data": image}), move |app, done| {
        let path = match done {
            Ok(p) => text_of(&json!({"p": p}), "p"),
            Err(e) => return app.fail(&e),
        };
        app.flush();
        app.load_then(None, move |app| {
            let text = app.data.borrow()["notes"]
                .as_array()
                .and_then(|l| l.iter().find(|n| text_of(n, "name") == name).map(|n| text_of(n, "text")))
                .unwrap_or_default();
            let chars: Vec<char> = text.chars().collect();
            let at = at.map(|a| (a.max(0) as usize).min(chars.len())).unwrap_or(chars.len());
            let (head, tail): (String, String) = (chars[..at].iter().collect(), chars[at..].iter().collect());
            let full = format!("{head}\n![снимок]({path})\n{tail}");
            app.act("save_note", json!({"space": space, "name": name, "text": full}));
        });
    });
}
