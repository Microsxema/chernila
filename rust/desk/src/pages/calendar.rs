//! «Календарь» (месяц на странице) и «Сегодня» (дела на сегодня и просроченные): общие для всех пространств.

use std::rc::Rc;

use chrono::{Datelike, Local, NaiveDate};
use gtk4::prelude::*;
use gtk4::{pango::EllipsizeMode, Align, Widget};
use serde_json::{json, Value};

use super::common::input;
use super::records::{command_button, section_add, section_head};
use crate::app::{button, column, label, row, text_of, App};
use crate::extras::{days_in, is_done, MONTHS};

const WEEKDAYS: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];

/// Данные календаря одним запросом: дела, а также деньги и часы по своим датам.
fn load(app: &Rc<App>) -> Value {
    app.call("calendar", json!({})).unwrap_or_else(|e| {
        app.fail(&e);
        json!({"tasks": [], "money": []})
    })
}

/// Все дела со сроком по всем пространствам, отфильтрованные строкой «слово или #тег» (пустая строка — все).
fn dated(app: &Rc<App>, filter: &str) -> Vec<Value> {
    dated_from(&load(app), filter)
}

fn dated_from(cal: &Value, filter: &str) -> Vec<Value> {
    log::trace!("desk:pages/calendar::dated_from({})", [chernila_core::journal::arg("filter", &filter)].join(", "));
    let words: Vec<String> = filter.split_whitespace().map(|w| w.trim_start_matches('#').to_lowercase()).collect();
    cal["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| !text_of(t, "due").is_empty())
        .filter(|t| {
            let tags: Vec<String> = t["tags"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_lowercase)).collect();
            let hay = format!("{} {} {} {}", text_of(t, "title"), text_of(t, "sheet"), text_of(t, "project"), tags.join(" ")).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .cloned()
        .collect()
}

/// События денег и часов, подходящие под строку фильтра (по названию).
fn money_from(cal: &Value, filter: &str) -> Vec<Value> {
    let words: Vec<String> = filter.split_whitespace().map(|w| w.trim_start_matches('#').to_lowercase()).collect();
    cal["money"].as_array().into_iter().flatten().filter(|e| words.iter().all(|w| text_of(e, "title").to_lowercase().contains(w.as_str()))).cloned().collect()
}

/// «Платёж: Поставщик · 100 ₽» или «Часы: Заказчик · 2 ч».
pub(crate) fn money_line(e: &Value) -> String {
    let amount = e["amount"].as_f64().map(|n| if n.fract() == 0.0 { format!("{n:.0}") } else { format!("{n:.2}") }).unwrap_or_default();
    let unit = text_of(e, "currency");
    format!("{} · {amount} {unit}", text_of(e, "title")).trim_end().to_string()
}

/// Открыть правку дела на странице «Задачи» его пространства.
pub(crate) fn open_task(app: &Rc<App>, task: &Value) {
    log::debug!("desk:pages/calendar::open_task({})", [chernila_core::journal::arg_json("task", task)].join(", "));
    let space = text_of(task, "space");
    if !space.is_empty() {
        app.load(Some(&space));
    }
    // Снимок для проверки версии берём из хранилища без полей выборки space и sheet.
    let current = app.data.borrow()["tasks"].as_array().and_then(|tasks| tasks.iter().find(|t| t["id"] == task["id"])).cloned();
    if let Some(record) = current {
        app.show("tasks");
        super::tasks::edit(app, &record);
    } else {
        app.fail("Задача недоступна");
    }
}

/// Карточка дела: отметка, название, пространство · проект, синие теги, срок; щелчок открывает правку.
pub(crate) fn card(app: &Rc<App>, task: &Value) -> gtk4::Box {
    log::trace!("desk:pages/calendar::card({})", [chernila_core::journal::arg_json("task", task)].join(", "));
    let done = is_done(task);
    let node = column(4);
    node.add_css_class("task");
    let head = row(8);
    let check = gtk4::CheckButton::new();
    check.set_active(done);
    check.set_valign(Align::Start);
    check.set_tooltip_text(Some(if done { "Вернуть в невыполненные" } else { "Отметить выполненным" }));
    {
        let (a, space, id) = (app.clone(), text_of(task, "space"), text_of(task, "id"));
        check.connect_toggled(move |c| {
            let args = json!({"space": space, "task": id, "done": c.is_active()});
            let a = a.clone();
            gtk4::glib::idle_add_local_once(move || {
                a.act("update_task", args);
            });
        });
    }
    let title = label(&text_of(task, "title"));
    title.add_css_class("task-title");
    title.set_hexpand(true);
    if done {
        title.add_css_class("struck");
    }
    head.append(&check);
    head.append(&title);
    node.append(&head);
    let place = [text_of(task, "sheet"), text_of(task, "project"), super::tasks::kind_name(&text_of(task, "kind")).to_string()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    if !place.is_empty() {
        let l = label(&place);
        l.add_css_class("task-small");
        l.set_xalign(0.0);
        node.append(&l);
    }
    let tags: Vec<String> = task["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect();
    if !tags.is_empty() {
        let l = label("");
        l.set_markup(&format!("<span foreground=\"#4385be\">{}</span>", gtk4::glib::markup_escape_text(&tags.join(" "))));
        l.add_css_class("task-small");
        l.set_xalign(0.0);
        node.append(&l);
    }
    let (due, hot) = crate::shell::due_text(&text_of(task, "due"));
    let foot = row(6);
    foot.append(&crate::icons::glyph(crate::icons::CLOCK, 12));
    let l = label(&due);
    l.add_css_class("task-small");
    l.set_xalign(0.0);
    if hot && !done {
        l.add_css_class("hot");
    }
    foot.append(&l);
    node.append(&foot);
    let click = gtk4::GestureClick::new();
    let (a, t) = (app.clone(), task.clone());
    click.connect_released(move |g, _, x, y| {
        // щелчок по галочке не открывает правку
        if g.widget().is_some_and(|w| {
            w.pick(x, y, gtk4::PickFlags::DEFAULT).is_some_and(|p| p.ancestor(gtk4::CheckButton::static_type()).is_some() || p.is::<gtk4::CheckButton>())
        }) {
            return;
        }
        let (a, t) = (a.clone(), t.clone());
        gtk4::glib::idle_add_local_once(move || open_task(&a, &t));
    });
    node.add_controller(click);
    node
}

/// Варианты места для новой записи: только календарь, колонки пространства или «Без колонки», если колонок нет.
fn place_options(space: &Value) -> Vec<(String, String)> {
    let mut options = vec![(chernila_core::store::CALENDAR_ONLY.to_string(), "Только в календаре".to_string())];
    let columns: Vec<&Value> = space["columns"].as_array().into_iter().flatten().collect();
    options.push((String::new(), "Без колонки".into()));
    options.extend(columns.iter().map(|c| (text_of(c, "id"), text_of(c, "name"))));
    options
}

/// Новая запись на выбранный день: окно выбора места (пространство, проект, колонка или «Только в календаре»), затем правка записи.
/// Напоминания, созвоны и события по умолчанию живут только в календаре, без проекта и доски; задача — в первой колонке.
pub(crate) fn add_on_day(app: &Rc<App>, day: &str, kind: &str) {
    log::debug!("desk:pages/calendar::add_on_day({})", [chernila_core::journal::arg("day", &day), chernila_core::journal::arg("kind", &kind)].join(", "));
    let spaces: Vec<Value> = load(app)["spaces"].as_array().cloned().unwrap_or_default();
    if spaces.is_empty() {
        app.fail("Нет пространств");
        return;
    }
    let (a, day, kind) = (app.clone(), day.to_string(), kind.to_string());
    let current = spaces.iter().position(|s| text_of(s, "id") == app.space()).unwrap_or(0);
    // для задачи выбираем первую колонку, а если колонок нет — «Без колонки»
    let task = kind.is_empty();
    // задача — в первую колонку доски, а если колонок нет, то «Без колонки»; остальные записи — только в календарь
    let default_for = move |options: &[(String, String)]| if task { options.len().saturating_sub(1).clamp(1, 2) } else { 0 };
    app.modal(move |b| {
        b.set_spacing(10);
        let title = label(&format!("Новая запись · {day}"));
        title.add_css_class("field-label");
        title.set_xalign(0.0);
        b.append(&title);

        let names: Vec<String> = spaces.iter().map(|s| text_of(s, "name")).collect();
        let space_pick = gtk4::DropDown::new(Some(gtk4::StringList::new(&names.iter().map(String::as_str).collect::<Vec<_>>())), gtk4::Expression::NONE);
        space_pick.set_selected(current as u32);
        let options = Rc::new(std::cell::RefCell::new(place_options(&spaces[current])));
        let model = gtk4::StringList::new(&[]);
        let fill = {
            let (options, model) = (options.clone(), model.clone());
            move || {
                let names: Vec<String> = options.borrow().iter().map(|o| o.1.clone()).collect();
                model.splice(0, model.n_items(), &names.iter().map(String::as_str).collect::<Vec<_>>());
            }
        };
        fill();
        let place_pick = gtk4::DropDown::new(Some(model.clone()), gtk4::Expression::NONE);
        place_pick.set_selected(default_for(&options.borrow()) as u32);
        {
            let (spaces, options, place_pick, fill) = (spaces.clone(), options.clone(), place_pick.clone(), fill.clone());
            space_pick.connect_selected_notify(move |p| {
                *options.borrow_mut() = place_options(&spaces[(p.selected() as usize).min(spaces.len() - 1)]);
                fill();
                place_pick.set_selected(default_for(&options.borrow()) as u32);
            });
        }
        // проект выбирается из зарегистрированных, а не набирается руками
        let project_names: Vec<String> = a
            .call("projects", json!({}))
            .ok()
            .map(|p| p["items"].as_array().into_iter().flatten().map(|i| text_of(i, "name")).filter(|n| !n.is_empty()).collect())
            .unwrap_or_default();
        let project_list: Vec<String> = std::iter::once("Без проекта".to_string()).chain(project_names).collect();
        let project = gtk4::DropDown::new(Some(gtk4::StringList::new(&project_list.iter().map(String::as_str).collect::<Vec<_>>())), gtk4::Expression::NONE);

        let grid = gtk4::Grid::new();
        grid.set_column_spacing(10);
        grid.set_row_spacing(8);
        for (i, (caption, widget)) in
            [("Пространство", space_pick.clone().upcast::<Widget>()), ("Колонка", place_pick.clone().upcast()), ("Проект", project.clone().upcast())]
                .into_iter()
                .enumerate()
        {
            let c = label(caption);
            c.add_css_class("muted");
            c.set_xalign(0.0);
            grid.attach(&c, 0, i as i32, 1, 1);
            widget.set_hexpand(true);
            grid.attach(&widget, 1, i as i32, 1, 1);
        }
        b.append(&grid);

        let buttons = row(8);
        buttons.set_halign(Align::End);
        let cancel = button("Отмена");
        cancel.add_css_class("outline");
        let create = button("Создать");
        create.add_css_class("main");
        let a1 = a.clone();
        cancel.connect_clicked(move |_| a1.close_modal());
        let (a2, day, kind) = (a.clone(), day.clone(), kind.clone());
        create.connect_clicked(move |_| {
            let space = text_of(&spaces[(space_pick.selected() as usize).min(spaces.len() - 1)], "id");
            let column = options.borrow().get(place_pick.selected() as usize).map(|o| o.0.clone()).unwrap_or_default();
            let mut args = json!({"space": space, "text": "Новая запись", "due": day, "kind": kind, "column": column});
            if let Some(name) = project_list.get(project.selected() as usize).filter(|_| project.selected() > 0) {
                args["project"] = json!(name);
            }
            a2.close_modal();
            a2.act_then("add_task", args, move |app, mut task| {
                task["space"] = json!(space);
                open_task(app, &task);
                // форма открыта поверх только что созданной записи: отмена её удалит, а не оставит «Новую запись»
                super::tasks::mark_fresh(app, &text_of(&task, "id"));
            });
        });
        buttons.append(&cancel);
        buttons.append(&create);
        b.append(&buttons);
    });
}

fn month_of(app: &App) -> (i32, u32) {
    let saved = app.flag("cal-ym");
    let parsed = saved.split_once('-').and_then(|(y, m)| Some((y.parse::<i32>().ok()?, m.parse::<u32>().ok()?))).filter(|(_, m)| (1..=12).contains(m));
    parsed.unwrap_or_else(|| {
        let now = Local::now().date_naive();
        (now.year(), now.month())
    })
}

/// Страница «Календарь»: заголовок и переходы по месяцам, сетка месяца, справа выбранный день.
pub fn page(app: &Rc<App>) -> Widget {
    let (year, month) = month_of(app);
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let chosen = Some(app.flag("cal-day")).filter(|d| !d.is_empty()).unwrap_or_else(|| today.clone());
    let filter = app.draft("cal-filter");
    let cal = load(app);
    let tasks = dated_from(&cal, &filter);
    let money = money_from(&cal, &filter);

    let page = column(0);
    let head = section_head("Календарь", tasks.len());
    let (a, day) = (app.clone(), chosen.clone());
    head.append(&section_add("Добавить задачу на выбранный день", move || add_on_day(&a, &day, "")));
    let spacer = column(0);
    spacer.set_hexpand(true);
    head.append(&spacer);
    let go = |by: i32| {
        let a = app.clone();
        move |_: &gtk4::Button| {
            let idx = year * 12 + month as i32 - 1 + by;
            a.set_flag("cal-ym", &format!("{:04}-{:02}", idx.div_euclid(12), idx.rem_euclid(12) + 1));
            a.redraw_page();
        }
    };
    let nav = row(8);
    nav.set_valign(Align::Center);
    let prev = button("‹");
    prev.add_css_class("outline");
    prev.set_tooltip_text(Some("Предыдущий месяц"));
    prev.connect_clicked(go(-1));
    let next = button("›");
    next.add_css_class("outline");
    next.set_tooltip_text(Some("Следующий месяц"));
    next.connect_clicked(go(1));
    let title = label(&format!("{} {year} г.", MONTHS[month as usize - 1]));
    title.add_css_class("cal-title");
    title.set_wrap(false);
    let now_btn = button("Сегодня");
    now_btn.add_css_class("outline");
    let a = app.clone();
    now_btn.connect_clicked(move |_| {
        a.set_flag("cal-ym", "");
        a.set_flag("cal-day", "");
        a.redraw_page();
    });
    let a = app.clone();
    let search = input(app, "cal-filter", "Все пространства · #тег", None);
    search.set_hexpand(false);
    search.set_width_chars(22);
    search.connect_activate(move |_| a.redraw_page());
    for w in [prev.upcast_ref::<Widget>(), title.upcast_ref(), next.upcast_ref(), now_btn.upcast_ref(), search.upcast_ref()] {
        nav.append(w);
    }
    head.append(&nav);
    page.append(&head);

    // сетка месяца: 7 колонок, недели с понедельника, соседние месяцы приглушены
    let grid = gtk4::Grid::new();
    grid.set_column_spacing(8);
    grid.set_row_spacing(8);
    grid.set_column_homogeneous(true);
    grid.set_row_homogeneous(false);
    grid.set_hexpand(true);
    for (i, d) in WEEKDAYS.iter().enumerate() {
        let l = label(d);
        l.add_css_class("field-caption");
        l.set_xalign(0.0);
        l.set_margin_start(8);
        grid.attach(&l, i as i32, 0, 1, 1);
    }
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or_default();
    let start = first - chrono::Duration::days(first.weekday().num_days_from_monday() as i64);
    let weeks = (first.weekday().num_days_from_monday() + days_in(year, month)).div_ceil(7);
    for cell in 0..weeks * 7 {
        let date = start + chrono::Duration::days(cell as i64);
        let key = date.format("%Y-%m-%d").to_string();
        let mut day_tasks: Vec<&Value> = tasks.iter().filter(|t| text_of(t, "due").starts_with(&key)).collect();
        day_tasks.sort_by_key(|t| (is_done(t), text_of(t, "due")));
        let btn = gtk4::Button::new();
        btn.add_css_class("cal-day");
        btn.set_size_request(-1, 96);
        btn.set_hexpand(true);
        if date.month() != month {
            btn.add_css_class("outside");
        }
        if key == today {
            btn.add_css_class("today");
        }
        if key == chosen {
            btn.add_css_class("chosen");
        }
        let inner = column(2);
        let number = label(&date.day().to_string());
        number.add_css_class("cal-number");
        number.set_xalign(0.0);
        inner.append(&number);
        let day_money: Vec<&Value> = money.iter().filter(|e| text_of(e, "date") == key).collect();
        for t in day_tasks.iter().take(2) {
            let time = text_of(t, "due").split('T').nth(1).map(|s| format!("{s} ")).unwrap_or_default();
            let chip = label(&format!("{time}{}", text_of(t, "title")));
            chip.add_css_class("cal-chip");
            chip.set_xalign(0.0);
            chip.set_wrap(false);
            chip.set_ellipsize(EllipsizeMode::End);
            if is_done(t) {
                chip.add_css_class("struck");
            }
            inner.append(&chip);
        }
        // деньги и часы: одна строка со счётом событий дня, подробности справа
        if !day_money.is_empty() {
            let chip = label(&format!("₽ {}", day_money.len()));
            chip.add_css_class("cal-chip");
            chip.add_css_class("cal-money");
            chip.set_xalign(0.0);
            chip.set_tooltip_text(Some(&day_money.iter().map(|e| money_line(e)).collect::<Vec<_>>().join("\n")));
            inner.append(&chip);
        }
        if day_tasks.len() > 2 {
            let more = label(&format!("Ещё {}", day_tasks.len() - 2));
            more.add_css_class("cal-chip");
            more.set_xalign(0.0);
            inner.append(&more);
        }
        btn.set_child(Some(&inner));
        let (a, ch) = (app.clone(), key.clone());
        btn.connect_clicked(move |_| {
            a.set_flag("cal-day", &ch);
            a.redraw_page();
        });
        grid.attach(&btn, (cell % 7) as i32, (cell / 7) as i32 + 1, 1, 1);
    }

    // справа выбранный день: дата, добавление, дела дня
    let side = column(10);
    side.add_css_class("panel-box");
    side.set_size_request(340, -1);
    side.set_margin_start(16);
    side.set_valign(Align::Start);
    let date = NaiveDate::parse_from_str(&chosen, "%Y-%m-%d").unwrap_or_default();
    let when = label(&format!(
        "{}, {} {}",
        crate::extras::WEEKDAYS_FULL[date.weekday().num_days_from_monday() as usize],
        date.day(),
        crate::extras::MONTHS_OF[date.month0() as usize]
    ));
    when.add_css_class("cal-title");
    when.set_xalign(0.0);
    side.append(&when);
    let buttons = gtk4::Grid::new();
    buttons.set_column_spacing(8);
    buttons.set_row_spacing(8);
    buttons.set_column_homogeneous(true);
    for (i, (key, name)) in super::tasks::KINDS.iter().enumerate() {
        let b = command_button(crate::icons::ADD, name);
        b.set_hexpand(true);
        b.set_width_request(-1);
        let (a, day, key) = (app.clone(), chosen.clone(), *key);
        b.connect_clicked(move |_| add_on_day(&a, &day, key));
        buttons.attach(&b, (i % 2) as i32, (i / 2) as i32, 1, 1);
    }
    side.append(&buttons);
    let mut mine: Vec<&Value> = tasks.iter().filter(|t| text_of(t, "due").starts_with(&chosen)).collect();
    mine.sort_by_key(|t| (is_done(t), text_of(t, "due")));
    if mine.is_empty() {
        let none = label("На этот день записей нет");
        none.add_css_class("muted");
        none.set_xalign(0.0);
        side.append(&none);
    }
    for t in mine {
        side.append(&card(app, t));
    }
    let day_money: Vec<&Value> = money.iter().filter(|e| text_of(e, "date") == chosen).collect();
    if !day_money.is_empty() {
        let caption = label("Деньги и часы");
        caption.add_css_class("field-caption");
        caption.set_xalign(0.0);
        side.append(&caption);
        for e in day_money {
            let line = label(&money_line(e));
            line.add_css_class("task-small");
            line.add_css_class("cal-money");
            line.set_xalign(0.0);
            line.set_wrap(true);
            side.append(&line);
        }
    }

    let body = row(16);
    body.append(&grid);
    body.append(&side);
    let scroll = gtk4::ScrolledWindow::builder().child(&body).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Automatic).build();
    page.append(&scroll);
    page.upcast()
}

/// Страница «Сегодня»: просроченные и сегодняшние дела всех пространств.
pub fn today(app: &Rc<App>) -> Widget {
    let today = Local::now().date_naive().format("%Y-%m-%d").to_string();
    let mut open: Vec<Value> = dated(app, "").into_iter().filter(|t| !is_done(t) && text_of(t, "due").get(..10).is_some_and(|d| d <= today.as_str())).collect();
    open.sort_by_key(|t| text_of(t, "due"));
    let page = column(0);
    page.append(&section_head("Сегодня", open.len()));
    if open.is_empty() {
        let none = label("На сегодня дел нет");
        none.add_css_class("muted");
        none.set_xalign(0.0);
        page.append(&none);
    }
    let list = column(0);
    for (caption, late) in [("Просрочено", true), ("Сегодня", false)] {
        let group: Vec<&Value> = open.iter().filter(|t| (text_of(t, "due").get(..10).unwrap_or("") < today.as_str()) == late).collect();
        if group.is_empty() {
            continue;
        }
        let head = label(caption);
        head.add_css_class("field-caption");
        head.set_xalign(0.0);
        head.set_margin_bottom(6);
        head.set_margin_top(if late { 0 } else { 12 });
        list.append(&head);
        for t in group {
            list.append(&card(app, t));
        }
    }
    let scroll = gtk4::ScrolledWindow::builder().child(&list).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    page.append(&scroll);
    page.upcast()
}
