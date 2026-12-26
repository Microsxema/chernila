//! Проекты.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gio, Align, DropDown, StringList, Widget};
use serde_json::{json, Value};

use super::common::{input, live, parse_tags, run, run_plain, sure, tag_line, tag_text};
use crate::app::{button, column, label, row, text_of, App};

/// Кнопки открытия проекта: ключ приложения и подпись.
const APPS: [(&str, &str); 8] = [
    ("webstorm", "WebStorm"),
    ("goland", "GoLand"),
    ("claude", "claude"),
    ("claude-resume", "claude resume"),
    ("codex", "codex"),
    ("codex-resume", "codex resume"),
    ("terminal", "терминал"),
    ("files", "файлы"),
];

/// Страница «Проекты».
pub fn page(app: &Rc<App>) -> Widget {
    live(app, "projects", "projects", 0, view)
}

/// Содержимое страницы: добавление папки («выбрать папку…»), список проектов (все или только этого пространства), открытие в IDE, терминале или файлах, теги, удаление; отмечает исчезнувшие папки.
fn view(app: &Rc<App>, data: &Value) -> Widget {
    let data_now = app.data.borrow().clone();
    let spaces = data_now["spaces"].as_array().cloned().unwrap_or_default();
    // по умолчанию показываются проекты этого пространства; общий список — по кнопке «все проекты»
    let only = app.flag("projects-all") != "1";
    let items: Vec<Value> =
        data["items"].as_array().cloned().unwrap_or_default().into_iter().filter(|p| !only || text_of(p, "space") == text_of(&data_now, "space")).collect();

    let page = column(10);
    let block = column(8);
    block.add_css_class("block");
    let add: Rc<dyn Fn()> = {
        let app = app.clone();
        Rc::new(move || {
            let args = json!({"path": app.draft("path"), "name": app.draft("pname"), "space": app.space()});
            run(&app, "project_add", args, None, |app, done| {
                if done.is_some() {
                    app.clear_drafts(&["path", "pname"]);
                }
            });
        })
    };
    let form = row(8);
    form.append(&input(app, "path", "папка: ~/work/project", Some(add.clone())));
    form.append(&input(app, "pname", "название #клиент", Some(add.clone())));
    let choose = button("выбрать папку…");
    choose.add_css_class("soft");
    let a = app.clone();
    choose.connect_clicked(move |_| {
        let a = a.clone();
        a.lower(); // окно выбора не должно оказаться под столом
        let dialog = gtk4::FileDialog::new();
        dialog.set_title("Папка проекта");
        let win = a.window.clone();
        dialog.select_folder(Some(&win), None::<&gio::Cancellable>, move |done| {
            if let Ok(folder) = done {
                if let Some(p) = folder.path() {
                    a.drafts.borrow_mut().insert("path".into(), p.to_string_lossy().into_owned());
                    a.redraw_page();
                }
            }
        });
    });
    form.append(&choose);
    let ok = button("добавить");
    ok.add_css_class("main");
    let a = add.clone();
    ok.connect_clicked(move |_| a());
    form.append(&ok);
    block.append(&form);
    let scope = row(8);
    for (text, value) in [("этого пространства", true), ("все проекты", false)] {
        let b = button(text);
        b.add_css_class(if only == value { "main" } else { "soft" });
        let a = app.clone();
        b.connect_clicked(move |_| {
            a.set_flag("projects-all", if value { "" } else { "1" });
            a.redraw_page();
        });
        scope.append(&b);
    }
    block.append(&scope);
    page.append(&block);
    let count = label(&format!("ПРОЕКТОВ: {}", items.len()));
    count.add_css_class("head4");
    page.append(&count);

    let apps: Vec<String> = data["apps"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
    let grid = gtk4::FlowBox::new();
    grid.set_selection_mode(gtk4::SelectionMode::None);
    grid.set_max_children_per_line(2);
    grid.set_homogeneous(true);
    grid.set_column_spacing(16);
    grid.set_row_spacing(16);
    for p in &items {
        let path = text_of(p, "path");
        let line = column(6);
        line.add_css_class("line");
        let head = row(8);
        let name = label(&text_of(p, "name"));
        name.add_css_class("line-title");
        head.append(&name);
        if let Some(t) = tag_line(app, &p["tags"]) {
            head.append(&t);
        }
        let short = label(&text_of(p, "short"));
        short.add_css_class("muted");
        short.set_hexpand(true);
        head.append(&short);
        // в общем списке проект из другого пространства (или без него) привязывается к текущему одним нажатием
        let here = text_of(&data_now, "space");
        if !only && !here.is_empty() && text_of(p, "space") != here {
            let take = button("в это пространство");
            take.add_css_class("soft");
            let (a, pth, id) = (app.clone(), path.clone(), here.clone());
            take.connect_clicked(move |_| run_plain(&a, "project_space", json!({"path": pth, "space": id}), None));
            head.append(&take);
        }
        let mut names = vec!["без пространства".to_string()];
        names.extend(spaces.iter().map(|s| text_of(s, "name")));
        let list = StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let where_ = DropDown::new(Some(list), gtk4::Expression::NONE);
        let current = spaces.iter().position(|s| text_of(s, "id") == text_of(p, "space")).map(|i| i + 1).unwrap_or(0);
        where_.set_selected(current as u32);
        let (a, sp, pth) = (app.clone(), spaces.clone(), path.clone());
        where_.connect_selected_notify(move |d| {
            let i = d.selected() as usize;
            let id = if i == 0 { String::new() } else { text_of(&sp[i - 1], "id") };
            run_plain(&a, "project_space", json!({"path": pth, "space": id}), None);
        });
        head.append(&where_);
        let editing = app.flag(&format!("ptag-{path}")) == "1";
        let tags_button = button("теги");
        tags_button.add_css_class(if editing { "on" } else { "soft" });
        let (a, pth, tags) = (app.clone(), path.clone(), p["tags"].clone());
        tags_button.connect_clicked(move |_| {
            let key = format!("ptag-{pth}");
            if a.flag(&key) == "1" {
                a.set_flag(&key, "");
                a.clear_drafts(&[format!("pt{pth}").as_str()]);
            } else {
                a.set_flag(&key, "1");
                a.drafts.borrow_mut().insert(format!("pt{pth}"), tag_text(&tags));
            }
            a.redraw_page();
        });
        head.append(&tags_button);
        let (a, pth) = (app.clone(), path.clone());
        head.append(&sure("×", "убрать?", move || run_plain(&a, "project_remove", json!({"path": pth}), None)));
        line.append(&head);
        if editing {
            let save: Rc<dyn Fn()> = {
                let (a, pth) = (app.clone(), path.clone());
                Rc::new(move || {
                    let pth = pth.clone();
                    run(&a, "project_tags", json!({"path": pth, "tags": a.draft(&format!("pt{pth}"))}), None, move |app, done| {
                        if done.is_some() {
                            app.set_flag(&format!("ptag-{pth}"), "");
                            app.clear_drafts(&[format!("pt{pth}").as_str()]);
                        }
                    });
                })
            };
            let f = row(8);
            f.append(&input(app, &format!("pt{path}"), "теги: #проект #клиент", Some(save.clone())));
            let ok = button("сохранить");
            ok.add_css_class("main");
            ok.connect_clicked(move |_| save());
            f.append(&ok);
            line.append(&f);
        }
        if p["exists"].as_bool().unwrap_or(false) {
            let acts = row(6);
            for a_name in &apps {
                let title = APPS.iter().find(|(k, _)| k == a_name).map(|(_, n)| *n).unwrap_or(a_name.as_str());
                let b = button(title);
                if a_name == "webstorm" {
                    b.add_css_class("main");
                }
                let (a, pth, what) = (app.clone(), path.clone(), a_name.clone());
                b.connect_clicked(move |_| run_plain(&a, "project_open", json!({"path": pth, "what": what}), None));
                acts.append(&b);
            }
            let scroll = gtk4::ScrolledWindow::builder().child(&acts).vscrollbar_policy(gtk4::PolicyType::Never).build();
            line.append(&scroll);
        } else {
            let l = label("папки больше нет");
            l.add_css_class("late-text");
            line.append(&l);
        }
        grid.insert(&line, -1);
    }
    page.append(&grid);
    if items.is_empty() {
        let others = data["items"].as_array().is_some_and(|a| !a.is_empty());
        let l = label(if only && others {
            "В этом пространстве проектов нет. Укажите папку сверху или нажмите «все проекты» и привяжите нужные к этому пространству."
        } else {
            "Проектов нет: укажите папку сверху или выберите её."
        });
        l.add_css_class("muted");
        page.append(&l);
    }
    let _ = (parse_tags, Align::Start);
    page.upcast()
}
