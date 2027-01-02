use std::cell::Cell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chernila_core::api::Api;
use gtk4::prelude::*;
use gtk4::{gdk, glib, Application, ApplicationWindow, Button, CheckButton, Entry, Label, Widget};
use serde_json::{json, Value};

use crate::app::App;

fn widgets(root: &impl IsA<Widget>) -> Vec<Widget> {
    let mut widgets = vec![root.as_ref().clone()];
    let mut index = 0;
    while let Some(widget) = widgets.get(index) {
        let mut next = widget.first_child();
        while let Some(child) = next {
            next = child.next_sibling();
            widgets.push(child);
        }
        index += 1;
    }
    widgets
}

fn wait_for<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    let context = glib::MainContext::default();
    loop {
        while context.pending() {
            context.iteration(false);
        }
        if let Some(result) = check() {
            return result;
        }
        assert!(Instant::now() < deadline, "Не дождались: {what}");
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Дать странице закончить дочитывание данных и перерисоваться: найденные до этого виджеты могут исчезнуть.
fn settle() {
    let until = Instant::now() + Duration::from_millis(500);
    let context = glib::MainContext::default();
    while Instant::now() < until {
        while context.pending() {
            context.iteration(false);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn find<T: IsA<Widget> + glib::types::StaticType>(root: &impl IsA<Widget>, what: &str, matches: impl Fn(&T) -> bool) -> T {
    wait_for(what, || widgets(root).into_iter().filter(Widget::is_mapped).filter_map(|w| w.downcast::<T>().ok()).find(&matches))
}

/// Кнопка с подписью или со значком и подписью внутри.
fn button_named(root: &impl IsA<Widget>, title: &str) -> Button {
    find(root, title, |b: &Button| {
        b.label().as_deref() == Some(title)
            || b.tooltip_text().as_deref() == Some(title)
            || b.child().is_some_and(|c| widgets(&c).into_iter().filter_map(|w| w.downcast::<Label>().ok()).any(|l| l.text() == title))
    })
}

/// Флажок строки готовой программы по её названию.
fn pick_launcher(root: &impl IsA<Widget>, title: &str) {
    let name = find(root, title, |l: &Label| l.text() == title && l.parent().and_then(|p| p.parent()).is_some_and(|row| row.has_css_class("launcher-pick")));
    let row = name.parent().and_then(|p| p.parent()).unwrap();
    row.first_child().unwrap().downcast::<CheckButton>().unwrap().set_active(true);
}

fn click(root: &impl IsA<Widget>, title: &str) {
    let button = button_named(root, title);
    assert!(button.is_sensitive(), "Кнопка отключена: {title}");
    button.emit_clicked();
}

/// Выбрать пункт списка по его подписи.
fn choose(root: &impl IsA<Widget>, option: &str) {
    let drop = widgets(root).into_iter().filter_map(|w| w.downcast::<gtk4::DropDown>().ok()).find(|d| {
        d.model().and_then(|m| m.downcast::<gtk4::StringList>().ok()).is_some_and(|m| (0..m.n_items()).any(|i| m.string(i).as_deref() == Some(option)))
    });
    let drop = drop.unwrap_or_else(|| panic!("нет списка с пунктом «{option}»"));
    let list = drop.model().unwrap().downcast::<gtk4::StringList>().unwrap();
    drop.set_selected((0..list.n_items()).find(|i| list.string(*i).as_deref() == Some(option)).unwrap());
}

fn fill(root: &impl IsA<Widget>, hint: &str, value: &str) -> Entry {
    let entry = find(root, hint, |entry: &Entry| entry.placeholder_text().is_some_and(|text| text.starts_with(hint)));
    entry.set_text(value);
    entry
}

/// Аудит раскладки: подписи не обрезаны и не выходят за окно. Ловит дефекты вида «цифры в клетке календаря обрезаны».
/// Прокручиваемое содержимое и всплывающие окна не проверяются на выход за границы: там это норма.
fn layout_problems(window: &ApplicationWindow) -> Vec<String> {
    let bounds = |w: &Widget| w.compute_bounds(window).map(|r| (r.x(), r.y(), r.width(), r.height()));
    let inside_scroll = |w: &Widget| {
        let mut up = w.parent();
        while let Some(p) = up {
            if p.is::<gtk4::ScrolledWindow>() || p.is::<gtk4::Popover>() {
                return true;
            }
            up = p.parent();
        }
        false
    };
    let (window_w, window_h) = (window.width() as f32, window.height() as f32);
    let mut problems = Vec::new();
    for w in widgets(window) {
        if !w.is_mapped() || !w.is_visible() || w.width() == 0 || w.height() == 0 {
            continue;
        }
        let describe = |what: &str| format!("{what}: {} «{}» {}x{}", w.type_().name(), w.widget_name(), w.width(), w.height());
        if let Some(label) = w.downcast_ref::<Label>() {
            let text = label.text();
            if text.is_empty() {
                continue;
            }
            let short: String = text.chars().take(30).collect();
            // текст раскладывается заново по выделенной ширине: если строк больше, чем помещается по высоте, он обрезан.
            // Так выглядели цифры «13» в тесной клетке календаря: перенос по символам и срезанная вторая строка
            let layout = label.create_pango_layout(Some(&text));
            layout.set_width(label.width() * gtk4::pango::SCALE);
            layout.set_wrap(label.wrap_mode());
            if !label.wraps() {
                layout.set_width(-1);
            }
            let (text_w, text_h) = layout.pixel_size();
            // подпись с многоточием обрезана намеренно: число строк задано
            if label.wraps() && label.ellipsize() == gtk4::pango::EllipsizeMode::None && text_h > label.height() + 1 {
                problems.push(format!("{} «{short}» нужна высота {text_h}: текст не помещается", describe("подпись")));
            }
            if !label.wraps() && label.ellipsize() == gtk4::pango::EllipsizeMode::None && text_w > label.width() + 1 {
                problems.push(format!("{} «{short}» нужна ширина {text_w}: текст не помещается", describe("подпись")));
            }
        }
        if !inside_scroll(&w) {
            if let Some((x, y, width, height)) = bounds(&w) {
                if x < -1.0 || y < -1.0 || x + width > window_w + 1.0 || y + height > window_h + 1.0 {
                    problems.push(format!("{} за границами окна: x={x:.0} y={y:.0} {width:.0}x{height:.0}", describe("виджет")));
                }
            }
        }
    }
    problems
}

/// Любая находка валит тест на всех размерах окна, в том числе на узких (900 и 760 px).
fn audit_layout(window: &ApplicationWindow, name: &str) {
    let problems = layout_problems(window);
    assert!(problems.is_empty(), "раскладка «{name}» ({}x{}):\n{}", window.width(), window.height(), problems.join("\n"));
}

fn screenshot(window: &ApplicationWindow, name: &str) {
    let frame = window.frame_clock().unwrap();
    let painted = Rc::new(Cell::new(false));
    let ready = painted.clone();
    let handler = frame.connect_after_paint(move |_| ready.set(true));
    window.queue_draw();
    wait_for("новый кадр для снимка", || painted.get().then_some(()));
    frame.disconnect(handler);
    let directory = PathBuf::from(std::env::var_os("CHERNILA_TEST_SHOTS").expect("папка снимков"));
    let size = std::env::var("CHERNILA_TEST_SIZE").expect("размер экрана");
    let output = directory.join(format!("{name}-{size}.png"));
    assert!(Command::new("grim").arg(output).status().unwrap().success());
    // проверка после снимка: при находке снимок остаётся для разбора глазами
    audit_layout(window, name);
}

/// Границы виджета с нужным классом стиля относительно окна.
fn bounds_of(app: &Rc<App>, class: &str) -> gtk4::graphene::Rect {
    let w = find(&app.content, class, |w: &Widget| w.has_css_class(class));
    w.compute_bounds(&app.window).unwrap_or_else(|| panic!("нет границ у {class}"))
}

/// Настройки: сетка 220 + 16, панели одной высоты, заголовок раздела на уровне первой кнопки меню, «Обновить» рядом с заголовком.
fn check_settings(app: &Rc<App>, window: &ApplicationWindow) {
    let sections = [
        ("data", "Данные и Git"),
        ("spaces", "Пространства"),
        ("behavior", "Поведение"),
        ("icons", "Значки в панели"),
        ("keys", "Клавиши"),
        ("debug", "Отладка"),
    ];
    let long = "git@example.invalid:user/очень-длинное-имя-закрытого-репозитория-для-проверки-переноса-адреса.git";
    for connected in [false, true] {
        if connected {
            app.call("set_remote", json!({"url": long})).unwrap();
            crate::state::clear();
        }
        for (key, title) in sections {
            app.set_flag("section", key);
            app.show("settings");
            settle();
            find(&app.content, "заголовок раздела", |l: &Label| l.has_css_class("settings-title") && l.text() == title);
            if key == "data" {
                find(&app.content, "карточка подключения", |l: &Label| l.text() == "Подключение репозитория");
                assert!(
                    !widgets(&app.content).into_iter().filter_map(|w| w.downcast::<Button>().ok()).any(|b| b.label().as_deref() == Some("⇡ commit & push")),
                    "в настройках нет второй кнопки commit & push"
                );
            }
            let (nav, panel) = (bounds_of(app, "settings-nav"), bounds_of(app, "settings-panel"));
            if window.width() < 820 {
                // узкое окно: меню полосой над содержимым
                assert!(nav.height() < 100.0 && panel.y() >= nav.y() + nav.height() - 1.0, "{key}: в узком окне меню не над панелью");
            } else {
                assert!((nav.width() - 220.0).abs() < 1.5, "{key}: ширина меню {}", nav.width());
                assert!((panel.x() - nav.x() - nav.width() - 16.0).abs() < 1.5, "{key}: расстояние между панелями {}", panel.x() - nav.x() - nav.width());
                assert!((nav.y() - panel.y()).abs() < 1.0 && (nav.y() + nav.height() - panel.y() - panel.height()).abs() < 1.0, "{key}: панели разной высоты");
                let first = find(&app.content, "первая кнопка меню", |b: &Button| b.has_css_class("nav"));
                let first = first.compute_bounds(&app.window).unwrap();
                let head = bounds_of(app, "settings-title");
                assert!(
                    ((first.y() + first.height() / 2.0) - (head.y() + head.height() / 2.0)).abs() < 2.0,
                    "{key}: заголовок и первая кнопка меню не на одном уровне"
                );
            }
            assert!(panel.x() + panel.width() <= window.width() as f32 + 1.0, "{key}: панель выходит за окно");
            let head = bounds_of(app, "settings-title");
            let refresh = bounds_of(app, "refresh");
            assert!(refresh.x() - (head.x() + head.width()) < 20.0, "{key}: «Обновить» далеко от заголовка");
            let name = format!("settings-{key}{}", if connected { "-connected" } else { "" });
            screenshot(window, &name);
        }
    }
}

/// Пустое состояние доски: без задач, с задачами без колонки, первая колонка, шаблон, удаление последней колонки.
fn check_empty_board(app: &Rc<App>, api: &Api, window: &ApplicationWindow) {
    let back = app.space();
    let space = api.store.add_space("Пустая доска").unwrap()["id"].as_str().unwrap().to_owned();
    app.load(Some(&space));
    click(&app.tabs, "Задачи");
    settle();
    let empty = || find(&app.content, "пустое состояние доски", |w: &Widget| w.has_css_class("empty-state"));
    let texts = || widgets(&app.content).into_iter().filter_map(|w| w.downcast::<Label>().ok()).map(|l| l.text().to_string()).collect::<Vec<_>>();

    // пустая доска без задач: одна компактная строка вместо длинного объяснения, шаблона в обычном режиме нет
    find(&app.content, "пояснение", |l: &Label| l.text() == "Доска пока не настроена");
    assert!(!texts().iter().any(|t| t.contains("На доске нет колонок")), "длинная плашка убрана");
    assert!(!texts().iter().any(|t| t.contains("Шаблоны доски")), "шаблон не показывается в обычном режиме");
    let head = find(&app.content, "заголовок страницы", |w: &Widget| w.has_css_class("section-head")).compute_bounds(&app.content).unwrap();
    let quick = find(&app.content, "строка быстрого добавления", |e: &Entry| {
        e.placeholder_text().is_some_and(|t| t.starts_with("Новая задача"))
    })
    .compute_bounds(&app.content)
    .unwrap();
    let gap = quick.y() - (head.y() + head.height());
    assert!((10.0..=14.0).contains(&gap), "от заголовка до строки добавления {gap} px, нужно около 12");
    let state = empty().compute_bounds(&app.content).unwrap();
    assert!((state.height() - 117.0).abs() < 30.0, "высота пустого состояния {}", state.height());
    screenshot(window, "board-empty");

    // доска без колонок с существующими задачами: задачи доступны в «Без колонки», пустое состояние остаётся
    app.show("overview");
    settle();
    empty();
    assert!(api.store.tasks(&space).unwrap().is_empty());
    screenshot(window, "task-widget-empty");
    click(&app.content, "Настроить доску");
    settle();
    assert_eq!(app.page_name(), "tasks");
    assert!(app.editing_columns.get());
    app.editing_columns.set(false);
    api.store.add_task(&space, "Задача без колонки", None).unwrap();
    app.load(Some(&space));
    settle();
    find(&app.content, "колонка «Без колонки»", |l: &Label| l.text() == "Без колонки");
    find(&app.content, "задача без колонки", |l: &Label| l.text() == "Задача без колонки");
    empty();
    screenshot(window, "board-loose-tasks");

    // «Добавить колонку»: режим правки, фокус в поле названия, там же шаблоны
    click(&app.content, "Добавить колонку");
    settle();
    assert!(app.editing_columns.get());
    let focused = GtkWindowExt::focus(&app.window).and_then(|w| w.downcast::<gtk4::Text>().ok()).and_then(|t| t.parent());
    assert!(
        focused.is_some_and(|p| p.downcast::<Entry>().is_ok_and(|e| e.placeholder_text().is_some_and(|t| t.starts_with("Новая колонка")))),
        "фокус в поле названия колонки"
    );
    find(&app.content, "шаблоны доски", |l: &Label| l.text() == "Шаблоны доски");
    screenshot(window, "board-edit-empty");

    // пустые заметки: то же пустое состояние с действием
    click(&app.tabs, "Заметки");
    settle();
    find(&app.content, "пустые заметки", |l: &Label| l.text() == "Заметок пока нет");
    screenshot(window, "notes-empty");
    click(&app.tabs, "Задачи");
    settle();

    // первая колонка
    fill(&app.content, "Новая колонка", "Идеи");
    click(&app.content, "Добавить");
    wait_for("первая колонка", || api.store.columns(&space).unwrap().iter().any(|c| c["name"] == "Идеи").then_some(()));
    settle();
    assert!(!texts().iter().any(|t| t.contains("Шаблоны доски")), "шаблон не предлагается, когда колонки уже есть");

    // удаление последней колонки возвращает пустое состояние; задачи остаются
    api.store.set_columns(&space, &[]).unwrap();
    app.editing_columns.set(false);
    app.load(Some(&space));
    settle();
    find(&app.content, "пояснение", |l: &Label| l.text() == "Доска пока не настроена");
    find(&app.content, "задача осталась", |l: &Label| l.text() == "Задача без колонки");

    // шаблон применяется только по желанию: в режиме правки
    app.editing_columns.set(true);
    app.render();
    settle();
    click(&app.content, "К выполнению → В работе → Выполнено");
    wait_for("шаблон применён", || (api.store.columns(&space).unwrap().len() == 3).then_some(()));
    let names: Vec<String> = api.store.columns(&space).unwrap().iter().map(|c| c["name"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["к выполнению", "в работе", "выполнено"]);
    assert_eq!(api.store.tasks(&space).unwrap()[0]["column"], api.store.columns(&space).unwrap()[0]["id"], "задача переехала в первую колонку");
    app.editing_columns.set(false);
    app.load(Some(&back));
    settle();
}

/// Закрыт ли виджет размытием: сам он или его предок помечен классом режима стримера.
fn veiled(widget: &Widget) -> bool {
    let mut at = Some(widget.clone());
    while let Some(w) = at {
        if ["blurable", "card-body", "modal-box", "toast", "urgent"].iter().any(|c| w.has_css_class(c)) {
            return true;
        }
        at = w.parent();
    }
    false
}

/// Подписи, поля и списки окна, где есть настоящее название или путь и нет размытия, а также любые подсказки с ними.
fn stream_uncovered(window: &ApplicationWindow, names: &[String]) -> Vec<String> {
    let hit = |text: &str| names.iter().any(|n| !n.trim().is_empty() && text.contains(n.as_str()));
    let mut found = Vec::new();
    for w in widgets(window) {
        if !w.is_mapped() {
            continue;
        }
        if let Some(t) = w.tooltip_text().filter(|t| hit(t)) {
            found.push(format!("подсказка «{t}»"));
        }
        if veiled(&w) {
            continue;
        }
        if let Some(l) = w.downcast_ref::<Label>().filter(|l| hit(&l.text())) {
            found.push(format!("подпись «{}»", l.text()));
        }
        if let Some(e) = w.downcast_ref::<Entry>().filter(|e| hit(&e.text())) {
            found.push(format!("поле «{}»", e.text()));
        }
        if let Some(model) = w.downcast_ref::<gtk4::DropDown>().and_then(|d| d.model()).and_then(|m| m.downcast::<gtk4::StringList>().ok()) {
            for i in 0..model.n_items() {
                if let Some(text) = model.string(i).filter(|t| hit(t)) {
                    found.push(format!("пункт списка «{text}»"));
                }
            }
        }
    }
    found
}

/// Тексты подписей пространств в боковой панели и заголовок, в порядке окна.
fn space_texts(app: &Rc<App>) -> Vec<String> {
    let mut texts: Vec<String> = widgets(&app.spaces)
        .into_iter()
        .filter_map(|w| w.downcast::<Label>().ok())
        .filter(|l| !l.has_css_class("count"))
        .map(|l| l.text().to_string())
        .collect();
    texts.push(app.title.text().to_string());
    texts
}

/// Режим стримера: названия остаются на своих местах под размытием, текст и данные не меняются, названия нажимаются, подсказок с ними нет, при выключении эффект снимается.
fn check_streamer(
    app: &Rc<App>,
    api: &Api,
    system: &chernila_backend::Client,
    window: &ApplicationWindow,
    launch_log: &std::path::Path,
    folder: &std::path::Path,
) {
    let spaces = api.store.spaces().unwrap();
    assert!(spaces.len() >= 2, "для проверки нужно не меньше двух пространств");
    let projects = system.call("projects", &json!({})).unwrap();
    let mut names: Vec<String> = spaces.iter().map(|s| s["name"].as_str().unwrap().to_owned()).collect();
    names.extend(projects["items"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_owned()));
    names.push(folder.to_str().unwrap().to_owned());
    let number = |app: &Rc<App>| spaces.iter().position(|s| s["id"].as_str() == Some(app.space().as_str())).unwrap();
    let original = app.space();

    app.show("projects");
    settle();
    app.drafts.borrow_mut().insert("keep-me".into(), "черновик".into());
    let plain = space_texts(app);
    let blurred = |label: &Label| label.has_css_class("blurable");
    assert!(widgets(&app.spaces).into_iter().filter_map(|w| w.downcast::<Label>().ok()).all(|l| l.has_css_class("blurable") || l.has_css_class("count")));
    crate::extras::set_stream(app, true, false);
    settle();
    assert!(window.has_css_class("stream"));

    // текст меток тот же, размыты только названия: точки, счётчики и кнопки остаются читаемыми
    assert_eq!(space_texts(app), plain, "текст меток не должен меняться");
    for name in spaces.iter().map(|s| s["name"].as_str().unwrap()) {
        let label = find(&app.spaces, "название пространства", |l: &Label| l.text() == name);
        assert!(blurred(&label), "название «{name}» не размыто");
    }
    assert!(blurred(&app.title), "заголовок с названием пространства не размыт");
    assert!(
        widgets(&app.spaces).into_iter().filter_map(|w| w.downcast::<Label>().ok()).filter(|l| l.has_css_class("count")).all(|l| !blurred(&l)),
        "счётчики не размываются"
    );
    assert!(
        widgets(&app.spaces).into_iter().filter_map(|w| w.downcast::<Button>().ok()).all(|b| !b.has_css_class("blurable")),
        "кнопки пространств не размываются"
    );

    // проекты: название, путь, ветка и теги размыты, кнопки запуска читаемы
    let project =
        projects["items"].as_array().unwrap().iter().find(|p| p["space"].as_str() == Some(original.as_str())).expect("проект в исходном пространстве");
    let name = project["name"].as_str().unwrap();
    let title = find(&app.content, "название проекта", |l: &Label| l.text() == name && l.has_css_class("project-name"));
    assert!(blurred(&title), "название проекта не размыто");
    let path = find(&app.content, "путь проекта", |l: &Label| l.has_css_class("project-path"));
    assert!(blurred(&path), "путь проекта не размыт");
    let launch = button_named(&app.content, "WebStorm");
    assert!(!veiled(launch.upcast_ref()), "кнопки запуска должны оставаться читаемыми");
    let shown = stream_uncovered(window, &names);
    assert!(shown.is_empty(), "проекты: настоящие названия без размытия: {shown:?}");
    screenshot(window, "stream-projects");
    let launches = || std::fs::read_to_string(launch_log).unwrap_or_default().lines().filter(|l| *l == folder.to_str().unwrap()).count();
    let before = launches();
    click(&app.content, "WebStorm");
    wait_for("запуск через тестовую заглушку", || (launches() > before).then_some(()));

    // остальные страницы
    for page in ["overview", "tasks", "notes", "servers", "work", "debts", "wish", "views", "tags", "search"] {
        app.show(page);
        settle();
        let shown = stream_uncovered(window, &names);
        assert!(shown.is_empty(), "{page}: настоящие названия без размытия: {shown:?}");
        if page == "overview" {
            screenshot(window, "stream-overview");
        }
    }
    for section in ["spaces", "behavior", "debug"] {
        app.set_flag("section", section);
        app.show("settings");
        settle();
        let shown = stream_uncovered(window, &names);
        assert!(shown.is_empty(), "настройки «{section}»: настоящие названия без размытия: {shown:?}");
        assert!(!app.title.has_css_class("blurable"), "заголовок «Настройки» должен читаться");
    }
    app.set_flag("section", "");

    // переключение нажатием на размытое название
    app.show("tasks");
    let other = spaces.iter().enumerate().find(|(i, _)| *i != number(app)).map(|(_, s)| s).unwrap();
    click(&app.spaces, other["name"].as_str().unwrap());
    wait_for("другое пространство", || (app.space() == other["id"].as_str().unwrap()).then_some(()));
    settle();
    assert_eq!(app.title.text(), other["name"].as_str().unwrap());
    assert!(blurred(&app.title));
    let shown = stream_uncovered(window, &names);
    assert!(shown.is_empty(), "после переключения: настоящие названия без размытия: {shown:?}");

    // выключение: эффект снят, текст, черновик и данные те же
    app.load(Some(&original));
    wait_for("исходное пространство", || (app.space() == original).then_some(()));
    app.show("projects");
    settle();
    crate::extras::set_stream(app, false, false);
    settle();
    assert!(!window.has_css_class("stream"));
    assert_eq!(space_texts(app), plain);
    assert_eq!(app.draft("keep-me"), "черновик");
    assert_eq!(api.store.spaces().unwrap(), spaces);
    assert_eq!(system.call("projects", &json!({})).unwrap(), projects);
    click(&app.content, &format!("Настройки {name}"));
    settle();
    find(&app.content, "форма правки проекта вернулась", |w: &Widget| w.has_css_class("compose"));
    app.flags.borrow_mut().remove("project-edit");
    app.show("projects");
    settle();
}

fn check_workspace_connections(app: &Rc<App>, api: &Api) {
    let home_space = app.space();
    let other_space = api.store.add_space("Другое").unwrap()["id"].as_str().unwrap().to_string();
    click(&app.tabs, "Сервера");
    find(&app.content, "пустые серверы", |label: &Label| label.text() == "Серверов пока нет.");

    // сервер и туннель создаются во встроенных формах и принадлежат текущему пространству
    click(&app.content, "Добавить сервер");
    // страница может перерисоваться после открытия формы, поэтому форму ищем заново при каждом шаге
    let form = || find(&app.content, "форма", |w: &Widget| w.has_css_class("compose"));
    settle();
    assert_eq!(find(&form(), "порт", |e: &Entry| e.placeholder_text().as_deref() == Some("22")).text(), "22");
    fill(&form(), "например, production", "Сервер первого проекта");
    fill(&form(), "user@host или", "dev@example.invalid");
    screenshot(&app.window, "server-add");
    click(&form(), "Добавить сервер");
    find(&app.content, "сервер первого проекта", |label: &Label| label.text() == "Сервер первого проекта");
    assert!(!app.modal_open());
    assert!(!widgets(&app.content).into_iter().any(|w| w.has_css_class("compose")), "форма закрылась после сохранения");

    click(&app.content, "Добавить туннель");
    settle();
    fill(&form(), "название или команда", "Туннель первого проекта");
    fill(&form(), "user@host", "dev@example.invalid");
    fill(&form(), "например, 5433", "15432");
    fill(&form(), "например, localhost", "localhost");
    fill(&form(), "например, 5432", "5432");
    screenshot(&app.window, "tunnel-add");
    click(&form(), "Добавить туннель");
    find(&app.content, "сохранённый туннель", |label: &Label| label.text() == "Туннель первого проекта");
    let result = app.backend.call("servers", &json!({"space": home_space})).unwrap();
    assert_eq!(result["tunnels"][0]["server"], "dev@example.invalid");
    let other = app.backend.call("servers", &json!({"space": other_space})).unwrap();
    assert!(other["servers"].as_array().unwrap().is_empty() && other["tunnels"].as_array().unwrap().is_empty());
    screenshot(&app.window, "workspace-connections");

    // правка открывает форму с сохранёнными значениями; «Отмена» закрывает её без изменений
    let edit = find(&app.content, "правка сервера", |b: &Button| b.tooltip_text().is_some_and(|t| t.starts_with("Изменить")));
    edit.emit_clicked();
    settle();
    find(&form(), "заголовок правки", |l: &Label| l.text() == "Редактирование сервера");
    // форма правки стоит в таблице на месте сервера, а не над ней
    assert!(form().parent().is_some_and(|p| p.has_css_class("data-table")), "форма правки должна быть внутри таблицы");
    screenshot(&app.window, "server-edit");
    click(&form(), "Отмена");
    assert!(!widgets(&app.content).into_iter().any(|w| w.has_css_class("compose")));

    // окно SSH показывает команду
    click(&app.content, "SSH");
    click(&app.content, "SSH");
    wait_for("окно SSH", || app.modal_open().then_some(()));
    find(&app.window, "команда ssh", |label: &Label| label.text() == "ssh dev@example.invalid");
    click(&app.window, "✕");
    assert!(!app.modal_open());

    app.load(Some(&other_space));
    app.show("servers");
    find(&app.content, "серверы второго пространства пусты", |l: &Label| l.text() == "Серверов пока нет.");
    find(&app.content, "туннели второго пространства пусты", |l: &Label| l.text() == "Туннелей пока нет.");
    assert!(!widgets(&app.content).into_iter().filter_map(|w| w.downcast::<Label>().ok()).any(|l| l.text() == "Сервер первого проекта"));

    app.load(Some(&home_space));
    // поиск ведёт к подключениям
    app.show("search");
    fill(&app.content, "что найти", "Туннель первого проекта");
    let found = find(&app.content, "туннель в поиске", |l: &Label| l.text() == "Туннель первого проекта");
    found.ancestor(Button::static_type()).unwrap().downcast::<Button>().unwrap().emit_clicked();
    find(&app.content, "поиск открыл подключения", |l: &Label| l.text() == "Сервер первого проекта");
}

#[test]
#[ignore = "графический тест запускается через tests/test_ui_workflows.sh"]
fn project_and_debt_workflows() {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let root = home.join("Desk");
    let folder = home.join("sample-project");
    std::fs::create_dir(&folder).unwrap();
    let api = Arc::new(Api::new(&root).unwrap());
    let system = Arc::new(chernila_backend::Client::new(std::env::var_os("CHERNILA_TEST_BACKEND").expect("путь к службе"), &root));
    let debt = api.store.add_debt("Поставщик", "1000 ₽", "out", "Аренда", "2099-12-31", &json!(["пример"])).unwrap();
    api.store.add_debt("Заказчик", "50 $", "in", "", "", &Value::Null).unwrap();

    gtk4::init().unwrap();
    let application = Application::builder().application_id("local.chernila.test").flags(gtk4::gio::ApplicationFlags::NON_UNIQUE).build();
    application.register(gtk4::gio::Cancellable::NONE).unwrap();
    let window = ApplicationWindow::new(&application);
    window.add_css_class("desk");
    let css = gtk4::CssProvider::new();
    css.load_from_data(include_str!("../style.css"));
    gtk4::style_context_add_provider_for_display(&gdk::Display::default().unwrap(), &css, gtk4::STYLE_PROVIDER_PRIORITY_USER + 1);
    let app = crate::shell::new(&window, system.clone(), false);
    *app.page.borrow_mut() = "projects".into();
    app.load(None);
    crate::shell::tick(&app);
    window.fullscreen();
    window.present();

    // форма закрыта, пока не нажат «＋»
    find(&app.content, "пустой список проектов", |l: &Label| l.text() == "Проектов пока нет.");
    click(&app.content, "Добавить проект");
    settle();
    let path = fill(&app.content, "~/Projects/my-project", folder.to_str().unwrap());
    let name = fill(&app.content, "Имя директории", "Пример проекта");
    fill(&app.content, "backend, rust", "#сайт, клиент");
    let editor = find(&app.content, "форма проекта", |w: &Widget| w.has_css_class("compose"));
    // справа остаётся узкий зазор под полосу прокрутки
    let editor_width = editor.compute_bounds(&app.content).unwrap().width();
    assert!(editor_width >= app.content.width() as f32 - 14.0, "ширина формы {editor_width}, ширина вкладки {}", app.content.width());
    if app.content.width() > 900 {
        assert!(path.width() > name.width(), "поле пути должно быть шире названия");
    }
    click(&editor, "Снять все");
    click(&editor, "Добавить проект");
    assert_eq!(app.toast_label.text(), "Выберите хотя бы одну программу запуска");
    assert_eq!(system.call("projects", &json!({})).unwrap()["items"], json!([]));

    // папка проекта - репозиторий: рядом с названием показывается ветка
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    std::fs::write(folder.join(".git/HEAD"), "ref: refs/heads/feature/search\n").unwrap();
    for title in ["WebStorm", "claude continue", "codex resume"] {
        pick_launcher(&editor, title);
    }
    app.toast_label.set_visible(false);
    screenshot(&window, "project-form");
    click(&editor, "Добавить проект");
    let row = find(&app.content, "сохранённый проект", |w: &Widget| w.has_css_class("rec-row"));
    assert!(row.height() < 100, "строка проекта растянулась: высота {}", row.height());
    let project = system.call("projects", &json!({})).unwrap()["items"][0].clone();
    assert_eq!(project["name"], "Пример проекта");
    assert_eq!(project["tags"], json!(["сайт", "клиент"]));
    for mode in ["WebStorm", "claude continue", "codex resume"] {
        assert!(project["apps"].as_array().unwrap().iter().any(|title| title == mode));
        button_named(&row, mode);
    }
    assert_eq!(project["apps"].as_array().unwrap().len(), 3);
    find(&row, "ветка git", |l: &Label| l.text() == "feature/search");
    screenshot(&window, "project-list");
    // поиск скрывает проекты без совпадения и возвращает их при очистке
    let search = fill(&app.content, "Проект или ветка", "нет такого");
    assert!(!row.is_visible());
    // поиск находит и по названию ветки
    search.set_text("feature");
    assert!(row.is_visible());
    search.set_text("нет такого");
    assert!(!row.is_visible());
    search.set_text("");
    assert!(row.is_visible());
    click(&row, "WebStorm");
    let log = home.join("launch.log");
    wait_for("вызов тестового WebStorm с путём проекта", || {
        std::fs::read_to_string(&log).ok().filter(|text| text.lines().any(|line| line == folder.to_str().unwrap()))
    });
    click(&app.content, "claude continue");
    wait_for("передача --continue тестовому терминалу", || {
        std::fs::read_to_string(&log).ok().filter(|text| text.contains("\n--continue\n"))
    });

    // «⋯» открывает форму настроек на месте строки
    click(&app.content, "Настройки Пример проекта");
    settle();
    screenshot(&window, "project-settings");
    click(&app.content, "Свои команды…");
    settle();
    click(&app.content, "Готовые программы…");
    pick_launcher(&window, "codex resume --last");
    screenshot(&window, "project-launchers");
    click(&window, "Применить");
    find(&app.content, "команда добавлена в редактор", |entry: &Entry| entry.text() == "codex resume --last");
    click(&app.content, "сохранить");
    wait_for("сохранение кнопок", || {
        system.call("projects", &json!({})).ok().filter(|p| p["items"][0]["apps"].as_array().unwrap().iter().any(|a| a == "codex resume --last")).map(|_| ())
    });
    // сохранение формы: новое название и теги
    fill(&app.content, "Имя директории", "Магазин");
    fill(&app.content, "backend, rust", "#сайт #магазин");
    click(&app.content, "Сохранить");
    wait_for("правка проекта", || {
        system
            .call("projects", &json!({}))
            .ok()
            .filter(|p| p["items"][0]["name"] == "Магазин" && p["items"][0]["tags"] == json!(["сайт", "магазин"]))
            .map(|_| ())
    });
    settle();
    click(&app.content, "codex resume --last");
    wait_for("аргументы тестового терминала", || {
        std::fs::read_to_string(&log).ok().filter(|text| text.contains("\nresume\n--last\n"))
    });

    check_workspace_connections(&app, &api);
    app.toast_label.set_visible(false);
    click(&app.tabs, "Долги");
    settle();
    for title in ["Я должен", "Мне должны"] {
        find(&app.content, title, |label: &Label| label.text() == title);
    }
    let who = find(&app.content, "Поставщик", |label: &Label| label.text() == "Поставщик");
    let row = who.ancestor(gtk4::Box::static_type()).and_then(|identity| identity.parent()).and_then(|head| head.parent()).unwrap();
    assert!(row.has_css_class("debt-row"));
    let due = find(&row, "срок", |label: &Label| label.text() == "до 31.12.2099");
    let balance = find(&row, "остаток", |label: &Label| label.has_css_class("debt-balance"));
    let actions = find(&row, "действия долга", |w: &Widget| w.has_css_class("debt-actions"));
    let who = who.compute_bounds(&row).unwrap();
    let due = due.compute_bounds(&row).unwrap();
    let balance = balance.compute_bounds(&row).unwrap();
    let actions = actions.compute_bounds(&row).unwrap();
    assert!(who.x() < due.x() && due.x() < balance.x());
    assert!(actions.y() >= balance.y() + balance.height());
    screenshot(&window, "debts");
    assert!(!widgets(&app.content).into_iter().any(|w| w.is::<Entry>()));
    click(&app.content, "Добавить запись");
    assert!(app.modal_open());
    click(&window, "Сохранить");
    find(&window, "ошибка формы долга", |label: &Label| label.text() == "Укажите, с кем долг");
    fill(&window, "Имя или организация", "Новая запись");
    fill(&window, "5000 ₽ или 30", "100 ₽");
    screenshot(&window, "debt-add");
    click(&window, "Сохранить");
    find(&app.content, "новый долг", |label: &Label| label.text() == "Новая запись");
    assert!(!app.modal_open());
    let dialog = || find(&window, "окно", |w: &Widget| w.has_css_class("modal-box"));
    let row = find(&app.content, "строка исходного долга", |w: &Widget| w.has_css_class("debt-row"));
    click(&row, "Погасить часть");
    wait_for("окно платежа", || app.modal_open().then_some(()));
    fill(&window, "Сумма", "2000");
    click(&dialog(), "Погасить часть");
    find(&window, "отказ в погашении сверх остатка", |label: &Label| label.text().starts_with("Остаток меньше"));
    assert_eq!(api.store.debts().unwrap()[0]["left"], 1000.0);
    fill(&window, "Сумма", "250");
    fill(&window, "Например, перевод", "наличные");
    screenshot(&window, "debt-payment");
    click(&dialog(), "Погасить часть");
    wait_for("частичное погашение", || (api.store.debts().unwrap()[0]["left"] == 750.0).then_some(()));
    find(&app.content, "обновлённый остаток", |label: &Label| label.has_css_class("debt-balance") && label.text().starts_with("750"));
    assert_eq!(api.store.debts().unwrap()[0]["paid"][0]["note"], "наличные");
    click(&app.content, "Занять ещё");
    wait_for("окно прибавки", || app.modal_open().then_some(()));
    fill(&window, "Сумма", "100");
    click(&dialog(), "Занять ещё");
    find(&app.content, "остаток после увеличения долга", |label: &Label| {
        label.has_css_class("debt-balance") && label.text().starts_with("850")
    });
    assert_eq!(api.store.debts().unwrap()[0]["more"][0]["amount"], 100.0);
    // строку ищем заново: страница может перерисоваться между шагами
    click(&app.content, "Редактировать");
    wait_for("окно правки долга", || app.modal_open().then_some(()));
    fill(&window, "Имя или организация", "Поставщик после правки");
    screenshot(&window, "debt-edit");
    click(&window, "Сохранить");
    find(&app.content, "новое название долга", |label: &Label| label.text() == "Поставщик после правки");
    assert!(!app.modal_open());
    click(&app.content, "Редактировать");
    wait_for("окно правки долга", || app.modal_open().then_some(()));
    click(&window, "✕ Удалить");
    assert!(api.store.debts().unwrap().iter().any(|item| item["id"] == debt));
    click(&window, "Подтвердить удаление?");
    wait_for("удаление после подтверждения", || (!api.store.debts().unwrap().iter().any(|item| item["id"] == debt)).then_some(()));

    // новое пространство открывается без колонок: задача лежит в «Без колонки», шаблон берётся по выбору
    let lone = api.store.add_task(&app.space(), "Задача без доски", None).unwrap();
    assert_eq!(lone["column"], "");
    app.load(None);
    app.show("tasks");
    settle();
    find(&app.content, "колонка без колонки", |l: &Label| l.text() == "Без колонки");
    find(&app.content, "пустое состояние доски", |l: &Label| l.text() == "Доска пока не настроена");
    // шаблон предлагается в режиме правки колонок
    click(&app.content, "Добавить колонку");
    settle();
    click(&app.content, "К выполнению → В работе → Выполнено");
    app.editing_columns.set(false);
    wait_for("колонки по шаблону", || (api.store.columns(&app.space()).unwrap().len() == 3).then_some(()));
    settle();
    find(&app.content, "заголовок колонки из шаблона", |l: &Label| l.text() == "Выполнено");
    assert_eq!(api.store.tasks(&app.space()).unwrap()[0]["column"], api.store.columns(&app.space()).unwrap()[0]["id"], "задача без колонки встала в первую");
    api.store.delete_task(&app.space(), lone["id"].as_str().unwrap()).unwrap();

    // заметки: список с датой, режимы «Читать» и «Править MD» с оформлением рядом
    let notes_space = app.space();
    api.store
        .add_note(&notes_space, "Архитектура агентов", "## Цель\n\nПредсказуемое выполнение сценариев.\n\n- реестр инструментов\n- аудит вызовов\n")
        .unwrap();
    api.store.add_note(&notes_space, "Развёртывание", "Шаги выкладки.").unwrap();
    app.load(None);
    click(&app.tabs, "Заметки");
    settle();
    find(&app.content, "подпись списка", |l: &Label| l.text() == "MARKDOWN");
    screenshot(&window, "notes-read");
    click(&app.content, "Править MD");
    settle();
    let source = find(&app.content, "исходник заметки", |t: &gtk4::TextView| t.has_css_class("note-source"));
    source.buffer().set_text("# Архитектура агентов\n\n## Новый раздел\n");
    wait_for("оформление рядом с исходником", || {
        widgets(&app.content).into_iter().filter_map(|w| w.downcast::<Label>().ok()).find(|l| l.text() == "Новый раздел").map(|_| ())
    });
    screenshot(&window, "notes-edit");
    click(&app.content, "Читать");
    settle();
    assert!(api.store.notes(&notes_space).unwrap().iter().any(|n| n["text"].as_str().is_some_and(|t| t.contains("Новый раздел"))));

    // Повторное открытие после прерванного сохранения. Оригинал изменился на диске.
    let key = app.note_name.borrow().clone().unwrap();
    let draft = crate::drafts::Draft::new(&app, &notes_space, "note", &key);
    draft.update(Some(json!({"text":"Текст после сбоя","expected":"Прежняя версия"})));
    app.load(None);
    settle();
    find(&app.content, "черновик", |l: &Label| l.text() == "Несохранённый черновик");
    assert!(!widgets(&app.content).iter().filter_map(|w| w.downcast_ref::<Button>()).any(|b| b.label().as_deref() == Some("Восстановить")));
    screenshot(&window, "notes-recovery");
    click(&app.content, "Сохранить копию");
    settle();
    assert!(draft.read().is_none());
    assert!(api.store.notes(&notes_space).unwrap().iter().any(|n| n["text"].as_str().unwrap().contains("Текст после сбоя")));
    assert!(api.store.notes(&notes_space).unwrap().iter().any(|n| n["name"] == key && n["text"].as_str().unwrap().contains("Новый раздел")));
    // теги: отдельная страница в группе «Рабочий стол»
    click(&app.window, "теги");
    settle();
    find(&app.content, "страница тегов", |l: &Label| l.text().contains("Тег связывает объекты"));
    // реестр: тег с описанием появляется в списке, даже пока его никто не использует
    fill(&app.content, "новый тег", "проверка");
    fill(&app.content, "описание", "Тег для проверки");
    click(&app.content, "Добавить");
    wait_for("тег в реестре", || {
        api.store.tag_registry().unwrap().iter().any(|t| t["name"] == "проверка" && t["description"] == "Тег для проверки").then_some(())
    });
    settle();
    find(&app.content, "тег из реестра без записей", |l: &Label| l.text() == "не используется");
    let usage = find(&app.content, "число проектов", |l: &Label| l.text() == "проект: 1");
    assert_eq!(usage.layout().line_count(), 1, "подпись проекта разорвана");
    screenshot(&window, "tags-registry");
    app.show("tasks");
    settle();

    // настройки: все разделы в одной сетке, репозиторий не подключён и подключён
    check_settings(&app, &window);
    find(&app.content, "журнал в отладке", |l: &Label| l.text().contains("показано"));
    app.set_flag("section", "");
    app.show("tasks");
    settle();

    check_empty_board(&app, &api, &window);
    check_streamer(&app, &api, &system, &window, &home.join("launch.log"), &folder);

    // календарь: страница месяца, типы записей, «Сегодня»
    let day = chrono::Local::now().format("%Y-%m-%d").to_string();
    // запись ссылается на проект по номеру: берём любой зарегистрированный проект
    let project = system.call("projects", &json!({})).unwrap()["items"][0].clone();
    let project_name = project["name"].as_str().unwrap().to_owned();
    let planned = api.store.add_task(&notes_space, "Обсудить интеграцию API #созвон", None).unwrap();
    let fields = json!({"due": format!("{day}T12:00"), "kind": "call", "project": project_name});
    api.store.update_task(&notes_space, planned["id"].as_str().unwrap(), fields.as_object().unwrap()).unwrap();
    app.load(None);
    click(&app.window, "календарь");
    settle();
    find(&app.content, "запись дня в клетке", |l: &Label| l.text().contains("Обсудить интеграцию"));
    find(&app.content, "тип в карточке дня", |l: &Label| l.text().contains("Созвон"));
    // деньги по своим датам: срок долга виден на календаре рядом с делами
    api.store.add_debt("Срок сегодня", "10 ₽", "out", "", &day, &Value::Null).unwrap();
    app.load(None);
    click(&app.window, "календарь");
    settle();
    find(&app.content, "строка денег в клетке дня", |l: &Label| l.text() == "₽ 1");
    find(&app.content, "срок долга в панели дня", |l: &Label| l.text().starts_with("Вернуть: Срок сегодня"));
    screenshot(&window, "calendar-page");
    // выборки: готовый фильтр, сохранённая выборка
    api.store.save_view("Созвоны", "тип:созвон").unwrap();
    click(&app.window, "выборки");
    settle();
    find(&app.content, "дело в выборке на сегодня", |l: &Label| l.text().contains("Обсудить интеграцию"));
    click(&app.content, "Созвоны");
    settle();
    find(&app.content, "дело в сохранённой выборке", |l: &Label| l.text().contains("Обсудить интеграцию"));
    screenshot(&window, "views");
    click(&app.content, "Без срока");
    settle();
    assert!(!widgets(&app.content).into_iter().filter_map(|w| w.downcast::<Label>().ok()).any(|l| l.text().contains("Обсудить интеграцию")));
    // событие: запись, сделанная другим писателем, появляется на экране без действий в окне
    crate::watch_data(app.clone());
    settle();
    app.show("tasks");
    settle();
    // заголовок последней колонки: при частичной перерисовке этот виджет остаётся тем же
    let done_title = find(&app.content, "заголовок колонки «Выполнено»", |l: &Label| l.text() == "Выполнено");
    api.store.add_task(&notes_space, "Запись другого писателя", None).unwrap();
    find(&app.content, "внешняя запись на доске", |l: &Label| l.text().contains("Запись другого писателя"));
    let after = find(&app.content, "заголовок колонки «Выполнено» после события", |l: &Label| l.text() == "Выполнено");
    assert_eq!(done_title, after, "колонка без изменений не должна перестраиваться");
    click(&app.window, "календарь");
    settle();
    // мини-календарь: снимок для проверки глазами и аудит раскладки
    crate::extras::calendar(&app, 2026, 12, "2026-12-31".into());
    settle();
    screenshot(&window, "mini-calendar");
    app.close_modal();
    settle();
    // отмена правки только что созданной записи не оставляет заготовку
    click(&app.content, "Напоминание");
    settle();
    click(&app.window, "Создать");
    settle();
    find(&app.content, "правка заготовки", |l: &Label| l.text() == "Редактирование задачи");
    click(&app.content, "Отмена");
    wait_for("заготовка удалена", || api.store.tasks(&notes_space).unwrap().iter().all(|t| t["title"] != "Новая запись").then_some(()));
    click(&app.window, "календарь");
    settle();
    click(&app.content, "Напоминание");
    settle();
    // окно выбора места: напоминание по умолчанию живёт только в календаре
    find(&app.window, "выбор места новой записи", |l: &Label| l.text().starts_with("Новая запись"));
    click(&app.window, "Создать");
    settle();
    find(&app.content, "правка новой записи", |l: &Label| l.text() == "Редактирование задачи");
    let made = api.store.tasks(&notes_space).unwrap().into_iter().find(|t| t["title"] == "Новая запись").expect("запись создана");
    assert_eq!(made["kind"], "reminder");
    assert_eq!(made["column"], "calendar", "напоминание не привязано к доске");
    assert!(made.get("project").is_none(), "и к проекту");
    assert!(made["due"].as_str().unwrap().starts_with(&day));
    // напоминания: несколько сроков и отсрочка на час сохраняются в записи
    fill(&app.content, "60, 15, 0", "30, 0");
    click(&app.content, "на час");
    click(&app.content, "Сохранить");
    // ждём событий, а не времени: форма закрыта и запись сохранена, только после этого проверяем
    wait_for("форма закрыта", || app.flag("task-edit").is_empty().then_some(()));
    let saved = wait_for("запись сохранена", || {
        api.store.tasks(&notes_space).unwrap().into_iter().find(|t| t["id"] == made["id"]).filter(|t| t.get("reminders").is_some())
    });
    settle();
    assert_eq!(saved["reminders"], json!([30, 0]), "напоминания из формы сохранены");
    assert!(saved.get("snooze_until").is_some(), "отсрочка сохранена вместе с формой");
    click(&app.window, "сегодня");
    settle();
    find(&app.content, "дело на сегодня", |l: &Label| l.text().contains("Обсудить интеграцию"));
    screenshot(&window, "today-page");
    crate::extras::calendar_today(&app);
    settle();
    find(&app.window, "день в окне часов", |l: &Label| l.text().contains("Обсудить интеграцию"));
    screenshot(&window, "clock-calendar");
    app.close_modal();
    let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let sample = json!({"items": [
        {"n": 3, "app": "flameshot", "summary": "Flameshot Info", "body": "Снимок скопирован в буфер обмена.", "time": now},
        {"n": 2, "app": "flameshot", "summary": "Flameshot Info", "body": "Снимок скопирован в буфер обмена.", "time": now},
        {"n": 1, "app": "notify-send", "summary": "Резервная копия готова", "body": "Система · пример уведомления", "time": now}]});
    app.cache.borrow_mut().insert("tray".into(), sample);
    crate::extras::tray(&app);
    settle();
    screenshot(&window, "tray");
    app.close_modal();
    app.show("tasks");
    settle();
    api.store.update_task(&notes_space, planned["id"].as_str().unwrap(), json!({"done": true}).as_object().unwrap()).unwrap();
    app.load(None);
    settle();
    // настройки колонки: форма на странице, лимит сохраняется
    click(&app.content, "Колонки");
    settle();
    click(&app.content, "Настройки колонки");
    settle();
    find(&app.content, "форма колонки", |l: &Label| l.text() == "Настройки колонки");
    click(&app.content, "синий");
    screenshot(&window, "column-settings");
    fill(&app.content, "0", "3");
    click(&app.content, "Сохранить");
    settle();
    let saved = api.store.columns(&notes_space).unwrap();
    assert_eq!(saved[0]["limit"], 3, "лимит колонки сохранён");
    assert_eq!(saved[0]["color"], "#4385be", "цвет колонки сохранён");
    click(&app.content, "✓ закончить правку");
    settle();
    find(&app.content, "лимит в заголовке колонки", |l: &Label| l.text().ends_with("/3"));
    // свернуть и развернуть колонку: состояние хранится в колонке, задачи на месте
    click(&app.content, "◂");
    wait_for("колонка свёрнута", || (api.store.columns(&notes_space).unwrap()[0]["collapsed"] == true).then_some(()));
    settle();
    click(&app.content, "▸");
    wait_for("колонка развёрнута", || api.store.columns(&notes_space).unwrap()[0].get("collapsed").is_none().then_some(()));
    settle();

    // карточки задач: описание, проект, теги, срок и приоритет
    let space = app.space();
    let first = api.store.add_task(&space, "Проверить маршрутизацию событий #backend", None).unwrap();
    let fields =
        json!({"description": "Проверить повторную доставку и идемпотентность.", "project": project_name, "priority": "high", "due": "2026-12-30T12:00"});
    api.store.update_task(&space, first["id"].as_str().unwrap(), fields.as_object().unwrap()).unwrap();
    api.store.add_task(&space, "Настроить мониторинг очередей #infra", None).unwrap();
    app.load(None);
    click(&app.tabs, "Задачи");
    settle();
    screenshot(&window, "task-cards");

    // задачи: «＋» в колонке создаёт задачу и открывает её правку
    click(&app.tabs, "Задачи");
    settle();
    click(&app.content, "Добавить задачу в колонку");
    // форма правки стоит на странице под заголовком, а не в окне
    find(&app.content, "заголовок правки задачи", |l: &Label| l.text() == "Редактирование задачи");
    assert!(!app.modal_open());
    assert!(app.data.borrow()["tasks"].as_array().unwrap().iter().any(|t| t["title"] == "Новая задача"));
    screenshot(&window, "task-new");
    fill(&app.content, "Название задачи", "Задача после правки");
    choose(&app.content, &project_name);
    click(&app.content, "Сохранить");
    wait_for("сохранение задачи", || {
        app.data.borrow()["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["title"] == "Задача после правки" && t["project"] == project_name.as_str() && t["project_id"] == project["id"])
            .map(|_| ())
    });
    // форма закрыта и обновление страницы завершено, только потом идём дальше
    wait_for("форма правки закрыта", || app.flag("task-edit").is_empty().then_some(()));
    settle();
    assert!(!widgets(&app.content).into_iter().any(|w| w.has_css_class("compose")));

    // Параллельное редактирование не затирает чужую версию и оставляет черновик.
    let snapshot = api.store.tasks(&space).unwrap().into_iter().find(|t| t["title"] == "Задача после правки").unwrap();
    super::tasks::edit(&app, &snapshot);
    settle();
    fill(&app.content, "Название задачи", "Черновик");
    app.drafts.borrow_mut().clear();
    super::tasks::edit(&app, &snapshot);
    settle();
    assert_eq!(app.draft("te-title"), "Черновик");
    api.store.update_task(&space, snapshot["id"].as_str().unwrap(), json!({"title":"Другая версия"}).as_object().unwrap()).unwrap();
    click(&app.content, "Сохранить");
    settle();
    assert_eq!(app.draft("te-title"), "Черновик");
    assert!(api.store.tasks(&space).unwrap().iter().any(|t| t["title"] == "Другая версия"));
    click(&app.content, "Отмена");
    app.load(None);

    // часы и счета: клиент, записи, счёт и новая запись без счёта
    let client = system.call("client_add", &json!({"text": "Клиент Пример 2000 ₽"})).unwrap();
    for text in ["1.5 встреча", "3 вёрстка"] {
        system.call("hours_log", &json!({"client": client, "text": text})).unwrap();
    }
    system.call("invoice", &json!({"client": client})).unwrap();
    system.call("hours_log", &json!({"client": client, "text": "2 правки"})).unwrap();
    click(&app.tabs, "Часы и счета");
    settle();
    find(&app.content, "счёт клиента", |l: &Label| l.text() == "Счета");
    screenshot(&window, "work-tables");
    click(&app.tabs, "Проекты");
    settle();
    click(&app.content, &format!("Настройки {project_name}"));
    settle();
    click(&app.content, "Удалить");
    click(&app.content, "Подтвердить удаление?");
    wait_for("удаление проекта", || system.call("projects", &json!({})).ok().filter(|v| v["items"] == json!([])));
    assert!(folder.is_dir());
    assert!(api.store.tasks(&space).unwrap().iter().all(|t| t["project_id"] != project["id"]));
    window.close();
}
