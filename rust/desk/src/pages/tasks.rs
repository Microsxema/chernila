//! Доска задач и окно правки задачи.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, glib, Align, DragSource, DropTarget, Entry, ScrolledWindow, StringList, Widget};
use serde_json::{json, Value};

use super::common::{dialog_head, field, form_grid, input, sure};
use crate::app::{button, column, label, row, text_of, App};
use crate::shell::due_text;

/// Ключ состояния: куда вернуть фокус после перерисовки доски в режиме правки.
const FOCUS: &str = "col-focus";

/// Сохранить название колонки из поля; второй аргумент — куда вернуть фокус.
type Rename = dyn Fn(&Entry, &str);

/// Элементы заголовка колонки, которым после перерисовки можно вернуть фокус.
struct Head {
    row: gtk4::Box,
    name: Entry,
    left: gtk4::Button,
    right: gtk4::Button,
}

/// Добавить колонку с заданным названием (верхняя строка в режиме правки); `true`, если колонка добавлена.
pub fn add_column(app: &Rc<App>, name: &str, entry: &gtk4::Entry) {
    log::debug!("desk:pages/tasks::add_column({})", [chernila_core::journal::arg("name", &name)].join(", "));
    let mut columns = app.data.borrow()["columns"].as_array().cloned().unwrap_or_default();
    columns.push(json!({"name": name}));
    let expected = app.data.borrow()["columns"].clone();
    let clear = entry.clone();
    app.act_then("set_columns", app.in_space(json!({"columns": columns,"expected":expected})), move |_, _| clear.set_text(""));
}

/// Страница «Задачи»: кнопки режима правки колонок в строке записи и сама доска.
pub fn page(app: &Rc<App>) -> Widget {
    let page = column(0);
    crate::pages::overview::drop_tools(app);
    let editing = app.editing_columns.get();
    let count = app.data.borrow()["tasks"].as_array().map_or(0, Vec::len);

    // строка записи: поле и «Добавить»; в режиме правки колонок поле создаёт колонку
    let entry =
        super::common::input(app, "task-quick", if editing { "Новая колонка: название и Enter" } else { "Новая задача  ·  завтра 18:00  #проект" }, None);
    entry.set_hexpand(true);
    // «Добавить колонку» в пустом состоянии переводит страницу в правку с фокусом в поле названия
    if editing && app.flag("focus-quick") == "1" {
        app.set_flag("focus-quick", "");
        let e = entry.clone();
        glib::idle_add_local_once(move || {
            e.grab_focus();
        });
    }
    let a = app.clone();
    entry.connect_activate(move |e| crate::shell::quick_add(&a, e));

    // заголовок: название, счётчик, «＋» и режим колонок справа
    let head = super::records::section_head("Задачи", count);
    app.board_view.borrow_mut().count = head.last_child().and_then(|w| w.downcast::<gtk4::Label>().ok());
    let target = entry.clone();
    head.append(&super::records::section_add("Добавить задачу", move || {
        target.grab_focus();
    }));
    let spacer = column(0);
    spacer.set_hexpand(true);
    head.append(&spacer);
    let toggle = if editing { button("✓ закончить правку") } else { crate::icons::icon_button(crate::icons::SLIDERS, "Колонки") };
    toggle.add_css_class(if editing { "main" } else { "outline" });
    let a = app.clone();
    toggle.connect_clicked(move |_| {
        a.editing_columns.set(!a.editing_columns.get());
        if !a.editing_columns.get() {
            close_column(&a);
        }
        a.render();
    });
    head.append(&toggle);
    page.append(&head);

    // правка задачи стоит сразу под заголовком, доска остаётся ниже
    let open_task = app.flag("task-edit");
    if !open_task.is_empty() {
        let found = app.data.borrow()["tasks"].as_array().and_then(|all| all.iter().find(|t| text_of(t, "id") == open_task).cloned());
        match found {
            Some(task) => page.append(&edit_form(app, &task)),
            None => app.set_flag("task-edit", ""),
        }
    }

    let open_col = app.flag("col-edit");
    if !open_col.is_empty() {
        let found = app.data.borrow()["columns"].as_array().and_then(|all| all.iter().find(|c| text_of(c, "id") == open_col).cloned());
        match found {
            Some(c) => page.append(&column_form(app, &c)),
            None => app.set_flag("col-edit", ""),
        }
    }

    // от заголовка до строки записи 12 px: их даёт отступ самого заголовка
    let quick = row(8);
    quick.set_margin_bottom(12);
    quick.append(&entry);
    let add = crate::icons::icon_button(crate::icons::ADD, "Добавить");
    add.add_css_class("outline");
    let (a, e) = (app.clone(), entry.clone());
    add.connect_clicked(move |_| crate::shell::quick_add(&a, &e));
    quick.append(&add);
    page.append(&quick);

    if editing {
        let hint = label("Правка колонок: название меняется в поле, стрелки переставляют колонки, «×» убирает колонку (задачи не удаляются)");
        hint.add_css_class("muted");
        hint.set_xalign(0.0);
        hint.set_margin_bottom(12);
        page.append(&hint);
        if app.data.borrow()["columns"].as_array().is_none_or(Vec::is_empty) {
            page.append(&template_row(app));
        }
    }
    page.append(&board(app));
    page.upcast()
}

/// Колонки для показа: задачи вне колонок (пустая колонка у новых пространств) собираются в колонке «Без колонки» слева.
fn visible(columns: &[Value], tasks: &[Value]) -> Vec<Value> {
    let mut shown = Vec::new();
    if tasks.iter().any(|t| text_of(t, "column").is_empty()) {
        shown.push(json!({"id": "", "name": "Без колонки"}));
    }
    shown.extend(columns.iter().cloned());
    shown
}

/// Шаблон колонок по выбору: сами по себе колонки не появляются. Показывается в режиме правки колонок, пока колонок нет.
fn template_row(app: &Rc<App>) -> gtk4::Box {
    let block = column(6);
    block.set_margin_bottom(12);
    let caption = label("Шаблоны доски");
    caption.add_css_class("muted");
    block.append(&caption);
    let use_it = button("К выполнению → В работе → Выполнено");
    use_it.add_css_class("outline");
    use_it.set_halign(Align::Start);
    let a = app.clone();
    use_it.connect_clicked(move |_| {
        let columns = ["к выполнению", "в работе", "выполнено"].map(|name| json!({"name": name}));
        a.act("set_columns", a.in_space(json!({"columns": columns, "expected": []})));
    });
    block.append(&use_it);
    block
}

/// Из виджета переходим к настройке доски на вкладке «Задачи».
fn no_columns(app: &Rc<App>) -> gtk4::Box {
    let (icon, label) = if app.page_name() == "overview" {
        (crate::icons::SLIDERS, "Настроить доску")
    } else {
        (crate::icons::ADD, "Добавить колонку")
    };
    let a = app.clone();
    super::common::empty_state(
        "Доска пока не настроена",
        Some(super::common::EmptyAction {
            icon: Some(icon),
            label: label.into(),
            on_click: Box::new(move || {
                a.editing_columns.set(true);
                a.set_flag("focus-quick", "1");
                a.show("tasks");
            }),
        }),
    )
}

/// Ширина колонки: обычная гибкая (не уже 230 px, на узком окне доска прокручивается), своя или узкая полоска у свёрнутой.
fn size_column(col: &gtk4::Box, c: &Value, edit: bool) {
    let collapsed = c["collapsed"] == true && !edit;
    let width = c["width"].as_i64().filter(|w| *w > 0);
    col.set_size_request(if collapsed { 76 } else { width.unwrap_or(230) as i32 }, -1);
    col.set_hexpand(!collapsed && width.is_none());
}

/// Доска задач с колонками; в режиме правки колонки можно переименовывать, двигать, добавлять и удалять. Используется и на странице, и в карточке на обзоре.
pub(super) fn board(app: &Rc<App>) -> Widget {
    let edit = app.editing_columns.get();
    let data = app.data.borrow().clone();
    let columns = data["columns"].as_array().cloned().unwrap_or_default();
    let tasks = data["tasks"].as_array().cloned().unwrap_or_default();
    let shown = if edit { columns.clone() } else { visible(&columns, &tasks) };
    let boardbox = row(12);
    boardbox.set_vexpand(true);
    // второй аргумент: куда вернуть фокус после перерисовки доски («id:←», «id:→», «id:name» или «none»)
    let save = {
        let app = app.clone();
        let expected = columns.clone();
        move |next: Vec<Value>, focus: &str| {
            // выход из поля («none») не должен затирать место, которое уже выбрано нажатием стрелки или Enter
            if focus != "none" || app.flag(FOCUS).is_empty() {
                app.set_flag(FOCUS, focus);
            }
            app.act("set_columns", app.in_space(json!({"columns": next,"expected":expected})));
        }
    };
    app.board_view.borrow_mut().cols.clear();
    let mut heads = Vec::new();
    for (i, c) in shown.iter().enumerate() {
        let id = text_of(c, "id");
        let loose = id.is_empty();
        let mine = column_tasks(c, &tasks);
        let col = column(0);
        col.add_css_class("column");
        size_column(&col, c, edit);
        if edit {
            col.add_css_class("editing");
            let head = column_head(c, i, (columns.len(), mine.len()), &columns, save.clone());
            // настройки колонки доступны только в режиме правки
            let setup = gtk4::Button::new();
            setup.set_child(Some(&crate::icons::glyph(crate::icons::SLIDERS, 14)));
            setup.set_tooltip_text(Some("Настройки колонки"));
            setup.add_css_class("cardbtn");
            let (a, current) = (app.clone(), c.clone());
            setup.connect_clicked(move |_| {
                open_column(&a, &current);
            });
            head.row.append(&setup);
            col.append(&head.row);
            append_cards(app, &col, &mine);
            heads.push((id.clone(), head));
        } else {
            fill_column(app, &col, c, i, &mine);
            app.board_view.borrow_mut().cols.push((id.clone(), col.clone(), column_signature(i, c, &mine)));
        }
        let drop = DropTarget::new(String::static_type(), gdk::DragAction::MOVE);
        let target = col.clone();
        drop.connect_enter(move |_, _, _| {
            target.add_css_class("over");
            gdk::DragAction::MOVE
        });
        let target = col.clone();
        drop.connect_leave(move |_| target.remove_css_class("over"));
        let (a, target, id) = (app.clone(), col.clone(), id.clone());
        drop.connect_drop(move |_, value, _, _| {
            target.remove_css_class("over");
            let Ok(task) = value.get::<String>() else { return false };
            let (a, id) = (a.clone(), id.clone());
            // перестраивать доску посреди собственного сигнала нельзя
            glib::idle_add_local_once(move || {
                if a.data.borrow()["tasks"].as_array().is_some_and(|l| l.iter().any(|t| text_of(t, "id") == task && text_of(t, "column") != id)) {
                    a.act("update_task", a.in_space(json!({"task": task, "column": id})));
                }
            });
            true
        });
        // в «Без колонки» перенос ничего не даст: колонку можно только выбрать
        if !loose {
            col.add_controller(drop);
        }
        boardbox.append(&col);
    }
    restore_focus(app, heads);
    let scroll = ScrolledWindow::builder()
        .child(&boardbox)
        .vexpand(true)
        .hscrollbar_policy(gtk4::PolicyType::Automatic)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .build();
    if columns.is_empty() && !edit && (shown.is_empty() || app.page_name() == "tasks") {
        // задачи без колонки остаются доступны: их колонка «Без колонки» показывается под пустым состоянием
        let stack = column(12);
        stack.append(&no_columns(app));
        stack.append(&scroll);
        return stack.upcast();
    }
    scroll.upcast()
}

/// Задачи колонки в порядке показа: вручную, по сроку или по приоритету; выполненные в конце, если так выбрано.
fn column_tasks<'a>(c: &Value, tasks: &'a [Value]) -> Vec<&'a Value> {
    log::trace!("desk:pages/tasks::column_tasks({})", [chernila_core::journal::arg_json("c", c), chernila_core::journal::arg("tasks", &tasks)].join(", "));
    let id = text_of(c, "id");
    let mut mine: Vec<&Value> = tasks.iter().filter(|t| text_of(t, "column") == id).collect();
    let display = text_of(c, "display");
    if display == "hide" {
        mine.retain(|t| t["done"] != true);
    }
    // порядок колонки: вручную (как лежат в списке), по сроку или по приоритету; выполненные — в конце, если так выбрано
    let by = text_of(c, "sort");
    mine.sort_by_key(|t| {
        let due = match text_of(t, "due") {
            d if d.is_empty() => "9".to_string(),
            d => d,
        };
        let rank = match text_of(t, "priority").as_str() {
            "high" => 0,
            "" => 1,
            _ => 2,
        };
        let key = match by.as_str() {
            "due" => (due, 0),
            "priority" => (String::new(), rank),
            _ => (String::new(), 0),
        };
        (display == "last" && t["done"] == true, key)
    });
    mine
}

/// Что нарисовано в колонке: по этой строке видно, нужно ли её перестраивать.
fn column_signature(i: usize, c: &Value, mine: &[&Value]) -> String {
    log::trace!("desk:pages/tasks::column_signature({})", [chernila_core::journal::arg("i", &i), chernila_core::journal::arg_json("c", c)].join(", "));
    format!("{i}{c}{}", mine.iter().map(|t| t.to_string()).collect::<String>())
}

/// Нарисованная доска: колонки и счётчик в заголовке страницы. Нужна, чтобы при событии менять только то, что изменилось.
#[derive(Default)]
pub struct BoardView {
    cols: Vec<(String, gtk4::Box, String)>,
    count: Option<gtk4::Label>,
}

/// Обновить доску на месте: перестраиваются только колонки, где что-то изменилось. `false` — доску надо рисовать заново (режим правки, другой набор колонок, страницы нет на экране).
pub fn patch_board(app: &Rc<App>) -> bool {
    if app.editing_columns.get() {
        log::debug!("board: columns are being edited, full redraw needed");
        return false;
    }
    let data = app.data.borrow().clone();
    let columns = data["columns"].as_array().cloned().unwrap_or_default();
    let tasks = data["tasks"].as_array().cloned().unwrap_or_default();
    let columns = visible(&columns, &tasks);
    {
        let view = app.board_view.borrow();
        let same = view.cols.len() == columns.len() && columns.iter().zip(&view.cols).all(|(c, v)| text_of(c, "id") == v.0);
        if !same || view.cols.first().is_none_or(|c| !c.1.is_mapped()) {
            log::debug!("board: column set changed or board not on screen, full redraw needed");
            return false;
        }
    }
    for (i, c) in columns.iter().enumerate() {
        let mine = column_tasks(c, &tasks);
        let signature = column_signature(i, c, &mine);
        let (col, old) = {
            let view = app.board_view.borrow();
            (view.cols[i].1.clone(), view.cols[i].2.clone())
        };
        if signature == old {
            continue;
        }
        log::debug!("board: rebuilding column {} (tasks {})", text_of(c, "id"), mine.len());
        size_column(&col, c, false);
        let at = crate::app::scroll_state(col.upcast_ref());
        while let Some(child) = col.first_child() {
            col.remove(&child);
        }
        fill_column(app, &col, c, i, &mine);
        crate::app::restore_scroll(col.upcast_ref(), &at);
        app.board_view.borrow_mut().cols[i].2 = signature;
    }
    if let Some(count) = &app.board_view.borrow().count {
        count.set_text(&tasks.len().to_string());
    }
    true
}

/// Содержимое колонки вне режима правки: заголовок и список карточек.
fn fill_column(app: &Rc<App>, col: &gtk4::Box, c: &Value, i: usize, mine: &[&Value]) {
    log::trace!("desk:pages/tasks::fill_column({})", [chernila_core::journal::arg_json("c", c), chernila_core::journal::arg("i", &i)].join(", "));
    col.append(&column_title(app, c, i, (mine.len(), mine.iter().filter(|t| !crate::extras::is_done(t)).count())));
    if c["collapsed"] != true {
        append_cards(app, col, mine);
    }
}

/// Прокручиваемый список карточек колонки.
fn append_cards(app: &Rc<App>, col: &gtk4::Box, mine: &[&Value]) {
    let list = column(0);
    for t in mine {
        list.append(&card(app, t));
    }
    let scroll = ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    col.append(&scroll);
}

/// Заголовок колонки в режиме правки: название (сохраняется по Enter и при уходе из поля), «←» «→» меняют порядок, «×» удаляет со вторым нажатием; колонка «done» не удаляется.
fn column_head(c: &Value, i: usize, (count, tasks): (usize, usize), columns: &[Value], save: impl Fn(Vec<Value>, &str) + Clone + 'static) -> Head {
    log::trace!(
        "desk:pages/tasks::column_head({})",
        [chernila_core::journal::arg_json("c", c), chernila_core::journal::arg("i", &i), chernila_core::journal::arg("columns", &columns)].join(", ")
    );
    let head = row(4);
    head.add_css_class("column-head");
    let name = Entry::builder().text(text_of(c, "name")).hexpand(true).placeholder_text("название колонки").build();
    name.add_css_class("column-name");
    let id = text_of(c, "id");
    // имя сохраняется по Enter и при уходе из поля, иначе набранное терялось при щелчке мимо
    let rename: Rc<Rename> = {
        let (cols, s, old) = (columns.to_vec(), save.clone(), text_of(c, "name"));
        let id = id.clone();
        Rc::new(move |e, focus| {
            let now = e.text().to_string();
            if now == old || now.trim().is_empty() {
                return;
            }
            s(
                cols.iter()
                    .map(|x| {
                        if text_of(x, "id") == id {
                            let mut y = x.clone();
                            y["name"] = now.clone().into();
                            y
                        } else {
                            x.clone()
                        }
                    })
                    .collect(),
                focus,
            );
        })
    };
    let r = rename.clone();
    let id = text_of(c, "id");
    name.connect_activate(move |e| r(e, &format!("{id}:name")));
    let focus = gtk4::EventControllerFocus::new();
    let (r, e) = (rename, name.clone());
    focus.connect_leave(move |_| r(&e, "none"));
    name.add_controller(focus);
    head.append(&name);
    let n = label(&tasks.to_string());
    n.add_css_class("chip");
    n.set_tooltip_text(Some("задач в колонке"));
    head.append(&n);
    let mut arrows = Vec::new();
    for (text, tip, to, ok) in [("←", "сдвинуть влево", i.wrapping_sub(1), i > 0), ("→", "сдвинуть вправо", i + 1, i + 1 < count)]
    {
        let b = tool_button(text, tip);
        b.set_sensitive(ok);
        let (cols, s, moved) = (columns.to_vec(), save.clone(), format!("{}:{text}", text_of(c, "id")));
        b.connect_clicked(move |_| {
            let mut next = cols.clone();
            next.swap(i, to);
            s(next, &moved);
        });
        head.append(&b);
        arrows.push(b);
    }
    let right = arrows.pop().expect("две стрелки");
    let left = arrows.pop().expect("две стрелки");
    {
        let drop = tool_button("×", "убрать колонку (второе нажатие подтверждает)");
        let (cols, s, id) = (columns.to_vec(), save, text_of(c, "id"));
        let armed = std::rc::Rc::new(std::cell::Cell::new(false));
        drop.connect_clicked(move |b| {
            if armed.get() {
                s(cols.iter().filter(|x| text_of(x, "id") != id).cloned().collect(), "none");
                return;
            }
            armed.set(true);
            b.set_label("убрать?");
            b.add_css_class("danger");
            let (b, armed) = (b.clone(), armed.clone());
            glib::timeout_add_local_once(std::time::Duration::from_secs(3), move || {
                armed.set(false);
                b.set_label("×");
                b.remove_css_class("danger");
            });
        });
        head.append(&drop);
    }
    Head { row: head, name, left, right }
}

/// После перерисовки GTK сам отдаёт фокус первому полю и выделяет в нём текст: возвращаем его туда, где он был (нажатая стрелка, а у крайней колонки противоположная), либо снимаем совсем.
fn restore_focus(app: &Rc<App>, heads: Vec<(String, Head)>) {
    let want = app.flag(FOCUS);
    if want.is_empty() {
        return;
    }
    app.set_flag(FOCUS, "");
    glib::idle_add_local_once(move || {
        let Some((id, what)) = want.split_once(':') else {
            if let Some(first) = heads.first() {
                if let Some(root) = first.1.row.root() {
                    root.set_focus(None::<&Widget>);
                }
            }
            return;
        };
        let Some((_, head)) = heads.iter().find(|(h, _)| h == id) else { return };
        // страницу могли перестроить до этого момента: убранный виджет фокус не принимает
        if head.name.root().is_none() {
            return;
        }
        match what {
            "name" => {
                head.name.grab_focus_without_selecting();
            }
            arrow => {
                let (same, other) = if arrow == "←" { (&head.left, &head.right) } else { (&head.right, &head.left) };
                if same.is_sensitive() { same } else { other }.grab_focus();
            }
        }
    });
}

/// Заголовок колонки: цветная точка (первая серая, «выполнено» зелёная, остальные оранжевые), название и число задач.
fn column_title(app: &Rc<App>, c: &Value, i: usize, (count, open): (usize, usize)) -> gtk4::Box {
    log::trace!(
        "desk:pages/tasks::column_title({})",
        [chernila_core::journal::arg_json("c", c), chernila_core::journal::arg("i", &i), chernila_core::journal::arg("count", &count)].join(", ")
    );
    let head = row(8);
    head.add_css_class("column-title");
    let dot = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    dot.add_css_class("column-dot");
    dot.add_css_class(if i == 0 { "first" } else { "work" });
    dot.set_valign(Align::Center);
    let paint = text_of(c, "color");
    if !paint.is_empty() {
        let css = gtk4::CssProvider::new();
        let class = format!("column-dot-{}", text_of(c, "id"));
        css.load_from_data(&format!(".{class} {{ background: {paint}; }}"));
        dot.add_css_class(&class);
        #[allow(deprecated)]
        dot.style_context().add_provider(&css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }
    let raw = text_of(c, "name");
    let mut letters = raw.chars();
    let shown: String = letters.next().map(|f| f.to_uppercase().chain(letters).collect()).unwrap_or_default();
    let name = label(&shown);
    name.set_hexpand(true);
    name.set_xalign(0.0);
    name.set_wrap(false);
    name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    let limit = c["limit"].as_i64().unwrap_or(0);
    // лимит считается по открытым задачам: выполненные в колонке его не занимают
    let n = label(&if limit > 0 { format!("{open}/{limit}") } else { count.to_string() });
    n.set_wrap(false);
    n.set_single_line_mode(true);
    n.set_ellipsize(gtk4::pango::EllipsizeMode::None);
    if limit > 0 {
        crate::mask::tip(&n, &format!("Открытых: {open} из {limit}. Всего в колонке: {count}"));
    }
    n.add_css_class("chip");
    if limit > 0 && open as i64 > limit {
        n.add_css_class("over");
    }
    n.set_valign(Align::Center);
    head.append(&dot);
    head.append(&name);
    head.append(&n);
    // «＋» создаёт задачу сразу в этой колонке и открывает её правку
    let (a, column_id) = (app.clone(), text_of(c, "id"));
    let add = super::records::section_add("Добавить задачу в колонку", move || {
        a.act_then("add_task", a.in_space(json!({"text":"Новая задача","column":column_id})), |a, task| {
            mark_fresh(a, &text_of(&task, "id"));
            edit(a, &task);
        });
    });
    add.set_size_request(28, 28);
    head.append(&add);
    // свёрнутая колонка остаётся узкой полоской: видны цвет, число задач и кнопка «развернуть»
    let collapsed = c["collapsed"] == true;
    if !text_of(c, "id").is_empty() {
        let toggle = tool_button(if collapsed { "▸" } else { "◂" }, if collapsed { "Развернуть колонку" } else { "Свернуть колонку" });
        let (a, id) = (app.clone(), text_of(c, "id"));
        toggle.connect_clicked(move |_| {
            let columns = a.data.borrow()["columns"].as_array().cloned().unwrap_or_default();
            let all: Vec<Value> = columns
                .iter()
                .map(|x| {
                    let mut y = x.clone();
                    if text_of(x, "id") == id {
                        y["collapsed"] = json!(x["collapsed"] != true);
                    }
                    y
                })
                .collect();
            a.act("set_columns", a.in_space(json!({"columns": all, "expected": columns})));
        });
        head.append(&toggle);
    }
    if collapsed {
        name.set_visible(false);
        add.set_visible(false);
        crate::mask::tip(&head, &shown);
    }
    head
}

/// Маленькая кнопка заголовка колонки в режиме правки.
fn tool_button(text: &str, tip: &str) -> gtk4::Button {
    log::trace!("desk:pages/tasks::tool_button({})", [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("tip", &tip)].join(", "));
    let b = button(text);
    b.add_css_class("cardbtn");
    crate::mask::tip(&b, tip);
    b
}

/// Карточка задачи: название, срок (просроченный подсвечивается, кроме выполненных) и теги; щелчок открывает правку, перетаскивание на другую колонку переносит задачу.
fn card(app: &Rc<App>, task: &Value) -> gtk4::Box {
    log::trace!("desk:pages/tasks::card({})", [chernila_core::journal::arg_json("task", task)].join(", "));
    let node = column(0);
    node.add_css_class("task");
    let done = crate::extras::is_done(task);
    let head = row(8);
    let check = gtk4::CheckButton::new();
    check.set_active(done);
    check.set_valign(Align::Center);
    check.set_tooltip_text(Some(if done { "Вернуть в невыполненные" } else { "Отметить выполненным" }));
    {
        let (a, id) = (app.clone(), text_of(task, "id"));
        check.connect_toggled(move |c| {
            let args = a.in_space(json!({"task":id,"done":c.is_active()}));
            let a = a.clone();
            // перестраивать доску посреди собственного сигнала нельзя
            glib::idle_add_local_once(move || {
                a.act("update_task", args);
            });
        });
    }
    let title = label(&text_of(task, "title"));
    title.add_css_class("task-title");
    title.set_valign(Align::Center);
    title.set_hexpand(true);
    if done {
        title.add_css_class("struck");
    }
    head.append(&check);
    head.append(&title);
    let (a, t) = (app.clone(), task.clone());
    let more = super::records::menu_button(&format!("Изменить задачу {}", text_of(task, "title")), move || edit(&a, &t));
    more.set_size_request(28, 28);
    more.set_valign(Align::Center);
    head.append(&more);
    node.append(&head);
    let description = text_of(task, "description");
    if !description.is_empty() {
        let l = label(&description);
        l.add_css_class("task-desc");
        l.set_xalign(0.0);
        l.set_wrap(true);
        l.set_lines(2);
        l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        node.append(&l);
    }
    // проект и теги одной строкой
    let tags: Vec<String> = task["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect();
    let project = glib::markup_escape_text(&text_of(task, "project"));
    let blue = glib::markup_escape_text(&tags.join(" "));
    let about = [
        kind_name(&text_of(task, "kind")).to_string(),
        REPEATS.iter().find(|r| r.0 == text_of(task, "repeat") && !r.0.is_empty()).map_or(String::new(), |r| format!("↻ {}", r.1.to_lowercase())),
        project.to_string(),
        if blue.is_empty() { String::new() } else { format!("<span foreground=\"#4385be\">{blue}</span>") },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("  ");
    if !about.is_empty() {
        let l = label("");
        l.set_markup(&about);
        l.add_css_class("task-small");
        l.set_xalign(0.0);
        l.set_wrap(true);
        node.append(&l);
    }
    // срок слева, приоритет справа
    let (due, hot) = due_text(&text_of(task, "due"));
    let priority = match text_of(task, "priority").as_str() {
        "high" => Some(("Высокий", "prio-high")),
        "low" => Some(("Низкий", "prio-low")),
        _ => None,
    };
    if !due.is_empty() || priority.is_some() {
        let foot = row(8);
        let clock = crate::icons::glyph(crate::icons::CLOCK, 12);
        clock.set_visible(!due.is_empty());
        foot.append(&clock);
        let l = label(&due);
        l.add_css_class("task-small");
        l.set_hexpand(true);
        l.set_xalign(0.0);
        if hot && !done {
            l.add_css_class("hot");
        }
        if done {
            l.add_css_class("struck");
        }
        foot.append(&l);
        if let Some((text, class)) = priority {
            let p = label(text);
            p.add_css_class("task-small");
            p.add_css_class(class);
            foot.append(&p);
        }
        node.append(&foot);
    }
    let id = text_of(task, "id");
    let source = DragSource::new();
    source.set_actions(gdk::DragAction::MOVE);
    let value = id.to_value();
    source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&value)));
    node.add_controller(source);
    let click = gtk4::GestureClick::new();
    let (a, t) = (app.clone(), task.clone());
    click.connect_released(move |g, _, x, y| {
        // щелчок по галочке не открывает правку
        if let (Some(w), Some(root)) = (g.widget(), g.widget()) {
            if root.pick(x, y, gtk4::PickFlags::DEFAULT).is_some_and(|p| p.is::<gtk4::CheckButton>() || p.ancestor(gtk4::CheckButton::static_type()).is_some())
            {
                let _ = w;
                return;
            }
        }
        let (a, t) = (a.clone(), t.clone());
        glib::idle_add_local_once(move || edit(&a, &t));
    });
    node.add_controller(click);
    node
}

/// Типы записей: ключ в данных и название. Задача — тип по умолчанию, в данных не хранится.
pub const KINDS: [(&str, &str); 4] = [("", "Задача"), ("reminder", "Напоминание"), ("call", "Созвон"), ("event", "Событие")];

/// Название типа записи по ключу из данных; для обычной задачи — пустая строка.
pub fn kind_name(key: &str) -> &'static str {
    log::trace!("desk:pages/tasks::kind_name({})", [chernila_core::journal::arg("key", &key)].join(", "));
    KINDS.iter().find(|k| k.0 == key && !key.is_empty()).map_or("", |k| k.1)
}

/// Повторы: ключ в данных и название.
const REPEATS: [(&str, &str); 5] =
    [("", "Не повторять"), ("daily", "Каждый день"), ("weekly", "Каждую неделю"), ("monthly", "Каждый месяц"), ("yearly", "Каждый год")];

const EDIT_DRAFTS: [&str; 13] = [
    "te-expected",
    "te-title",
    "te-due",
    "te-column",
    "te-tags",
    "te-desc",
    "te-project",
    "te-priority",
    "te-done",
    "te-kind",
    "te-repeat",
    "te-reminders",
    "te-snooze",
];

/// Напоминания задачи в виде строки для поля формы: пусто — по умолчанию (в срок), «нет» — без напоминаний.
fn reminders_text(task: &Value) -> String {
    match task.get("reminders").and_then(Value::as_array) {
        None => String::new(),
        Some(list) if list.is_empty() => "нет".into(),
        Some(list) => list.iter().filter_map(Value::as_i64).map(|m| m.to_string()).collect::<Vec<_>>().join(", "),
    }
}

/// Снимок формы вместе с исходной версией для проверки конфликтов.
pub(super) fn save_task_draft(app: &App) {
    log::debug!("desk:pages/tasks::save_task_draft");
    let id = app.flag("task-edit");
    if id.is_empty() {
        return;
    }
    let fields: serde_json::Map<String, Value> = EDIT_DRAFTS.iter().map(|k| (k.to_string(), app.draft(k).into())).collect();
    crate::drafts::Draft::new(app, &app.space(), "task", &id).update(Some(Value::Object(fields)));
}
/// Запись, созданная одним нажатием и ещё не сохранённая формой: при отмене она удаляется, а не остаётся заготовкой.
pub fn mark_fresh(app: &App, id: &str) {
    app.set_flag("task-fresh", id);
}

fn discard_fresh(app: &Rc<App>) {
    let id = app.flag("task-edit");
    if !id.is_empty() && app.flag("task-fresh") == id {
        app.set_flag("task-fresh", "");
        app.act("delete_task", app.in_space(json!({"task": id})));
    }
}

fn close_edit(app: &App) {
    crate::drafts::Draft::new(app, &app.space(), "task", &app.flag("task-edit")).update(None);
    app.clear_drafts(&EDIT_DRAFTS);
    app.set_flag("task-edit", "");
}

/// Открыть правку задачи на странице «Задачи»: поля берутся из задачи и живут в черновиках.
/// Проекты стола, на которые можно сослаться из записи: (номер, название). Записи без номера пропускаются.
pub(crate) fn project_choices(app: &App) -> Vec<(String, String)> {
    log::trace!("desk:pages/tasks::project_choices");
    app.call("projects", json!({}))
        .ok()
        .map(|p| {
            p["items"].as_array().into_iter().flatten().map(|i| (text_of(i, "id"), text_of(i, "name"))).filter(|p| !p.0.is_empty() && !p.1.is_empty()).collect()
        })
        .unwrap_or_default()
}

pub fn edit(app: &Rc<App>, task: &Value) {
    log::debug!("desk:pages/tasks::edit({})", [chernila_core::journal::arg_json("task", task)].join(", "));
    app.clear_drafts(&EDIT_DRAFTS);
    let tags = task["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect::<Vec<_>>().join(" ");
    {
        let mut drafts = app.drafts.borrow_mut();
        drafts.insert("te-expected".into(), task.to_string());
        drafts.insert("te-title".into(), text_of(task, "title"));
        drafts.insert("te-due".into(), text_of(task, "due").replace('T', " "));
        drafts.insert("te-column".into(), text_of(task, "column"));
        drafts.insert("te-tags".into(), tags);
        drafts.insert("te-desc".into(), text_of(task, "description"));
        drafts.insert("te-project".into(), text_of(task, "project_id"));
        drafts.insert("te-priority".into(), text_of(task, "priority"));
        drafts.insert("te-kind".into(), text_of(task, "kind"));
        drafts.insert("te-repeat".into(), text_of(task, "repeat"));
        drafts.insert("te-reminders".into(), reminders_text(task));
        drafts.insert("te-done".into(), crate::extras::is_done(task).to_string());
    }
    if let Some(saved) = crate::drafts::Draft::new(app, &app.space(), "task", &text_of(task, "id")).read() {
        for key in EDIT_DRAFTS {
            if let Some(s) = saved[key].as_str() {
                app.drafts.borrow_mut().insert(key.into(), s.into());
            }
        }
        app.toast("Восстановлен черновик задачи", false);
    }
    app.set_flag("task-edit", &text_of(task, "id"));
    app.redraw_page();
}

/// Форма правки задачи на месте доски: название, проект и приоритет, колонка и срок, теги, описание, действия.
fn edit_form(app: &Rc<App>, task: &Value) -> gtk4::Box {
    log::debug!("desk:pages/tasks::edit_form({})", [chernila_core::journal::arg_json("task", task)].join(", "));
    let id = text_of(task, "id");
    let columns = app.data.borrow()["columns"].as_array().cloned().unwrap_or_default();
    let card = column(12);
    card.add_css_class("line");
    card.add_css_class("compose");
    let a = app.clone();
    card.append(&dialog_head("Редактирование задачи", move || {
        discard_fresh(&a);
        close_edit(&a);
        a.redraw_page();
    }));

    let title = input(app, "te-title", "Название задачи", None);
    let due = input(app, "te-due", "2026-12-31 18:00", None);
    let tags = input(app, "te-tags", "теги: #проект #клиент", None);
    let reminders = input(app, "te-reminders", "60, 15, 0 · «нет»", None);
    due.connect_changed(|d| {
        let t = d.text();
        if crate::extras::parse_due(&t, chrono::Local::now().date_naive()).is_some() {
            d.remove_css_class("invalid");
        } else if t.trim().len() >= 8 {
            d.add_css_class("invalid");
        }
    });

    // список выбирает колонку, в черновик пишется её идентификатор
    // «Только в календаре» и «Без колонки» есть всегда: запись из календаря не должна выглядеть лежащей в первой колонке доски
    let ids: Vec<String> =
        [chernila_core::store::CALENDAR_ONLY.to_string(), String::new()].into_iter().chain(columns.iter().map(|c| text_of(c, "id"))).collect();
    let names: Vec<String> =
        ["Только в календаре".to_string(), "Без колонки".to_string()].into_iter().chain(columns.iter().map(|c| text_of(c, "name"))).collect();
    let place = gtk4::DropDown::new(Some(StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>())), gtk4::Expression::NONE);
    place.set_selected(ids.iter().position(|c| *c == app.draft("te-column")).unwrap_or(0) as u32);
    let a = app.clone();
    place.connect_selected_notify(move |p| {
        a.drafts.borrow_mut().insert("te-column".into(), ids.get(p.selected() as usize).cloned().unwrap_or_default());
        save_task_draft(&a);
    });
    // проект выбирается из зарегистрированных: в записи хранится его номер, название подтягивается при чтении
    let choices = project_choices(app);
    let project_names: Vec<String> = std::iter::once("Без проекта".to_string()).chain(choices.iter().map(|p| p.1.clone())).collect();
    let project = gtk4::DropDown::new(Some(StringList::new(&project_names.iter().map(String::as_str).collect::<Vec<_>>())), gtk4::Expression::NONE);
    crate::mask::lock_list(&project);
    project.set_selected(choices.iter().position(|p| p.0 == app.draft("te-project")).map_or(0, |i| i as u32 + 1));
    let a = app.clone();
    project.connect_selected_notify(move |p| {
        let id = (p.selected() as usize).checked_sub(1).and_then(|i| choices.get(i)).map(|c| c.0.clone()).unwrap_or_default();
        a.drafts.borrow_mut().insert("te-project".into(), id);
        save_task_draft(&a);
    });
    const LEVELS: [&str; 3] = ["", "low", "high"];
    let level = gtk4::DropDown::new(Some(StringList::new(&["обычный", "низкий", "высокий"])), gtk4::Expression::NONE);
    level.set_selected(LEVELS.iter().position(|l| *l == app.draft("te-priority")).unwrap_or(0) as u32);
    let a = app.clone();
    level.connect_selected_notify(move |l| {
        a.drafts.borrow_mut().insert("te-priority".into(), LEVELS[l.selected().min(2) as usize].into());
        save_task_draft(&a);
    });

    let kind = gtk4::DropDown::new(Some(StringList::new(&KINDS.iter().map(|k| k.1).collect::<Vec<_>>())), gtk4::Expression::NONE);
    kind.set_selected(KINDS.iter().position(|k| k.0 == app.draft("te-kind")).unwrap_or(0) as u32);
    let a = app.clone();
    kind.connect_selected_notify(move |k| {
        a.drafts.borrow_mut().insert("te-kind".into(), KINDS[k.selected().min(3) as usize].0.into());
        save_task_draft(&a);
    });

    let repeat = gtk4::DropDown::new(Some(StringList::new(&REPEATS.iter().map(|r| r.1).collect::<Vec<_>>())), gtk4::Expression::NONE);
    repeat.set_selected(REPEATS.iter().position(|r| r.0 == app.draft("te-repeat")).unwrap_or(0) as u32);
    let a = app.clone();
    repeat.connect_selected_notify(move |r| {
        a.drafts.borrow_mut().insert("te-repeat".into(), REPEATS[r.selected().min(4) as usize].0.into());
        save_task_draft(&a);
    });

    let desc = gtk4::TextView::builder().wrap_mode(gtk4::WrapMode::WordChar).accepts_tab(false).build();
    desc.add_css_class("desc-input");
    desc.buffer().set_text(&app.draft("te-desc"));
    let a = app.clone();
    desc.buffer().connect_changed(move |b| {
        a.drafts.borrow_mut().insert("te-desc".into(), b.text(&b.start_iter(), &b.end_iter(), false).to_string());
        save_task_draft(&a);
    });
    let desc_box = ScrolledWindow::builder().child(&desc).min_content_height(96).max_content_height(200).build();

    let grid = form_grid();
    grid.attach(&field("Название", &title), 0, 0, 2, 1);
    grid.attach(&field("Тип", &kind), 0, 1, 1, 1);
    grid.attach(&field("Приоритет", &level), 1, 1, 1, 1);
    grid.attach(&field("Проект", &project), 0, 2, 1, 1);
    grid.attach(&field("Колонка", &place), 1, 2, 1, 1);
    grid.attach(&field("Срок", &due), 0, 3, 1, 1);
    grid.attach(&field("Теги", &tags), 1, 3, 1, 1);
    grid.attach(&field("Повтор", &repeat), 0, 4, 1, 1);
    grid.attach(&field("Напоминания, минут до срока", &reminders), 1, 4, 1, 1);
    grid.attach(&field("Описание", &desc_box), 0, 5, 2, 1);
    card.append(&grid);
    let done = gtk4::CheckButton::with_label("Выполнено");
    done.add_css_class("orange-check");
    done.set_active(app.draft("te-done") == "true");
    let a = app.clone();
    done.connect_toggled(move |c| {
        a.drafts.borrow_mut().insert("te-done".into(), c.is_active().to_string());
        save_task_draft(&a);
    });
    card.append(&done);

    // отложить напоминания: сохраняется сразу, точный момент хранится по UTC
    let snooze = row(8);
    snooze.set_halign(Align::Start);
    let tomorrow = {
        let now = chrono::Local::now().naive_local();
        let nine = (now.date() + chrono::Duration::days(1)).and_hms_opt(chernila_core::reminders::DEFAULT_HOUR, 0, 0).unwrap_or(now);
        (nine - now).num_minutes().max(1)
    };
    for (text, minutes) in [("на 10 минут", 10), ("на час", 60), ("до завтра", tomorrow), ("снять", 0)] {
        let b = button(text);
        b.add_css_class("outline");
        let a = app.clone();
        b.connect_clicked(move |_| {
            a.drafts.borrow_mut().insert("te-snooze".into(), minutes.to_string());
            save_task_draft(&a);
            a.toast(
                if minutes == 0 {
                    "Отсрочка будет снята после сохранения"
                } else {
                    "Напоминания будут отложены после сохранения"
                },
                false,
            );
        });
        snooze.append(&b);
    }
    // подпись над кнопками, как у остальных полей формы: левые края совпадают
    card.append(&field("Отложить напоминания", &snooze));

    // передать задачу ассистенту
    let ask = row(8);
    ask.set_halign(Align::End);
    for who in ["claude", "codex"] {
        let b = button(who);
        b.add_css_class("outline");
        let (a, id) = (app.clone(), id.clone());
        b.connect_clicked(move |_| {
            a.call_bg("ask", json!({"who": who, "space": a.space(), "task": id}), |app, done| {
                if let Err(e) = done {
                    app.fail(&e);
                }
            });
        });
        ask.append(&b);
    }
    card.append(&ask);

    let buttons = row(8);
    let (a, task_id) = (app.clone(), id.clone());
    let delete = sure("Удалить", "Подтвердить удаление?", move || {
        close_edit(&a);
        a.act("delete_task", a.in_space(json!({"task": task_id})));
    });
    delete.add_css_class("debt-delete");
    buttons.append(&delete);
    let sp = column(0);
    sp.set_hexpand(true);
    buttons.append(&sp);
    let cancel = button("Отмена");
    cancel.add_css_class("outline");
    let a = app.clone();
    cancel.connect_clicked(move |_| {
        discard_fresh(&a);
        close_edit(&a);
        a.redraw_page();
    });
    buttons.append(&cancel);
    let save = button("Сохранить");
    save.add_css_class("main");
    let (a, due_entry) = (app.clone(), due.clone());
    save.connect_clicked(move |_| {
        // срок проверяется до закрытия формы, чтобы набранное не пропадало
        let Some(stamp) = crate::extras::parse_due(&a.draft("te-due"), chrono::Local::now().date_naive()) else {
            due_entry.add_css_class("invalid");
            due_entry.grab_focus();
            a.toast("Срок: 2026-12-31 или 31.12, время через пробел: 31.12 18:00", true);
            return;
        };
        let words: Vec<String> = regex::Regex::new(r"[\p{L}\d_-]+").unwrap().find_iter(&a.draft("te-tags")).map(|m| m.as_str().to_lowercase()).collect();
        a.set_flag("task-fresh", "");
        let mut args = a.in_space(json!({"task": id, "expected": serde_json::from_str::<Value>(&a.draft("te-expected")).unwrap_or_default(), "title": a.draft("te-title"), "column": a.draft("te-column"), "due": stamp, "tags": words,
            "description": a.draft("te-desc"), "project_id": a.draft("te-project"), "priority": a.draft("te-priority"), "kind": a.draft("te-kind"), "repeat": a.draft("te-repeat"), "reminders": a.draft("te-reminders"), "done": a.draft("te-done") == "true"}));
        // отсрочка применяется вместе с остальной формой: отдельная запись устарила бы снимок «expected»
        if let Ok(minutes) = a.draft("te-snooze").parse::<i64>() {
            args["snooze"] = json!(minutes);
        }
        a.act_then("update_task", args, |a, _| {
            close_edit(a);
            a.redraw_page();
        });
    });
    buttons.append(&save);
    card.append(&buttons);
    card
}

// --- настройки колонки

/// Цвета колонки: акценты палитры Flexoki.
const PALETTE: [(&str, &str); 8] = [
    ("#d14d41", "красный"),
    ("#da702c", "оранжевый"),
    ("#d0a215", "жёлтый"),
    ("#879a39", "зелёный"),
    ("#3aa99f", "бирюзовый"),
    ("#4385be", "синий"),
    ("#8b7ec8", "фиолетовый"),
    ("#ce5d97", "розовый"),
];

const COLUMN_DRAFTS: [&str; 10] = ["ce-expected", "ce-name", "ce-color", "ce-tags", "ce-sort", "ce-target", "ce-display", "ce-reopen", "ce-limit", "ce-width"];

/// Закрыть настройки колонки и забыть набранное.
fn close_column(app: &App) {
    app.clear_drafts(&COLUMN_DRAFTS);
    app.set_flag("col-edit", "");
}

/// Открыть настройки колонки на странице «Задачи»: значения берутся из колонки и живут в черновиках.
fn open_column(app: &Rc<App>, c: &Value) {
    log::debug!("desk:pages/tasks::open_column({})", [chernila_core::journal::arg_json("c", c)].join(", "));
    app.clear_drafts(&COLUMN_DRAFTS);
    {
        let mut d = app.drafts.borrow_mut();
        d.insert("ce-expected".into(), app.data.borrow()["columns"].to_string());
        d.insert("ce-name".into(), text_of(c, "name"));
        d.insert("ce-color".into(), text_of(c, "color"));
        d.insert("ce-tags".into(), text_of(c, "defaults"));
        d.insert("ce-sort".into(), text_of(c, "sort"));
        d.insert("ce-target".into(), text_of(c, "target"));
        d.insert("ce-display".into(), text_of(c, "display"));
        d.insert("ce-reopen".into(), (c["reopen"] == true).to_string());
        d.insert("ce-limit".into(), c["limit"].as_i64().unwrap_or(0).to_string());
        d.insert("ce-width".into(), c["width"].as_i64().unwrap_or(0).to_string());
    }
    app.set_flag("col-edit", &text_of(c, "id"));
    app.redraw_page();
}

/// Выпадающий список с фиксированными значениями; выбранное пишется в черновик.
fn choice(app: &Rc<App>, key: &str, options: &[(String, String)]) -> gtk4::DropDown {
    log::trace!("desk:pages/tasks::choice({})", [chernila_core::journal::arg("key", &key)].join(", "));
    let names: Vec<&str> = options.iter().map(|o| o.1.as_str()).collect();
    let drop = gtk4::DropDown::new(Some(StringList::new(&names)), gtk4::Expression::NONE);
    drop.set_selected(options.iter().position(|o| o.0 == app.draft(key)).unwrap_or(0) as u32);
    let (a, key, values) = (app.clone(), key.to_string(), options.iter().map(|o| o.0.clone()).collect::<Vec<_>>());
    drop.connect_selected_notify(move |d| {
        a.drafts.borrow_mut().insert(key.clone(), values.get(d.selected() as usize).cloned().unwrap_or_default());
    });
    drop
}

/// Форма настроек колонки на месте доски: название, цвет, теги, порядок, перенос при завершении, показ завершённых, возврат и лимит.
fn column_form(app: &Rc<App>, current: &Value) -> gtk4::Box {
    log::trace!("desk:pages/tasks::column_form({})", [chernila_core::journal::arg_json("current", current)].join(", "));
    let id = text_of(current, "id");
    let columns = app.data.borrow()["columns"].as_array().cloned().unwrap_or_default();
    let card = column(12);
    card.add_css_class("line");
    card.add_css_class("compose");
    let a = app.clone();
    card.append(&dialog_head("Настройки колонки", move || {
        close_column(&a);
        a.redraw_page();
    }));

    let name = input(app, "ce-name", "Название колонки", None);
    let tags = input(app, "ce-tags", "теги: #проект #клиент", None);
    let limit = input(app, "ce-limit", "0", None);
    let width = input(app, "ce-width", "0", None);
    limit.set_input_purpose(gtk4::InputPurpose::Digits);

    // цвет: ряд образцов палитры; повторный щелчок по выбранному снимает цвет
    let color = row(8);
    color.set_hexpand(true);
    let swatches: Rc<std::cell::RefCell<Vec<(gtk4::Button, &'static str)>>> = Rc::default();
    for (hex, name) in PALETTE {
        let b = gtk4::Button::new();
        b.add_css_class("swatch");
        crate::mask::tip(&b, name);
        let class = format!("swatch-{}", hex.trim_start_matches('#'));
        b.add_css_class(&class);
        if app.draft("ce-color") == hex {
            b.add_css_class("picked");
        }
        let (a, list) = (app.clone(), swatches.clone());
        b.connect_clicked(move |me| {
            let on = !me.has_css_class("picked");
            for (other, _) in list.borrow().iter() {
                other.remove_css_class("picked");
            }
            if on {
                me.add_css_class("picked");
            }
            a.drafts.borrow_mut().insert("ce-color".into(), if on { hex.to_string() } else { String::new() });
        });
        swatches.borrow_mut().push((b.clone(), hex));
        color.append(&b);
    }

    let sort = choice(app, "ce-sort", &[("".into(), "Вручную".into()), ("due".into(), "По сроку".into()), ("priority".into(), "По приоритету".into())]);
    let mut targets = vec![("".to_string(), "Оставить на месте".to_string())];
    targets.extend(columns.iter().filter(|c| text_of(c, "id") != id).map(|c| (text_of(c, "id"), format!("Переместить в «{}»", text_of(c, "name")))));
    let target = choice(app, "ce-target", &targets);
    let display = choice(app, "ce-display", &[("".into(), "В общем списке".into()), ("last".into(), "В конце".into()), ("hide".into(), "Скрыть".into())]);
    let reopen = gtk4::CheckButton::with_label("Возвращать после повторного открытия");
    reopen.add_css_class("orange-check");
    reopen.set_active(app.draft("ce-reopen") == "true");
    reopen.set_valign(Align::End);
    let a = app.clone();
    reopen.connect_toggled(move |c| {
        a.drafts.borrow_mut().insert("ce-reopen".into(), c.is_active().to_string());
    });

    let grid = form_grid();
    grid.attach(&field("Название", &name), 0, 0, 1, 1);
    grid.attach(&field("Цвет", &color), 1, 0, 1, 1);
    grid.attach(&field("Теги по умолчанию", &tags), 0, 1, 1, 1);
    grid.attach(&field("Порядок", &sort), 1, 1, 1, 1);
    grid.attach(&field("При завершении", &target), 0, 2, 1, 1);
    grid.attach(&field("Завершённые", &display), 1, 2, 1, 1);
    grid.attach(&reopen, 0, 3, 1, 1);
    grid.attach(&field("Лимит открытых · 0 без лимита", &limit), 1, 3, 1, 1);
    grid.attach(&field("Ширина, px · 0 обычная", &width), 0, 4, 1, 1);
    card.append(&grid);

    let buttons = row(8);
    {
        let (a, id, columns) = (app.clone(), id.clone(), columns.clone());
        let delete = sure("Удалить колонку", "Подтвердить удаление?", move || {
            let rest: Vec<Value> = columns.iter().filter(|c| text_of(c, "id") != id).cloned().collect();
            save_columns(&a, rest);
        });
        delete.add_css_class("debt-delete");
        buttons.append(&delete);
    }
    let sp = column(0);
    sp.set_hexpand(true);
    buttons.append(&sp);
    let cancel = button("Отмена");
    cancel.add_css_class("outline");
    let a = app.clone();
    cancel.connect_clicked(move |_| {
        close_column(&a);
        a.redraw_page();
    });
    buttons.append(&cancel);
    let save = button("Сохранить");
    save.add_css_class("main");
    let a = app.clone();
    save.connect_clicked(move |_| {
        let title = a.draft("ce-name").trim().to_string();
        if title.is_empty() {
            a.toast("У колонки должно быть название", true);
            return;
        }
        let collapsed = columns.iter().any(|c| text_of(c, "id") == id && c["collapsed"] == true);
        let limit: i64 = a.draft("ce-limit").trim().parse().unwrap_or(0);
        let width: i64 = a.draft("ce-width").trim().parse().unwrap_or(0);
        let changed = json!({"id": id, "name": title, "color": a.draft("ce-color"), "defaults": a.draft("ce-tags"), "sort": a.draft("ce-sort"),
            "target": a.draft("ce-target"), "display": a.draft("ce-display"), "reopen": a.draft("ce-reopen") == "true", "limit": limit.max(0), "width": width.max(0), "collapsed": collapsed});
        let all: Vec<Value> = columns.iter().map(|c| if text_of(c, "id") == id { changed.clone() } else { c.clone() }).collect();
        save_columns(&a, all);
    });
    buttons.append(&save);
    card.append(&buttons);
    card
}

fn save_columns(app: &Rc<App>, columns: Vec<Value>) {
    log::debug!("desk:pages/tasks::save_columns({})", [chernila_core::journal::arg("columns", &columns)].join(", "));
    let expected = serde_json::from_str::<Value>(&app.draft("ce-expected")).unwrap_or_default();
    app.act_then("set_columns", app.in_space(json!({"columns":columns,"expected":expected})), |app, _| {
        close_column(app);
        app.redraw_page();
    });
}
