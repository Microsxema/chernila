//! Календарь, уведомления, режим стримера, размер текста, перетаскивание файлов, снимок экрана.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use base64::Engine;
use chernila_core::config;
use chrono::{Datelike, Local, NaiveDate};
use gtk4::prelude::*;
use gtk4::{gdk, glib, Align, Entry, Grid, ScrolledWindow};
use serde_json::{json, Value};

use crate::app::{button, column, label, row, text_of, App};

/// Названия месяцев для календаря.
const MONTHS: [&str; 12] = ["январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август", "сентябрь", "октябрь", "ноябрь", "декабрь"];
/// Короткие названия месяцев.
const SHORT_MONTHS: [&str; 12] = ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];

// --- календарь

/// Сколько дней в месяце.
fn days_in(year: i32, month: u32) -> u32 {
    let next = if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1) } else { NaiveDate::from_ymd_opt(year, month + 1, 1) };
    next.and_then(|n| n.pred_opt()).map_or(30, |d| d.day())
}

/// Открыть календарь на текущем месяце.
pub fn calendar_today(app: &Rc<App>) {
    let now = Local::now().date_naive();
    calendar(app, now.year(), now.month(), now.format("%Y-%m-%d").to_string());
}

/// Календарь месяца: дни со сроками задач отмечены, выбранный день показывает свои задачи.
pub fn calendar(app: &Rc<App>, year: i32, month: u32, chosen: String) {
    let data = app.data.borrow().clone();
    let due: Vec<Value> =
        data["tasks"].as_array().into_iter().flatten().filter(|t| !text_of(t, "due").is_empty() && text_of(t, "column") != "done").cloned().collect();
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let a = app.clone();
    app.modal(move |b| {
        let head = row(8);
        let step = |by: i32| {
            let (a, chosen) = (a.clone(), chosen.clone());
            move |_: &gtk4::Button| {
                let idx = year * 12 + month as i32 - 1 + by;
                let (y, m) = (idx.div_euclid(12), idx.rem_euclid(12) as u32 + 1);
                let (a, chosen) = (a.clone(), chosen.clone());
                glib::idle_add_local_once(move || calendar(&a, y, m, chosen));
            }
        };
        let prev = button("‹");
        prev.connect_clicked(step(-1));
        let next = button("›");
        next.connect_clicked(step(1));
        let title = label(&format!("{} {year}", MONTHS[month as usize - 1]));
        title.set_hexpand(true);
        title.set_halign(Align::Center);
        head.append(&prev);
        head.append(&title);
        head.append(&next);
        b.append(&head);
        let grid = Grid::new();
        grid.set_column_homogeneous(true);
        grid.set_row_spacing(4);
        grid.set_column_spacing(4);
        for (i, d) in ["пн", "вт", "ср", "чт", "пт", "сб", "вс"].iter().enumerate() {
            let l = label(d);
            l.add_css_class("muted");
            l.set_halign(Align::Center);
            grid.attach(&l, i as i32, 0, 1, 1);
        }
        let first = NaiveDate::from_ymd_opt(year, month, 1).map_or(0, |d| d.weekday().num_days_from_monday());
        for day in 1..=days_in(year, month) {
            let key = format!("{year:04}-{month:02}-{day:02}");
            let dot = due.iter().any(|t| text_of(t, "due").starts_with(&key));
            let btn = button(&format!("{day}{}", if dot { " •" } else { "" }));
            if let Some(l) = btn.child().and_then(|c| c.downcast::<gtk4::Label>().ok()) {
                l.set_xalign(0.5);
            }
            if key == chosen {
                btn.add_css_class("main");
            } else if key == today {
                btn.add_css_class("today");
            }
            let (a2, ch) = (a.clone(), key.clone());
            btn.connect_clicked(move |_| {
                let (a2, ch) = (a2.clone(), ch.clone());
                glib::idle_add_local_once(move || calendar(&a2, year, month, ch));
            });
            let pos = first + day - 1;
            grid.attach(&btn, (pos % 7) as i32, (pos / 7) as i32 + 1, 1, 1);
        }
        b.append(&grid);
        for t in due.iter().filter(|t| text_of(t, "due").starts_with(&chosen)) {
            let time = text_of(t, "due").split('T').nth(1).unwrap_or("").to_string();
            let l = label(&format!("{}  {time}", text_of(t, "title")));
            b.append(&l);
        }
        let input = Entry::builder().placeholder_text("Задача на выбранную дату (время необязательно, например 18:00)").build();
        b.append(&input);
        let buttons = row(8);
        buttons.set_halign(Align::End);
        let close = button("закрыть");
        let a1 = a.clone();
        close.connect_clicked(move |_| a1.close_modal());
        let write = button("записать");
        write.add_css_class("main");
        let go: Rc<dyn Fn()> = {
            let (a, input, chosen) = (a.clone(), input.clone(), chosen.clone());
            Rc::new(move || {
                let text = input.text().trim().to_string();
                if text.is_empty() {
                    return;
                }
                let Some(task) = a.call("add_task", a.in_space(json!({"text": text}))).map_err(|e| a.fail(&e)).ok() else { return };
                let time = text_of(&task, "due").split('T').nth(1).map(|t| format!("T{t}")).unwrap_or_default();
                if let Err(e) = a.call("update_task", a.in_space(json!({"task": text_of(&task, "id"), "due": format!("{chosen}{time}")}))) {
                    a.fail(&e);
                }
                a.load(None);
                calendar(&a, year, month, chosen.clone());
            })
        };
        let g = go.clone();
        write.connect_clicked(move |_| g());
        input.connect_activate(move |_| go());
        buttons.append(&close);
        buttons.append(&write);
        b.append(&buttons);
        input.grab_focus();
    });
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
        b.set_label(&if unread > 0 { format!("♪ уведомления · {unread}") } else { "♪ уведомления".to_string() });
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
    name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as usize % 6
}

/// Срочность из ответа mako: «critical»/«low» или число 2/0.
fn urgency(item: &Value) -> &'static str {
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
fn note_card(app: &Rc<App>, entry: &Entry2, fresh: bool) -> gtk4::Box {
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
    let time = label(if iso.len() >= 16 { &iso[11..16] } else { "" });
    time.add_css_class("muted");
    top.append(&time);
    if entry.ns.len() > 1 {
        let times = label(&format!("×{}", entry.ns.len()));
        times.add_css_class("note-count");
        top.append(&times);
    }
    let rm = button("×");
    rm.add_css_class("note-rm");
    let (a, ns) = (app.clone(), entry.ns.clone());
    rm.connect_clicked(move |_| {
        a.close_modal();
        remove_all(&a, ns.clone());
    });
    top.append(&rm);
    text.append(&top);
    let title = label(&summary);
    title.add_css_class("note-title");
    if level == "critical" {
        title.add_css_class("late-text");
    }
    text.append(&title);
    let body = text_of(item, "body");
    if !body.is_empty() {
        let b = label(&body);
        b.add_css_class("muted");
        b.set_lines(4);
        b.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        text.append(&b);
    }
    card.append(&text);
    card
}

/// Окно со списком уведомлений: по дням, одинаковые подряд склеены; открытие отмечает их прочитанными.
pub fn tray(app: &Rc<App>) {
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
                let h = label(&day_title(&this, today));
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
    if on {
        app.window.add_css_class("stream");
    } else {
        app.window.remove_css_class("stream");
    }
    let mut child = app.common.first_child();
    while let Some(w) = child {
        if w.widget_name() == "stream" {
            if let Some(b) = w.downcast_ref::<gtk4::Button>() {
                b.set_label(if on { "◉ стример включён" } else { "◉ режим стримера" });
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
}

/// Переключить режим стримера.
pub fn toggle_stream(app: &Rc<App>) {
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
    let z = if zoom.is_finite() && (0.5..=3.0).contains(&zoom) { zoom } else { 1.0 };
    ZOOM.with(|p| p.load_from_data(&format!("window.desk {{ font-size: {:.1}px; }}", 14.0 * z)));
}

/// Запуск дополнений: масштаб, режим стримера и опрос уведомлений раз в 5 секунд.
pub fn start(app: &Rc<App>) {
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
    PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()).unwrap_or_else(|| "/tmp".into())).join(format!("chernila-{name}"))
}

/// Снимок выделенной области становится стикером; работает и без запущенного стола.
pub fn shot(root: &Path) {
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
        let space = if spaces.contains(&current) { current } else { spaces[0].clone() };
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
