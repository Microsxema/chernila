//! Правка кнопок запуска проектов: название, команда и «в терминале»; порядок, добавление и удаление.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GBox, CheckButton, Entry, Label};
use serde_json::{json, Value};

use super::common::run;
use crate::app::{button, column, label, row, text_of, App};

/// Строка списка: название, команда, в терминале ли.
type Line = (String, String, bool);

/// Пояснение к готовой программе: что это и в каком режиме запускается.
fn describe(title: &str) -> String {
    log::trace!("desk:pages/launchers::describe({})", [chernila_core::journal::arg("title", &title)].join(", "));
    let mode = |name: &str| match title.strip_prefix(name).map(str::trim) {
        Some("") => "новая сессия",
        Some("resume") => "выбрать сессию",
        Some("continue" | "resume --last") => "последняя сессия",
        _ => "терминал",
    };
    match title.to_lowercase().as_str() {
        t if t.starts_with("claude") => format!("Claude Code · {}", mode("claude")),
        t if t.starts_with("codex") => format!("Codex CLI · {}", mode("codex")),
        "терминал" => "Терминал в директории проекта".into(),
        "файлы" => "Файловый менеджер".into(),
        "webstorm" | "goland" | "rustrover" => "IDE · GUI".into(),
        _ => "Приложение".into(),
    }
}

/// Команда для показа справа: папка проекта — «.», пустая команда — оболочка.
fn shown_command(command: &str) -> String {
    log::trace!("desk:pages/launchers::shown_command({})", [chernila_core::journal::arg("command", &command)].join(", "));
    if command.trim().is_empty() {
        "$SHELL".into()
    } else {
        command.replace("{path}", ".")
    }
}

/// Готовые программы списком: флажок, значок, название с пояснением и команда; `count` показывает число выбранных.
pub(super) fn preset_picker(options: &[Value], selected: impl Fn(&Value) -> bool, change: impl Fn(&Value, bool) + 'static, count: &Label) -> GBox {
    log::trace!("desk:pages/launchers::preset_picker({})", [chernila_core::journal::arg("options", &options)].join(", "));
    let panel = column(8);
    panel.add_css_class("project-launcher-choices");
    let heading = row(6);
    let title = label("Программы запуска");
    title.add_css_class("line-title");
    title.set_hexpand(true);
    title.set_xalign(0.0);
    heading.append(&title);
    panel.append(&heading);

    let checks: Rc<RefCell<Vec<CheckButton>>> = Rc::default();
    let change = Rc::new(change);
    let show = {
        let (count, checks) = (count.clone(), checks.clone());
        Rc::new(move || count.set_text(&format!("Выбрано: {}", checks.borrow().iter().filter(|c| c.is_active()).count())))
    };
    let list = column(6);
    for option in options {
        let name = text_of(option, "title");
        let line = row(10);
        line.add_css_class("launcher-pick");
        let check = CheckButton::new();
        check.set_active(selected(option));
        let (change, option_copy, show) = (change.clone(), option.clone(), show.clone());
        check.connect_toggled(move |check| {
            change(&option_copy, check.is_active());
            show();
        });
        line.append(&check);
        line.append(&crate::icons::glyph(crate::icons::for_launcher(&name), 18));
        let text = column(2);
        let n = label(&name);
        n.set_xalign(0.0);
        n.set_wrap(false);
        let d = label(&describe(&name));
        d.add_css_class("muted");
        d.add_css_class("status-text");
        d.set_xalign(0.0);
        d.set_wrap(false);
        text.append(&n);
        text.append(&d);
        text.set_hexpand(true);
        line.append(&text);
        let command = label(&shown_command(&text_of(option, "command")));
        command.set_wrap(false);
        command.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        command.set_max_width_chars(22);
        command.add_css_class("muted");
        command.add_css_class("status-text");
        line.append(&command);
        // щелчок по строке переключает флажок
        let click = gtk4::GestureClick::new();
        let target = check.clone();
        click.connect_released(move |_, _, _, _| target.set_active(!target.is_active()));
        line.add_controller(click);
        list.append(&line);
        checks.borrow_mut().push(check);
    }
    panel.append(&list);
    for (text, active) in [("Снять все", false), ("Выбрать все", true)] {
        let select = button(text);
        select.add_css_class("tiny");
        let checks = checks.clone();
        select.connect_clicked(move |_| {
            for check in checks.borrow().iter() {
                check.set_active(active);
            }
        });
        heading.append(&select);
    }
    show();
    panel
}

/// Окно правки: список кнопок, добавление, возврат к стандартным и сохранение.
pub fn editor(app: &Rc<App>, path: &str, current: &Value, custom: bool, presets: &[Value]) -> GBox {
    log::trace!(
        "desk:pages/launchers::editor({})",
        [
            chernila_core::journal::arg("path", &path),
            chernila_core::journal::arg_json("current", current),
            chernila_core::journal::arg("custom", &custom),
            chernila_core::journal::arg("presets", &presets)
        ]
        .join(", ")
    );
    let lines: Vec<Line> = current.as_array().into_iter().flatten().map(launcher_line).collect();
    let state = Rc::new(RefCell::new(lines));
    let holder = column(8);
    holder.add_css_class("block");
    let entries = column(8);
    if !presets.is_empty() {
        let pick = button("Готовые программы…");
        pick.add_css_class("soft");
        pick.set_halign(Align::Start);
        let (app, path, state, entries, presets) = (app.clone(), path.to_owned(), state.clone(), entries.downgrade(), presets.to_vec());
        pick.connect_clicked(move |_| {
            let Some(entries) = entries.upgrade() else { return };
            let presets: Vec<_> = presets
                .iter()
                .filter(|option| {
                    let preset = launcher_line(option);
                    !state.borrow().iter().any(|line| line.0.trim() == preset.0 && *line != preset)
                })
                .cloned()
                .collect();
            if presets.is_empty() {
                app.toast("Названия готовых программ уже заняты вашими командами", false);
                return;
            }
            let (a, path, state) = (app.clone(), path.clone(), state.clone());
            app.modal(move |panel| {
                let draft = Rc::new(RefCell::new(state.borrow().clone()));
                let changed = draft.clone();
                let count = label("");
                count.add_css_class("muted");
                count.add_css_class("status-text");
                panel.append(&preset_picker(
                    &presets,
                    |option| draft.borrow().contains(&launcher_line(option)),
                    move |option, active| {
                        let entry = launcher_line(option);
                        let mut lines = changed.borrow_mut();
                        if active {
                            lines.push(entry);
                        } else {
                            lines.retain(|line| *line != entry);
                        }
                    },
                    &count,
                ));
                let buttons = row(8);
                count.set_hexpand(true);
                count.set_xalign(0.0);
                buttons.append(&count);
                let cancel = button("Отмена");
                let desk = a.clone();
                cancel.connect_clicked(move |_| desk.close_modal());
                buttons.append(&cancel);
                let apply = button("Применить");
                apply.add_css_class("main");
                apply.connect_clicked(move |_| {
                    state.replace(draft.borrow().clone());
                    fill(&a, &path, &state, &entries, custom);
                    a.close_modal();
                });
                buttons.append(&apply);
                panel.append(&buttons);
            });
        });
        holder.append(&pick);
    }
    fill(app, path, &state, &entries, custom);
    holder.append(&entries);
    holder
}

fn launcher_line(launcher: &Value) -> Line {
    log::trace!("desk:pages/launchers::launcher_line({})", [chernila_core::journal::arg_json("launcher", launcher)].join(", "));
    (text_of(launcher, "title"), text_of(launcher, "command"), launcher["terminal"].as_bool().unwrap_or(false))
}

/// Перерисовать список; набранное в полях хранится в `state`, поэтому не теряется.
fn fill(app: &Rc<App>, path: &str, state: &Rc<RefCell<Vec<Line>>>, holder: &GBox, custom: bool) {
    log::trace!("desk:pages/launchers::fill({})", [chernila_core::journal::arg("path", &path), chernila_core::journal::arg("custom", &custom)].join(", "));
    crate::app::clear(holder);
    let hint = label(
        "Команда запускается в папке проекта; {path} — путь к ней. Пример: code {path}. Пустая команда с отметкой «в терминале» просто открывает терминал.",
    );
    hint.add_css_class("muted");
    hint.set_wrap(true);
    hint.set_xalign(0.0);
    holder.append(&hint);
    let count = state.borrow().len();
    for i in 0..count {
        let (title, command, terminal) = state.borrow()[i].clone();
        let line = row(8);
        let name = Entry::builder().text(title.as_str()).placeholder_text("название").width_chars(16).build();
        let cmd = Entry::builder().text(command.as_str()).placeholder_text("команда, например: code {path}").hexpand(true).build();
        let term = CheckButton::with_label("в терминале");
        term.add_css_class("orange-check");
        term.set_active(terminal);
        let s = state.clone();
        name.connect_changed(move |e| s.borrow_mut()[i].0 = e.text().to_string());
        let s = state.clone();
        cmd.connect_changed(move |e| s.borrow_mut()[i].1 = e.text().to_string());
        let s = state.clone();
        term.connect_toggled(move |c| s.borrow_mut()[i].2 = c.is_active());
        line.append(&name);
        line.append(&cmd);
        line.append(&term);
        let order = row(0);
        order.add_css_class("linked");
        for (text, tip, to) in [("▲", "выше", i.checked_sub(1)), ("▼", "ниже", (i + 1 < count).then_some(i + 1))] {
            let b = button(text);
            b.add_css_class("soft");
            b.add_css_class("order");
            b.set_tooltip_text(Some(tip));
            b.set_sensitive(to.is_some());
            if let Some(to) = to {
                let (a, p, s, h) = (app.clone(), path.to_string(), state.clone(), holder.clone());
                b.connect_clicked(move |_| {
                    s.borrow_mut().swap(i, to);
                    fill(&a, &p, &s, &h, custom);
                });
            }
            order.append(&b);
        }
        line.append(&order);
        let del = button("×");
        del.add_css_class("cardbtn");
        del.set_tooltip_text(Some("убрать кнопку"));
        let (a, p, s, h) = (app.clone(), path.to_string(), state.clone(), holder.clone());
        del.connect_clicked(move |_| {
            s.borrow_mut().remove(i);
            fill(&a, &p, &s, &h, custom);
        });
        line.append(&del);
        holder.append(&line);
    }
    let bar = row(8);
    let add = button("+ кнопка");
    add.add_css_class("soft");
    let (a, p, s, h) = (app.clone(), path.to_string(), state.clone(), holder.clone());
    add.connect_clicked(move |_| {
        s.borrow_mut().push((String::new(), String::new(), false));
        fill(&a, &p, &s, &h, custom);
    });
    bar.append(&add);
    let reset = button("стандартные");
    reset.add_css_class("soft");
    reset.set_sensitive(custom);
    reset.set_tooltip_text(Some("вернуть стандартный набор"));
    let (a, p) = (app.clone(), path.to_string());
    reset.connect_clicked(move |_| {
        let key = format!("plaunch-{p}");
        run(&a, "project_launchers_reset", json!({"path": p}), Some("Кнопки возвращены"), move |app, done| {
            if done.is_some() {
                app.set_flag(&key, "");
            }
        })
    });
    bar.append(&reset);
    let space = label("");
    space.set_hexpand(true);
    bar.append(&space);
    let save = button("сохранить");
    save.add_css_class("main");
    let (a, s, p) = (app.clone(), state.clone(), path.to_string());
    save.connect_clicked(move |_| {
        let key = format!("plaunch-{p}");
        let items: Vec<Value> = s.borrow().iter().map(|(t, c, term)| json!({"title": t, "command": c, "terminal": term})).collect();
        run(&a, "project_launchers_save", json!({"path": p, "items": items}), Some("Кнопки сохранены"), move |app, done| {
            if done.is_some() {
                app.set_flag(&key, "");
            }
        });
    });
    bar.append(&save);
    holder.append(&bar);
}
