//! Боковая панель, шапка, вкладки и строка записи.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chernila_core::api::Api;
use chernila_core::system::System;
use chrono::{Datelike, Local, Timelike};
use gtk4::prelude::*;
use gtk4::{glib, Align, ApplicationWindow, Overlay};
use regex::Regex;
use serde_json::{json, Value};

use crate::app::{button, clear, column, label, row, text_of, App, TABS};

/// Дни недели для даты в левой панели.
const WEEKDAYS: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
/// Месяцы в родительном падеже для даты («25 декабря»).
const MONTHS: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];

/// Заголовок страницы по её ключу; для остальных страниц — None.
fn titles(page: &str) -> Option<&'static str> {
    Some(match page {
        "wish" => "Вишлист",
        "settings" => "Настройки",
        "system" => "Система",
        "search" => "Поиск",
        _ => return None,
    })
}

/// Собрать окно: левая панель (время, пространства, срочное, общие кнопки), строка быстрого ввода и место для страницы; вернуть состояние `App`.
pub fn new(window: &ApplicationWindow, api: Arc<Api>, system: Arc<System>, layer: bool) -> Rc<App> {
    let side = column(0);
    side.add_css_class("side");
    side.set_size_request(270, -1);
    side.set_hexpand(false);
    let time = gtk4::Label::new(None);
    time.add_css_class("time");
    time.set_xalign(0.0);
    let date = gtk4::Label::new(None);
    date.add_css_class("date");
    date.set_xalign(0.0);
    let clock = column(0);
    clock.set_margin_start(8);
    clock.append(&time);
    clock.append(&date);
    side.append(&clock);
    let caption = label("ПРОСТРАНСТВА");
    caption.add_css_class("head4");
    side.append(&caption);
    let spaces = column(2);
    side.append(&spaces);
    let new_space = button("+ пространство");
    new_space.add_css_class("faint");
    side.append(&new_space);
    let spacer = column(0);
    spacer.set_vexpand(true);
    side.append(&spacer);
    let common = column(0);
    let caption = label("ОБЩЕЕ");
    caption.add_css_class("head4");
    common.append(&caption);
    side.append(&common);

    let title = label("");
    title.add_css_class("title");
    title.set_hexpand(true);
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    title.set_wrap(false);
    let urgent = row(10);
    let push = button("⇡ commit & push");
    push.add_css_class("main");
    let head = row(14);
    head.set_height_request(40);
    head.append(&title);
    head.append(&urgent);
    head.append(&push);
    let tabs = row(0);
    tabs.add_css_class("tabs");
    let quick_row = row(12);
    let quick = gtk4::Entry::builder().hexpand(true).placeholder_text("Новая запись: задача со сроком  ·  !заметка  ·  *вишлист и цена").build();
    quick_row.append(&quick);
    let content = column(0);
    content.set_vexpand(true);
    let main = column(12);
    main.set_hexpand(true);
    main.append(&head);
    main.append(&tabs);
    main.append(&quick_row);
    main.append(&content);

    let root = row(28);
    root.set_margin_top(14);
    root.set_margin_bottom(20);
    root.set_margin_start(20);
    root.set_margin_end(20);
    root.append(&side);
    root.append(&main);
    let overlay = Overlay::new();
    overlay.set_child(Some(&root));
    let toast_label = label("");
    toast_label.add_css_class("toast");
    toast_label.set_halign(Align::End);
    toast_label.set_valign(Align::End);
    toast_label.set_margin_end(24);
    toast_label.set_margin_bottom(24);
    toast_label.set_max_width_chars(60);
    toast_label.set_visible(false);
    overlay.add_overlay(&toast_label);
    window.set_child(Some(&overlay));

    let app = Rc::new(App {
        api,
        system,
        notified: Arc::new(Mutex::new(HashSet::new())),
        data: RefCell::new(Value::Null),
        page: RefCell::new("overview".into()),
        back: RefCell::new("overview".into()),
        window: window.clone(),
        overlay,
        title,
        tabs,
        spaces,
        urgent,
        content,
        quick_row,
        quick,
        push,
        time,
        date,
        common,
        toast_label,
        modal_widget: RefCell::new(None),
        toast_id: Rc::new(Cell::new(0)),
        alerts: RefCell::new(Vec::new()),
        snoozed: RefCell::new(HashMap::new()),
        raised: Cell::new(false),
        raised_at: Cell::new(Instant::now()),
        layer,
        editing_columns: Cell::new(false),
        note_name: RefCell::new(None),
        editing: Cell::new(false),
        wish_filter: RefCell::new("all".into()),
        pending_note: RefCell::new(None),
        save_timer: RefCell::new(None),
        drafts: RefCell::new(HashMap::new()),
        cache: RefCell::new(HashMap::new()),
        flags: RefCell::new(HashMap::new()),
        pin_roots: RefCell::new(Vec::new()),
    });
    wire(&app, &new_space);
    app
}

/// Подключить кнопки левой панели (вишлист, поиск, система, настройки, уведомления, тихий режим, стример) и «+ пространство».
fn wire(app: &Rc<App>, new_space: &gtk4::Button) {
    for (key, text) in [
        ("wish", "★ вишлист"),
        ("search", "⌕ поиск        Ctrl K"),
        ("system", "▤ система"),
        ("settings", "⚙ настройки"),
        ("tray", "♪ уведомления"),
        ("quiet", "◌ тихий режим"),
        ("stream", "◉ режим стримера"),
    ] {
        let b = button(text);
        b.set_widget_name(key);
        let a = app.clone();
        b.connect_clicked(move |_| match key {
            "quiet" => quiet(&a),
            "stream" => crate::extras::toggle_stream(&a),
            "tray" => crate::extras::tray(&a),
            other => a.show(other),
        });
        app.common.append(&b);
    }
    let a = app.clone();
    new_space.connect_clicked(move |_| add_space(&a));
    if let Some(clock) = app.time.parent() {
        let click = gtk4::GestureClick::new();
        let a = app.clone();
        click.connect_released(move |_, _, _, _| crate::extras::calendar_today(&a));
        clock.add_controller(click);
    }
    let a = app.clone();
    app.push.connect_clicked(move |b| {
        b.set_sensitive(false);
        a.call_bg("push", json!({}), |app, done| {
            app.push.set_sensitive(true);
            match done {
                Ok(v) => app.toast(v.as_str().unwrap_or("Отправлено"), false),
                Err(e) => app.fail(&e),
            }
            app.refresh_git();
        });
    });
    let a = app.clone();
    app.quick.connect_activate(move |e| quick_add(&a, e));
    tick(app);
    let a = app.clone();
    glib::timeout_add_seconds_local(10, move || {
        tick(&a);
        a.refresh_alerts();
        glib::ControlFlow::Continue
    });
}

/// Обновить часы и дату в левой панели.
pub fn tick(app: &Rc<App>) {
    let now = Local::now();
    app.time.set_text(&format!("{:02}:{:02}", now.hour(), now.minute()));
    app.date.set_text(&format!("{}, {} {}", WEEKDAYS[now.weekday().num_days_from_monday() as usize], now.day(), MONTHS[now.month0() as usize]));
}

/// «Тихий режим»: тёмный экран с часами поверх всего, щелчок возвращает стол.
fn quiet(app: &Rc<App>) {
    let scrim = column(14);
    scrim.add_css_class("quiet");
    scrim.set_hexpand(true);
    scrim.set_vexpand(true);
    scrim.set_valign(Align::Fill);
    let time = gtk4::Label::new(Some(&app.time.text()));
    time.add_css_class("quiet-time");
    time.set_vexpand(true);
    time.set_valign(Align::End);
    let date = gtk4::Label::new(Some(&app.date.text()));
    date.add_css_class("date");
    let hint = gtk4::Label::new(Some("щелчок — вернуть стол"));
    hint.add_css_class("muted");
    hint.set_vexpand(true);
    hint.set_valign(Align::End);
    hint.set_margin_bottom(30);
    scrim.append(&time);
    scrim.append(&date);
    scrim.append(&hint);
    let click = gtk4::GestureClick::new();
    let (o, s) = (app.overlay.clone(), scrim.clone());
    click.connect_pressed(move |_, _, _, _| o.remove_overlay(&s));
    scrim.add_controller(click);
    app.overlay.add_overlay(&scrim);
}

/// Окно создания пространства: название и цвет.
pub(crate) fn add_space(app: &Rc<App>) {
    let name = gtk4::Entry::builder().placeholder_text("название: клиент, проект, личное").build();
    let a = app.clone();
    let n = name.clone();
    app.modal(move |b| {
        let caption = label("новое пространство");
        caption.add_css_class("field-label");
        b.append(&caption);
        b.append(&n);
        let buttons = row(8);
        buttons.set_halign(Align::End);
        let cancel = button("отмена");
        let create = button("создать");
        create.add_css_class("main");
        let (a1, a2, n2) = (a.clone(), a.clone(), n.clone());
        cancel.connect_clicked(move |_| a1.close_modal());
        let go = move || {
            a2.close_modal();
            match a2.call("add_space", json!({"name": n2.text().to_string()})) {
                Ok(space) => {
                    *a2.page.borrow_mut() = "overview".into();
                    a2.load(Some(&text_of(&space, "id")));
                }
                Err(e) => a2.fail(&e),
            }
        };
        let go2 = go.clone();
        create.connect_clicked(move |_| go());
        n.connect_activate(move |_| go2());
        buttons.append(&cancel);
        buttons.append(&create);
        b.append(&buttons);
    });
    name.grab_focus();
}

/// «!название» — заметка, «*монитор 30000» — вишлист, остальное — дело.
fn quick_add(app: &Rc<App>, entry: &gtk4::Entry) {
    let text = entry.text().trim().to_string();
    if text.is_empty() {
        return;
    }
    let done = if let Some(title) = text.strip_prefix('!') {
        app.act("add_note", app.in_space(json!({"title": title})))
    } else if let Some(rest) = text.strip_prefix('*') {
        let mut title = Regex::new(r"(?i)^хочу\s+").unwrap().replace(rest.trim(), "").to_string();
        let tag = Regex::new(r"(?:^|\s)#([\p{L}\d_-]+)").unwrap();
        let mut tags: Vec<String> = Vec::new();
        for c in tag.captures_iter(&title) {
            let t = c[1].to_lowercase();
            if !tags.contains(&t) {
                tags.push(t);
            }
        }
        title = tag.replace_all(&title, "").trim().to_string();
        let price_re = Regex::new(r"(?i)\s(\d[\d ]*(?:[.,]\d{1,2})?)\s*(₽|р|руб|\$|€|usd|eur)?$").unwrap();
        let (mut price, mut currency) = (0.0, "₽");
        if let Some(c) = price_re.captures(&title) {
            price = c[1].replace(' ', "").replace(',', ".").parse().unwrap_or(0.0);
            currency = match c.get(2).map(|m| m.as_str().to_lowercase()).as_deref() {
                Some("$") | Some("usd") => "$",
                Some("€") | Some("eur") => "€",
                _ => "₽",
            };
            title.truncate(c.get(0).unwrap().start());
        }
        app.act("add_wish", json!({"title": title, "price": price, "currency": currency, "tags": tags, "kind": "thing"}))
    } else {
        app.act("add_task", app.in_space(json!({"text": text})))
    };
    if done.is_some() {
        entry.set_text("");
    }
}

/// Перерисовать окно: пространства, вкладки, заголовок, срочное и текущая страница.
pub fn render(app: &Rc<App>) {
    let data = app.data.borrow().clone();
    let page = app.page_name();
    clear(&app.spaces);
    for s in data["spaces"].as_array().into_iter().flatten() {
        let b = gtk4::Button::new();
        b.add_css_class("space");
        b.add_css_class("flat");
        let inner = row(12);
        let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        dot.add_css_class("dot");
        dot.set_valign(Align::Center);
        let css = gtk4::CssProvider::new();
        let class = format!("dot-{}", text_of(s, "id"));
        css.load_from_data(&format!(".{class} {{ background: {}; }}", text_of(s, "color")));
        dot.add_css_class(&class);
        #[allow(deprecated)]
        dot.style_context().add_provider(&css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        inner.append(&dot);
        let name = label(&text_of(s, "name"));
        name.set_hexpand(true);
        inner.append(&name);
        let open = s["open"].as_i64().unwrap_or(0);
        if open > 0 {
            let count = gtk4::Label::new(Some(&open.to_string()));
            count.add_css_class("count");
            inner.append(&count);
        }
        b.set_child(Some(&inner));
        if text_of(s, "id") == text_of(&data, "space") {
            b.add_css_class("on");
        }
        let (a, id) = (app.clone(), text_of(s, "id"));
        b.connect_clicked(move |_| {
            if ["wish", "system", "settings", "search"].contains(&a.page_name().as_str()) {
                *a.page.borrow_mut() = "overview".into();
            }
            a.load(Some(&id));
        });
        app.spaces.append(&b);
    }
    let current = data["spaces"].as_array().and_then(|l| l.iter().find(|s| s["id"] == data["space"])).map(|s| text_of(s, "name")).unwrap_or_default();
    app.title.set_text(titles(&page).map(String::from).unwrap_or(current).as_str());
    clear(&app.tabs);
    let own = !["wish", "system", "search", "settings"].contains(&page.as_str());
    app.tabs.set_visible(own);
    if own {
        for (key, name) in TABS {
            let b = button(name);
            if key == page {
                b.add_css_class("on");
            }
            let a = app.clone();
            b.connect_clicked(move |_| a.show(key));
            app.tabs.append(&b);
        }
    }
    let mut child = app.common.first_child();
    while let Some(w) = child {
        if let Some(b) = w.downcast_ref::<gtk4::Button>() {
            if b.widget_name() == page {
                b.add_css_class("on");
            } else {
                b.remove_css_class("on");
            }
        }
        child = w.next_sibling();
    }
    app.quick_row.set_visible(["overview", "tasks", "wish"].contains(&page.as_str()));
    if page != "overview" {
        crate::pages::overview::drop_tools(app);
    }
    if page == "overview" {
        app.content.remove_css_class("blurable");
    } else {
        app.content.add_css_class("blurable");
    }
    clear(&app.content);
    app.content.append(&app.build_page());
    render_urgent(app);
}

/// Страница, к которой относится тревога этого вида.
fn alert_page(kind: &str) -> &'static str {
    match kind {
        "task" => "tasks",
        "tunnel" => "servers",
        "timer" | "bill" => "work",
        _ => "system",
    }
}

/// Показать полосу срочного: тревоги, которые не отложены; остальные свёрнуты в «ещё».
pub fn render_urgent(app: &Rc<App>) {
    clear(&app.urgent);
    let now = chrono::Utc::now().timestamp_millis();
    let shown: Vec<Value> = app.alerts.borrow().iter().filter(|a| app.snoozed.borrow().get(&text_of(a, "key")).copied().unwrap_or(0) < now).cloned().collect();
    for a in shown.iter().take(2) {
        let text = if text_of(a, "kind") == "task" { format!("{}: {}", text_of(a, "why"), text_of(a, "title")) } else { text_of(a, "title") };
        let b = button(&text);
        b.add_css_class("urgent");
        if a["level"] == 2 {
            b.add_css_class("late");
        }
        b.set_tooltip_text(Some(&text_of(a, "why")));
        let (x, a) = (app.clone(), a.clone());
        b.connect_clicked(move |_| open_alert(&x, &a));
        app.urgent.append(&b);
    }
    if shown.len() > 2 {
        let more = button(&format!("ещё {}", shown.len() - 2));
        app.urgent.append(&more);
    }
}

/// Окно тревоги: отложить на час, отметить задачу выполненной или открыть связанную страницу.
fn open_alert(app: &Rc<App>, a: &Value) {
    let (app2, a) = (app.clone(), a.clone());
    app.modal(move |b| {
        let title = label(&text_of(&a, "title"));
        let why = label(&text_of(&a, "why"));
        why.add_css_class("muted");
        b.append(&title);
        b.append(&why);
        let buttons = row(8);
        buttons.set_halign(Align::End);
        let snooze = button("отложить на час");
        let (x, key) = (app2.clone(), text_of(&a, "key"));
        snooze.connect_clicked(move |_| {
            x.snoozed.borrow_mut().insert(key.clone(), chrono::Utc::now().timestamp_millis() + 3_600_000);
            x.close_modal();
            render_urgent(&x);
        });
        buttons.append(&snooze);
        if text_of(&a, "kind") == "task" {
            let done = button("выполнено");
            let (x, a2) = (app2.clone(), a.clone());
            done.connect_clicked(move |_| {
                x.close_modal();
                x.act("update_task", json!({"space": a2["data"]["space"], "task": a2["data"]["id"], "column": "done"}));
                x.refresh_alerts();
            });
            buttons.append(&done);
        }
        let open = button("открыть");
        open.add_css_class("main");
        let (x, a2) = (app2.clone(), a.clone());
        open.connect_clicked(move |_| {
            x.close_modal();
            if text_of(&a2, "kind") == "task" {
                x.load(Some(&text_of(&a2["data"], "space")));
            }
            x.show(alert_page(&text_of(&a2, "kind")));
        });
        buttons.append(&open);
        b.append(&buttons);
    });
}

/// Сроки: «сегодня», «завтра», «дд.мм» и время; второй элемент — просрочено или сегодня.
pub fn due_text(due: &str) -> (String, bool) {
    if due.is_empty() {
        return (String::new(), false);
    }
    let (day, time) = due.split_once('T').unwrap_or((due, ""));
    let now = Local::now();
    let today = now.format("%Y-%m-%d").to_string();
    let tomorrow = (now + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
    let mut text = if day == today {
        "сегодня".into()
    } else if day == tomorrow {
        "завтра".into()
    } else {
        format!("{}.{}", day.get(8..10).unwrap_or(""), day.get(5..7).unwrap_or(""))
    };
    if !time.is_empty() {
        text.push(' ');
        text.push_str(time);
    }
    (text, day <= today.as_str())
}
