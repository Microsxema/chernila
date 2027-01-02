//! Проекты.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{pango::EllipsizeMode, Align, Widget};
use serde_json::{json, Value};

use super::common::{dialog_head, field, input, live, run, run_plain, sure, tag_line, tag_text};
use super::records::{command_button, menu_button, section_add, section_head, Grid};
use crate::app::{button, column, label, row, text_of, App};

const SELECTED_LAUNCHERS: &str = "project-selected-launchers";

/// Страница «Проекты».
pub fn page(app: &Rc<App>) -> Widget {
    live(app, "projects", "projects", 0, view)
}

/// Содержимое страницы: добавление папки («выбрать папку…»), список проектов этого пространства, открытие в IDE, терминале или файлах, теги, удаление; отмечает исчезнувшие папки.
fn view(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/projects::view({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    // проекты этого пространства; папка из общего списка без пространства привязывается повторным «добавить»
    let here = app.space();
    let items: Vec<_> = data["items"].as_array().into_iter().flatten().filter(|p| text_of(p, "space") == here).collect();

    let page = column(0);
    let defaults = data["launcher_options"].as_array().map(Vec::as_slice).unwrap_or_default();
    let extras = data["launcher_extra_options"].as_array().into_iter().flatten();
    let options: Vec<_> = defaults.iter().chain(extras).cloned().collect();
    let add: Rc<dyn Fn()> = {
        let app = app.clone();
        let options = options.clone();
        Rc::new(move || {
            let selected = app.drafts.borrow().get(SELECTED_LAUNCHERS).cloned();
            let launchers = if let Some(selected) = selected {
                let chosen: Vec<_> = options.iter().filter(|option| selected.lines().any(|title| option["title"] == title)).collect();
                if chosen.is_empty() {
                    app.fail("Выберите хотя бы одну программу запуска");
                    return;
                }
                json!(chosen)
            } else {
                Value::Null
            };
            let args = json!({"path": app.draft("path"), "name": app.draft("pname"), "tags": app.draft("project-tags"),
                "space": app.space(), "launchers": launchers});
            run(&app, "project_add", args, None, |app, done| {
                if done.is_some() {
                    clear_project_form(app);
                }
            });
        })
    };
    // форма открывается только кнопкой «＋»
    let open = app.flag("project-add") == "1";
    let rows: Rc<RefCell<Vec<(gtk4::Box, String)>>> = Rc::default();
    page.append(&head(app, items.len(), &rows));
    if open {
        page.append(&add_form(app, &options, defaults, add));
    } else if items.is_empty() {
        let none = label("Проектов пока нет.");
        none.add_css_class("muted");
        none.set_xalign(0.0);
        page.append(&none);
    }
    // карточки идут друг за другом, каждая во всю ширину
    let grid = Grid::new().surface();
    for (i, p) in items.iter().enumerate() {
        let path = text_of(p, "path");
        if app.flag("project-edit") == path {
            grid.append(&edit_form(app, p, &options, i, items.len()));
            continue;
        }
        let line = column(6);
        line.add_css_class("rec-row");
        let head = row(12);
        head.set_valign(Align::Center);
        let info = column(3);
        info.set_hexpand(true);
        info.set_valign(Align::Center);
        let top = row(8);
        let title = text_of(p, "name");
        let name = label(&title);
        // название, путь, ветка и теги в режиме стримера размыты; размер и положение текста не меняются
        crate::mask::veil(&name);
        name.add_css_class("project-name");
        name.set_wrap(false);
        name.set_ellipsize(EllipsizeMode::End);
        name.set_max_width_chars(36);
        crate::mask::tip(&name, &title);
        top.append(&name);
        // ветка git рядом с названием
        if let Some(branch) = p["branch"].as_str() {
            let chip = row(4);
            chip.set_valign(Align::Center);
            crate::mask::tip(&chip, &format!("Ветка {branch}"));
            chip.append(&crate::icons::glyph(crate::icons::BRANCH, 13));
            let text = label(branch);
            crate::mask::veil(&text);
            text.add_css_class("project-branch");
            text.set_wrap(false);
            text.set_ellipsize(EllipsizeMode::End);
            text.set_max_width_chars(28);
            chip.append(&text);
            top.append(&chip);
        }
        if let Some(t) = tag_line(app, &p["tags"]) {
            crate::mask::veil(&t);
            top.append(&t);
        }
        info.append(&top);
        let short = label(&text_of(p, "short"));
        crate::mask::veil(&short);
        short.add_css_class("muted");
        short.add_css_class("project-path");
        short.set_xalign(0.0);
        short.set_wrap(false);
        short.set_ellipsize(EllipsizeMode::Middle);
        short.set_width_chars(12);
        crate::mask::tip(&short, &path);
        info.append(&short);
        head.append(&info);
        if p["exists"].as_bool().unwrap_or(false) {
            let acts = row(2);
            for name in p["apps"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                let launch = command_button(crate::icons::for_launcher(name), name);
                let (a, path, what) = (app.clone(), path.clone(), name.to_owned());
                launch.connect_clicked(move |_| run_plain(&a, "project_open", json!({"path": path, "what": what}), None));
                acts.append(&launch);
            }
            if acts.first_child().is_some() {
                let scroll = gtk4::ScrolledWindow::builder().child(&acts).vscrollbar_policy(gtk4::PolicyType::Never).propagate_natural_width(true).build();
                scroll.set_valign(Align::Center);
                // на узком окне (до 1100 px) программы идут под путём, а не справа
                if app.flag("layout") == "wide" || app.flag("layout").is_empty() {
                    head.append(&scroll);
                } else {
                    scroll.set_halign(Align::Start);
                    scroll.set_margin_top(6);
                    info.append(&scroll);
                }
            }
        } else {
            let missing = label("Папка недоступна");
            missing.add_css_class("late-text");
            head.append(&missing);
        }
        let (a, project) = (app.clone(), (*p).clone());
        head.append(&menu_button(&format!("Настройки {title}"), move || open_edit(&a, &project)));
        line.append(&head);
        if app.flag(&format!("plaunch-{path}")) == "1" {
            line.append(&super::launchers::editor(app, &path, &p["launchers"], p["custom"].as_bool().unwrap_or(false), &options));
        }
        let tags = p["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
        rows.borrow_mut().push((line.clone(), format!("{} {tags} {path} {}", text_of(p, "name"), text_of(p, "branch")).to_lowercase()));
        grid.append(&line);
    }
    page.append(&grid);
    apply_search(&rows, &app.draft("project-search"));
    page.upcast()
}

/// Скрыть проекты, в названии, тегах или пути которых нет запроса.
fn apply_search(rows: &Rc<RefCell<Vec<(gtk4::Box, String)>>>, query: &str) {
    log::debug!("desk:pages/projects::apply_search({})", [chernila_core::journal::arg("query", &query)].join(", "));
    let query = query.trim().to_lowercase();
    for (line, haystack) in rows.borrow().iter() {
        line.set_visible(haystack.contains(&query));
    }
}

/// Шапка страницы: название с числом проектов, поиск и «Добавить проект».
fn head(app: &Rc<App>, count: usize, rows: &Rc<RefCell<Vec<(gtk4::Box, String)>>>) -> gtk4::Box {
    log::trace!("desk:pages/projects::head({})", [chernila_core::journal::arg("count", &count)].join(", "));
    let head = section_head("Проекты", count);
    let a = app.clone();
    let add = section_add("Добавить проект", move || {
        a.set_flag("project-add", if a.flag("project-add") == "1" { "0" } else { "1" });
        a.redraw_page();
    });
    head.append(&add);

    let search_box = row(8);
    search_box.add_css_class("search-box");
    search_box.set_hexpand(true);
    search_box.set_halign(Align::End);
    search_box.set_valign(Align::Center);
    search_box.append(&crate::icons::glyph(crate::icons::SEARCH, 15));
    let search = input(app, "project-search", "Проект или ветка", None);
    search.set_has_frame(false);
    search.add_css_class("passive-input");
    search.set_hexpand(false);
    search.set_width_chars(18);
    search.set_max_width_chars(18);
    search.set_valign(Align::Center);
    let rows = rows.clone();
    search.connect_changed(move |e| apply_search(&rows, &e.text()));
    search_box.append(&search);
    // набранное в поиске может быть названием проекта
    crate::mask::veil(&search_box);
    head.append(&search_box);

    head
}

/// Форма добавления проекта: директория, название, теги, программы запуска.
fn add_form(app: &Rc<App>, options: &[Value], defaults: &[Value], add: Rc<dyn Fn()>) -> gtk4::Box {
    log::debug!(
        "desk:pages/projects::add_form({})",
        [chernila_core::journal::arg("options", &options), chernila_core::journal::arg("defaults", &defaults)].join(", ")
    );
    let card = column(12);
    card.add_css_class("line");
    card.add_css_class("compose");
    // поля формы содержат настоящие названия и пути: в режиме стримера форма размыта
    crate::mask::veil(&card);
    let a = app.clone();
    card.append(&dialog_head("Добавление проекта", move || {
        clear_project_form(&a);
        a.redraw_page();
    }));
    let path_row = row(8);
    let path_input = input(app, "path", "~/Projects/my-project", Some(add.clone()));
    path_input.set_width_chars(18);
    path_row.append(&path_input);
    let choose = button("Выбрать…");
    choose.set_tooltip_text(Some("Выбрать папку проекта"));
    choose.add_css_class("outline");
    let a = app.clone();
    choose.connect_clicked(move |_| {
        super::common::pick_folder(&a, "Папка проекта", |a, path| {
            a.drafts.borrow_mut().insert("path".into(), path);
            a.redraw_page();
        });
    });
    path_row.append(&choose);
    let fields = row(12);
    let path_field = field("Директория проекта", &path_row);
    path_field.set_hexpand(true);
    let name_input = input(app, "pname", "Имя директории", Some(add.clone()));
    name_input.set_width_chars(22);
    let name_field = field("Название", &name_input);
    name_field.set_hexpand(false);
    fields.append(&path_field);
    fields.append(&name_field);
    card.append(&fields);
    let tags = input(app, "project-tags", "backend, rust, work", Some(add.clone()));
    card.append(&field("Теги", &tags));
    let count = label("");
    count.add_css_class("muted");
    count.add_css_class("status-text");
    count.set_hexpand(true);
    count.set_xalign(0.0);
    if !options.is_empty() {
        let default_titles = defaults.iter().filter_map(|option| option["title"].as_str()).collect::<Vec<_>>().join("\n");
        card.append(&launcher_choices(app, options, SELECTED_LAUNCHERS, default_titles, &count));
    }
    let buttons = row(8);
    buttons.append(&count);
    let cancel = button("Отмена");
    cancel.add_css_class("outline");
    let a = app.clone();
    cancel.connect_clicked(move |_| {
        clear_project_form(&a);
        a.redraw_page();
    });
    buttons.append(&cancel);
    let ok = button("Добавить проект");
    ok.add_css_class("main");
    ok.connect_clicked(move |_| add());
    buttons.append(&ok);
    card.append(&buttons);
    card
}

fn clear_project_form(app: &App) {
    app.clear_drafts(&["path", "pname", "project-tags", SELECTED_LAUNCHERS]);
    app.set_flag("project-add", "0");
}

const EDIT_DRAFTS: [&str; 4] = ["pe-path", "pe-name", "pe-tags", EDIT_LAUNCHERS];
const EDIT_LAUNCHERS: &str = "pe-launchers";

/// Закрыть форму настроек проекта и забыть набранное.
fn close_edit(app: &App) {
    app.clear_drafts(&EDIT_DRAFTS);
    app.set_flag("project-edit", "");
}

/// «⋯»: открыть форму настроек проекта (повторное нажатие закрывает).
fn open_edit(app: &Rc<App>, project: &Value) {
    log::debug!("desk:pages/projects::open_edit({})", [chernila_core::journal::arg_json("project", project)].join(", "));
    let path = text_of(project, "path");
    if app.flag("project-edit") == path {
        close_edit(app);
    } else {
        app.clear_drafts(&EDIT_DRAFTS);
        let mut drafts = app.drafts.borrow_mut();
        drafts.insert("pe-path".into(), text_of(project, "short"));
        drafts.insert("pe-name".into(), text_of(project, "name"));
        drafts.insert("pe-tags".into(), tag_text(&project["tags"]));
        drop(drafts);
        app.set_flag("project-edit", &path);
    }
    app.redraw_page();
}

/// Форма настроек проекта на месте строки: папка, название, теги, программы запуска, удаление и порядок.
fn edit_form(app: &Rc<App>, project: &Value, options: &[Value], index: usize, count: usize) -> gtk4::Box {
    log::debug!(
        "desk:pages/projects::edit_form({})",
        [
            chernila_core::journal::arg_json("project", project),
            chernila_core::journal::arg("options", &options),
            chernila_core::journal::arg("index", &index),
            chernila_core::journal::arg("count", &count)
        ]
        .join(", ")
    );
    let path = text_of(project, "path");
    let card = column(12);
    card.add_css_class("line");
    card.add_css_class("compose");
    // поля формы содержат настоящие названия и пути: в режиме стримера форма размыта
    crate::mask::veil(&card);
    let a = app.clone();
    card.append(&dialog_head(&format!("Настройки · {}", text_of(project, "name")), move || {
        close_edit(&a);
        a.redraw_page();
    }));

    let save: Rc<dyn Fn()> = {
        let (a, path, options) = (app.clone(), path.clone(), options.to_vec());
        Rc::new(move || {
            let mut args = json!({"path": path, "new_path": a.draft("pe-path"), "name": a.draft("pe-name"), "tags": a.draft("pe-tags")});
            if let Some(selected) = a.drafts.borrow().get(EDIT_LAUNCHERS).cloned() {
                let chosen: Vec<_> = options.iter().filter(|option| selected.lines().any(|title| option["title"] == title)).collect();
                if chosen.is_empty() {
                    a.fail("Выберите хотя бы одну программу запуска");
                    return;
                }
                args["launchers"] = json!(chosen);
            }
            run(&a, "project_edit", args, None, |app, done| {
                if done.is_some() {
                    close_edit(app);
                }
            });
        })
    };

    let path_row = row(8);
    let path_input = input(app, "pe-path", "~/Projects/my-project", Some(save.clone()));
    path_input.set_width_chars(18);
    path_row.append(&path_input);
    let choose = button("Выбрать…");
    choose.set_tooltip_text(Some("Выбрать папку проекта"));
    choose.add_css_class("outline");
    let a = app.clone();
    choose.connect_clicked(move |_| {
        super::common::pick_folder(&a, "Папка проекта", |a, path| {
            a.drafts.borrow_mut().insert("pe-path".into(), path);
            a.redraw_page();
        });
    });
    path_row.append(&choose);
    let fields = row(12);
    let path_field = field("Директория проекта", &path_row);
    path_field.set_hexpand(true);
    let name_input = input(app, "pe-name", "Имя директории", Some(save.clone()));
    name_input.set_width_chars(22);
    let name_field = field("Название", &name_input);
    name_field.set_hexpand(false);
    fields.append(&path_field);
    fields.append(&name_field);
    card.append(&fields);
    card.append(&field("Теги", &input(app, "pe-tags", "backend, rust, work", Some(save.clone()))));

    let count_label = label("");
    count_label.add_css_class("muted");
    count_label.add_css_class("status-text");
    count_label.set_hexpand(true);
    count_label.set_xalign(0.0);
    if !options.is_empty() {
        let current = project["apps"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join("\n");
        card.append(&launcher_choices(app, options, EDIT_LAUNCHERS, current, &count_label));
    }

    let buttons = row(8);
    let (a, pth, project_id) = (app.clone(), path.clone(), text_of(project, "id"));
    let delete = sure("Удалить", "Подтвердить удаление?", move || {
        let path = pth.clone();
        run(&a, "project_remove", json!({"project_id": project_id}), None, move |app, result| {
            if result.is_some() && app.flag("project-edit") == path {
                close_edit(app);
            }
        });
    });
    delete.add_css_class("debt-delete");
    buttons.append(&delete);
    for (text, dir, enabled) in [("Выше", "up", index > 0), ("Ниже", "down", index + 1 < count)] {
        let b = button(text);
        b.add_css_class("tiny");
        b.set_sensitive(enabled);
        let (a, pth) = (app.clone(), path.clone());
        b.connect_clicked(move |_| run_plain(&a, "project_move", json!({"path": pth, "dir": dir}), None));
        buttons.append(&b);
    }
    let custom = button("Свои команды…");
    custom.add_css_class("tiny");
    let (a, key) = (app.clone(), format!("plaunch-{path}"));
    custom.connect_clicked(move |_| {
        a.set_flag(&key, if a.flag(&key) == "1" { "" } else { "1" });
        a.redraw_page();
    });
    buttons.append(&custom);
    buttons.append(&count_label);
    let cancel = button("Отмена");
    cancel.add_css_class("outline");
    let a = app.clone();
    cancel.connect_clicked(move |_| {
        close_edit(&a);
        a.redraw_page();
    });
    buttons.append(&cancel);
    let ok = button("Сохранить");
    ok.add_css_class("main");
    ok.connect_clicked(move |_| save());
    buttons.append(&ok);
    card.append(&buttons);
    if app.flag(&format!("plaunch-{path}")) == "1" {
        card.append(&super::launchers::editor(app, &path, &project["launchers"], project["custom"].as_bool().unwrap_or(false), options));
    }
    card
}

fn launcher_choices(app: &Rc<App>, options: &[Value], key: &'static str, default_titles: String, count: &gtk4::Label) -> gtk4::Box {
    log::trace!(
        "desk:pages/projects::launcher_choices({})",
        [
            chernila_core::journal::arg("options", &options),
            chernila_core::journal::arg("key", &key),
            chernila_core::journal::arg("default_titles", &default_titles)
        ]
        .join(", ")
    );
    let selected = app.drafts.borrow().get(key).cloned().unwrap_or_else(|| default_titles.clone());
    let a = app.clone();
    super::launchers::preset_picker(
        options,
        |option| selected.lines().any(|title| option["title"] == title),
        move |option, active| {
            let title = text_of(option, "title");
            let mut drafts = a.drafts.borrow_mut();
            let draft = drafts.entry(key.into()).or_insert_with(|| default_titles.clone());
            let mut selected: Vec<_> = draft.lines().filter(|name| *name != title).collect();
            if active {
                selected.push(&title);
            }
            *draft = selected.join("\n");
        },
        count,
    )
}
