//! Настройки: данные и git, пространства, поведение, теги, значки в панели, клавиши, отладка.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use chernila_core::config;
use gtk4::prelude::*;
use gtk4::{gio, glib, Align, Box as GBox, Button, DropDown, Entry, Label, ScrolledWindow, StringList, Switch, TextView, Widget};
use serde_json::{json, Value};

use super::common::{run, run_plain, sure};
use super::search;
use super::settings_ui as ui;
use crate::app::{button, column, label, row, text_of, App};

/// Разделы настроек: ключ и подпись в меню слева.
const SECTIONS: [(&str, &str); 6] =
    [("data", "Данные и Git"), ("spaces", "Пространства"), ("behavior", "Поведение"), ("icons", "Значки в панели"), ("keys", "Клавиши"), ("debug", "Отладка")];

/// Сочетания клавиш самого стола (не sway); показываются в «Клавиши» отдельной группой.
const KEYS: [(&str, &str); 4] = [
    ("Esc", "опустить стол, закрыть окно"),
    ("Ctrl+K", "поиск"),
    ("Ctrl+V", "снимок из буфера: стикер, заметка, вишлист"),
    ("Ctrl+Shift+S", "режим стримера: скрыть адреса, суммы и тексты"),
];

/// Сколько путей изменённых файлов показывает список; остальные считаются строкой «и ещё N».
const CHANGED_SHOWN: usize = 30;

/// Как называть изменённые файлы на кнопке «commit & push»: часть пути и название группы.
const CHANGES: [(&str, &str); 10] = [
    ("/notes/img/", "снимки"),
    ("/notes/", "заметки"),
    ("tasks.json", "задачи"),
    ("stickers.json", "стикеры"),
    ("canvas.json", "расстановка на холсте"),
    ("zones.json", "расстановка на холсте"),
    ("wishlist/", "вишлист"),
    ("projects", "проекты"),
    ("servers", "сервера и туннели"),
    ("tunnels", "сервера и туннели"),
];

/// Страница «Настройки»: меню разделов слева и содержимое выбранного справа (раздел помнится в флаге «section»).
pub fn page(app: &Rc<App>) -> Widget {
    let mut section = app.flag("section");
    if !SECTIONS.iter().any(|s| s.0 == section) {
        section = "data".into();
    }
    let nav: Vec<Button> = SECTIONS
        .iter()
        .map(|(key, name)| {
            let b = button(name);
            b.add_css_class("mode");
            b.add_css_class("nav");
            if *key == section {
                b.add_css_class("on");
            }
            let a = app.clone();
            b.connect_clicked(move |_| {
                a.set_flag("section", key);
                a.redraw_page();
            });
            b
        })
        .collect();
    let (layout, panel) = ui::settings_layout(&nav, app.window.width() < ui::NARROW_WINDOW);

    // «Обновить» стоит рядом с заголовком в каждом разделе: читает заново то, что стол держит в памяти
    let (a, key) = (app.clone(), section.clone());
    let refresh = ui::refresh_button(move || {
        forget_cache(&key);
        a.redraw_page();
    });
    let mut actions = vec![&refresh];
    let add_space = soft("+ Пространство");
    if section == "spaces" {
        let a = app.clone();
        add_space.connect_clicked(move |_| crate::shell::add_space(&a));
        actions.push(&add_space);
    }
    let title = SECTIONS.iter().find(|s| s.0 == section).map_or("", |s| s.1);
    panel.append(&ui::section_header(title, &actions));

    let holder = ui::cards();
    let scroll =
        ScrolledWindow::builder().child(&holder).hexpand(true).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Automatic).overlay_scrolling(false).build();
    scroll.add_css_class("settings-scroll");
    // над прокруткой: то, что должно оставаться на виду (поиск по клавишам)
    let bar = row(8);
    bar.add_css_class("settings-bar");
    bar.set_visible(false);
    match section.as_str() {
        "data" => fetch(app, &holder, "status", data_view),
        "spaces" => holder.append(&spaces_view(app)),
        "behavior" => behavior_view(app, &holder),
        "icons" => fetch(app, &holder, "tray_icons", icons_view),
        "keys" => holder.append(&keys_view(&bar)),
        _ => {
            // журнал занимает всё свободное место раздела
            holder.set_vexpand(true);
            holder.append(&debug_view(app));
        }
    }
    panel.append(&bar);
    panel.append(&scroll);
    layout.upcast()
}

/// Забыть то, что раздел держит в памяти, чтобы при перерисовке он прочитал данные заново.
fn forget_cache(section: &str) {
    log::debug!("desk:pages/settings::forget_cache({})", [chernila_core::journal::arg("section", &section)].join(", "));
    match section {
        "data" => crate::state::forget(&crate::state::page_key("status")),
        "icons" => crate::state::forget(&crate::state::page_key("tray_icons")),
        "keys" => crate::swaykeys::forget(),
        _ => {}
    }
}

/// Прочитать в фоне и нарисовать, когда ответ придёт.
fn fetch(app: &Rc<App>, holder: &GBox, method: &'static str, view: fn(&Rc<App>, &Value) -> Widget) {
    log::trace!("desk:pages/settings::fetch({})", [chernila_core::journal::arg("method", &method)].join(", "));
    // прошлый ответ лежит в памяти: страница рисуется сразу, а свежие данные подменяют её, только если изменились
    let key = crate::state::page_key(method);
    let known = crate::state::get(&key);
    let body = column(0);
    holder.append(&body);
    match &known {
        Some(v) => body.append(&view(app, v)),
        None => {
            let wait = row(8);
            let spin = gtk4::Spinner::new();
            spin.start();
            wait.append(&spin);
            wait.append(&muted("Чтение…"));
            body.append(&wait);
        }
    }
    app.call_bg(method, json!({}), move |app, done| {
        if body.root().is_none() {
            return;
        }
        match done {
            Ok(v) => {
                if known.as_deref() == Some(&v) {
                    return;
                }
                let _ = crate::state::put(&key, v.clone());
                crate::app::clear(&body);
                body.append(&view(app, &v));
            }
            Err(e) if known.is_none() => {
                // не только всплывающая ошибка: на странице остаётся причина и кнопка «Обновить» в заголовке
                crate::app::clear(&body);
                body.append(&muted(&format!("Не удалось прочитать: {e}")));
            }
            Err(e) => app.fail(&e),
        }
    });
}

/// Приглушённая подпись.
fn muted(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/settings::muted({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = label(text);
    l.add_css_class("muted");
    l
}
/// Поле ввода с подсказкой, растягивается по ширине.
fn field(text: &str, placeholder: &str) -> Entry {
    log::trace!(
        "desk:pages/settings::field({})",
        [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("placeholder", &placeholder)].join(", ")
    );
    Entry::builder().text(text).placeholder_text(placeholder).hexpand(true).build()
}

/// Спокойная кнопка, не привлекающая внимания.
fn soft(text: &str) -> gtk4::Button {
    log::trace!("desk:pages/settings::soft({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let b = button(text);
    b.add_css_class("soft");
    b
}

/// Заметная оранжевая кнопка для главного действия блока.
fn main_button(text: &str) -> gtk4::Button {
    log::trace!("desk:pages/settings::main_button({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let b = button(text);
    b.add_css_class("main");
    b
}

/// Выполнить действие по Enter в поле (до того, как Enter обработает само поле).
fn on_enter(entry: &Entry, action: impl Fn() + 'static) {
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    keys.connect_key_pressed(move |_, key, _, _| {
        if matches!(key, gtk4::gdk::Key::Return | gtk4::gdk::Key::KP_Enter) {
            action();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    entry.add_controller(keys);
}

// --- данные и git

/// Свести список изменённых файлов в короткие группы с числом файлов («заметки · 3»), по таблице CHANGES.
fn changes_of(files: &[Value]) -> Vec<String> {
    log::trace!("desk:pages/settings::changes_of({})", [chernila_core::journal::arg("files", &files)].join(", "));
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for f in files.iter().filter_map(Value::as_str).filter(|f| !f.starts_with('.')) {
        let name = CHANGES.iter().find(|(part, _)| f.contains(part) || f.starts_with(part.trim_start_matches('/'))).map_or("прочее", |c| c.1);
        match counts.iter_mut().find(|c| c.0 == name) {
            Some(c) => c.1 += 1,
            None => counts.push((name, 1)),
        }
    }
    counts.into_iter().map(|(n, c)| if c > 1 { format!("{n} · {c}") } else { n.to_string() }).collect()
}

/// Отправить (push) или забрать (pull) данные в фоне: подсказка, затем показ результата и перечитывание данных.
fn sync(app: &Rc<App>, method: &'static str) {
    log::trace!("desk:pages/settings::sync({})", [chernila_core::journal::arg("method", &method)].join(", "));
    app.toast(if method == "push" { "Отправка…" } else { "Загрузка…" }, false);
    app.flush();
    app.call_bg(method, json!({}), |app, done| {
        match done {
            Ok(v) => app.toast(v.as_str().unwrap_or("Готово"), false),
            Err(e) => app.fail(&e),
        }
        app.load(None);
        app.redraw_page();
    });
}

/// Перезапустить стол тем же файлом и теми же аргументами (процесс заменяется, пид не меняется).
fn restart() {
    use std::os::unix::process::CommandExt;
    if let Ok(exe) = std::env::current_exe() {
        let error = Command::new(exe).args(std::env::args().skip(1)).exec();
        log::error!("restart failed: {error}");
    }
}

/// Спросить подтверждение и перейти на другую папку данных; пустая папка получает копию, старая остаётся.
fn move_folder(app: &Rc<App>, path: String) {
    log::debug!("desk:pages/settings::move_folder({})", [chernila_core::journal::arg("path", &path)].join(", "));
    let a = app.clone();
    app.modal(move |b| {
        b.append(&label(&format!("Перейти на папку {path}?")));
        b.append(&muted("В пустую папку данные скопируются, старая останется. Стол перезапустится."));
        let buttons = row(8);
        buttons.set_halign(Align::End);
        let cancel = button("отмена");
        let go = main_button("перейти");
        let a1 = a.clone();
        cancel.connect_clicked(move |_| a1.close_modal());
        let a2 = a.clone();
        go.connect_clicked(move |_| {
            a2.close_modal();
            a2.flush();
            match config::move_data(a2.backend.root(), &path) {
                Ok(_) => {
                    a2.toast("Перезапуск…", false);
                    glib::timeout_add_local_once(Duration::from_millis(600), restart);
                }
                Err(e) => a2.fail(&e.0),
            }
        });
        buttons.append(&cancel);
        buttons.append(&go);
        b.append(&buttons);
    });
}

/// «Данные и Git»: состояние копии, подключение репозитория, папка данных и подпись коммитов.
fn data_view(app: &Rc<App>, st: &Value) -> Widget {
    log::trace!("desk:pages/settings::data_view({})", [chernila_core::journal::arg_json("st", st)].join(", "));
    let page = ui::cards();
    let remote = text_of(st, "remote");
    page.append(&repo_state_card(app, st, &remote));
    page.append(&connect_card(app, &remote));
    page.append(&ui::group_title("Локальные данные"));
    page.append(&local_data_card(app, st));
    page.upcast()
}

/// Состояние копии: подключён ли репозиторий, есть ли неотправленное, и список изменённых файлов.
/// Отправка («commit & push») лежит в шапке стола и здесь не дублируется.
fn repo_state_card(app: &Rc<App>, st: &Value, remote: &str) -> GBox {
    let files: Vec<String> =
        st["changes"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|f| !f.starts_with('.')).map(String::from).collect();
    let ahead = st["ahead"].as_i64().unwrap_or(0);
    let pending = !files.is_empty() || ahead > 0;
    let card = ui::settings_card();

    let (title, value) = if remote.is_empty() {
        ("Только на этом компьютере", "Удалённая копия не настроена".to_string())
    } else {
        let state = match (pending, ahead) {
            (false, _) => "Всё сохранено.".to_string(),
            (true, 0) => "Есть изменения, которые ещё не отправлены.".to_string(),
            (true, n) => format!("Есть изменения; неотправленных коммитов: {n}."),
        };
        ("Репозиторий подключён", format!("{remote}\n{state}"))
    };
    let pull = soft("Забрать");
    let a = app.clone();
    pull.connect_clicked(move |_| sync(&a, "pull"));
    let line = row(12);
    let dot = Label::new(Some("●"));
    dot.add_css_class(if remote.is_empty() { "muted" } else { "ok" });
    dot.set_valign(Align::Start);
    dot.set_margin_top(1);
    line.append(&dot);
    let pref = ui::preference_row(title, &value, if remote.is_empty() { None } else { Some(pull.upcast_ref()) });
    pref.set_hexpand(true);
    line.append(&pref);
    card.append(&line);

    if !files.is_empty() {
        card.append(&ui::rule());
        let body = column(4);
        body.add_css_class("changed-files");
        let groups = changes_of(&files.iter().map(|f| Value::String(f.clone())).collect::<Vec<_>>());
        for group in &groups {
            let l = muted(group);
            l.add_css_class("changed-group");
            body.append(&l);
        }
        for f in files.iter().take(CHANGED_SHOWN) {
            let l = muted(f);
            l.add_css_class("changed-file");
            body.append(&l);
        }
        if files.len() > CHANGED_SHOWN {
            body.append(&muted(&format!("и ещё {}", files.len() - CHANGED_SHOWN)));
        }
        let summary = groups.iter().map(|g| g.replace(" · ", " ")).collect::<Vec<_>>().join(", ");
        let a = app.clone();
        card.append(&ui::disclosure(
            "Изменённые файлы",
            Some(files.len()),
            &summary,
            app.flag("git-files") == "on",
            move |on| a.set_flag("git-files", if on { "on" } else { "off" }),
            &body,
        ));
    }
    card
}

/// Подключение репозитория: адрес, предупреждение и инструкция, пока адрес не задан.
fn connect_card(app: &Rc<App>, remote: &str) -> GBox {
    let card = ui::settings_card();
    card.add_css_class("connect");
    let head = row(8);
    let title = label("Подключение репозитория");
    title.add_css_class("pref-title");
    title.set_hexpand(true);
    head.append(&title);
    let create = button("Создать на GitHub ↗");
    create.add_css_class("link");
    create.set_valign(Align::Center);
    let a = app.clone();
    create.connect_clicked(move |_| run_plain(&a, "open", json!({"url": "https://github.com/new"}), None));
    head.append(&create);
    card.append(&head);

    let caption = label("SSH-адрес закрытого репозитория");
    caption.add_css_class("caption");
    card.append(&caption);
    let url = field(remote, "git@github.com:логин/закрытый-репозиторий.git");
    let save_url: Rc<dyn Fn()> = {
        let (a, url) = (app.clone(), url.clone());
        Rc::new(move || run(&a, "set_remote", json!({"url": url.text().to_string()}), Some("Адрес сохранён"), |a, _| a.refresh_git()))
    };
    let r = row(12);
    r.append(&url);
    let save = main_button(if remote.is_empty() { "Подключить" } else { "Сохранить" });
    save.set_valign(Align::Center);
    let s = save_url.clone();
    save.connect_clicked(move |_| s());
    on_enter(&url, move || save_url());
    r.append(&save);
    card.append(&r);
    let warn = muted("Открытый репозиторий стол не примет. Пароли стол не хранит, но все данные, включая текст заметок, попадут в репозиторий.");
    warn.add_css_class("pref-value");
    warn.set_margin_top(10);
    card.append(&warn);

    // шаги нужны, пока репозиторий не подключён
    if remote.is_empty() {
        card.append(&ui::rule());
        let steps = column(4);
        steps.add_css_class("steps");
        for step in [
            "1. Создайте на GitHub пустой репозиторий, обязательно Private.",
            "2. Скопируйте его SSH-адрес и вставьте в поле выше.",
            "3. Нажмите «Подключить», затем «commit & push» в шапке.",
        ] {
            steps.append(&muted(step));
        }
        let a = app.clone();
        card.append(&ui::disclosure(
            "Как подключить",
            None,
            "",
            app.flag("git-howto") == "on",
            move |on| a.set_flag("git-howto", if on { "on" } else { "off" }),
            &steps,
        ));
    }
    card
}

/// Локальные данные: папка с данными и автор коммитов; формы правки раскрываются внутри карточки.
fn local_data_card(app: &Rc<App>, st: &Value) -> GBox {
    let card = ui::settings_card();

    let folder_text = text_of(st, "folder");
    let change = soft("Изменить");
    let folder = field(&folder_text, "~/Desk");
    let (editor, body) = ui::inline_editor();
    ui::toggles(&change, &editor);
    card.append(&ui::preference_row("Папка с данными", if folder_text.is_empty() { "~/Desk" } else { &folder_text }, Some(change.upcast_ref())));
    let r = row(8);
    r.append(&folder);
    let pick = soft("Выбрать…");
    let (a, f) = (app.clone(), folder.clone());
    pick.connect_clicked(move |_| {
        let f = f.clone();
        super::common::pick_folder(&a, "Папка с данными", move |a, path| {
            f.set_text(&path);
            move_folder(a, path);
        });
    });
    r.append(&pick);
    let go = main_button("Перейти");
    let (a, f) = (app.clone(), folder.clone());
    go.connect_clicked(move |_| move_folder(&a, f.text().to_string()));
    r.append(&go);
    body.append(&r);
    card.append(&editor);

    card.append(&ui::rule());
    let author = &st["author"];
    let (name, email) = (text_of(author, "name"), text_of(author, "email"));
    let shown = match (name.is_empty(), email.is_empty()) {
        (true, true) => "Имя и почта не указаны".to_string(),
        (false, true) => name.clone(),
        (true, false) => email.clone(),
        (false, false) => format!("{name} <{email}>"),
    };
    let change = soft("Изменить");
    let (editor, body) = ui::inline_editor();
    ui::toggles(&change, &editor);
    card.append(&ui::preference_row("Автор коммитов", &shown, Some(change.upcast_ref())));
    let who = field(&name, "имя для коммитов");
    let mail = field(&email, "почта для коммитов");
    let save = main_button("Сохранить");
    let (a, w, m) = (app.clone(), who.clone(), mail.clone());
    save.connect_clicked(move |_| {
        run(&a, "set_author", json!({"name": w.text().to_string(), "email": m.text().to_string()}), Some("Подпись сохранена"), |a, _| {
            a.refresh_git()
        });
    });
    let r = row(8);
    r.append(&who);
    r.append(&mail);
    r.append(&save);
    body.append(&r);
    card.append(&editor);
    card
}

// --- пространства

/// «Пространства»: переименование и выбор цвета; «+ Пространство» стоит в заголовке раздела.
fn spaces_view(app: &Rc<App>) -> Widget {
    let page = ui::cards();
    let colors: Vec<String> = app
        .call("settings", json!({}))
        .ok()
        .and_then(|s| s["colors"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|c| c.as_str().map(String::from))
        .collect();
    let spaces = app.data.borrow()["spaces"].as_array().cloned().unwrap_or_default();
    for s in &spaces {
        let id = text_of(s, "id");
        let card = ui::settings_card();
        let top = row(12);
        let name = field(&text_of(s, "name"), "");
        let rename: Rc<dyn Fn()> = {
            let (a, id, name) = (app.clone(), id.clone(), name.clone());
            Rc::new(move || {
                a.act_then("rename_space", json!({"space": id, "name": name.text().to_string()}), |a, _| a.redraw_page());
            })
        };
        let r = rename.clone();
        on_enter(&name, move || r());
        top.append(&name);
        let ok = soft("Переименовать");
        ok.set_valign(Align::Center);
        ok.connect_clicked(move |_| rename());
        top.append(&ok);
        card.append(&top);
        let info = muted(&format!("открытых задач: {}", s["open"]));
        info.add_css_class("pref-value");
        info.set_margin_top(10);
        card.append(&info);
        // теги по умолчанию: их получают все новые записи пространства
        let defaults = row(12);
        defaults.set_margin_top(10);
        let tags_now = s["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ");
        let tags = field(&tags_now, "теги новых записей: #работа #клиент");
        let save_tags: Rc<dyn Fn()> = {
            let (a, id, tags) = (app.clone(), id.clone(), tags.clone());
            Rc::new(move || {
                run(&a, "space_tags", json!({"space": id, "tags": tags.text().to_string()}), Some("Теги по умолчанию сохранены"), |a, _| a.redraw_page())
            })
        };
        let st = save_tags.clone();
        on_enter(&tags, move || st());
        defaults.append(&tags);
        let save_button = soft("Сохранить теги");
        save_button.set_valign(Align::Center);
        save_button.connect_clicked(move |_| save_tags());
        defaults.append(&save_button);
        card.append(&defaults);
        let dots = row(6);
        dots.set_margin_top(10);
        for color in &colors {
            // заполненный кружок; выбранный обведён светлым кольцом, как в форме колонки
            let dot = button("");
            dot.add_css_class("swatch");
            dot.add_css_class(&format!("swatch-{}", color.trim_start_matches('#').to_lowercase()));
            if *color == text_of(s, "color") {
                dot.add_css_class("picked");
            }
            crate::mask::tip(&dot, color);
            let (a, id, color) = (app.clone(), id.clone(), color.clone());
            dot.connect_clicked(move |_| {
                a.act_then("color_space", json!({"space": id, "color": color}), |a, _| a.redraw_page());
            });
            dots.append(&dot);
        }
        card.append(&dots);
        page.append(&card);
    }
    page.upcast()
}

// --- поведение

/// Строка настройки с переключателем: название, пояснение и действие при смене.
fn switch_line(title: &str, what: &str, on: bool, change: impl Fn(bool) + 'static) -> GBox {
    log::trace!(
        "desk:pages/settings::switch_line({})",
        [chernila_core::journal::arg("title", &title), chernila_core::journal::arg("what", &what), chernila_core::journal::arg("on", &on)].join(", ")
    );
    let sw = Switch::new();
    sw.set_active(on);
    sw.connect_state_set(move |_, on| {
        change(on);
        glib::Propagation::Proceed
    });
    ui::preference_row(title, what, Some(sw.upcast_ref()))
}

/// «Поведение»: размер текста, всплывающие уведомления и «Перечитать данные» с состоянием памяти стола.
fn behavior_view(app: &Rc<App>, holder: &GBox) {
    let card = ui::settings_card();
    let current = config::settings().get("zoom").and_then(Value::as_f64).unwrap_or(1.0);
    let zooms: Vec<f64> =
        app.call("settings", json!({})).ok().and_then(|s| s["zooms"].as_array().cloned()).unwrap_or_default().iter().filter_map(Value::as_f64).collect();
    card.append(&ui::preference_row("Размер текста", "крупнее или мельче основной текст на столе", None));
    let buttons = row(6);
    buttons.set_margin_top(10);
    for z in zooms {
        let b = button(&format!("{}%", (z * 100.0).round()));
        b.add_css_class(if (z - current).abs() < 0.001 { "main" } else { "soft" });
        let a = app.clone();
        b.connect_clicked(move |_| {
            crate::extras::apply_zoom(z);
            run(&a, "set_setting", json!({"key": "zoom", "value": z}), None, |a, _| a.redraw_page());
        });
        buttons.append(&b);
    }
    card.append(&buttons);
    card.append(&ui::rule());
    let notify = config::settings().get("notify") != Some(&Value::Bool(false));
    let a = app.clone();
    card.append(&switch_line(
        "Всплывающие уведомления",
        "просроченные задачи, батарея, диск",
        notify,
        move |on| {
            run_plain(&a, "set_setting", json!({"key": "notify", "value": on}), None);
        },
    ));
    card.append(&ui::rule());
    let again = main_button("Перезагрузить");
    let a = app.clone();
    again.connect_clicked(move |_| {
        // заодно забываем всё, что стол держал в памяти, чтобы страницы прочитались заново
        crate::state::clear();
        a.load(None);
        a.toast("Данные перечитаны", false);
    });
    let (entries, bytes) = crate::state::stats();
    card.append(&ui::preference_row(
        "Перечитать данные",
        &format!(
            "Заметки, задачи и панели загружаются с диска заново.\nКэш: {entries} из {} записей, {} из {} КБ. Хранится до перезапуска стола.",
            crate::state::MAX_ENTRIES,
            bytes.div_ceil(1024),
            crate::state::MAX_TOTAL_BYTES / 1024
        ),
        Some(again.upcast_ref()),
    ));
    holder.append(&card);
}

// --- теги

/// Страница «Теги»: все теги по всем разделам, переименование и объединение, переход ко всему помеченному.
pub fn tags_page(app: &Rc<App>) -> Widget {
    let holder = ui::cards();
    tags_view(app, &holder);
    ScrolledWindow::builder().child(&holder).hexpand(true).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).overlay_scrolling(false).build().upcast()
}

fn tags_view(app: &Rc<App>, holder: &GBox) {
    holder.append(&muted("Чтение…"));
    let spaces: Vec<(String, String)> = app.data.borrow()["spaces"].as_array().into_iter().flatten().map(|s| (text_of(s, "id"), text_of(s, "name"))).collect();
    let (backend, holder, app) = (app.backend.clone(), holder.clone(), app.clone());
    glib::spawn_future_local(async move {
        let (table, registry) = gio::spawn_blocking(move || {
            let registry = backend.call("tags", &json!({})).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
            (search::tag_table(&backend, &spaces), registry)
        })
        .await
        .unwrap_or_default();
        if holder.root().is_none() {
            return;
        }
        crate::app::clear(&holder);
        // реестр и использование вместе: тег из реестра без записей тоже виден, тег из записей без реестра — тоже
        let described: std::collections::HashMap<String, String> = registry.iter().map(|t| (text_of(t, "name"), text_of(t, "description"))).collect();
        let mut rows: Vec<(String, Vec<(&'static str, usize)>)> = table.clone();
        for name in described.keys() {
            if !rows.iter().any(|r| &r.0 == name) {
                rows.push((name.clone(), Vec::new()));
            }
        }
        rows.sort_by(|a, b| {
            let (x, y): (usize, usize) = (a.1.iter().map(|k| k.1).sum(), b.1.iter().map(|k| k.1).sum());
            y.cmp(&x).then(a.0.cmp(&b.0))
        });
        let hint = muted("Тег связывает объекты из разных разделов. Нажмите на него, чтобы увидеть всё помеченное. Если новое имя уже есть, теги объединятся. Теги проекта действуют и на его задачи; теги по умолчанию пространства задаются в настройках пространства.");
        hint.set_wrap(true);
        hint.set_xalign(0.0);
        hint.add_css_class("pref-value");
        holder.append(&hint);
        // новый тег с описанием: появляется в реестре, даже пока его никто не использует
        let add_card = ui::settings_card();
        let add = row(8);
        let new_name = field("", "новый тег");
        new_name.set_hexpand(false);
        new_name.set_width_chars(16);
        let new_note = field("", "описание");
        let create = main_button("Добавить");
        let (a, n, d) = (app.clone(), new_name.clone(), new_note.clone());
        create.connect_clicked(move |_| {
            run(&a, "tag_save", json!({"name": n.text().to_string(), "description": d.text().to_string()}), Some("Тег добавлен"), |a, _| {
                a.redraw_page()
            });
        });
        add.append(&new_name);
        add.append(&new_note);
        add.append(&create);
        add_card.append(&add);
        holder.append(&add_card);
        let list = ui::settings_card();
        let narrow = app.window.width() < 1000;
        for (tag, kinds) in &rows {
            let line = column(6);
            line.set_margin_top(10);
            line.set_margin_bottom(10);
            let top = row(8);
            let chip = button(&format!("#{tag}"));
            chip.add_css_class("chip");
            let (a, t) = (app.clone(), tag.clone());
            chip.connect_clicked(move |_| {
                a.set_flag("q", &format!("#{t}"));
                a.show("search");
            });
            top.append(&chip);
            let what = muted(&if kinds.is_empty() {
                "не используется".to_string()
            } else {
                kinds.iter().map(|(k, n)| format!("{k}: {n}")).collect::<Vec<_>>().join(" · ")
            });
            what.set_hexpand(true);
            top.append(&what);
            let edit = if narrow {
                line.append(&top);
                row(8)
            } else {
                top
            };
            let to = field(tag, "");
            to.set_hexpand(narrow);
            to.set_width_chars(16);
            let rename: Rc<dyn Fn()> = {
                let (a, old, to) = (app.clone(), tag.clone(), to.clone());
                Rc::new(move || {
                    let new = to.text().trim().trim_start_matches('#').to_string();
                    if new.is_empty() || new == old {
                        return;
                    }
                    let old = old.clone();
                    a.call_bg("tag_rename", json!({"old": old, "new": new}), move |app, done| {
                        if let Err(e) = done {
                            return app.fail(&e);
                        }
                        app.call_bg("tag_rename_system", json!({"old": old, "new": new}), move |app, done| {
                            match done {
                                Ok(_) => app.toast(&format!("#{old} → #{new}"), false),
                                Err(e) => app.fail(&e),
                            }
                            app.load(None);
                            app.redraw_page();
                        });
                    });
                })
            };
            let r = rename.clone();
            on_enter(&to, move || r());
            edit.append(&to);
            let ok = soft("переименовать");
            ok.connect_clicked(move |_| rename());
            edit.append(&ok);
            line.append(&edit);

            // описание живёт в реестре; пустое описание тоже сохраняет тег в реестре
            let bottom = row(8);
            let note = field(described.get(tag).map_or("", String::as_str), "описание тега");
            let save: Rc<dyn Fn()> =
                {
                    let (a, tag, note) = (app.clone(), tag.clone(), note.clone());
                    Rc::new(move || {
                        run(&a, "tag_save", json!({"name": tag, "description": note.text().to_string()}), Some("Описание сохранено"), |a, _| a.redraw_page())
                    })
                };
            let s = save.clone();
            on_enter(&note, move || s());
            bottom.append(&note);
            let save_button = soft("сохранить описание");
            save_button.connect_clicked(move |_| save());
            bottom.append(&save_button);
            if described.contains_key(tag) {
                let (a, tag) = (app.clone(), tag.clone());
                let forget = soft("убрать из реестра");
                forget.connect_clicked(move |_| {
                    run(&a, "tag_delete", json!({"name": tag}), Some("Тег убран из реестра"), |a, _| a.redraw_page())
                });
                bottom.append(&forget);
            }
            line.append(&bottom);
            if list.first_child().is_some() {
                list.append(&ui::rule());
            }
            list.append(&line);
        }
        if rows.is_empty() {
            holder.append(&super::common::empty_state("Тегов пока нет: добавьте #тег к задаче, заметке, желанию, долгу, серверу или проекту", None));
        } else {
            holder.append(&ui::group_title(&format!("Все теги · {}", rows.len())));
            holder.append(&list);
        }
    });
}

// --- значки в панели

/// «Значки в панели»: замена значков приложений в трее waybar.
fn icons_view(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/settings::icons_view({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let page = ui::cards();
    if data["included"] != true {
        let card = ui::settings_card();
        let warn = label(&format!("waybar пока не читает файл замен: добавьте \"include\": [\"{}\"] в config.jsonc", text_of(data, "file")));
        warn.add_css_class("wait-state");
        card.append(&warn);
        page.append(&card);
    }
    let hint = muted(&format!("Здесь можно заменить иконку любого приложения из трея. Правки применяются сразу, файл: {}", text_of(data, "file")));
    hint.add_css_class("pref-value");
    page.append(&hint);
    let apply = |app: &Rc<App>, id: String, icon: String| {
        run(app, "tray_icon_set", json!({"id": id, "icon": icon}), Some("Значок заменён"), |_, _| {});
    };
    let items = data["items"].as_array().cloned().unwrap_or_default();
    for item in &items {
        let card = ui::settings_card();
        let id = text_of(item, "id");
        let own = text_of(item, "icon");
        let native = text_of(item, "native");
        let state = if own.is_empty() {
            format!("родная иконка{}", if native.is_empty() { String::new() } else { format!(": {native}") })
        } else {
            "своя иконка".into()
        };
        let running = format!("{id}{}", if item["running"] == true { "" } else { " · не запущено" });
        card.append(&ui::preference_row(&text_of(item, "title"), &format!("{running}\n{state}"), None));
        let r = row(12);
        r.set_margin_top(12);
        let entry = field(&own, "файл .png/.svg или имя иконки из темы");
        r.append(&entry);
        let go: Rc<dyn Fn()> = {
            let (a, id, e) = (app.clone(), id.clone(), entry.clone());
            Rc::new(move || apply(&a, id.clone(), e.text().to_string()))
        };
        let g = go.clone();
        on_enter(&entry, move || g());
        let ok = main_button("Применить");
        ok.connect_clicked(move |_| go());
        r.append(&ok);
        if !own.is_empty() {
            let reset = soft("Сбросить");
            let (a, id) = (app.clone(), id.clone());
            reset.connect_clicked(move |_| run(&a, "tray_icon_reset", json!({"id": id}), Some("Родная иконка вернулась"), |_, _| {}));
            r.append(&reset);
        }
        card.append(&r);
        page.append(&card);
    }
    if items.is_empty() {
        let card = ui::settings_card();
        card.append(&muted("В трее пока ничего нет."));
        page.append(&card);
    }
    page.append(&ui::group_title("Приложение, которого сейчас нет в трее"));
    let card = ui::settings_card();
    let r = row(12);
    let id = field("", "код приложения из трея");
    let icon = field("", "файл или имя иконки");
    r.append(&id);
    r.append(&icon);
    let add = soft("Добавить");
    add.set_valign(Align::Center);
    let (a, i, c) = (app.clone(), id.clone(), icon.clone());
    add.connect_clicked(move |_| apply(&a, i.text().trim().to_string(), c.text().to_string()));
    r.append(&add);
    card.append(&r);
    page.append(&card);
    let n = data["library"].as_array().map_or(0, Vec::len);
    if n > 0 {
        let note = muted(&format!("Свои значки лежат в ~/.config/sway/chernila/icons ({n})"));
        note.add_css_class("pref-value");
        page.append(&note);
    }
    page.upcast()
}

// --- клавиши

/// Клавиши: всё, что настроено в sway (с режимами и подключёнными файлами), и клавиши самого стола. Список ищется по тексту.
fn keys_view(bar: &GBox) -> Widget {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut groups: Vec<crate::swaykeys::Group> = crate::swaykeys::cached(&home);
    groups.push(crate::swaykeys::Group {
        title: "Внутри стола".into(),
        rows: KEYS.iter().map(|(k, what)| crate::swaykeys::Row { keys: vec![k.to_string()], what: what.to_string(), cmd: String::new() }).collect(),
    });
    let root = ui::cards();
    bar.set_visible(true);
    let find = Entry::builder().placeholder_text("найти сочетание или действие").hexpand(true).build();
    bar.append(&find);
    let mut parts: Vec<(GBox, Vec<(GBox, String)>)> = Vec::new();
    for g in groups {
        let section = column(12);
        section.append(&ui::group_title(&g.title));
        let card = ui::settings_card();
        let mut rows = Vec::new();
        for r in g.rows {
            let line = row(10);
            line.add_css_class("key-row");
            let keys = row(4);
            keys.set_size_request(190, -1);
            keys.set_valign(Align::Start);
            for k in &r.keys {
                let chip = label(k);
                chip.add_css_class("chip");
                chip.set_valign(Align::Start);
                keys.append(&chip);
            }
            line.append(&keys);
            let what = label(&r.what);
            what.set_xalign(0.0);
            what.set_wrap(true);
            what.set_hexpand(true);
            what.set_valign(Align::Center);
            line.append(&what);
            if !r.cmd.is_empty() {
                let cmd = muted(&r.cmd);
                cmd.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                cmd.set_max_width_chars(48);
                cmd.set_xalign(1.0);
                cmd.set_valign(Align::Center);
                crate::mask::tip(&line, &r.cmd);
                line.append(&cmd);
            }
            card.append(&line);
            rows.push((line, format!("{} {} {}", r.keys.join(" "), r.what, r.cmd).to_lowercase()));
        }
        section.append(&card);
        root.append(&section);
        parts.push((section, rows));
    }
    find.connect_changed(move |e| {
        let q = e.text().to_lowercase();
        for (block, rows) in &parts {
            let mut any = false;
            for (line, hay) in rows {
                let show = q.trim().is_empty() || hay.contains(q.trim());
                line.set_visible(show);
                any |= show;
            }
            block.set_visible(any);
        }
    });
    root.upcast()
}

/// Сколько стол занимает в системе. Нужна, чтобы следить за утечками: память «куча» не должна расти без конца.
fn process_block() -> GBox {
    use crate::procstat as ps;
    let b = ui::settings_card();
    let grid = gtk4::Grid::new();
    grid.set_column_spacing(16);
    grid.set_column_homogeneous(false);
    grid.set_row_spacing(4);
    let names = ["Память всего", "Куча стола", "Библиотеки и файлы", "Пик памяти", "Потоки", "Файлы и сокеты", "Процессорное время", "Работает", "Кэш стола"];
    let values: Vec<gtk4::Label> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let name = muted(n);
            name.set_xalign(0.0);
            let value = label("");
            value.set_xalign(0.0);
            value.set_selectable(true);
            // три столбца пар «название — значение», чтобы блок занимал три строки
            let (row, col) = ((i % 3) as i32, (i / 3) as i32 * 2);
            value.set_margin_end(24);
            grid.attach(&name, col, row, 1, 1);
            grid.attach(&value, col + 1, row, 1, 1);
            value
        })
        .collect();
    b.append(&grid);
    let chart = label("");
    chart.add_css_class("spark");
    chart.set_xalign(0.0);
    chart.set_wrap(false);
    // график и подпись к нему в одной строке: одна точка — 10 секунд, час истории
    let trend = muted("");
    trend.set_xalign(0.0);
    trend.set_wrap(true);
    trend.set_hexpand(true);
    let strip = column(4);
    strip.set_margin_top(12);
    strip.append(&chart);
    strip.append(&trend);
    b.append(&strip);
    let leak = muted("");
    leak.set_visible(false);
    leak.set_xalign(0.0);
    leak.set_wrap(true);
    b.append(&leak);

    let update: Rc<dyn Fn()> = Rc::new(move || {
        let s = ps::take();
        let (entries, bytes) = crate::state::stats();
        let shown = [
            ps::mem(s.rss),
            ps::mem(s.anon),
            ps::mem(s.file),
            ps::mem(s.peak),
            s.threads.to_string(),
            s.fds.to_string(),
            ps::duration(s.cpu),
            ps::duration(s.uptime),
            format!("{entries} записей, {} КБ", bytes.div_ceil(1024)),
        ];
        for (l, v) in values.iter().zip(shown) {
            l.set_text(&v);
        }
        let h = ps::history();
        let anon: Vec<u64> = h.iter().map(|p| p.anon).collect();
        chart.set_text(&format!("{}  сейчас {}", ps::spark(&anon, 40), ps::mem(s.anon)));
        match ps::trend(&h, |p| p.anon) {
            Some((delta, secs)) => {
                let sign = if delta >= 0 { "+" } else { "−" };
                trend.set_text(&format!(
                    "за {}: {sign}{} · точка — 10 с, рост без возврата вниз значит утечку",
                    ps::duration(secs),
                    ps::mem(delta.unsigned_abs())
                ));
                let per_hour = delta as f64 * 3600.0 / secs.max(1.0);
                // растёт заметно и давно: больше 20 МБ в час на окне не короче получаса
                let growing = secs >= 1800.0 && per_hour > 20.0 * 1024.0;
                leak.set_text(if growing { "Куча растёт быстрее 20 МБ в час: возможна утечка памяти." } else { "" });
                leak.set_visible(growing);
            }
            None => trend.set_text("нужно не менее двух точек"),
        }
    });
    update();
    let (weak, u) = (b.downgrade(), update);
    glib::timeout_add_local(Duration::from_secs(2), move || {
        let Some(b) = weak.upgrade() else { return glib::ControlFlow::Break };
        if b.is_mapped() {
            u();
        }
        glib::ControlFlow::Continue
    });
    b
}

// --- отладка и журнал

/// Уровни журнала для фильтра в «Отладке»: ключ и пояснение.
const LEVELS: [(&str, &str); 4] = [("debug", "всё"), ("info", "события и выше"), ("warn", "предупреждения и ошибки"), ("error", "только ошибки")];
/// Сколько последних строк журнала показывать.
const LINES: [i64; 4] = [100, 300, 1000, 3000];

/// Параметры чтения журнала по выбранным уровню, числу строк и поиску.
fn log_args(app: &App) -> Value {
    let level = app.flag("log-level");
    json!({"lines": app.flag("log-lines").parse::<i64>().unwrap_or(300), "level": if level.is_empty() { "debug".to_string() } else { level }, "query": app.flag("log-q")})
}

/// Скопировать текст в буфер обмена через wl-copy.
fn copy(text: &str) {
    log::trace!("desk:pages/settings::copy({})", [chernila_core::journal::arg("text", &text)].join(", "));
    if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

/// «Отладка»: режим отладки, процесс стола (память, потоки, график) и журнал.
fn debug_view(app: &Rc<App>) -> Widget {
    let mode = ui::settings_card();
    let debug = config::settings().get("debug") == Some(&Value::Bool(true));
    let a = app.clone();
    let line = switch_line(
        "Режим отладки",
        "Пишет в журнал запросы, команды, записи на диск и действия на экране. Включайте на время поиска причины: файл растёт быстрее.",
        debug,
        move |on| {
            run_plain(&a, "set_setting", json!({"key": "debug", "value": on}), Some(if on { "Режим отладки включён" } else { "Режим отладки выключен" }));
        },
    );
    mode.append(&line);
    let note = muted("В журнале бывают названия и адреса; секреты не пишутся. Просмотрите журнал перед отправкой.");
    note.add_css_class("pref-value");
    note.set_margin_top(8);
    mode.append(&note);
    let b = ui::settings_card();

    let level = {
        let v = app.flag("log-level");
        if LEVELS.iter().any(|l| l.0 == v) {
            v
        } else {
            "debug".into()
        }
    };
    let lines: i64 = app.flag("log-lines").parse().ok().filter(|n| LINES.contains(n)).unwrap_or(300);
    let query = app.flag("log-q");
    let follow = app.flag("log-follow") != "off";

    let view = TextView::new();
    view.set_editable(false);
    view.set_cursor_visible(false);
    view.set_monospace(true);
    view.set_wrap_mode(gtk4::WrapMode::WordChar);
    view.add_css_class("log");
    let buffer = view.buffer();
    let tags = [("error", "#d14d41"), ("warn", "#d0a215")];
    for (name, color) in tags {
        buffer.create_tag(Some(name), &[("foreground", &color)]);
    }
    let scroll = ScrolledWindow::builder().child(&view).min_content_height(240).vexpand(true).build();
    let info = muted("");
    let asking = Rc::new(Cell::new(false));
    let first = Rc::new(Cell::new(true));
    let shown: Rc<RefCell<Vec<(String, String)>>> = Rc::new(RefCell::new(vec![]));

    let refresh: Rc<dyn Fn()> = {
        let (app, buffer, scroll, info, asking, first, shown) =
            (app.clone(), buffer.clone(), scroll.clone(), info.clone(), asking.clone(), first.clone(), shown.clone());
        Rc::new(move || {
            if asking.get() {
                return;
            }
            asking.set(true);
            let args = log_args(&app);
            let (buffer, scroll, info, asking, first, shown) = (buffer.clone(), scroll.clone(), info.clone(), asking.clone(), first.clone(), shown.clone());
            app.call_bg("log_read", args, move |app, done| {
                asking.set(false);
                let got = match done {
                    Ok(v) => v,
                    Err(e) => return app.fail(&e),
                };
                let entries: Vec<(String, String)> =
                    got["entries"].as_array().cloned().unwrap_or_default().iter().map(|e| (text_of(e, "level").to_lowercase(), text_of(e, "text"))).collect();
                info.set_text(&format!("показано {} из {} · {} · {}", got["shown"], got["total"], text_of(&got, "size"), text_of(&got, "path")));
                let first_time = first.replace(false);
                // журнал не менялся: текст не трогаем, иначе он каждые 2 с сбрасывается и прыгает
                if !first_time && *shown.borrow() == entries {
                    return;
                }
                let adj = scroll.vadjustment();
                let (old, stick) = (adj.value(), first_time || adj.value() + adj.page_size() >= adj.upper() - 40.0);
                buffer.set_text("");
                if entries.is_empty() {
                    buffer.set_text("Записей нет.");
                }
                for (level, text) in &entries {
                    let mut end = buffer.end_iter();
                    let text = format!("{text}\n");
                    match level.as_str() {
                        l @ ("error" | "warn") => buffer.insert_with_tags_by_name(&mut end, &text, &[l]),
                        _ => buffer.insert(&mut end, &text),
                    }
                }
                *shown.borrow_mut() = entries;
                // внизу — едем за новыми строками, иначе остаёмся там, где читает человек
                glib::idle_add_local_once(move || adj.set_value(if stick { adj.upper() - adj.page_size() } else { old }));
            });
        })
    };

    let filters = row(8);
    let bar = row(8);
    bar.set_halign(Align::End);
    let levels = DropDown::new(Some(StringList::new(&LEVELS.map(|l| l.1))), gtk4::Expression::NONE);
    levels.set_selected(LEVELS.iter().position(|l| l.0 == level).unwrap_or(0) as u32);
    let (a, r) = (app.clone(), refresh.clone());
    levels.connect_selected_notify(move |d| {
        a.set_flag("log-level", LEVELS[d.selected() as usize].0);
        r();
    });
    filters.append(&levels);
    let counts =
        DropDown::new(Some(StringList::new(&LINES.map(|n| format!("{n} записей")).iter().map(String::as_str).collect::<Vec<_>>())), gtk4::Expression::NONE);
    counts.set_selected(LINES.iter().position(|n| *n == lines).unwrap_or(1) as u32);
    let (a, r) = (app.clone(), refresh.clone());
    counts.connect_selected_notify(move |d| {
        a.set_flag("log-lines", &LINES[d.selected() as usize].to_string());
        r();
    });
    filters.append(&counts);
    let q = Entry::builder().text(&query).placeholder_text("поиск по журналу").hexpand(true).build();
    let (a, r, typing) = (app.clone(), refresh.clone(), Rc::new(Cell::new(0u32)));
    q.connect_changed(move |e| {
        a.set_flag("log-q", e.text().as_str());
        let n = typing.get() + 1;
        typing.set(n);
        let (r, typing) = (r.clone(), typing.clone());
        glib::timeout_add_local_once(Duration::from_millis(250), move || {
            if typing.get() == n {
                r();
            }
        });
    });
    filters.append(&q);
    let check = gtk4::CheckButton::with_label("следить");
    check.add_css_class("orange-check");
    check.set_active(follow);
    let a = app.clone();
    check.connect_toggled(move |c| a.set_flag("log-follow", if c.is_active() { "on" } else { "off" }));
    bar.append(&check);
    let now = button("обновить");
    let r = refresh.clone();
    now.connect_clicked(move |_| r());
    bar.append(&now);
    let cp = button("копировать");
    let a = app.clone();
    cp.connect_clicked(move |_| {
        let args = log_args(&a);
        a.call_bg("log_read", args, |app, done| match done {
            Ok(v) => {
                let text = text_of(&v, "text");
                copy(&text);
                app.toast(&format!("Скопировано записей: {}", text.lines().count()), false);
            }
            Err(e) => app.fail(&e),
        });
    });
    bar.append(&cp);
    let (a, r, f) = (app.clone(), refresh.clone(), first.clone());
    bar.append(&sure("очистить", "точно очистить?", move || {
        let (r, f) = (r.clone(), f.clone());
        a.call_bg("log_clear", json!({}), move |app, done| match done {
            Ok(_) => {
                f.set(true);
                r();
            }
            Err(e) => app.fail(&e),
        });
    }));
    b.append(&filters);
    b.append(&bar);
    b.append(&scroll);
    b.append(&info);

    refresh();
    let (weak, r, a, sc) = (view.downgrade(), refresh, app.clone(), scroll.clone());
    glib::timeout_add_local(Duration::from_secs(2), move || {
        let Some(v) = weak.upgrade() else { return glib::ControlFlow::Break };
        if v.is_mapped() && a.flag("log-follow") != "off" && !a.modal_open()
            // человек читает выше конца: не трогаем текст, пока не вернётся вниз
            && { let adj = sc.vadjustment(); adj.value() + adj.page_size() >= adj.upper() - 40.0 }
        {
            r();
        }
        glib::ControlFlow::Continue
    });
    let root = ui::cards();
    root.append(&ui::group_title("Процесс стола"));
    root.append(&process_block());
    root.append(&ui::group_title("Режим отладки"));
    root.append(&mode);
    root.append(&ui::group_title("Журнал"));
    b.set_vexpand(true);
    root.set_vexpand(true);
    root.append(&b);
    root.upcast()
}
