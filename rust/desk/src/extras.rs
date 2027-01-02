//! Календарь, уведомления, режим стримера, размер текста, перетаскивание файлов, снимок экрана.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use base64::Engine;
use chernila_core::config;
use chrono::{Datelike, Local, NaiveDate};
use gtk4::prelude::*;
use gtk4::{gdk, glib, Align, Grid, ScrolledWindow};
use serde_json::{json, Value};

use crate::app::{button, column, label, row, text_of, App};

/// Названия месяцев для календаря.
pub(crate) const MONTHS: [&str; 12] = ["январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август", "сентябрь", "октябрь", "ноябрь", "декабрь"];
/// Короткие названия месяцев.
const SHORT_MONTHS: [&str; 12] = ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];

// --- календарь

/// Срок как в календаре и в окне правки: «2026-12-31», «31.12», «31.12.2026», «завтра», с временем через пробел («31.12 18:00»).
/// Возвращает «ГГГГ-ММ-ДД» или «ГГГГ-ММ-ДДTЧЧ:ММ»; пустая строка — срока нет; None — не разобрано.
pub fn parse_due(text: &str, today: NaiveDate) -> Option<String> {
    log::trace!("desk:extras::parse_due({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let t = text.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let mut parts = t.split_whitespace().flat_map(|p| p.split('T')).filter(|p| !p.is_empty());
    let (day, time) = (parts.next()?, parts.next());
    if parts.next().is_some() {
        return None;
    }
    let date = parse_day(day, today)?;
    let stamp = date.format("%Y-%m-%d").to_string();
    Some(match time {
        Some(clock) => format!("{stamp}T{}", parse_clock(clock)?),
        None => stamp,
    })
}

/// День: ГГГГ-ММ-ДД, ДД.ММ, ДД.ММ.ГГГГ, «сегодня», «завтра», «послезавтра».
fn parse_day(text: &str, today: NaiveDate) -> Option<NaiveDate> {
    log::trace!("desk:extras::parse_day({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let word = text.to_lowercase();
    if let Some(shift) = ["сегодня", "завтра", "послезавтра"].iter().position(|w| *w == word) {
        return Some(today + chrono::Duration::days(shift as i64));
    }
    if let Ok(d) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return Some(d);
    }
    let p: Vec<&str> = text.split('.').collect();
    if !(2..=3).contains(&p.len()) || p.iter().any(|x| x.is_empty() || !x.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let (d, m): (u32, u32) = (p[0].parse().ok()?, p[1].parse().ok()?);
    let year = match p.get(2) {
        Some(y) if y.len() == 4 => y.parse().ok()?,
        Some(y) if y.len() == 2 => 2000 + y.parse::<i32>().ok()?,
        Some(_) => return None,
        None => today.year(),
    };
    let found = NaiveDate::from_ymd_opt(year, m, d)?;
    // «5.01» в конце декабря — это январь следующего года
    Some(if p.len() == 2 && found < today - chrono::Duration::days(180) { NaiveDate::from_ymd_opt(year + 1, m, d)? } else { found })
}

/// «8:05», «08:05», «8.05», «0805» -> «08:05»; None, если это не время суток.
pub fn parse_clock(text: &str) -> Option<String> {
    log::trace!("desk:extras::parse_clock({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let t = text.trim();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (h, m) = match t.split_once([':', '.']) {
        Some(parts) => parts,
        None if t.len() == 4 => t.split_at(2),
        None => return None,
    };
    if !digits(h) || !digits(m) || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

/// Сколько дней в месяце.
pub(crate) fn days_in(year: i32, month: u32) -> u32 {
    log::trace!("desk:extras::days_in({})", [chernila_core::journal::arg("year", &year), chernila_core::journal::arg("month", &month)].join(", "));
    let next = if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1) } else { NaiveDate::from_ymd_opt(year, month + 1, 1) };
    next.and_then(|n| n.pred_opt()).map_or(30, |d| d.day())
}

/// Выполнено ли дело: на доске это колонка «выполнено», у записи календаря — отметка.
pub(crate) fn is_done(task: &Value) -> bool {
    log::trace!("desk:extras::is_done({})", [chernila_core::journal::arg_json("task", task)].join(", "));
    chernila_core::store::is_done(task)
}

/// Открыть календарь на текущем месяце.
pub fn calendar_today(app: &Rc<App>) {
    let now = Local::now().date_naive();
    calendar(app, now.year(), now.month(), now.format("%Y-%m-%d").to_string());
}

/// Дни недели с большой буквы, для заголовка выбранного дня.
pub(crate) const WEEKDAYS_FULL: [&str; 7] = ["Понедельник", "Вторник", "Среда", "Четверг", "Пятница", "Суббота", "Воскресенье"];
/// Месяцы в родительном падеже.
pub(crate) const MONTHS_OF: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];

/// Цвет пространства по его номеру в списке пространств календаря.
fn space_color(spaces: &[Value], id: &str) -> String {
    log::trace!("desk:extras::space_color({})", [chernila_core::journal::arg("spaces", &spaces), chernila_core::journal::arg("id", &id)].join(", "));
    spaces.iter().find(|s| text_of(s, "id") == id).map(|s| text_of(s, "color")).filter(|c| !c.is_empty()).unwrap_or_else(|| "#878580".into())
}

/// Календарь по нажатию на часы: месяц с точками пространств, выбранный день со списком записей, кнопки добавления по типам и переход на страницу «Календарь».
pub fn calendar(app: &Rc<App>, year: i32, month: u32, chosen: String) {
    log::trace!(
        "desk:extras::calendar({})",
        [chernila_core::journal::arg("year", &year), chernila_core::journal::arg("month", &month), chernila_core::journal::arg("chosen", &chosen)].join(", ")
    );
    let cal = app.call("calendar", json!({})).unwrap_or_else(|e| {
        app.fail(&e);
        json!({"spaces": [], "tasks": []})
    });
    let spaces: Vec<Value> = cal["spaces"].as_array().cloned().unwrap_or_default();
    let due: Vec<Value> = cal["tasks"].as_array().into_iter().flatten().filter(|t| !text_of(t, "due").is_empty()).cloned().collect();
    // те же события денег и часов, что на странице «Календарь»: общий источник — запрос `calendar`
    let money: Vec<Value> = cal["money"].as_array().cloned().unwrap_or_default();
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let a = app.clone();
    app.modal(move |b| {
        b.add_css_class("tray");
        b.add_css_class("mini-calendar");
        b.set_size_request(500, -1);
        b.set_spacing(14);

        // шапка: «Декабрь 2026», «Сегодня», месяцы назад и вперёд, закрыть
        let head = row(6);
        let title = label(&format!("{} {year}", capitalized(MONTHS[month as usize - 1])));
        title.add_css_class("mini-title");
        title.set_hexpand(true);
        title.set_xalign(0.0);
        head.append(&title);
        let tool = |text: &str, tip: &str| {
            let t = button(text);
            t.add_css_class("flat");
            t.add_css_class("mini-tool");
            crate::mask::tip(&t, tip);
            t
        };
        let now = tool("Сегодня", "Перейти к сегодняшнему дню");
        let a1 = a.clone();
        now.connect_clicked(move |_| {
            let a1 = a1.clone();
            glib::idle_add_local_once(move || calendar_today(&a1));
        });
        let step = |by: i32, text: &str, tip: &str| {
            let t = tool(text, tip);
            let (a, chosen) = (a.clone(), chosen.clone());
            t.connect_clicked(move |_| {
                let idx = year * 12 + month as i32 - 1 + by;
                let (y, m) = (idx.div_euclid(12), idx.rem_euclid(12) as u32 + 1);
                let (a, chosen) = (a.clone(), chosen.clone());
                glib::idle_add_local_once(move || calendar(&a, y, m, chosen));
            });
            t
        };
        let prev = step(-1, "‹", "Предыдущий месяц");
        let next = step(1, "›", "Следующий месяц");
        let close = tool("✕", "Закрыть");
        let a1 = a.clone();
        close.connect_clicked(move |_| a1.close_modal());
        for w in [&now, &prev, &next, &close] {
            head.append(w);
        }
        b.append(&head);

        // сетка дней: недели с понедельника, дни соседних месяцев приглушены
        let grid = Grid::new();
        grid.set_column_homogeneous(true);
        grid.set_row_spacing(2);
        for (i, d) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"].iter().enumerate() {
            let l = label(d);
            l.add_css_class("mini-week");
            grid.attach(&l, i as i32, 0, 1, 1);
        }
        let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default();
        let lead = first.weekday().num_days_from_monday();
        let start = first - chrono::Duration::days(lead as i64);
        for cell in 0..((lead + days_in(year, month)).div_ceil(7) * 7) {
            let date = start + chrono::Duration::days(cell as i64);
            let key = date.format("%Y-%m-%d").to_string();
            let mut places: Vec<String> = Vec::new();
            for t in due.iter().filter(|t| text_of(t, "due").starts_with(&key) && !is_done(t)) {
                let color = space_color(&spaces, &text_of(t, "space"));
                if !places.contains(&color) {
                    places.push(color);
                }
            }
            if money.iter().any(|e| text_of(e, "date") == key) {
                places.push("#879a39".into());
            }
            let btn = gtk4::Button::new();
            btn.add_css_class("mini-day");
            if date.month() != month {
                btn.add_css_class("outside");
            }
            if key == today {
                btn.add_css_class("today");
            }
            if key == chosen {
                btn.add_css_class("chosen");
            }
            let inner = column(1);
            let number = label(&date.day().to_string());
            number.add_css_class("mini-number");
            number.set_halign(Align::Center);
            inner.append(&number);
            let dots = label("");
            dots.set_halign(Align::Center);
            dots.add_css_class("mini-dots");
            // точки цвета пространств; у выбранного дня они тёмные
            let tint = |c: &String| if key == chosen { "#141413".to_string() } else { c.clone() };
            let marks: String = places.iter().take(3).map(|c| format!("<span foreground=\"{}\">●</span>", tint(c))).collect::<Vec<_>>().join(" ");
            dots.set_markup(if marks.is_empty() { " " } else { &marks });
            inner.append(&dots);
            btn.set_child(Some(&inner));
            let (a2, ch) = (a.clone(), key.clone());
            btn.connect_clicked(move |_| {
                let (a2, ch) = (a2.clone(), ch.clone());
                let (y, m) = (date.year(), date.month());
                glib::idle_add_local_once(move || calendar(&a2, y, m, ch));
            });
            grid.attach(&btn, (cell % 7) as i32, (cell / 7) as i32 + 1, 1, 1);
        }
        b.append(&grid);
        b.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));

        // выбранный день: название, сколько записей, сами записи по времени
        let mut day: Vec<(String, &Value)> =
            due.iter().filter(|t| text_of(t, "due").starts_with(&chosen)).map(|t| (text_of(t, "due").split('T').nth(1).unwrap_or("").to_string(), t)).collect();
        day.sort_by_key(|(time, t)| (is_done(t), if time.is_empty() { "00".to_string() } else { time.clone() }));
        let date = NaiveDate::parse_from_str(&chosen, "%Y-%m-%d").unwrap_or_default();
        let top = row(8);
        let when = label(&format!("{}, {} {}", WEEKDAYS_FULL[date.weekday().num_days_from_monday() as usize], date.day(), MONTHS_OF[date.month0() as usize]));
        when.add_css_class("mini-day-title");
        when.set_hexpand(true);
        when.set_xalign(0.0);
        let count = label(&format!("Все пространства · {}", day.len()));
        count.add_css_class("muted");
        count.add_css_class("mini-small");
        top.append(&when);
        top.append(&count);
        b.append(&top);

        let day_money: Vec<&Value> = money.iter().filter(|e| text_of(e, "date") == chosen).collect();
        let list = column(8);
        if day.is_empty() && day_money.is_empty() {
            let none = label("На этот день записей нет");
            none.add_css_class("muted");
            none.set_xalign(0.0);
            list.append(&none);
        }
        for (time, task) in day {
            let done = is_done(task);
            let item = gtk4::Button::new();
            item.add_css_class("mini-item");
            let line = row(12);
            let at = label(if time.is_empty() { "Весь день" } else { &time });
            at.add_css_class("muted");
            at.set_xalign(0.0);
            at.set_width_chars(9);
            let dot = label("");
            dot.set_markup(&format!("<span foreground=\"{}\">●</span>", space_color(&spaces, &text_of(task, "space"))));
            dot.set_valign(Align::Center);
            let text = column(2);
            text.set_hexpand(true);
            let what = label(&text_of(task, "title"));
            what.set_xalign(0.0);
            what.set_wrap(false);
            what.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            let kind = crate::pages::kind_name(&text_of(task, "kind")).to_lowercase();
            let meta = [text_of(task, "sheet"), if kind.is_empty() { "задача".to_string() } else { kind }, text_of(task, "project")];
            let meta = label(&meta.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "));
            meta.add_css_class("muted");
            meta.add_css_class("mini-small");
            meta.set_xalign(0.0);
            meta.set_wrap(false);
            meta.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            if done {
                what.add_css_class("struck");
                at.add_css_class("struck");
            }
            text.append(&what);
            text.append(&meta);
            line.append(&at);
            line.append(&dot);
            line.append(&text);
            item.set_child(Some(&line));
            let (a2, t) = (a.clone(), task.clone());
            item.connect_clicked(move |_| {
                let (a2, t) = (a2.clone(), t.clone());
                glib::idle_add_local_once(move || {
                    a2.close_modal();
                    crate::pages::open_task_page(&a2, &t);
                });
            });
            list.append(&item);
        }
        for e in day_money {
            let line = label(&crate::pages::money_line(e));
            line.add_css_class("muted");
            line.add_css_class("mini-small");
            line.add_css_class("cal-money");
            line.set_xalign(0.0);
            line.set_wrap(true);
            list.append(&line);
        }
        let scroll = gtk4::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .min_content_height(130)
            .max_content_height(260)
            .propagate_natural_height(true)
            .build();
        b.append(&scroll);

        // добавление записи выбранного типа на выбранный день
        let kinds = row(8);
        kinds.set_homogeneous(true);
        for (key, name) in crate::pages::KINDS {
            let k = crate::icons::icon_button(crate::icons::ADD, name);
            k.remove_css_class("flat");
            k.add_css_class("outline");
            let (a2, ch) = (a.clone(), chosen.clone());
            k.connect_clicked(move |_| {
                let (a2, ch) = (a2.clone(), ch.clone());
                glib::idle_add_local_once(move || {
                    a2.close_modal();
                    crate::pages::add_record_on_day(&a2, &ch, key);
                });
            });
            kinds.append(&k);
        }
        b.append(&kinds);

        let open = button("Открыть календарь ↗");
        open.add_css_class("flat");
        open.set_halign(Align::Center);
        let (a2, ch) = (a.clone(), chosen.clone());
        open.connect_clicked(move |_| {
            a2.close_modal();
            a2.set_flag("cal-ym", &format!("{year:04}-{month:02}"));
            a2.set_flag("cal-day", &ch);
            a2.show("calendar");
        });
        b.append(&open);
    });
}

/// Название месяца с большой буквы.
fn capitalized(text: &str) -> String {
    log::trace!("desk:extras::capitalized({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let mut letters = text.chars();
    letters.next().map(|f| f.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

// --- уведомления

/// Файл, где помнится, какие уведомления уже прочитаны: ~/.local/state/chernila/tray-read.
fn state_file() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state"));
    base.join("chernila/tray-read")
}

/// Номер последнего прочитанного уведомления.
fn read_until() -> i64 {
    std::fs::read_to_string(state_file()).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0)
}

/// Уведомления из последнего ответа ядра (кэш страницы).
fn items_of(app: &Rc<App>) -> Vec<Value> {
    app.cache.borrow().get("tray").and_then(|v| v["items"].as_array().cloned()).unwrap_or_default()
}

/// Кнопка «уведомления» в левой панели.
fn bell(app: &Rc<App>) -> Option<gtk4::Button> {
    let mut child = app.common.first_child();
    while let Some(w) = child {
        if w.widget_name() == "tray" {
            return w.downcast::<gtk4::Button>().ok();
        }
        child = w.next_sibling();
    }
    None
}

/// Обновить кнопку уведомлений: число непрочитанных.
fn update_bell(app: &Rc<App>) {
    let until = read_until();
    let unread = items_of(app).iter().filter(|i| i["n"].as_i64().unwrap_or(0) > until).count();
    if let Some(b) = bell(app) {
        crate::icons::set_side_text(&b, &if unread > 0 { format!("уведомления · {unread}") } else { "уведомления".to_string() });
        if unread > 0 {
            b.add_css_class("new");
        } else {
            b.remove_css_class("new");
        }
    }
}

/// Прочитать уведомления в фоне и обновить кнопку.
pub fn refresh_tray(app: &Rc<App>) {
    app.call_bg("notifications", json!({}), |app, done| {
        if let Ok(v) = done {
            app.cache.borrow_mut().insert("tray".into(), v);
            update_bell(app);
        }
    });
}

/// Название дня для заголовка группы: «сегодня», «вчера», «5 дек»; для старых без времени «раньше».
fn day_title(day: &str, today: NaiveDate) -> String {
    log::trace!("desk:extras::day_title({})", [chernila_core::journal::arg("day", &day)].join(", "));
    let Ok(d) = NaiveDate::parse_from_str(day, "%Y-%m-%d") else { return "раньше".into() };
    match (today - d).num_days() {
        0 => "сегодня".into(),
        1 => "вчера".into(),
        _ => format!("{} {}", d.day(), SHORT_MONTHS[d.month0() as usize]),
    }
}

/// Один пункт списка уведомлений: само уведомление и номера всех склеенных с ним повторов.
struct Entry2 {
    item: Value,
    ns: Vec<i64>,
}

/// Подряд идущие одинаковые уведомления (то же приложение, заголовок и текст) склеиваются в одно с числом повторов.
fn merge(items: &[Value]) -> Vec<Entry2> {
    log::debug!("desk:extras::merge({})", [chernila_core::journal::arg("items", &items)].join(", "));
    let key = |i: &Value| (text_of(i, "app"), text_of(i, "summary"), text_of(i, "body"));
    let mut out: Vec<Entry2> = Vec::new();
    for item in items {
        let n = item["n"].as_i64().unwrap_or(0);
        match out.last_mut() {
            Some(last) if key(&last.item) == key(item) => last.ns.push(n),
            _ => out.push(Entry2 { item: item.clone(), ns: vec![n] }),
        }
    }
    out
}

/// Номер цвета значка приложения: одно и то же имя всегда даёт один и тот же цвет.
fn tone(name: &str) -> usize {
    log::trace!("desk:extras::tone({})", [chernila_core::journal::arg("name", &name)].join(", "));
    name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as usize % 6
}

/// Срочность из ответа mako: «critical»/«low» или число 2/0.
fn urgency(item: &Value) -> &'static str {
    log::trace!("desk:extras::urgency({})", [chernila_core::journal::arg_json("item", item)].join(", "));
    match text_of(item, "urgency").to_lowercase().as_str() {
        "critical" | "2" => "critical",
        "low" | "0" => "low",
        _ => "normal",
    }
}

/// Удалить уведомления по очереди (каждое отдельным вызовом ядра) и обновить список.
fn remove_all(app: &Rc<App>, mut ns: Vec<i64>) {
    let Some(n) = ns.pop() else {
        refresh_tray(app);
        return;
    };
    app.call_bg("notification_remove", json!({"n": n}), move |app, done| {
        if let Err(e) = done {
            app.fail(&e);
        }
        remove_all(app, ns);
    });
}

/// Карточка одного уведомления: цветной значок с буквой приложения, название и время, заголовок, текст, «×» при наведении.
fn note_card(app: &Rc<App>, entry: &Entry2, fresh: bool) -> gtk4::Overlay {
    log::trace!("desk:extras::note_card({})", [chernila_core::journal::arg("fresh", &fresh)].join(", "));
    let item = &entry.item;
    let card = row(12);
    card.add_css_class("note-card");
    let app_name = text_of(item, "app");
    let shown = if app_name.is_empty() { "система".to_string() } else { app_name };
    let level = urgency(item);
    let chip = label(&shown.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default());
    chip.add_css_class("note-chip");
    chip.add_css_class(&format!("tone-{}", tone(&shown)));
    if level == "critical" {
        chip.add_css_class("critical");
    }
    chip.set_valign(Align::Start);
    chip.set_halign(Align::Center);
    chip.set_xalign(0.5);
    card.append(&chip);

    let text = column(3);
    text.set_hexpand(true);
    let top = row(8);
    let summary = text_of(item, "summary");
    // у части программ название приложения совпадает с заголовком — второй раз его не показываем
    let who = label(if shown == summary { "" } else { &shown });
    who.add_css_class("note-app");
    who.set_hexpand(true);
    top.append(&who);
    if fresh {
        let dot = label("●");
        dot.add_css_class("note-fresh");
        top.append(&dot);
    }
    let iso = text_of(item, "time");
    // время и число повторов одной строкой: «15:32 · ×12»
    let clock = if iso.len() >= 16 { iso[11..16].to_string() } else { String::new() };
    let stamp = if entry.ns.len() > 1 { format!("{clock} · ×{}", entry.ns.len()) } else { clock };
    let time = label(&stamp);
    time.add_css_class("muted");
    time.add_css_class("note-time");
    top.append(&time);
    let rm = button("×");
    rm.add_css_class("note-rm");
    let (a, ns) = (app.clone(), entry.ns.clone());
    rm.connect_clicked(move |_| {
        a.close_modal();
        remove_all(&a, ns.clone());
    });
    text.append(&top);
    let title = label(&summary);
    title.add_css_class("note-title");
    if level == "critical" {
        title.add_css_class("late-text");
    }
    text.append(&title);
    let body = text_of(item, "body");
    if !body.is_empty() {
        let cut: String = body.chars().take(240).collect();
        let b = label(&if cut.len() < body.len() { format!("{cut}…") } else { body.clone() });
        b.add_css_class("muted");
        b.set_wrap(true);
        b.set_xalign(0.0);
        text.append(&b);
    }
    card.append(&text);
    // «×» удаляет запись и появляется при наведении в нижнем углу, не занимая места в строке
    rm.set_halign(Align::End);
    rm.set_valign(Align::End);
    rm.set_margin_end(8);
    rm.set_margin_bottom(6);
    let holder = gtk4::Overlay::new();
    holder.set_child(Some(&card));
    holder.add_overlay(&rm);
    holder
}

/// Окно со списком уведомлений: по дням, одинаковые подряд склеены; открытие отмечает их прочитанными.
pub fn tray(app: &Rc<App>) {
    log::debug!("notification tray opened");
    let seen = read_until();
    let items = items_of(app);
    let newest = items.iter().map(|i| i["n"].as_i64().unwrap_or(0)).max().unwrap_or(0);
    let path = state_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&path, newest.to_string());
    update_bell(app);
    let a = app.clone();
    app.modal(move |b| {
        b.add_css_class("tray");
        let head = row(8);
        let titles = column(2);
        titles.set_hexpand(true);
        let t = label("Уведомления");
        t.add_css_class("tray-title");
        titles.append(&t);
        let fresh_count = items.iter().filter(|i| i["n"].as_i64().unwrap_or(0) > seen).count();
        let sub = match (items.len(), fresh_count) {
            (0, _) => "пока ничего".to_string(),
            (n, 0) => format!("всего {n}"),
            (n, f) => format!("всего {n}, новых {f}"),
        };
        let s = label(&sub);
        s.add_css_class("muted");
        titles.append(&s);
        head.append(&titles);
        let clear = button("очистить всё");
        clear.add_css_class("soft");
        clear.set_valign(Align::Start);
        clear.set_sensitive(!items.is_empty());
        let a1 = a.clone();
        clear.connect_clicked(move |_| {
            a1.close_modal();
            a1.call_bg("notifications_clear", json!({}), |app, done| {
                if let Err(e) = done {
                    app.fail(&e);
                }
                refresh_tray(app);
            });
        });
        let close = button("×");
        close.add_css_class("soft");
        close.set_valign(Align::Start);
        let a2 = a.clone();
        close.connect_clicked(move |_| a2.close_modal());
        head.append(&clear);
        head.append(&close);
        b.append(&head);

        let list = column(6);
        let today = Local::now().date_naive();
        let mut day = String::new();
        let mut first = true;
        for entry in merge(&items) {
            let iso = text_of(&entry.item, "time");
            let this = if iso.len() >= 10 { iso[..10].to_string() } else { String::new() };
            if first || this != day {
                let h = label(&day_title(&this, today).to_uppercase());
                h.add_css_class("tray-day");
                list.append(&h);
                day = this;
                first = false;
            }
            let fresh = entry.ns.iter().any(|n| *n > seen);
            list.append(&note_card(&a, &entry, fresh));
        }
        if items.is_empty() {
            let l = label("Нет уведомлений.");
            l.add_css_class("muted");
            list.append(&l);
        }
        let scroll = ScrolledWindow::builder().child(&list).min_content_height(120).max_content_height(560).propagate_natural_height(true).build();
        scroll.set_hscrollbar_policy(gtk4::PolicyType::Never);
        b.append(&scroll);
    });
}

// --- режим стримера и размер текста

/// Включить или выключить режим стримера (скрывает адреса, суммы и тексты); при `save` запоминает в настройках.
pub fn set_stream(app: &Rc<App>, on: bool, save: bool) {
    log::debug!("desk:extras::set_stream({})", [chernila_core::journal::arg("on", &on), chernila_core::journal::arg("save", &save)].join(", "));
    if on {
        app.window.add_css_class("stream");
    } else {
        app.window.remove_css_class("stream");
    }
    crate::mask::set_on(on);
    let mut child = app.common.first_child();
    while let Some(w) = child {
        if w.widget_name() == "stream" {
            if let Some(b) = w.downcast_ref::<gtk4::Button>() {
                crate::icons::set_side_text(b, if on { "стример включён" } else { "режим стримера" });
                if on {
                    b.add_css_class("armed");
                } else {
                    b.remove_css_class("armed");
                }
            }
            break;
        }
        child = w.next_sibling();
    }
    if save {
        app.call_bg("set_setting", json!({"key": "stream", "value": on}), |app, done| {
            if let Err(e) = done {
                app.fail(&e);
            }
        });
    }
    // названия в боковой панели, заголовке и страницах рисуются заново с настоящими или скрытыми именами; черновики остаются в `drafts`
    if app.data.borrow()["spaces"].is_array() {
        app.render();
    }
}

/// Переключить режим стримера.
pub fn toggle_stream(app: &Rc<App>) {
    log::debug!("desk:extras::toggle_stream");
    let on = app.window.has_css_class("stream");
    set_stream(app, !on, true);
}

thread_local! {
    /// Стиль размера основного текста; один на всю программу.
    static ZOOM: gtk4::CssProvider = {
        let p = gtk4::CssProvider::new();
        if let Some(d) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(&d, &p, gtk4::STYLE_PROVIDER_PRIORITY_USER + 2);
        }
        p
    };
}

/// Размер основного текста; крупные заголовки и часы остаются как есть.
pub fn apply_zoom(zoom: f64) {
    log::debug!("desk:extras::apply_zoom({})", [chernila_core::journal::arg("zoom", &zoom)].join(", "));
    let z = if zoom.is_finite() && (0.5..=3.0).contains(&zoom) { zoom } else { 1.0 };
    ZOOM.with(|p| p.load_from_data(&format!("window.desk {{ font-size: {:.1}px; }}", 14.0 * z)));
}

/// Запуск дополнений: масштаб, режим стримера и опрос уведомлений раз в 5 секунд.
pub fn start(app: &Rc<App>) {
    log::debug!("desk:extras::start");
    let settings = config::settings();
    apply_zoom(settings.get("zoom").and_then(Value::as_f64).unwrap_or(1.0));
    if settings.get("stream") == Some(&Value::Bool(true)) {
        set_stream(app, true, false);
    }
    refresh_tray(app);
    let a = app.clone();
    glib::timeout_add_seconds_local(5, move || {
        refresh_tray(&a);
        glib::ControlFlow::Continue
    });
}

// --- перетаскивание файлов

/// Перетащенные в окно файлы: картинки идут на холст (стикер), в вишлист или в открытую заметку.
pub fn drop_files(app: &Rc<App>, files: Vec<PathBuf>) {
    let page = app.page_name();
    if !["wish", "notes", "overview"].contains(&page.as_str()) {
        return app.toast("Картинки кладутся на холст, в вишлист или в заметку", true);
    }
    let images: Vec<PathBuf> = files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp", "gif", "bmp"].contains(&e.to_string_lossy().to_lowercase().as_str())))
        .collect();
    if images.is_empty() {
        return app.toast("Перетащите файл картинки (или Ctrl+V)", true);
    }
    for path in images {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        match page.as_str() {
            "notes" => crate::pages::insert_image_data(app, data),
            "overview" => {
                app.act("add_sticker", app.in_space(json!({"image": data})));
            }
            _ => crate::pages::add_wish(app, Some(data)),
        }
    }
}

// --- снимок области экрана (--shot)

/// Файл в каталоге времени выполнения ($XDG_RUNTIME_DIR, иначе /tmp).
fn runtime(name: &str) -> PathBuf {
    log::trace!("desk:extras::runtime({})", [chernila_core::journal::arg("name", &name)].join(", "));
    PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()).unwrap_or_else(|| "/tmp".into())).join(format!("chernila-{name}"))
}

/// Снимок выделенной области становится стикером; работает и без запущенного стола.
pub fn shot(root: &Path) {
    log::trace!("desk:extras::shot({})", [chernila_core::journal::arg("root", &root)].join(", "));
    let message = (|| -> Result<&'static str, String> {
        let area = Command::new("slurp").output().map_err(|e| e.to_string())?;
        if !area.status.success() {
            return Ok(""); // выделение отменили
        }
        let image = Command::new("grim").args(["-g", String::from_utf8_lossy(&area.stdout).trim(), "-"]).output().map_err(|e| e.to_string())?;
        if !image.status.success() {
            return Err("grim не снял экран".into());
        }
        let store = chernila_core::store::Store::new(root).map_err(|e| e.0)?;
        let spaces: Vec<String> = store.spaces().map_err(|e| e.0)?.iter().map(|s| s["id"].as_str().unwrap_or("").to_string()).collect();
        let current = std::fs::read_to_string(runtime("space")).unwrap_or_default();
        let space = if spaces.contains(&current) { current } else { spaces.first().ok_or("Нет доступных пространств")?.clone() };
        store.add_sticker(&space, "", Some(&base64::engine::general_purpose::STANDARD.encode(&image.stdout))).map_err(|e| e.0)?;
        Ok("Снимок лежит на холсте")
    })();
    let text = match message {
        Ok("") => return,
        Ok(done) => done.to_string(),
        Err(e) => format!("Снимок не получился: {e}"),
    };
    let _ = Command::new("notify-send").args(["--", "Рабочий стол", &text]).spawn();
    if let Some(pid) = std::fs::read_to_string(runtime("app.lock")).ok().and_then(|t| t.trim().parse::<i32>().ok()) {
        let alive = std::fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains("chernila"));
        if alive {
            unsafe { libc::kill(pid, libc::SIGWINCH) }; // перечитать холст
        }
    }
}

#[cfg(test)]
mod notice_tests {
    use super::*;

    fn note(n: i64, app: &str, summary: &str) -> Value {
        json!({"n": n, "app": app, "summary": summary, "body": "", "time": "2026-12-26T14:00:00"})
    }

    #[test]
    fn repeated_notices_are_merged_only_when_adjacent() {
        let items = vec![note(5, "a", "x"), note(4, "a", "x"), note(3, "b", "x"), note(2, "a", "x")];
        let m = merge(&items);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].ns, vec![5, 4]);
        assert_eq!(m[2].ns, vec![2]);
    }

    #[test]
    fn day_titles_and_tones_are_stable() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        assert_eq!(day_title("2026-12-26", today), "сегодня");
        assert_eq!(day_title("2026-12-25", today), "вчера");
        assert_eq!(day_title("2026-12-03", today), "3 дек");
        assert_eq!(day_title("", today), "раньше");
        assert_eq!(tone("flameshot"), tone("flameshot"));
        assert!(tone("anything") < 6);
    }

    #[test]
    fn urgency_accepts_words_and_numbers() {
        assert_eq!(urgency(&json!({"urgency": "critical"})), "critical");
        assert_eq!(urgency(&json!({"urgency": "2"})), "critical");
        assert_eq!(urgency(&json!({"urgency": "low"})), "low");
        assert_eq!(urgency(&json!({})), "normal");
    }
}

#[cfg(test)]
mod clock_tests {
    use super::{parse_clock, parse_due};
    use chrono::NaiveDate;

    fn today() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 28).unwrap()
    }

    #[test]
    fn due_accepts_dates_and_times() {
        let due = |t: &str| parse_due(t, today());
        assert_eq!(due("").as_deref(), Some(""));
        assert_eq!(due("2026-12-31").as_deref(), Some("2026-12-31"));
        assert_eq!(due("2026-12-31 18:00").as_deref(), Some("2026-12-31T18:00"));
        assert_eq!(due("2026-12-31T8:05").as_deref(), Some("2026-12-31T08:05"));
        assert_eq!(due("31.12 18:00").as_deref(), Some("2026-12-31T18:00"));
        assert_eq!(due("5.01").as_deref(), Some("2027-01-05"));
        assert_eq!(due("5.01.2027").as_deref(), Some("2027-01-05"));
        assert_eq!(due("завтра 9.30").as_deref(), Some("2026-12-29T09:30"));
    }

    #[test]
    fn due_rejects_garbage() {
        for bad in ["31.02", "2026-13-01", "2026-12-31 25:00", "2026-12-31 18:00 ещё", "вчера", "1.2.3", "32.12", "12", "2026-12-31 18"] {
            assert_eq!(parse_due(bad, today()), None, "{bad}");
        }
    }

    #[test]
    fn clock_accepts_common_spellings() {
        assert_eq!(parse_clock("18:00").as_deref(), Some("18:00"));
        assert_eq!(parse_clock("8:05").as_deref(), Some("08:05"));
        assert_eq!(parse_clock("8.05").as_deref(), Some("08:05"));
        assert_eq!(parse_clock(" 0805 ").as_deref(), Some("08:05"));
        assert_eq!(parse_clock("23:59").as_deref(), Some("23:59"));
        assert_eq!(parse_clock("0:00").as_deref(), Some("00:00"));
    }

    #[test]
    fn clock_rejects_non_times() {
        for bad in ["24:00", "12:60", "18", "18:5", "1:2:3", "ab:cd", "-1:00", "123:00", "18:000", ":30", ""] {
            assert_eq!(parse_clock(bad), None, "{bad}");
        }
    }
}
