//! Общее для страниц: живое чтение, поля с черновиками, действия.

use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{glib, Entry, ScrolledWindow, Widget};
use serde_json::Value;

use crate::app::{button, clear, column, label, row, App};

/// Функция, которая рисует страницу по прочитанным данным.
pub type View = fn(&Rc<App>, &Value) -> Widget;

/// Страница сразу рисует то, что помнит, и дочитывает свежее.
pub fn live(app: &Rc<App>, name: &'static str, method: &'static str, every: u32, view: View) -> Widget {
    log::trace!(
        "desk:pages/common::live({})",
        [chernila_core::journal::arg("name", &name), chernila_core::journal::arg("method", &method), chernila_core::journal::arg("every", &every)].join(", ")
    );
    live_with_args(app, name.into(), method, serde_json::json!({}), every, view)
}

/// Каждая область с собственными аргументами получает отдельный ключ кеша.
pub(super) fn live_with_args(app: &Rc<App>, name: String, method: &'static str, args: Value, every: u32, view: View) -> Widget {
    log::trace!(
        "desk:pages/common::live_with_args({})",
        [
            chernila_core::journal::arg("name", &name),
            chernila_core::journal::arg("method", &method),
            chernila_core::journal::arg_json("args", &args),
            chernila_core::journal::arg("every", &every)
        ]
        .join(", ")
    );
    live_build(app, name, method, args, every, view, true)
}

/// Страница без общей прокрутки: шапка стоит на месте, а прокручивает нужную часть сам `view`.
pub fn live_fixed(app: &Rc<App>, name: &'static str, method: &'static str, every: u32, view: View) -> Widget {
    log::trace!(
        "desk:pages/common::live_fixed({})",
        [chernila_core::journal::arg("name", &name), chernila_core::journal::arg("method", &method), chernila_core::journal::arg("every", &every)].join(", ")
    );
    live_build(app, name.into(), method, serde_json::json!({}), every, view, false)
}

fn live_build(app: &Rc<App>, name: String, method: &'static str, args: Value, every: u32, view: View, scrolled: bool) -> Widget {
    log::trace!(
        "desk:pages/common::live_build({})",
        [
            chernila_core::journal::arg("name", &name),
            chernila_core::journal::arg("method", &method),
            chernila_core::journal::arg_json("args", &args),
            chernila_core::journal::arg("every", &every),
            chernila_core::journal::arg("scrolled", &scrolled)
        ]
        .join(", ")
    );
    let holder = column(0);
    holder.set_vexpand(true);
    let scroll = scrolled.then(|| ScrolledWindow::builder().child(&holder).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Automatic).build());
    // тонкая полоса появляется только при прокрутке и ложится в узкий зазор справа, а не на содержимое
    if scrolled {
        holder.set_margin_end(10);
    }
    let draw: Rc<dyn Fn()> = {
        let (app, holder, name) = (app.clone(), holder.downgrade(), name.clone());
        Rc::new(move || {
            let Some(holder) = holder.upgrade() else { return };
            clear(&holder);
            match app.cache.borrow().get(&name) {
                Some(v) => holder.append(&view(&app, v)),
                None => holder.append(&label("Чтение…")),
            }
        })
    };
    draw();
    let fetch: Rc<dyn Fn()> = {
        let (a, h, s) = (app.clone(), holder.downgrade(), scroll.as_ref().map(|s| s.downgrade()));
        Rc::new(move || {
            let Some(h) = h.upgrade() else { return };
            let s = s.as_ref().and_then(|s| s.upgrade());
            let draw = draw.clone();
            let (a2, name) = (a.clone(), name.clone());
            a.call_bg(method, args.clone(), move |app, done| match done {
                Ok(v) => {
                    a2.cache.borrow_mut().insert(name, v);
                    // Перестройка может сбросить ввод или оставить связанный с формой диалог без виджетов.
                    let typing = h.root().and_then(|r| gtk4::prelude::RootExt::focus(&r)).is_some_and(|f| {
                        // поле поиска возвращает себе фокус после каждой перестройки и свежие данные не задерживает
                        f.is::<gtk4::Text>() && f.is_ancestor(&h) && !f.parent().is_some_and(|p| p.has_css_class("passive-input"))
                    });
                    if h.is_mapped() && !typing && !app.modal_open() {
                        let Some(s) = s else { return draw() };
                        let at = s.vadjustment().value();
                        draw();
                        let adj = s.vadjustment();
                        glib::idle_add_local_once(move || adj.set_value(at));
                    }
                }
                Err(e) if h.is_mapped() => app.fail(&e),
                Err(_) => {}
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
    match scroll {
        Some(s) => s.upcast(),
        None => holder.upcast(),
    }
}

/// Поле, набранное в которое живёт в черновиках.
pub fn input(app: &Rc<App>, key: &str, placeholder: &str, on_enter: Option<Rc<dyn Fn()>>) -> Entry {
    log::trace!(
        "desk:pages/common::input({})",
        [chernila_core::journal::arg("key", &key), chernila_core::journal::arg("placeholder", &placeholder)].join(", ")
    );
    let e = Entry::builder().text(app.draft(key)).placeholder_text(placeholder).hexpand(true).build();
    let (a, k) = (app.clone(), key.to_string());
    e.connect_changed(move |e| {
        a.drafts.borrow_mut().insert(k.clone(), e.text().to_string());
        if k.starts_with("te-") {
            super::tasks::save_task_draft(&a);
        }
    });
    if let Some(f) = on_enter {
        e.connect_activate(move |_| f());
    }
    e
}

/// Действие, перерисовка страницы и срочное; `then(успех)` — что делать дальше.
pub fn run(app: &Rc<App>, method: &str, args: Value, message: Option<&'static str>, then: impl FnOnce(&Rc<App>, Option<Value>) + 'static) {
    log::debug!(
        "desk:pages/common::run({})",
        [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", &args), chernila_core::journal::arg("message", &message)]
            .join(", ")
    );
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
    log::debug!(
        "desk:pages/common::run_plain({})",
        [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", &args), chernila_core::journal::arg("message", &message)]
            .join(", ")
    );
    run(app, method, args, message, |_, _| {});
}

/// Опасное срабатывает со второго нажатия.
pub fn sure(text: &str, question: &str, action: impl Fn() + 'static) -> gtk4::Button {
    log::trace!("desk:pages/common::sure({})", [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("question", &question)].join(", "));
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
    log::trace!("desk:pages/common::short({})", [chernila_core::journal::arg("iso", &iso)].join(", "));
    format!("{}.{}", iso.get(8..10).unwrap_or(""), iso.get(5..7).unwrap_or(""))
}

/// Теги массивом в строку «#один #два».
pub fn tag_text(tags: &Value) -> String {
    log::trace!("desk:pages/common::tag_text({})", [chernila_core::journal::arg_json("tags", tags)].join(", "));
    tags.as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect::<Vec<_>>().join(" ")
}

/// Теги карточки: щелчок по тегу открывает поиск по нему.
pub fn tag_line(app: &Rc<App>, tags: &Value) -> Option<gtk4::Box> {
    log::trace!("desk:pages/common::tag_line({})", [chernila_core::journal::arg_json("tags", tags)].join(", "));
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

/// Выбор папки. Системный диалог открывается отдельной программой (zenity), а не окном стола: стол — слой-обои,
/// и диалог дочерним окном такого слоя обрывал связь с композитором, роняя стол. Пока диалог открыт, стол опущен, после — поднимается обратно.
/// Повторное нажатие, пока диалог открыт, игнорируется. Отмена ничего не делает; если zenity нет, показывается подсказка ввести путь вручную.
pub fn pick_folder(app: &Rc<App>, title: &str, then: impl FnOnce(&Rc<App>, String) + 'static) {
    log::trace!("desk:pages/common::pick_folder({})", [chernila_core::journal::arg("title", &title)].join(", "));
    // пока диалог открыт, повторные нажатия не открывают второй
    thread_local!(static OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if OPEN.replace(true) {
        return;
    }
    let was_raised = app.raised.get();
    app.lower();
    let (tx, rx) = async_channel::bounded::<Result<Option<String>, String>>(1);
    let title = format!("--title={title}");
    std::thread::spawn(move || {
        let out = std::process::Command::new("zenity").args(["--file-selection", "--directory", &title]).output();
        let _ = tx.send_blocking(match out {
            Ok(o) if o.status.success() => Ok(Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty())),
            Ok(_) => Ok(None),
            Err(e) => Err(e.to_string()),
        });
    });
    let a = app.clone();
    glib::spawn_future_local(async move {
        let done = rx.recv().await;
        OPEN.set(false);
        if was_raised && !a.raised.get() {
            a.toggle();
        }
        match done {
            Ok(Ok(Some(path))) => then(&a, path),
            Ok(Err(_)) => a.toast("для выбора папки нужна программа zenity: введите путь вручную", true),
            _ => {}
        }
    });
}

/// Поле с подписью сверху.
pub fn field(caption: &str, widget: &impl IsA<Widget>) -> gtk4::Box {
    log::trace!("desk:pages/common::field({})", [chernila_core::journal::arg("caption", &caption)].join(", "));
    let c = label(caption);
    c.add_css_class("field-caption");
    c.set_xalign(0.0);
    let b = column(5);
    b.append(&c);
    b.append(widget);
    b
}

/// Сетка формы: две равные колонки с промежутками.
pub fn form_grid() -> gtk4::Grid {
    let grid = gtk4::Grid::new();
    grid.set_column_spacing(12);
    grid.set_row_spacing(10);
    grid.set_column_homogeneous(true);
    grid
}

/// Шапка окна: заголовок и крестик, который закрывает окно.
pub fn dialog_head(title: &str, on_close: impl Fn() + 'static) -> gtk4::Box {
    log::trace!("desk:pages/common::dialog_head({})", [chernila_core::journal::arg("title", &title)].join(", "));
    let head = row(8);
    let name = label(title);
    name.add_css_class("debt-title");
    name.set_hexpand(true);
    name.set_xalign(0.0);
    let close = button("✕");
    close.add_css_class("cardbtn");
    close.connect_clicked(move |_| on_close());
    head.append(&name);
    head.append(&close);
    head
}

/// Строка ошибки формы: скрыта, пока ошибки нет.
pub fn error_line() -> gtk4::Label {
    let error = label("");
    error.add_css_class("late-text");
    error.set_visible(false);
    error
}

/// Отправка формы: не больше одного запроса зараз. Успех закрывает окно и вызывает `done`,
/// ошибка показывается в самом окне, а набранное остаётся.
pub fn submitter(
    app: &Rc<App>,
    error: &gtk4::Label,
    method: &'static str,
    args: impl Fn() -> Value + 'static,
    done: impl Fn(&Rc<App>) + 'static,
) -> Rc<dyn Fn()> {
    let operation = chernila_core::api::replayable(method).then(chernila_core::repository::operation_id);
    let (app, error, done) = (app.clone(), error.clone(), Rc::new(done));
    let pending = Rc::new(std::cell::Cell::new(false));
    Rc::new(move || {
        if pending.replace(true) {
            return;
        }
        error.set_visible(false);
        let (pending, error, done) = (pending.clone(), error.clone(), done.clone());
        let mut request = args();
        if let Some(id) = &operation {
            request["operation_id"] = id.clone().into()
        }
        app.call_bg(method, request, move |app, result| {
            pending.set(false);
            match result {
                Ok(_) => {
                    if error.root().is_some() {
                        app.close_modal();
                    }
                    done(app);
                }
                Err(message) if error.root().is_some() => {
                    error.set_text(&message);
                    error.set_visible(true);
                }
                Err(message) => app.fail(&message),
            }
        });
    })
}

/// Действие пустого состояния: значок (необязательный), подпись и обработчик нажатия.
pub struct EmptyAction {
    pub icon: Option<&'static str>,
    pub label: String,
    pub on_click: Box<dyn Fn()>,
}

/// Компактное пустое состояние: пояснение и рядом необязательное действие; пунктирная рамка, без заливки.
/// Действие — плоская кнопка без рамки; значок плюса оранжевый, при наведении подпись тоже.
pub fn empty_state(text: &str, action: Option<EmptyAction>) -> gtk4::Box {
    log::trace!("desk:pages/common::empty_state({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let outer = crate::app::row(0);
    outer.add_css_class("empty-state");
    outer.set_hexpand(true);
    let inner = crate::app::row(12);
    inner.set_halign(gtk4::Align::Center);
    inner.set_hexpand(true);
    let note = crate::app::label(text);
    note.add_css_class("empty-note");
    note.set_valign(gtk4::Align::Center);
    inner.append(&note);
    if let Some(action) = action {
        let button = gtk4::Button::new();
        button.add_css_class("flat");
        button.add_css_class("empty-action");
        let content = crate::app::row(8);
        if let Some(icon) = action.icon {
            let glyph = crate::icons::glyph(icon, 16);
            glyph.add_css_class("empty-plus");
            content.append(&glyph);
        }
        let name = gtk4::Label::new(Some(&action.label));
        content.append(&name);
        button.set_child(Some(&content));
        button.set_valign(gtk4::Align::Center);
        let on_click = action.on_click;
        button.connect_clicked(move |_| on_click());
        inner.append(&button);
    }
    outer.append(&inner);
    outer
}
