//! Долги.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{glib, Align, DropDown, Widget};
use serde_json::{json, Value};

use super::common::{dialog_head, error_line, field, form_grid, input, live_fixed, short, submitter, sure, tag_line, tag_text};
use super::records::{section_add, section_head};
use super::wish::money as money_in;
use crate::app::{button, column, label, row, text_of, App};

/// Страница «Долги».
pub fn page(app: &Rc<App>) -> Widget {
    live_fixed(app, "debts", "debts", 0, view)
}

/// После записи показать новый остаток, даже если на странице остался фокус в поле ввода.
fn change(app: &Rc<App>, method: &str, args: Value, success: &'static str, finish: impl FnOnce(&Rc<App>) + 'static) {
    log::trace!(
        "desk:pages/debts::change({})",
        [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", &args), chernila_core::journal::arg("success", &success)]
            .join(", ")
    );
    app.call_bg(method, args, move |app, done| {
        if let Err(message) = done {
            app.fail(&message);
            return;
        }
        refresh(app, success, finish);
    });
}

fn refresh(app: &Rc<App>, success: &'static str, finish: impl FnOnce(&Rc<App>) + 'static) {
    log::trace!("desk:pages/debts::refresh({})", [chernila_core::journal::arg("success", &success)].join(", "));
    app.call_bg("debts", json!({}), move |app, debts| {
        match debts {
            Ok(debts) => {
                app.cache.borrow_mut().insert("debts".into(), debts);
                app.toast(success, false);
            }
            Err(message) => app.fail(&message),
        }
        finish(app);
        if app.page_name() == "debts" {
            app.redraw_page();
        }
        app.refresh_alerts();
    });
}

/// Сумма с валютой.
fn fmt(value: f64, currency: &str) -> String {
    log::trace!("desk:pages/debts::fmt({})", [chernila_core::journal::arg("value", &value), chernila_core::journal::arg("currency", &currency)].join(", "));
    money_in(value, currency)
}

/// Сумма для поля ввода: «2000», а не «2000.0».
fn plain(value: f64) -> String {
    log::trace!("desk:pages/debts::plain({})", [chernila_core::journal::arg("value", &value)].join(", "));
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

/// Число из поля записи.
fn amount(d: &Value, key: &str) -> f64 {
    log::trace!("desk:pages/debts::amount({})", [chernila_core::journal::arg_json("d", d), chernila_core::journal::arg("key", &key)].join(", "));
    d[key].as_f64().unwrap_or(0.0)
}

/// Сводка и списки долгов. Форма новой записи открывается по кнопке.
fn view(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/debts::view({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let items = data.as_array().cloned().unwrap_or_default();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let is_late = |d: &Value| !text_of(d, "due").is_empty() && amount(d, "left") > 0.0 && text_of(d, "due") < today;
    let mut open: Vec<&Value> = items.iter().filter(|d| amount(d, "left") > 0.0).collect();
    open.sort_by(|a, b| is_late(b).cmp(&is_late(a)).then(amount(b, "left").total_cmp(&amount(a, "left"))));
    let closed: Vec<&Value> = items.iter().filter(|d| amount(d, "left") <= 0.0).collect();
    let totals = |direction: &str| {
        let mut by: Vec<(String, f64)> = Vec::new();
        for d in open.iter().filter(|d| text_of(d, "direction") == direction) {
            let c = text_of(d, "currency");
            match by.iter_mut().find(|(k, _)| *k == c) {
                Some((_, v)) => *v += amount(d, "left"),
                None => by.push((c, amount(d, "left"))),
            }
        }
        if by.is_empty() {
            "—".to_string()
        } else {
            by.iter().map(|(c, v)| fmt(*v, c)).collect::<Vec<_>>().join(" · ")
        }
    };

    let page = column(14);
    let toolbar = section_head("Долги", open.len());
    toolbar.add_css_class("tight");
    let a = app.clone();
    toolbar.append(&section_add("Добавить запись", move || add_debt(&a)));
    page.append(&toolbar);
    let sums = row(12);
    sums.set_homogeneous(true);
    for (title, dir) in [("Мне должны", "in"), ("Я должен", "out")] {
        let b = column(4);
        b.add_css_class("sum");
        let t = label(title);
        t.add_css_class("field-caption");
        let v = label(&totals(dir));
        v.add_css_class("sum-value");
        b.append(&t);
        b.append(&v);
        let hint = label("Открытые обязательства");
        hint.add_css_class("field-caption");
        b.append(&hint);
        sums.append(&b);
    }
    page.append(&sums);

    let list_panel = column(10);
    list_panel.add_css_class("block");
    for (title, dir) in [("Я должен", "out"), ("Мне должны", "in")] {
        let h = label(&title.to_uppercase());
        h.add_css_class("debt-group");
        list_panel.append(&h);
        let list: Vec<&&Value> = open.iter().filter(|d| text_of(d, "direction") == dir).collect();
        if list.is_empty() {
            let l = label("Нет записей.");
            l.add_css_class("muted");
            list_panel.append(&l);
        }
        for d in list {
            list_panel.append(&debt_row(app, d, is_late(d)));
        }
    }
    if !closed.is_empty() {
        let h = label("ВОЗВРАЩЁННЫЕ");
        h.add_css_class("debt-group");
        list_panel.append(&h);
        for d in closed {
            list_panel.append(&debt_row(app, d, false));
        }
    }
    // шапка и сводки стоят на месте, прокручиваются только записи; место в списке запоминается между перерисовками
    let scroll = gtk4::ScrolledWindow::builder().child(&list_panel).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    let at = app.flag("debts-scroll").parse::<f64>().unwrap_or(0.0);
    let adj = scroll.vadjustment();
    glib::idle_add_local_once(glib::clone!(
        #[weak]
        adj,
        move || adj.set_value(at)
    ));
    let a = app.clone();
    adj.connect_value_changed(move |v| a.set_flag("debts-scroll", &v.value().to_string()));
    page.set_vexpand(true);
    page.append(&scroll);
    page.upcast()
}

fn add_debt(app: &Rc<App>) {
    const DRAFTS: [&str; 5] = ["dwho", "damount", "dnote", "ddue", "dtags"];
    let a = app.clone();
    app.modal(move |panel| {
        let x = a.clone();
        panel.append(&dialog_head("Добавить запись", move || {
            x.clear_drafts(&DRAFTS);
            x.close_modal();
        }));
        let direction = DropDown::from_strings(&["Я должен", "Мне должны"]);
        let error = error_line();
        let save = {
            let (app, direction) = (a.clone(), direction.clone());
            let args = move || {
                let d = |k: &str| app.draft(k);
                json!({"who": d("dwho"), "amount": d("damount"), "direction": if direction.selected() == 1 { "in" } else { "out" },
                    "note": d("dnote"), "due": d("ddue"), "tags": d("dtags")})
            };
            submitter(&a, &error, "add_debt", args, |app| {
                app.clear_drafts(&DRAFTS);
                refresh(app, "Долг добавлен", |_| {});
            })
        };
        let grid = form_grid();
        let entry = |key, hint| input(&a, key, hint, Some(save.clone()));
        grid.attach(&field("Название", &entry("dwho", "Имя или организация")), 0, 0, 2, 1);
        grid.attach(&field("Направление", &direction), 0, 1, 1, 1);
        grid.attach(&field("Сумма", &entry("damount", "5000 ₽ или 30 $")), 1, 1, 1, 1);
        grid.attach(&field("Срок", &entry("ddue", "ГГГГ-ММ-ДД")), 0, 2, 1, 1);
        grid.attach(&field("Теги", &entry("dtags", "#проект #клиент")), 1, 2, 1, 1);
        grid.attach(&field("Примечание", &entry("dnote", "Необязательно")), 0, 3, 2, 1);
        panel.append(&grid);
        panel.append(&error);
        let actions = row(8);
        actions.set_halign(Align::End);
        let cancel = button("Отмена");
        cancel.connect_clicked(move |_| {
            a.clear_drafts(&DRAFTS);
            a.close_modal();
        });
        actions.append(&cancel);
        let add = button("Сохранить");
        add.add_css_class("main");
        add.connect_clicked(move |_| save());
        actions.append(&add);
        panel.append(&actions);
    });
}

/// Окно правки долга: название, направление, вся сумма, срок, теги, примечание; удаление со вторым нажатием.
fn edit_debt_dialog(app: &Rc<App>, d: &Value) {
    log::debug!("desk:pages/debts::edit_debt_dialog({})", [chernila_core::journal::arg_json("d", d)].join(", "));
    let id = text_of(d, "id");
    let (a, d) = (app.clone(), d.clone());
    app.modal(move |panel| {
        let x = a.clone();
        panel.append(&dialog_head("Редактирование", move || x.close_modal()));
        let make = |text: &str, hint: &str| gtk4::Entry::builder().text(text).placeholder_text(hint).hexpand(true).build();
        let who = make(&text_of(&d, "who"), "Имя или организация");
        let sum = make(&format!("{} {}", plain(amount(&d, "amount")), text_of(&d, "currency")), "5000 ₽ или 30 $");
        let due = make(&text_of(&d, "due"), "ГГГГ-ММ-ДД, например 2027-01-31");
        let tags = make(&tag_text(&d["tags"]), "#проект #клиент");
        let note = make(&text_of(&d, "note"), "Необязательно");
        let direction = DropDown::from_strings(&["Я должен", "Мне должны"]);
        direction.set_selected(if d["direction"] == "in" { 1 } else { 0 });
        let error = error_line();
        let save = {
            let (id, who, sum, due, tags, note, direction) = (id.clone(), who.clone(), sum.clone(), due.clone(), tags.clone(), note.clone(), direction.clone());
            let args = move || {
                json!({"debt": id, "who": who.text().to_string(), "amount": sum.text().to_string(),
                    "direction": if direction.selected() == 1 { "in" } else { "out" },
                    "due": due.text().to_string(), "tags": tags.text().to_string(), "note": note.text().to_string()})
            };
            submitter(&a, &error, "edit_debt", args, |app| refresh(app, "Изменения сохранены", |_| {}))
        };
        for e in [&who, &sum, &due, &tags, &note] {
            let s = save.clone();
            e.connect_activate(move |_| s());
        }
        let grid = form_grid();
        grid.attach(&field("Название", &who), 0, 0, 2, 1);
        grid.attach(&field("Направление", &direction), 0, 1, 1, 1);
        grid.attach(&field("Вся сумма долга", &sum), 1, 1, 1, 1);
        grid.attach(&field("Срок", &due), 0, 2, 1, 1);
        grid.attach(&field("Теги", &tags), 1, 2, 1, 1);
        grid.attach(&field("Примечание", &note), 0, 3, 2, 1);
        panel.append(&grid);
        panel.append(&error);
        let actions = row(8);
        let (x, did) = (a.clone(), id.clone());
        let delete = sure("✕ Удалить", "Подтвердить удаление?", move || {
            change(&x, "delete_debt", json!({"debt": did}), "Долг удалён", |app| app.close_modal())
        });
        delete.add_css_class("debt-delete");
        actions.append(&delete);
        let spacer = column(0);
        spacer.set_hexpand(true);
        actions.append(&spacer);
        let cancel = button("Отмена");
        let x = a.clone();
        cancel.connect_clicked(move |_| x.close_modal());
        let ok = button("Сохранить");
        ok.add_css_class("main");
        ok.connect_clicked(move |_| save());
        actions.append(&cancel);
        actions.append(&ok);
        panel.append(&actions);
        who.grab_focus();
    });
}

/// Окно операции по долгу: «погасить часть» / «вернули часть» или «занять ещё» / «дать ещё».
/// Показывает остаток до и после, сумма с кнопкой «Весь остаток» (только для погашения) и необязательное примечание.
fn amount_dialog(app: &Rc<App>, d: &Value, more: bool) {
    log::trace!("desk:pages/debts::amount_dialog({})", [chernila_core::journal::arg_json("d", d), chernila_core::journal::arg("more", &more)].join(", "));
    let id = text_of(d, "id");
    let currency = text_of(d, "currency");
    let left = amount(d, "left");
    let outgoing = d["direction"] == "out";
    let name = if more {
        if outgoing {
            "Занять ещё"
        } else {
            "Дать ещё"
        }
    } else if outgoing {
        "Погасить часть"
    } else {
        "Вернули часть"
    };
    let (a, who) = (app.clone(), text_of(d, "who"));
    app.modal(move |panel| {
        let x = a.clone();
        panel.append(&dialog_head(name, move || x.close_modal()));
        let who = label(&who);
        who.add_css_class("line-title");
        who.set_xalign(0.0);
        panel.append(&who);

        let cards = row(12);
        cards.set_homogeneous(true);
        let card = |caption: &str, value: &str| {
            let b = column(4);
            b.add_css_class("sum");
            let c = label(caption);
            c.add_css_class("field-caption");
            let v = label(value);
            v.add_css_class("sum-value");
            b.append(&c);
            b.append(&v);
            (b, v)
        };
        let (now, _) = card("Текущий остаток", &fmt(left, &currency));
        let (next, after) = card("После операции", &fmt(left, &currency));
        cards.append(&now);
        cards.append(&next);
        panel.append(&cards);

        let sum = gtk4::Entry::builder().placeholder_text("Сумма").hexpand(true).build();
        let note = gtk4::Entry::builder().placeholder_text("Например, перевод или наличные").hexpand(true).build();
        // остаток после операции пересчитывается по мере набора
        let cur = currency.clone();
        sum.connect_changed(move |e| {
            let typed: String = e.text().chars().filter(|c| !c.is_whitespace()).collect::<String>().replace(',', ".");
            let typed = typed.trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').to_string();
            let value = typed.parse::<f64>().ok().filter(|v| *v > 0.0);
            let shown = match value {
                Some(v) if more => left + v,
                Some(v) => (left - v).max(0.0),
                None => left,
            };
            after.set_text(&fmt(shown, &cur));
        });
        let line = row(10);
        line.append(&sum);
        if !more {
            let all = button("Весь остаток");
            all.add_css_class("soft");
            let (s, text) = (sum.clone(), plain(left));
            all.connect_clicked(move |_| s.set_text(&text));
            line.append(&all);
        }
        panel.append(&field(&format!("Сумма, {currency}"), &line));
        panel.append(&field("Примечание (необязательно)", &note));
        let error = error_line();
        panel.append(&error);

        let save = {
            let (id, sum, note) = (id.clone(), sum.clone(), note.clone());
            let args = move || json!({"debt": id, "amount": sum.text().to_string(), "note": note.text().to_string()});
            submitter(&a, &error, if more { "more_debt" } else { "pay_debt" }, args, move |app| {
                refresh(app, if more { "Сумма добавлена" } else { "Платёж записан" }, |_| {})
            })
        };
        for e in [&sum, &note] {
            let s = save.clone();
            e.connect_activate(move |_| s());
        }
        let actions = row(8);
        actions.set_halign(Align::End);
        let cancel = button("Отмена");
        let x = a.clone();
        cancel.connect_clicked(move |_| x.close_modal());
        let ok = button(name);
        ok.add_css_class("main");
        ok.connect_clicked(move |_| save());
        actions.append(&cancel);
        actions.append(&ok);
        panel.append(&actions);
        sum.grab_focus();
    });
}

/// Строка долга: с кем, остаток из суммы, срок; открывается форма: «внести возврат», «закрыть полностью», «дал ещё» / «занял ещё», изменение полей.
fn debt_row(app: &Rc<App>, d: &Value, late: bool) -> gtk4::Box {
    log::trace!("desk:pages/debts::debt_row({})", [chernila_core::journal::arg_json("d", d), chernila_core::journal::arg("late", &late)].join(", "));
    let id = text_of(d, "id");
    let currency = text_of(d, "currency");
    let left = amount(d, "left");
    let line = column(6);
    line.add_css_class("line");
    line.add_css_class("debt-row");

    let head = row(12);
    let identity = row(10);
    identity.set_hexpand(true);
    let who = label(&text_of(d, "who"));
    who.add_css_class("line-title");
    if let Ok(date) = chrono::NaiveDate::parse_from_str(&text_of(d, "date"), "%Y-%m-%d") {
        who.set_tooltip_text(Some(&format!("Дата записи: {}", date.format("%d.%m.%Y"))));
    }
    identity.append(&who);
    let due = text_of(d, "due");
    if !due.is_empty() {
        let date = chrono::NaiveDate::parse_from_str(&due, "%Y-%m-%d").map_or_else(|_| due.clone(), |d| d.format("%d.%m.%Y").to_string());
        let deadline = label(&format!("{} {date}", if late { "Просрочен с" } else { "до" }));
        deadline.add_css_class(if late { "late-text" } else { "muted" });
        deadline.set_tooltip_text(Some(&due));
        identity.append(&deadline);
    }
    if let Some(t) = tag_line(app, &d["tags"]) {
        identity.append(&t);
    }
    head.append(&identity);
    let sum = label(&fmt(left, &currency));
    sum.add_css_class("debt-balance");
    sum.set_wrap(false);
    head.append(&sum);
    let has_payments = d["paid"].as_array().is_some_and(|p| !p.is_empty());
    if has_payments {
        let of = label(&format!("из {}", fmt(amount(d, "amount"), &currency)));
        of.add_css_class("muted");
        of.set_wrap(false);
        head.append(&of);
    }
    line.append(&head);
    let more: Vec<String> =
        d["more"].as_array().into_iter().flatten().map(|m| format!("{} {}", fmt(amount(m, "amount"), &currency), short(&text_of(m, "date")))).collect();
    let meta: Vec<String> = [text_of(d, "note"), if more.is_empty() { String::new() } else { format!("добавлено: {}", more.join(", ")) }]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    if !meta.is_empty() {
        let m = label(&meta.join(" · "));
        m.add_css_class("muted");
        line.append(&m);
    }
    if has_payments && amount(d, "amount") > 0.0 {
        let bar = gtk4::ProgressBar::new();
        bar.add_css_class("meter");
        bar.set_fraction(((amount(d, "amount") - left) / amount(d, "amount")).clamp(0.0, 1.0));
        line.append(&bar);
    }

    let acts = row(4);
    acts.add_css_class("debt-actions");
    let open = |icon: &'static str, text: &str, more: bool| {
        let b = crate::icons::icon_button(icon, text);
        b.add_css_class("tab");
        let (a, dd) = (app.clone(), d.clone());
        b.connect_clicked(move |_| {
            let (a, dd) = (a.clone(), dd.clone());
            glib::idle_add_local_once(move || amount_dialog(&a, &dd, more));
        });
        b
    };
    let outgoing = d["direction"] == "out";
    if left > 0.0 {
        acts.append(&open(crate::icons::ADD, if outgoing { "Занять ещё" } else { "Дать ещё" }, true));
        acts.append(&open(crate::icons::CHECK, if outgoing { "Погасить часть" } else { "Вернули часть" }, false));
    } else {
        let l = label("возвращён");
        l.add_css_class("muted");
        acts.append(&l);
    }
    let edit = crate::icons::icon_button(crate::icons::EDIT, "Редактировать");
    edit.add_css_class("tab");
    let (a, dd) = (app.clone(), d.clone());
    edit.connect_clicked(move |_| {
        let (a, dd) = (a.clone(), dd.clone());
        glib::idle_add_local_once(move || edit_debt_dialog(&a, &dd));
    });
    acts.append(&edit);
    let spacer = column(0);
    spacer.set_hexpand(true);
    acts.append(&spacer);
    let (a, did) = (app.clone(), id.clone());
    let delete =
        sure("✕ Удалить", "Подтвердить удаление?", move || change(&a, "delete_debt", json!({"debt": did}), "Долг удалён", |_| {}));
    delete.add_css_class("debt-delete");
    acts.append(&delete);
    line.append(&acts);
    line
}
