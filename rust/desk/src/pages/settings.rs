//! Настройки: данные и git, пространства, поведение, теги, значки в панели, клавиши, отладка.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use chernila_core::config;
use gtk4::prelude::*;
use gtk4::{gio, glib, Align, Box as GBox, DropDown, Entry, ScrolledWindow, StringList, Switch, TextView, Widget};
use serde_json::{json, Value};

use super::common::{run, run_plain, sure};
use super::search;
use crate::app::{button, column, label, row, text_of, App};

/// Разделы настроек: ключ и подпись в меню слева.
const SECTIONS: [(&str, &str); 7] = [
    ("data", "Данные и git"),
    ("spaces", "Пространства"),
    ("behavior", "Поведение"),
    ("tags", "Теги"),
    ("icons", "Значки в панели"),
    ("keys", "Клавиши"),
    ("debug", "Отладка"),
];

/// Сочетания клавиш самого стола (не sway); показываются в «Клавиши» отдельной группой.
const KEYS: [(&str, &str); 4] = [
    ("Esc", "опустить стол, закрыть окно"),
    ("Ctrl+K", "поиск"),
    ("Ctrl+V", "снимок из буфера: стикер, заметка, вишлист"),
    ("Ctrl+Shift+S", "режим стримера: скрыть адреса, суммы и тексты"),
];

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
    let page = row(16);
    page.set_vexpand(true);
    let menu = column(4);
    menu.set_valign(Align::Fill);
    menu.add_css_class("block");
    menu.set_size_request(220, -1);
    for (key, name) in SECTIONS {
        let b = button(name);
        b.add_css_class("tab");
        if key == section {
            b.add_css_class("on");
        }
        let a = app.clone();
        b.connect_clicked(move |_| {
            a.set_flag("section", key);
            a.redraw_page();
        });
        menu.append(&b);
    }
    page.append(&menu);

    let holder = column(12);
    holder.set_hexpand(true);
    let scroll =
        ScrolledWindow::builder().child(&holder).hexpand(true).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).overlay_scrolling(false).build();
    // над прокруткой: то, что должно оставаться на виду (поиск по клавишам)
    let bar = row(8);
    bar.set_visible(false);
    match section.as_str() {
        "data" => fetch(app, &holder, "status", data_view),
        "spaces" => holder.append(&spaces_view(app)),
        "behavior" => behavior_view(app, &holder),
        "tags" => tags_view(app, &holder),
        "icons" => fetch(app, &holder, "tray_icons", icons_view),
        "keys" => holder.append(&keys_view(app, &bar)),
        _ => holder.append(&debug_view(app)),
    }
    let right = column(12);
    right.set_hexpand(true);
    right.append(&bar);
    right.append(&scroll);
    page.append(&right);
    page.upcast()
}

/// Прочитать в фоне и нарисовать, когда ответ придёт.
fn fetch(app: &Rc<App>, holder: &GBox, method: &'static str, view: fn(&Rc<App>, &Value) -> Widget) {
    // прошлый ответ лежит в памяти: страница рисуется сразу, а свежие данные подменяют её, только если изменились
    let key = crate::state::page_key(method);
    let known = crate::state::get(&key);
    // кнопка всегда сверху: память ускоряет открытие, а она нужна, когда данные поменяли снаружи
    let again = soft("↻ обновить");
    again.set_halign(Align::End);
    let (a, k) = (app.clone(), key.clone());
    again.connect_clicked(move |_| {
        crate::state::forget(&k);
        a.redraw_page();
    });
    holder.append(&again);
    let body = column(12);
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
                // не только всплывающая ошибка: на странице остаётся причина и кнопка повторить
                crate::app::clear(&body);
                body.append(&muted(&format!("Не удалось прочитать: {e}")));
            }
            Err(e) => app.fail(&e),
        }
    });
}

/// Приглушённая подпись.
fn muted(text: &str) -> gtk4::Label {
    let l = label(text);
    l.add_css_class("muted");
    l
}

/// Заголовок блока: заглавными буквами, мелким шрифтом.
fn head(text: &str) -> gtk4::Label {
    let l = label(&text.to_uppercase());
    l.add_css_class("head4");
    l.set_margin_start(0);
    l
}

/// Блок настроек: карточка с заголовком и строками.
fn block() -> GBox {
    let b = column(8);
    b.add_css_class("block");
    b
}

/// Поле ввода с подсказкой, растягивается по ширине.
fn field(text: &str, placeholder: &str) -> Entry {
    Entry::builder().text(text).placeholder_text(placeholder).hexpand(true).build()
}

/// Спокойная кнопка, не привлекающая внимания.
fn soft(text: &str) -> gtk4::Button {
    let b = button(text);
    b.add_css_class("soft");
    b
}

/// Заметная оранжевая кнопка для главного действия блока.
fn main_button(text: &str) -> gtk4::Button {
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
        log::error!("не перезапустился: {error}");
    }
}

/// Спросить подтверждение и перейти на другую папку данных; пустая папка получает копию, старая остаётся.
fn move_folder(app: &Rc<App>, path: String) {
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
            match config::move_data(&a2.api.store.root, &path) {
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

/// «Данные и git»: состояние копии, подключение репозитория, адрес, папка данных и подпись коммитов.
fn data_view(app: &Rc<App>, st: &Value) -> Widget {
    let two = column(12);
    let sync_block = block();
    sync_block.append(&head("копия данных в закрытом репозитории"));
    let remote = text_of(st, "remote");
    let files = st["changes"].as_array().cloned().unwrap_or_default();
    let ahead = st["ahead"].as_i64().unwrap_or(0);
    let pending = !files.is_empty() || ahead > 0;

    // состояние и действия: что с копией сейчас и чем её отправить
    let state = column(2);
    state.add_css_class("line");
    let top = row(8);
    let status = label(if remote.is_empty() {
        "● Данные хранятся только на этом компьютере"
    } else {
        "● Репозиторий подключён"
    });
    status.set_hexpand(true);
    status.set_xalign(0.0);
    status.add_css_class(if remote.is_empty() { "muted" } else { "ok" });
    top.append(&status);
    if !remote.is_empty() {
        let pull = soft("⇣ Забрать");
        pull.set_valign(Align::Center);
        let a = app.clone();
        pull.connect_clicked(move |_| sync(&a, "pull"));
        top.append(&pull);
    }
    let push = main_button("⇡ commit & push");
    push.set_valign(Align::Center);
    let a = app.clone();
    push.connect_clicked(move |_| sync(&a, "push"));
    top.append(&push);
    state.append(&top);
    state.append(&muted(&match (pending, ahead) {
        (false, _) => "Всё сохранено.".to_string(),
        (true, 0) => "Есть изменения, которые ещё не отправлены.".to_string(),
        (true, n) => format!("Есть изменения; неотправленных коммитов: {n}."),
    }));
    if pending {
        let chips = row(6);
        chips.set_margin_top(4);
        for c in changes_of(&files) {
            let l = label(&c);
            l.add_css_class("chip");
            chips.append(&l);
        }
        state.append(&chips);
    }
    sync_block.append(&state);

    // подключение: шаги только пока репозиторий не задан
    if remote.is_empty() {
        let steps = column(4);
        steps.add_css_class("line");
        let top = row(8);
        let title = label("Как подключить");
        title.set_hexpand(true);
        title.set_xalign(0.0);
        top.append(&title);
        let open = soft("открыть github.com/new");
        open.set_valign(Align::Center);
        let a = app.clone();
        open.connect_clicked(move |_| run_plain(&a, "open", json!({"url": "https://github.com/new"}), None));
        top.append(&open);
        steps.append(&top);
        for step in
            ["1. Создайте на GitHub пустой репозиторий, обязательно Private.", "2. Скопируйте его SSH-адрес и вставьте ниже.", "3. Нажмите «commit & push»."]
        {
            let l = muted(step);
            l.set_xalign(0.0);
            steps.append(&l);
        }
        sync_block.append(&steps);
    }

    // адрес репозитория
    let address = column(6);
    address.add_css_class("line");
    address.append(&label("Адрес репозитория"));
    let url = field(&remote, "git@github.com:логин/закрытый-репозиторий.git");
    let save_url: Rc<dyn Fn()> = {
        let (a, url) = (app.clone(), url.clone());
        Rc::new(move || run(&a, "set_remote", json!({"url": url.text().to_string()}), Some("Адрес сохранён"), |a, _| a.refresh_git()))
    };
    let r = row(8);
    r.append(&url);
    let save = main_button("Сохранить адрес");
    let s = save_url.clone();
    save.connect_clicked(move |_| s());
    on_enter(&url, move || save_url());
    r.append(&save);
    address.append(&r);
    let warn = muted("Открытый репозиторий стол не примет. Паролей он не хранит, но всё из заметок уйдёт туда.");
    warn.set_wrap(true);
    warn.set_xalign(0.0);
    address.append(&warn);
    sync_block.append(&address);
    two.append(&sync_block);

    let data = block();
    data.append(&head("папка с данными"));
    let folder = field(&text_of(st, "folder"), "~/Desk");
    let r = row(8);
    r.append(&folder);
    let pick = soft("выбрать…");
    let (a, f) = (app.clone(), folder.clone());
    pick.connect_clicked(move |_| {
        a.lower(); // окно выбора не должно оказаться под столом
        let (a, f) = (a.clone(), f.clone());
        let dialog = gtk4::FileDialog::new();
        dialog.set_title("Папка с данными");
        let win = a.window.clone();
        dialog.select_folder(Some(&win), None::<&gio::Cancellable>, move |done| {
            if let Some(p) = done.ok().and_then(|d| d.path()) {
                let p = p.to_string_lossy().into_owned();
                f.set_text(&p);
                move_folder(&a, p);
            }
        });
    });
    r.append(&pick);
    let go = soft("перейти");
    let (a, f) = (app.clone(), folder.clone());
    go.connect_clicked(move |_| move_folder(&a, f.text().to_string()));
    r.append(&go);
    data.append(&r);
    data.append(&head("кем подписаны коммиты"));
    let author = &st["author"];
    let who = field(&text_of(author, "name"), "имя для коммитов");
    let mail = field(&text_of(author, "email"), "почта для коммитов");
    let save = soft("сохранить");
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
    data.append(&r);
    two.append(&data);
    two.upcast()
}

// --- пространства

/// «Пространства»: переименование, выбор цвета и кнопка «+ пространство».
fn spaces_view(app: &Rc<App>) -> Widget {
    let b = block();
    b.append(&head("пространства"));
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
        let line = column(8);
        line.add_css_class("line");
        let top = row(8);
        let name = field(&text_of(s, "name"), "");
        let rename: Rc<dyn Fn()> = {
            let (a, id, name) = (app.clone(), id.clone(), name.clone());
            Rc::new(move || {
                if a.act("rename_space", json!({"space": id, "name": name.text().to_string()})).is_some() {
                    a.load(None);
                    a.redraw_page();
                }
            })
        };
        let r = rename.clone();
        on_enter(&name, move || r());
        top.append(&name);
        let ok = soft("переименовать");
        ok.connect_clicked(move |_| rename());
        top.append(&ok);
        top.append(&muted(&format!("открытых задач: {}", s["open"])));
        line.append(&top);
        let dots = row(6);
        for color in &colors {
            let dot = button("");
            dot.add_css_class("swatch");
            if *color == text_of(s, "color") {
                dot.add_css_class("on");
            }
            if let Some(l) = dot.child().and_then(|c| c.downcast::<gtk4::Label>().ok()) {
                l.set_use_markup(true);
                l.set_markup(&format!("<span foreground=\"{color}\" size=\"x-large\">●</span>"));
            }
            let (a, id, color) = (app.clone(), id.clone(), color.clone());
            dot.connect_clicked(move |_| {
                if a.act("color_space", json!({"space": id, "color": color})).is_some() {
                    a.load(None);
                    a.redraw_page();
                }
            });
            dots.append(&dot);
        }
        line.append(&dots);
        b.append(&line);
    }
    let add = soft("+ пространство");
    add.set_halign(Align::Start);
    let a = app.clone();
    add.connect_clicked(move |_| crate::shell::add_space(&a));
    b.append(&add);
    b.upcast()
}

// --- поведение

/// Строка настройки с переключателем: название, пояснение и действие при смене.
fn switch_line(title: &str, what: &str, on: bool, change: impl Fn(bool) + 'static) -> GBox {
    let line = column(2);
    line.add_css_class("line");
    let r = row(8);
    let t = label(title);
    t.set_hexpand(true);
    r.append(&t);
    let sw = Switch::new();
    sw.set_active(on);
    sw.set_valign(Align::Center);
    sw.connect_state_set(move |_, on| {
        change(on);
        glib::Propagation::Proceed
    });
    r.append(&sw);
    line.append(&r);
    if !what.is_empty() {
        line.append(&muted(what));
    }
    line
}

/// «Поведение»: размер текста, всплывающие уведомления и «Перечитать данные» с состоянием памяти стола.
fn behavior_view(app: &Rc<App>, holder: &GBox) {
    let look = block();
    look.append(&head("стол"));
    let current = config::settings().get("zoom").and_then(Value::as_f64).unwrap_or(1.0);
    let zooms: Vec<f64> =
        app.call("settings", json!({})).ok().and_then(|s| s["zooms"].as_array().cloned()).unwrap_or_default().iter().filter_map(Value::as_f64).collect();
    let size = column(2);
    size.add_css_class("line");
    size.append(&label("Размер текста"));
    size.append(&muted("крупнее или мельче основной текст на столе"));
    let buttons = row(6);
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
    size.append(&buttons);
    look.append(&size);
    let notify = config::settings().get("notify") != Some(&Value::Bool(false));
    let a = app.clone();
    look.append(&switch_line(
        "Всплывающие уведомления",
        "просроченные задачи, батарея, диск",
        notify,
        move |on| {
            run_plain(&a, "set_setting", json!({"key": "notify", "value": on}), None);
        },
    ));
    // как переключатели рядом: название слева, заметная кнопка справа, пояснения под ними
    let reload = column(2);
    reload.add_css_class("line");
    let top = row(8);
    let title = label("Перечитать данные");
    title.set_hexpand(true);
    top.append(&title);
    let again = main_button("↻ Перезагрузить");
    again.set_valign(Align::Center);
    let a = app.clone();
    again.connect_clicked(move |_| {
        // заодно забываем всё, что стол держал в памяти, чтобы страницы прочитались заново
        crate::state::clear();
        a.load(None);
        a.toast("Данные перечитаны", false);
    });
    top.append(&again);
    reload.append(&top);
    reload.append(&muted("Заметки, задачи и панели загружаются с диска заново."));
    let (entries, bytes) = crate::state::stats();
    let memo = muted(&format!(
        "Кэш: {entries} из {} записей, {} из {} КБ. Хранится до перезапуска стола.",
        crate::state::MAX_ENTRIES,
        bytes.div_ceil(1024),
        crate::state::MAX_TOTAL_BYTES / 1024
    ));
    memo.set_wrap(true);
    memo.set_xalign(0.0);
    reload.append(&memo);
    look.append(&reload);
    holder.append(&look);
}

// --- теги

/// «Теги»: все теги по всем разделам, переименование и объединение, переход ко всему помеченному.
fn tags_view(app: &Rc<App>, holder: &GBox) {
    holder.append(&muted("Чтение…"));
    let spaces: Vec<(String, String)> = app.data.borrow()["spaces"].as_array().into_iter().flatten().map(|s| (text_of(s, "id"), text_of(s, "name"))).collect();
    let (api, system, holder, app) = (app.api.clone(), app.system.clone(), holder.clone(), app.clone());
    glib::spawn_future_local(async move {
        let table = gio::spawn_blocking(move || search::tag_table(&api, &system, &spaces)).await.unwrap_or_default();
        if holder.root().is_none() {
            return;
        }
        crate::app::clear(&holder);
        let b = block();
        b.append(&head(&format!("теги · {}", table.len())));
        let hint = muted("Тег связывает объекты из разных разделов. Нажмите на него, чтобы увидеть всё помеченное. Если новое имя уже есть, теги объединятся.");
        hint.set_wrap(true);
        hint.set_xalign(0.0);
        hint.set_margin_bottom(4);
        b.append(&hint);
        for (tag, kinds) in &table {
            let line = row(8);
            line.add_css_class("line");
            let chip = button(&format!("#{tag}"));
            chip.add_css_class("chip");
            let (a, t) = (app.clone(), tag.clone());
            chip.connect_clicked(move |_| {
                a.set_flag("q", &format!("#{t}"));
                a.show("search");
            });
            line.append(&chip);
            let what = muted(&kinds.iter().map(|(k, n)| format!("{k}: {n}")).collect::<Vec<_>>().join(" · "));
            what.set_hexpand(true);
            line.append(&what);
            let to = field(tag, "");
            to.set_hexpand(false);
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
            line.append(&to);
            let ok = soft("переименовать");
            ok.connect_clicked(move |_| rename());
            line.append(&ok);
            b.append(&line);
        }
        if table.is_empty() {
            b.append(&muted("Тегов пока нет: добавьте #тег к задаче, заметке, желанию, долгу, серверу или проекту."));
        }
        holder.append(&b);
    });
}

// --- значки в панели

/// «Значки в панели»: замена значков приложений в трее waybar.
fn icons_view(app: &Rc<App>, data: &Value) -> Widget {
    let b = block();
    b.append(&head("значки в панели"));
    if data["included"] != true {
        b.append(&label(&format!("● waybar пока не читает файл замен: добавьте \"include\": [\"{}\"] в config.jsonc", text_of(data, "file"))));
    }
    b.append(&muted(&format!("Здесь можно заменить иконку любого приложения из трея. Правки применяются сразу, файл: {}", text_of(data, "file"))));
    let apply = |app: &Rc<App>, id: String, icon: String| {
        run(app, "tray_icon_set", json!({"id": id, "icon": icon}), Some("Значок заменён"), |_, _| {});
    };
    let items = data["items"].as_array().cloned().unwrap_or_default();
    for item in &items {
        let line = column(6);
        line.add_css_class("line");
        let id = text_of(item, "id");
        let top = row(8);
        let t = label(&text_of(item, "title"));
        t.set_hexpand(true);
        top.append(&t);
        top.append(&muted(&format!("{id}{}", if item["running"] == true { "" } else { " · не запущено" })));
        line.append(&top);
        let own = text_of(item, "icon");
        let native = text_of(item, "native");
        line.append(&muted(&if own.is_empty() {
            format!("родная иконка{}", if native.is_empty() { String::new() } else { format!(": {native}") })
        } else {
            "своя иконка".into()
        }));
        let r = row(8);
        let entry = field(&own, "файл .png/.svg или имя иконки из темы");
        r.append(&entry);
        let go: Rc<dyn Fn()> = {
            let (a, id, e) = (app.clone(), id.clone(), entry.clone());
            Rc::new(move || apply(&a, id.clone(), e.text().to_string()))
        };
        let g = go.clone();
        on_enter(&entry, move || g());
        let ok = main_button("применить");
        ok.connect_clicked(move |_| go());
        r.append(&ok);
        if !own.is_empty() {
            let reset = soft("сбросить");
            let (a, id) = (app.clone(), id.clone());
            reset.connect_clicked(move |_| run(&a, "tray_icon_reset", json!({"id": id}), Some("Родная иконка вернулась"), |_, _| {}));
            r.append(&reset);
        }
        line.append(&r);
        b.append(&line);
    }
    if items.is_empty() {
        b.append(&muted("В трее пока ничего нет."));
    }
    b.append(&head("приложение, которого сейчас нет в трее"));
    let r = row(8);
    let id = field("", "код приложения из трея");
    let icon = field("", "файл или имя иконки");
    r.append(&id);
    r.append(&icon);
    let add = soft("добавить");
    let (a, i, c) = (app.clone(), id.clone(), icon.clone());
    add.connect_clicked(move |_| apply(&a, i.text().trim().to_string(), c.text().to_string()));
    r.append(&add);
    b.append(&r);
    let n = data["library"].as_array().map_or(0, Vec::len);
    if n > 0 {
        b.append(&muted(&format!("Свои значки лежат в ~/.config/sway/chernila/icons ({n})")));
    }
    b.upcast()
}

// --- клавиши

/// Клавиши: всё, что настроено в sway (с режимами и подключёнными файлами), и клавиши самого стола. Список ищется по тексту.
fn keys_view(app: &Rc<App>, bar: &GBox) -> Widget {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut groups: Vec<crate::swaykeys::Group> = crate::swaykeys::cached(&home);
    groups.push(crate::swaykeys::Group {
        title: "Внутри стола".into(),
        rows: KEYS.iter().map(|(k, what)| crate::swaykeys::Row { keys: vec![k.to_string()], what: what.to_string(), cmd: String::new() }).collect(),
    });
    let root = column(12);
    bar.set_visible(true);
    let top = bar;
    let find = Entry::builder().placeholder_text("найти сочетание или действие").hexpand(true).build();
    top.append(&find);
    // конфиг sway правят руками: кнопка читает его заново
    let again = soft("↻ обновить");
    again.set_tooltip_text(Some("прочитать конфиг sway заново"));
    let a = app.clone();
    again.connect_clicked(move |_| {
        crate::swaykeys::forget();
        a.redraw_page();
    });
    top.append(&again);
    let mut parts: Vec<(GBox, Vec<(GBox, String)>)> = Vec::new();
    for g in groups {
        let b = block();
        b.append(&head(&g.title));
        let mut rows = Vec::new();
        for r in g.rows {
            let line = row(10);
            line.set_margin_bottom(2);
            let keys = row(4);
            keys.set_size_request(250, -1);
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
                line.set_tooltip_text(Some(&r.cmd));
                line.append(&cmd);
            }
            b.append(&line);
            rows.push((line, format!("{} {} {}", r.keys.join(" "), r.what, r.cmd).to_lowercase()));
        }
        root.append(&b);
        parts.push((b, rows));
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
    let b = block();
    b.append(&head("процесс стола"));
    let grid = gtk4::Grid::new();
    grid.set_column_spacing(24);
    grid.set_row_spacing(4);
    let names =
        ["Память всего", "Куча стола", "Библиотеки и файлы", "Пик памяти", "Потоки", "Открытые файлы и сокеты", "Процессорное время", "Работает", "Кэш стола"];
    let values: Vec<gtk4::Label> = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let name = muted(n);
            name.set_xalign(0.0);
            let value = label("");
            value.set_xalign(0.0);
            value.set_selectable(true);
            grid.attach(&name, 0, i as i32, 1, 1);
            grid.attach(&value, 1, i as i32, 1, 1);
            value
        })
        .collect();
    b.append(&grid);
    let chart = label("");
    chart.add_css_class("spark");
    chart.set_xalign(0.0);
    b.append(&muted("Куча за последний час, одна точка — 10 секунд. Устойчивый рост без возврата вниз указывает на утечку."));
    b.append(&chart);
    let trend = muted("");
    trend.set_xalign(0.0);
    b.append(&trend);
    let leak = muted("");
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
        chart.set_text(&format!("{}  сейчас {}", ps::spark(&anon, 60), ps::mem(s.anon)));
        match ps::trend(&h, |p| p.anon) {
            Some((delta, secs)) => {
                let sign = if delta >= 0 { "+" } else { "−" };
                trend.set_text(&format!("За {}: {sign}{}", ps::duration(secs), ps::mem(delta.unsigned_abs())));
                let per_hour = delta as f64 * 3600.0 / secs.max(1.0);
                // растёт заметно и давно: больше 20 МБ в час на окне не короче получаса
                leak.set_text(if secs >= 1800.0 && per_hour > 20.0 * 1024.0 {
                    "Куча растёт быстрее 20 МБ в час: возможна утечка памяти."
                } else {
                    ""
                });
            }
            None => trend.set_text("Недостаточно данных: нужно не менее двух точек."),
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
    if let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

/// «Отладка»: режим отладки, процесс стола (память, потоки, график) и журнал.
fn debug_view(app: &Rc<App>) -> Widget {
    let b = block();
    b.append(&head("отладка и журнал"));
    let debug = config::settings().get("debug") == Some(&Value::Bool(true));
    let a = app.clone();
    let line = switch_line(
        "Режим отладки",
        "Пишет в журнал каждый запрос интерфейса с временем выполнения, команды системы, записи на диск и действия на экране. \
        Включайте, чтобы найти причину, потом выключайте: файл растёт быстрее. Ошибки и медленные запросы пишутся всегда.",
        debug,
        move |on| {
            run_plain(&a, "set_setting", json!({"key": "debug", "value": on}), Some(if on { "Режим отладки включён" } else { "Режим отладки выключен" }));
        },
    );
    line.append(&muted(
        "В журнале могут быть названия задач, адреса серверов и имена. Длинные тексты сокращаются, картинки и секреты не пишутся, \
        но перед отправкой журнала кому-либо просмотрите его.",
    ));
    b.append(&line);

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
    let scroll = ScrolledWindow::builder().child(&view).min_content_height(430).vexpand(true).build();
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

    let bar = row(8);
    let levels = DropDown::new(Some(StringList::new(&LEVELS.map(|l| l.1))), gtk4::Expression::NONE);
    levels.set_selected(LEVELS.iter().position(|l| l.0 == level).unwrap_or(0) as u32);
    let (a, r) = (app.clone(), refresh.clone());
    levels.connect_selected_notify(move |d| {
        a.set_flag("log-level", LEVELS[d.selected() as usize].0);
        r();
    });
    bar.append(&levels);
    let counts =
        DropDown::new(Some(StringList::new(&LINES.map(|n| format!("{n} записей")).iter().map(String::as_str).collect::<Vec<_>>())), gtk4::Expression::NONE);
    counts.set_selected(LINES.iter().position(|n| *n == lines).unwrap_or(1) as u32);
    let (a, r) = (app.clone(), refresh.clone());
    counts.connect_selected_notify(move |d| {
        a.set_flag("log-lines", &LINES[d.selected() as usize].to_string());
        r();
    });
    bar.append(&counts);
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
    bar.append(&q);
    let check = gtk4::CheckButton::with_label("следить");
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
    b.append(&bar);
    b.append(&scroll);
    b.append(&info);

    refresh();
    let (weak, r, a) = (view.downgrade(), refresh, app.clone());
    glib::timeout_add_local(Duration::from_secs(2), move || {
        let Some(v) = weak.upgrade() else { return glib::ControlFlow::Break };
        if v.is_mapped() && a.flag("log-follow") != "off" && !a.modal_open() {
            r();
        }
        glib::ControlFlow::Continue
    });
    let root = column(12);
    root.append(&process_block());
    root.append(&b);
    root.upcast()
}
