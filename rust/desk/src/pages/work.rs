//! Часы и счета.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Widget;
use serde_json::{json, Value};

use super::common::{input, live, run, run_plain, short, sure, tag_line};
use super::wish::money;
use crate::app::{button, column, label, row, text_of, App};

/// Страница «Часы и счета»; обновляется каждые 30 секунд.
pub fn page(app: &Rc<App>) -> Widget {
    live(app, "work", "work", 30, view)
}

/// Число из поля записи.
fn num(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap_or(0.0)
}

/// Часы дробным числом в «ч:мм».
fn hhmm(hours: f64) -> String {
    let m = (hours * 60.0).round() as i64;
    format!("{}:{:02}", m / 60, m % 60)
}

/// Содержимое страницы: клиенты с итогами, учёт часов (запуск таймера «▶ начать», «+ часы» задним числом) и счета («выставить счёт», «оплачен», «открыть», «отменить»).
fn view(app: &Rc<App>, data: &Value) -> Widget {
    let clients = data["clients"].as_array().cloned().unwrap_or_default();
    let running = &data["running"];
    let mut chosen = app.flag("work-client");
    if !clients.iter().any(|c| text_of(c, "id") == chosen) {
        chosen = if running.is_object() { text_of(running, "client") } else { clients.first().map(|c| text_of(c, "id")).unwrap_or_default() };
    }
    let current = clients.iter().find(|c| text_of(c, "id") == chosen).cloned();

    let page = row(16);
    page.set_valign(gtk4::Align::Start);
    let list = column(8);
    list.add_css_class("block");
    list.set_size_request(260, -1);
    let h = label("КЛИЕНТЫ");
    h.add_css_class("head4");
    list.append(&h);
    for c in &clients {
        let on = running.is_object() && text_of(running, "client") == text_of(c, "id");
        let b = button(&format!("{}{}", if on { "● " } else { "" }, text_of(c, "name")));
        b.add_css_class("tab");
        if text_of(c, "id") == chosen {
            b.add_css_class("on");
        }
        let (a, id) = (app.clone(), text_of(c, "id"));
        b.connect_clicked(move |_| {
            a.set_flag("work-client", &id);
            a.redraw_page();
        });
        list.append(&b);
    }
    let add: Rc<dyn Fn()> = {
        let a = app.clone();
        Rc::new(move || {
            let text = format!("{} {}", a.draft("cname").trim(), a.draft("crate").trim()).trim().to_string();
            run(&a, "client_add", json!({"text": text}), None, |app, done| {
                if let Some(key) = done {
                    if let Some(k) = key.as_str() {
                        app.set_flag("work-client", k);
                    }
                    app.clear_drafts(&["cname", "crate"]);
                }
            });
        })
    };
    list.append(&input(app, "cname", "название клиента", Some(add.clone())));
    list.append(&input(app, "crate", "ставка в час: 2000 ₽", Some(add.clone())));
    let addb = button("добавить клиента");
    addb.add_css_class("soft");
    addb.connect_clicked(move |_| add());
    list.append(&addb);
    page.append(&list);

    let main = column(8);
    main.add_css_class("block");
    main.set_hexpand(true);
    let Some(c) = current else {
        let h = label("УЧЁТ ЧАСОВ");
        h.add_css_class("head4");
        main.append(&h);
        let l = label("Клиентов пока нет. Введите название и ставку за час, затем запускайте таймер или записывайте часы вручную. По отработанным часам выставляются счета.");
        l.add_css_class("muted");
        l.set_wrap(true);
        l.set_xalign(0.0);
        main.append(&l);
        page.append(&main);
        return page.upcast();
    };
    let cid = text_of(&c, "id");
    let cur = text_of(&c, "currency");
    let head = row(8);
    let n = label(&text_of(&c, "name"));
    n.add_css_class("line-title");
    head.append(&n);
    if let Some(t) = tag_line(app, &json!([text_of(&c, "tag")])) {
        head.append(&t);
    }
    let rate = label(&format!("{}/ч", money(num(&c, "rate"), &cur)));
    rate.add_css_class("muted");
    rate.set_hexpand(true);
    rate.set_xalign(0.0);
    head.append(&rate);
    if !c["used"].as_bool().unwrap_or(false) {
        let (a, id) = (app.clone(), cid.clone());
        head.append(&sure("убрать", "точно убрать?", move || run_plain(&a, "client_remove", json!({"client": id}), None)));
    }
    main.append(&head);
    let stats = row(16);
    stats.append(&label(&format!("этот месяц {} · {}", hhmm(num(&c, "month_hours")), money(num(&c, "month_sum"), &cur))));
    for t in [
        format!("без счёта {} · {}", hhmm(num(&c, "open_hours")), money(num(&c, "open_sum"), &cur)),
        format!("ожидает оплаты {}", money(num(&c, "waiting"), &cur)),
    ] {
        let l = label(&t);
        l.add_css_class("muted");
        stats.append(&l);
    }
    main.append(&stats);

    let go = |method: &'static str| -> Rc<dyn Fn()> {
        let (a, id) = (app.clone(), cid.clone());
        Rc::new(move || {
            let args = if method == "timer_start" { json!({"client": id, "note": a.draft("note")}) } else { json!({"client": id, "text": a.draft("note")}) };
            run(&a, method, args, None, |app, done| {
                if done.is_some() {
                    app.clear_drafts(&["note"]);
                }
            });
        })
    };
    let (start, log) = (go("timer_start"), go("hours_log"));
    let form = row(8);
    form.append(&input(app, "note", "над чем работа #тег   ·   задним числом: 1.5 встреча", Some(start.clone())));
    let mine = running.is_object() && text_of(running, "client") == cid;
    let go_b = if mine {
        let b = button(&format!("■ стоп  {}", text_of(running, "spent")));
        let a = app.clone();
        b.connect_clicked(move |_| run_plain(&a, "timer_stop", json!({}), None));
        b
    } else {
        let b = button("▶ начать");
        b.connect_clicked(move |_| start());
        b
    };
    go_b.add_css_class("main");
    form.append(&go_b);
    let plus = button("+ часы");
    plus.add_css_class("soft");
    plus.connect_clicked(move |_| log());
    form.append(&plus);
    let bill = button("выставить счёт");
    bill.add_css_class("soft");
    let (a, id) = (app.clone(), cid.clone());
    bill.connect_clicked(move |_| run(&a, "invoice", json!({"client": id}), Some("Счёт сохранён"), |_, _| {}));
    form.append(&bill);
    main.append(&form);

    let entries: Vec<&Value> = data["entries"].as_array().into_iter().flatten().filter(|e| text_of(e, "client") == cid).take(14).collect();
    if !entries.is_empty() {
        let h = label("ЧАСЫ");
        h.add_css_class("head4");
        main.append(&h);
    }
    for e in entries {
        let line = row(8);
        line.add_css_class("line");
        let d = label(&short(&text_of(e, "start")));
        d.add_css_class("muted");
        line.append(&d);
        let s = label(&text_of(e, "spent"));
        s.add_css_class("line-title");
        line.append(&s);
        let note = text_of(e, "note");
        let nl = label(if note.is_empty() { "работа" } else { &note });
        nl.set_hexpand(true);
        nl.set_xalign(0.0);
        nl.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        line.append(&nl);
        let invoiced = !text_of(e, "invoice").is_empty() && !e["invoice"].is_null() && e["invoice"] != json!(false);
        let state = if e["end"].is_null() || text_of(e, "end").is_empty() {
            "идёт"
        } else if invoiced {
            "в счёте"
        } else {
            ""
        };
        let st = label(state);
        st.add_css_class("muted");
        line.append(&st);
        if !invoiced {
            let (a, id) = (app.clone(), e["id"].clone());
            line.append(&sure("×", "стереть?", move || run_plain(&a, "entry_remove", json!({"id": id}), None)));
        }
        main.append(&line);
    }
    let bills: Vec<&Value> = data["invoices"].as_array().into_iter().flatten().filter(|i| text_of(i, "client") == cid).take(8).collect();
    if !bills.is_empty() {
        let h = label("СЧЕТА");
        h.add_css_class("head4");
        main.append(&h);
    }
    for i in bills {
        let line = row(8);
        line.add_css_class("line");
        let d = label(&short(&text_of(i, "date")));
        d.add_css_class("muted");
        line.append(&d);
        let s = label(&money(num(i, "sum"), &text_of(i, "currency")));
        s.add_css_class("line-title");
        line.append(&s);
        let paid = text_of(i, "paid");
        let info = label(&format!("{} ч · {}", i["hours"], if paid.is_empty() { "ожидает оплаты".to_string() } else { format!("оплачен {}", short(&paid)) }));
        info.add_css_class("muted");
        info.set_hexpand(true);
        info.set_xalign(0.0);
        line.append(&info);
        let id = i["id"].clone();
        let open = button("открыть");
        let (a, idc) = (app.clone(), id.clone());
        open.connect_clicked(move |_| run_plain(&a, "invoice_open", json!({"id": idc}), None));
        line.append(&open);
        if paid.is_empty() {
            let ok = button("оплачен");
            ok.add_css_class("main");
            let (a, idc) = (app.clone(), id.clone());
            ok.connect_clicked(move |_| run_plain(&a, "invoice_paid", json!({"id": idc}), None));
            line.append(&ok);
            let (a, idc) = (app.clone(), id);
            line.append(&sure("отменить", "точно отменить?", move || run_plain(&a, "invoice_cancel", json!({"id": idc}), None)));
        }
        main.append(&line);
    }
    page.append(&main);
    page.upcast()
}
