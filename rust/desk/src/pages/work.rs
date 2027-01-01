//! Часы и счета.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Widget;
use serde_json::{json, Value};

use super::common::{input, live, run, run_plain, short, sure, tag_line};
use super::records::{section_head, Grid};
use super::wish::money;
use crate::app::{button, column, label, row, text_of, App};

/// Страница «Часы и счета»; обновляется каждые 30 секунд.
pub fn page(app: &Rc<App>) -> Widget {
    live(app, "work", "work", 30, view)
}

/// Число из поля записи.
fn num(v: &Value, k: &str) -> f64 {
    log::trace!("desk:pages/work::num({})", [chernila_core::journal::arg_json("v", v), chernila_core::journal::arg("k", &k)].join(", "));
    v[k].as_f64().unwrap_or(0.0)
}

/// Часы дробным числом в «ч:мм».
fn hhmm(hours: f64) -> String {
    log::trace!("desk:pages/work::hhmm({})", [chernila_core::journal::arg("hours", &hours)].join(", "));
    let m = (hours * 60.0).round() as i64;
    format!("{}:{:02}", m / 60, m % 60)
}

/// Содержимое страницы: клиенты с итогами, учёт часов (запуск таймера «▶ начать», «+ часы» задним числом) и счета («выставить счёт», «оплачен», «открыть», «отменить»).
fn view(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/work::view({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let clients = data["clients"].as_array().cloned().unwrap_or_default();
    let running = &data["running"];
    let mut chosen = app.flag("work-client");
    if !clients.iter().any(|c| text_of(c, "id") == chosen) {
        chosen = if running.is_object() { text_of(running, "client") } else { clients.first().map(|c| text_of(c, "id")).unwrap_or_default() };
    }
    let current = clients.iter().find(|c| text_of(c, "id") == chosen).cloned();

    let outer = column(16);
    let body = row(16);
    // на узком окне клиенты и учёт часов идут друг под другом
    let compact = !matches!(app.flag("layout").as_str(), "" | "wide");
    if compact {
        body.set_orientation(gtk4::Orientation::Vertical);
    }
    body.set_valign(gtk4::Align::Start);
    outer.append(&body);
    let list = column(8);
    list.add_css_class("block");
    list.set_size_request(if compact { -1 } else { 260 }, -1);
    list.append(&section_head("Клиенты", clients.len()));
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
    body.append(&list);

    let main = column(8);
    main.add_css_class("block");
    main.set_hexpand(true);
    let Some(c) = current else {
        main.append(&section_head("Учёт часов", 0));
        let l = label("Клиентов пока нет. Введите название и ставку за час, затем запускайте таймер или записывайте часы вручную. По отработанным часам выставляются счета.");
        l.add_css_class("muted");
        l.set_wrap(true);
        l.set_xalign(0.0);
        main.append(&l);
        body.append(&main);
        return outer.upcast();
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

    // сводка над данными: три равных блока
    let stats = row(12);
    stats.set_homogeneous(true);
    for (title, value) in [
        ("Этот месяц", format!("{} · {}", hhmm(num(&c, "month_hours")), money(num(&c, "month_sum"), &cur))),
        ("Без счёта", format!("{} · {}", hhmm(num(&c, "open_hours")), money(num(&c, "open_sum"), &cur))),
        ("Ожидает оплаты", money(num(&c, "waiting"), &cur)),
    ] {
        let b = column(4);
        b.add_css_class("sum");
        let t = label(title);
        t.add_css_class("field-caption");
        let v = label(&value);
        v.add_css_class("sum-value");
        v.set_wrap(false);
        b.append(&t);
        b.append(&v);
        stats.append(&b);
    }
    outer.prepend(&stats);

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
    let entries: Vec<&Value> = data["entries"].as_array().into_iter().flatten().filter(|e| text_of(e, "client") == cid).take(14).collect();
    main.append(&section_head("Учёт часов", entries.len()));
    let form = row(8);
    form.add_css_class("line");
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

    if !entries.is_empty() {
        let grid = Grid::sized(96, 44).adaptive(app);
        let table = grid.surface();
        table.append(&grid.head(&["Работа", "Дата", "Часы"], "Состояние"));
        for e in entries {
            let note = text_of(e, "note");
            let work = cell(if note.is_empty() { "работа" } else { &note }, true);
            let date = cell(&short(&text_of(e, "start")), false);
            let spent = cell(&text_of(e, "spent"), false);
            let invoiced = !text_of(e, "invoice").is_empty() && !e["invoice"].is_null() && e["invoice"] != json!(false);
            let state = if e["end"].is_null() || text_of(e, "end").is_empty() {
                "идёт"
            } else if invoiced {
                "в счёте"
            } else {
                ""
            };
            let acts = row(8);
            if !invoiced {
                let (a, id) = (app.clone(), e["id"].clone());
                acts.append(&sure("×", "стереть?", move || run_plain(&a, "entry_remove", json!({"id": id}), None)));
            }
            table.append(&grid.line("rec-row", &[work.upcast_ref(), date.upcast_ref(), spent.upcast_ref()], cell(state, false).upcast_ref(), &acts));
        }
        main.append(&table);
    }

    let bills: Vec<&Value> = data["invoices"].as_array().into_iter().flatten().filter(|i| text_of(i, "client") == cid).take(8).collect();
    let head = section_head("Счета", bills.len());
    head.add_css_class("next-section");
    main.append(&head);
    if bills.is_empty() {
        let l = label("Счетов пока нет.");
        l.add_css_class("muted");
        l.set_xalign(0.0);
        main.append(&l);
    } else {
        let grid = Grid::sized(150, 250).adaptive(app);
        let table = grid.surface();
        table.append(&grid.head(&["Счёт", "Дата", "Сумма"], "Статус"));
        for i in bills {
            let paid = text_of(i, "paid");
            let title = cell(&format!("{} ч", i["hours"]), true);
            let date = cell(&short(&text_of(i, "date")), false);
            let sum = cell(&money(num(i, "sum"), &text_of(i, "currency")), false);
            let status = cell(&if paid.is_empty() { "● ожидает оплаты".to_string() } else { format!("● оплачен {}", short(&paid)) }, false);
            status.add_css_class(if paid.is_empty() { "check-state" } else { "on-state" });
            status.add_css_class("status-text");
            let id = i["id"].clone();
            let acts = row(8);
            let open = button("открыть");
            open.add_css_class("outline");
            let (a, idc) = (app.clone(), id.clone());
            open.connect_clicked(move |_| run_plain(&a, "invoice_open", json!({"id": idc}), None));
            acts.append(&open);
            if paid.is_empty() {
                let ok = button("оплачен");
                ok.add_css_class("main");
                let (a, idc) = (app.clone(), id.clone());
                ok.connect_clicked(move |_| run_plain(&a, "invoice_paid", json!({"id": idc}), None));
                acts.append(&ok);
                let (a, idc) = (app.clone(), id);
                acts.append(&sure("отменить", "точно отменить?", move || run_plain(&a, "invoice_cancel", json!({"id": idc}), None)));
            }
            table.append(&grid.line("rec-row", &[title.upcast_ref(), date.upcast_ref(), sum.upcast_ref()], status.upcast_ref(), &acts));
        }
        main.append(&table);
    }
    body.append(&main);
    outer.upcast()
}

/// Ячейка таблицы: короткий текст; первая колонка заметнее.
fn cell(text: &str, strong: bool) -> gtk4::Label {
    log::trace!("desk:pages/work::cell({})", [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("strong", &strong)].join(", "));
    let l = label(text);
    l.add_css_class(if strong { "record-name" } else { "record-sub" });
    l.set_xalign(0.0);
    l.set_wrap(false);
    l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    l
}
