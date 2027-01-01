//! «Диск»: сколько места занимают домашняя папка и её кэши. Считает ядро (`chernila_core::disk`), страница только показывает.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{ScrolledWindow, Widget};
use serde_json::{json, Value};

use super::system::{meter, size};
use crate::app::{button, clear, column, label, row, App};
use crate::state;

/// Ключ в памяти стола, где лежит последний отчёт.
const KEY: &str = "disk";
/// Отчёт старше этого считается устаревшим и при открытии страницы пересчитывается (секунды).
const STALE: i64 = 600;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn bytes(v: &Value, key: &str) -> f64 {
    log::trace!("desk:pages/disk::bytes({})", [chernila_core::journal::arg_json("v", v), chernila_core::journal::arg("key", &key)].join(", "));
    v[key].as_u64().map_or(0.0, |b| b as f64)
}

/// Блок «Диск» для страницы «Система». Показывает прошлый отчёт сразу, свежий считает в фоне.
pub fn view(app: &Rc<App>) -> Widget {
    let holder = column(10);
    holder.add_css_class("block");
    let scroll = ScrolledWindow::builder().child(&holder).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    draw(app, &holder);
    let fresh = state::get(KEY).is_some_and(|r| now() - r["at"].as_i64().unwrap_or(0) < STALE);
    if !fresh {
        recount(app, &holder);
    }
    scroll.upcast()
}

/// Запустить подсчёт в фоне; пока он идёт, повторно не запускается.
fn recount(app: &Rc<App>, holder: &gtk4::Box) {
    if app.flag("disk-busy") == "1" {
        return;
    }
    app.set_flag("disk-busy", "1");
    draw(app, holder);
    let h = holder.clone();
    app.call_bg("disk", json!({}), move |app, done| {
        app.set_flag("disk-busy", "");
        match done {
            Ok(mut report) => {
                report["at"] = json!(now());
                if let Err(e) = state::put(KEY, report) {
                    log::warn!("disk report could not be cached: {e:?}");
                }
            }
            Err(e) => app.fail(&e),
        }
        // страницу могли уже закрыть
        if h.root().is_some() {
            draw(app, &h);
        }
    });
}

fn draw(app: &Rc<App>, holder: &gtk4::Box) {
    clear(holder);
    let head = |text: &str| {
        let l = label(&text.to_uppercase());
        l.add_css_class("head4");
        l
    };
    holder.append(&head("диск и кэши"));
    let busy = app.flag("disk-busy") == "1";
    let Some(report) = state::get(KEY) else {
        holder.append(&muted(if busy {
            "Считаю размеры… это может занять до минуты."
        } else {
            "Размеры ещё не посчитаны."
        }));
        return;
    };

    let (total, free) = (bytes(&report["fs"], "total"), bytes(&report["fs"], "free"));
    let used = (total - free).max(0.0);
    holder.append(&meter("раздел с домашней папкой", if total > 0.0 { used / total } else { 0.0 }, &format!("занято {} из {}", size(used), size(total))));
    let home = bytes(&report, "home");
    holder.append(&meter("домашняя папка", if total > 0.0 { home / total } else { 0.0 }, &size(home)));
    holder.append(&muted(&format!("свободно {}", size(free))));

    holder.append(&head("самое большое в домашней папке"));
    for item in report["entries"].as_array().into_iter().flatten() {
        holder.append(&entry(item, home));
    }
    for group in report["groups"].as_array().into_iter().flatten() {
        let total = bytes(group, "bytes");
        holder.append(&head(&format!("{} · {}", group["name"].as_str().unwrap_or(""), size(total))));
        for item in group["items"].as_array().into_iter().flatten() {
            holder.append(&entry(item, total));
        }
    }
    let system = report["system"].as_array().cloned().unwrap_or_default();
    if !system.is_empty() {
        holder.append(&head("вне домашней папки"));
        for item in &system {
            holder.append(&entry(item, bytes(&report["fs"], "total").max(1.0)));
        }
    }

    let foot = row(8);
    let ago = (now() - report["at"].as_i64().unwrap_or(0)).max(0);
    let took = report["seconds"].as_f64().unwrap_or(0.0);
    let info = muted(&format!("посчитано {} назад, за {took:.0} с", duration(ago)));
    info.set_hexpand(true);
    foot.append(&info);
    let again = button(if busy { "считаю…" } else { "↻ пересчитать" });
    again.add_css_class("soft");
    again.set_sensitive(!busy);
    let (a, h) = (app.clone(), holder.clone());
    again.connect_clicked(move |_| recount(&a, &h));
    foot.append(&again);
    holder.append(&foot);
}

/// Строка списка: название, размер и полоса относительно `whole`.
fn entry(item: &Value, whole: f64) -> gtk4::Box {
    log::trace!("desk:pages/disk::entry({})", [chernila_core::journal::arg_json("item", item), chernila_core::journal::arg("whole", &whole)].join(", "));
    let b = bytes(item, "bytes");
    meter(item["name"].as_str().unwrap_or(""), if whole > 0.0 { b / whole } else { 0.0 }, &size(b))
}

fn muted(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/disk::muted({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = label(text);
    l.add_css_class("muted");
    l
}

/// «5 мин», «2 ч», «меньше минуты».
fn duration(seconds: i64) -> String {
    log::trace!("desk:pages/disk::duration({})", [chernila_core::journal::arg("seconds", &seconds)].join(", "));
    match seconds {
        s if s < 60 => "меньше минуты".into(),
        s if s < 3600 => format!("{} мин", s / 60),
        s => format!("{} ч", s / 3600),
    }
}
