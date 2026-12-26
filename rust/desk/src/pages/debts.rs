//! Долги.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Widget};
use serde_json::{json, Value};

use super::common::{input, live, parse_tags, run, short, sure, tag_line, tag_text};
use super::wish::money as money_in;
use crate::app::{button, column, label, row, text_of, App};

/// Страница «Долги».
pub fn page(app: &Rc<App>) -> Widget {
    live(app, "debts", "debts", 0, view)
}

/// Сумма с валютой.
fn fmt(value: f64, currency: &str) -> String {
    money_in(value, currency)
}

/// Число из поля записи.
fn amount(d: &Value, key: &str) -> f64 {
    d[key].as_f64().unwrap_or(0.0)
}

/// Содержимое страницы: форма добавления («мне должны» / «я должен»), списки долгов; просроченным считается долг с прошедшим сроком и ненулевым остатком; возвращённые вынесены в отдельный блок.
fn view(app: &Rc<App>, data: &Value) -> Widget {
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

    let page = column(12);
    page.add_css_class("block");
    let sums = row(12);
    for (title, dir) in [("Я должен", "out"), ("Мне должны", "in")] {
        let b = column(4);
        b.add_css_class("sum");
        b.set_hexpand(true);
        let t = label(title);
        t.add_css_class("muted");
        let v = label(&totals(dir));
        v.add_css_class("sum-value");
        b.append(&t);
        b.append(&v);
        sums.append(&b);
    }
    page.append(&sums);

    let add = {
        let app = app.clone();
        move |direction: &'static str| {
            let d = |k: &str| app.draft(k);
            let args = json!({"who": d("dwho"), "amount": d("damount"), "direction": direction, "note": d("dnote"), "due": d("ddue"), "tags": d("dtags")});
            run(&app, "add_debt", args, None, |app, done| {
                if done.is_some() {
                    app.clear_drafts(&["dwho", "damount", "dnote", "ddue", "dtags"]);
                }
            });
        }
    };
    let enter: Rc<dyn Fn()> = {
        let a = add.clone();
        Rc::new(move || a("out"))
    };
    let form1 = row(8);
    form1.append(&input(app, "dwho", "с кем: имя или организация", Some(enter.clone())));
    form1.append(&input(app, "damount", "сумма: 5000 ₽ или 30 $", Some(enter.clone())));
    let form2 = row(8);
    form2.append(&input(app, "dnote", "примечание", Some(enter.clone())));
    form2.append(&input(app, "ddue", "вернуть до: 2027-01-31", Some(enter.clone())));
    let (owe, owed) = (button("я должен"), button("мне должны"));
    owe.add_css_class("main");
    owed.add_css_class("soft");
    let a = add.clone();
    owe.connect_clicked(move |_| a("out"));
    let a = add.clone();
    owed.connect_clicked(move |_| a("in"));
    form2.append(&owe);
    form2.append(&owed);
    page.append(&form1);
    page.append(&form2);
    page.append(&input(app, "dtags", "теги: #проект #клиент", Some(enter)));

    for (title, dir) in [("Я должен", "out"), ("Мне должны", "in")] {
        let h = label(&title.to_uppercase());
        h.add_css_class("head4");
        page.append(&h);
        let list: Vec<&&Value> = open.iter().filter(|d| text_of(d, "direction") == dir).collect();
        if list.is_empty() {
            let l = label("Нет записей.");
            l.add_css_class("muted");
            page.append(&l);
        }
        for d in list {
            page.append(&debt_row(app, d, is_late(d)));
        }
    }
    if !closed.is_empty() {
        let h = label("ВОЗВРАЩЁННЫЕ");
        h.add_css_class("head4");
        page.append(&h);
        for d in closed {
            page.append(&debt_row(app, d, false));
        }
    }
    page.upcast()
}

/// Строка долга: с кем, остаток из суммы, срок; открывается форма: «внести возврат», «закрыть полностью», «дал ещё» / «занял ещё», изменение полей.
fn debt_row(app: &Rc<App>, d: &Value, late: bool) -> gtk4::Box {
    let id = text_of(d, "id");
    let mode = app.flag(&format!("debt-{id}"));
    let currency = text_of(d, "currency");
    let left = amount(d, "left");
    let line = column(6);
    line.add_css_class("line");

    let head = row(8);
    let who = label(&text_of(d, "who"));
    who.add_css_class("line-title");
    head.append(&who);
    if let Some(t) = tag_line(app, &d["tags"]) {
        head.append(&t);
    }
    let more: Vec<String> =
        d["more"].as_array().into_iter().flatten().map(|m| format!("{} {}", fmt(amount(m, "amount"), &currency), short(&text_of(m, "date")))).collect();
    let due = text_of(d, "due");
    let meta: Vec<String> = [
        text_of(d, "note"),
        format!("с {}", short(&text_of(d, "date"))),
        if more.is_empty() { String::new() } else { format!("добавлено: {}", more.join(", ")) },
        if due.is_empty() { String::new() } else { format!("{}{}", if late { "срок вышел " } else { "вернуть до " }, short(&due)) },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect();
    let m = label(&meta.join(" · "));
    m.add_css_class("muted");
    m.set_hexpand(true);
    head.append(&m);
    let sum = label(&fmt(left, &currency));
    sum.add_css_class("line-title");
    if late {
        sum.add_css_class("late-text");
    }
    head.append(&sum);
    if d["paid"].as_array().is_some_and(|p| !p.is_empty()) {
        let of = label(&format!("из {}", fmt(amount(d, "amount"), &currency)));
        of.add_css_class("muted");
        head.append(&of);
    }
    line.append(&head);
    if d["paid"].as_array().is_some_and(|p| !p.is_empty()) && amount(d, "amount") > 0.0 {
        let bar = gtk4::ProgressBar::new();
        bar.add_css_class("meter");
        bar.set_fraction(((amount(d, "amount") - left) / amount(d, "amount")).clamp(0.0, 1.0));
        line.append(&bar);
    }

    let set_mode = {
        let (app, id, d, mode) = (app.clone(), id.clone(), d.clone(), mode.clone());
        Rc::new(move |next: &str| {
            let key = format!("debt-{id}");
            app.clear_drafts(
                &["pay", "more", "ew", "ea", "en", "ed", "et"]
                    .iter()
                    .map(|k| format!("{k}{id}"))
                    .collect::<Vec<_>>()
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            );
            if !next.is_empty() && next != mode {
                app.set_flag(&key, next);
                if next == "edit" {
                    let mut dr = app.drafts.borrow_mut();
                    dr.insert(format!("ew{id}"), text_of(&d, "who"));
                    dr.insert(format!("ea{id}"), format!("{} {}", d["amount"], text_of(&d, "currency")));
                    dr.insert(format!("en{id}"), text_of(&d, "note"));
                    dr.insert(format!("ed{id}"), text_of(&d, "due"));
                    dr.insert(format!("et{id}"), tag_text(&d["tags"]));
                }
            } else {
                app.set_flag(&key, "");
            }
            app.redraw_page();
        })
    };
    let acts = row(4);
    let tab = |key: &str, text: &str| {
        let b = button(text);
        b.add_css_class("tab");
        if mode == key {
            b.add_css_class("on");
        }
        let (s, k) = (set_mode.clone(), key.to_string());
        b.connect_clicked(move |_| s(&k));
        b
    };
    if left > 0.0 {
        acts.append(&tab("pay", "вернули часть"));
        acts.append(&tab("more", if text_of(d, "direction") == "out" { "занял ещё" } else { "дал ещё" }));
    } else {
        let l = label("возвращён");
        l.add_css_class("muted");
        acts.append(&l);
    }
    acts.append(&tab("edit", "изменить"));
    let spacer = column(0);
    spacer.set_hexpand(true);
    acts.append(&spacer);
    let (a, did) = (app.clone(), id.clone());
    acts.append(&sure("удалить", "точно удалить?", move || super::common::run_plain(&a, "delete_debt", json!({"debt": did}), None)));
    line.append(&acts);

    let finish = {
        let s = set_mode.clone();
        move |ok: bool| {
            if ok {
                s("");
            }
        }
    };
    let go = |method: &'static str, args: Rc<dyn Fn() -> Value>| -> Rc<dyn Fn()> {
        let (a, f) = (app.clone(), finish.clone());
        Rc::new(move || {
            let f = f.clone();
            run(&a, method, args(), None, move |_, done| f(done.is_some()));
        })
    };
    let form = row(8);
    form.add_css_class("dform");
    match mode.as_str() {
        "pay" => {
            let (a, did) = (app.clone(), id.clone());
            let pay = go(
                "pay_debt",
                Rc::new({
                    let (a, did) = (a.clone(), did.clone());
                    move || json!({"debt": did, "amount": a.draft(&format!("pay{did}"))})
                }),
            );
            form.append(&input(app, &format!("pay{id}"), &format!("сколько вернули (осталось {})", fmt(left, &currency)), Some(pay.clone())));
            let ok = button("внести возврат");
            ok.add_css_class("main");
            let p = pay.clone();
            ok.connect_clicked(move |_| p());
            form.append(&ok);
            let all = button("закрыть полностью");
            all.add_css_class("soft");
            let full = go(
                "pay_debt",
                Rc::new({
                    let did = did.clone();
                    move || json!({"debt": did, "amount": left.to_string()})
                }),
            );
            all.connect_clicked(move |_| full());
            form.append(&all);
            line.append(&form);
        }
        "more" => {
            let (a, did) = (app.clone(), id.clone());
            let more = go(
                "more_debt",
                Rc::new({
                    let (a, did) = (a.clone(), did.clone());
                    move || json!({"debt": did, "amount": a.draft(&format!("more{did}"))})
                }),
            );
            form.append(&input(
                app,
                &format!("more{id}"),
                if text_of(d, "direction") == "out" { "сколько занял ещё" } else { "сколько дал ещё" },
                Some(more.clone()),
            ));
            let ok = button("записать");
            ok.add_css_class("main");
            ok.connect_clicked(move |_| more());
            form.append(&ok);
            line.append(&form);
        }
        "edit" => {
            let (a, did) = (app.clone(), id.clone());
            let save = go(
                "edit_debt",
                Rc::new(move || {
                    let g = |p: &str| a.draft(&format!("{p}{did}"));
                    json!({"debt": did, "who": g("ew"), "amount": g("ea"), "note": g("en"), "due": g("ed"), "tags": g("et")})
                }),
            );
            for (p, ph) in [("ew", "с кем"), ("ea", "вся сумма долга"), ("en", "примечание"), ("ed", "вернуть до: 2027-01-31"), ("et", "теги: #проект #клиент")]
            {
                form.append(&input(app, &format!("{p}{id}"), ph, Some(save.clone())));
            }
            let ok = button("сохранить");
            ok.add_css_class("main");
            ok.connect_clicked(move |_| save());
            form.append(&ok);
            form.set_halign(Align::Fill);
            line.append(&form);
        }
        _ => {}
    }
    let _ = parse_tags;
    line
}
