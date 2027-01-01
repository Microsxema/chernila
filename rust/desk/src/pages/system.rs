//! Система: процессы и переключатели.

use std::rc::Rc;
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{glib, Widget};
use serde_json::{json, Value};

use super::common::{live, run_plain};
use crate::app::{button, column, label, row, text_of, App};

/// Страница «Система»: слева процессы и нагрузка, в середине переключатели, ползунки, плеер и быстрый запуск, справа диск и кэши.
pub fn page(app: &Rc<App>) -> Widget {
    let two = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
    two.set_homogeneous(true);
    two.append(&live(app, "processes", "processes", 3, processes));
    two.append(&live(app, "controls", "controls", 3, middle));
    super::health::keep(app, &two);
    two.append(&super::disk::view(app));
    two.upcast()
}

/// Размер в МБ или ГБ.
pub(super) fn size(v: f64) -> String {
    log::trace!("desk:pages/system::size({})", [chernila_core::journal::arg("v", &v)].join(", "));
    let gib = 2f64.powi(30);
    if v >= gib {
        format!("{:.1} ГБ", v / gib)
    } else {
        format!("{} МБ", (v / 2f64.powi(20)).round())
    }
}

/// Полоса нагрузки с названием и значением.
pub(super) fn meter(name: &str, share: f64, text: &str) -> gtk4::Box {
    log::trace!(
        "desk:pages/system::meter({})",
        [chernila_core::journal::arg("name", &name), chernila_core::journal::arg("share", &share), chernila_core::journal::arg("text", &text)].join(", ")
    );
    let b = column(2);
    let r = row(8);
    let n = label(name);
    n.set_hexpand(true);
    n.set_xalign(0.0);
    let t = label(text);
    t.add_css_class("muted");
    r.append(&n);
    r.append(&t);
    b.append(&r);
    let bar = gtk4::ProgressBar::new();
    bar.add_css_class("meter");
    bar.set_fraction(share.clamp(0.0, 1.0));
    b.append(&bar);
    b
}

/// Процессор, память и список процессов: сортировка «по процессору» или «по памяти», кнопка btop, завершение процесса со вторым нажатием («завершить?»).
fn processes(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/system::processes({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let f = |k: &str| data[k].as_f64().unwrap_or(0.0);
    let order = if app.flag("proc-order").is_empty() { "cpu".to_string() } else { app.flag("proc-order") };
    let armed = app.flag("armed");
    let block = column(8);
    block.add_css_class("block");
    block.append(&meter("процессор", f("cpu") / 100.0, &format!("{}%", f("cpu").round())));
    block.append(&meter("память", f("used") / f("total").max(1.0), &format!("{} / {}", size(f("used")), size(f("total")))));
    let bar = row(8);
    for (key, text) in [("cpu", "по процессору"), ("memory", "по памяти")] {
        let b = button(text);
        b.add_css_class("mode");
        if order == key {
            b.add_css_class("on");
        }
        let a = app.clone();
        b.connect_clicked(move |_| {
            a.set_flag("proc-order", key);
            a.redraw_page();
        });
        bar.append(&b);
    }
    let sp = column(0);
    sp.set_hexpand(true);
    bar.append(&sp);
    let btop = button("btop");
    btop.add_css_class("soft");
    let a = app.clone();
    btop.connect_clicked(move |_| run_plain(&a, "monitor", json!({}), None));
    bar.append(&btop);
    block.append(&bar);

    let mut groups = data["groups"].as_array().cloned().unwrap_or_default();
    groups.sort_by(|a, b| b[order.as_str()].as_f64().unwrap_or(0.0).total_cmp(&a[order.as_str()].as_f64().unwrap_or(0.0)));
    for g in groups.iter().take(22) {
        let name = text_of(g, "name");
        let count = g["count"].as_i64().unwrap_or(1);
        let line = row(10);
        line.add_css_class("line");
        line.add_css_class("proc");
        let n = label(&if count > 1 { format!("{name}  ×{count}") } else { name.clone() });
        n.set_hexpand(true);
        n.set_xalign(0.0);
        n.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        line.append(&n);
        for t in [format!("{:.1}%", g["cpu"].as_f64().unwrap_or(0.0)), size(g["memory"].as_f64().unwrap_or(0.0))] {
            let l = label(&t);
            l.add_css_class("muted");
            l.set_width_chars(8);
            l.set_xalign(1.0);
            line.append(&l);
        }
        if !g["keep"].as_bool().unwrap_or(false) {
            let b = button(if armed == name { "завершить?" } else { "×" });
            b.add_css_class("mini");
            let (a, nm) = (app.clone(), name);
            b.connect_clicked(move |_| {
                if a.flag("armed") != nm {
                    a.set_flag("armed", &nm);
                    a.redraw_page();
                    let a2 = a.clone();
                    glib::timeout_add_local_once(Duration::from_secs(4), move || a2.set_flag("armed", ""));
                    return;
                }
                a.set_flag("armed", "");
                run_plain(&a, "end_process", json!({"name": nm}), None);
            });
            line.append(&b);
        } else {
            let gap = label("");
            gap.set_width_chars(3);
            line.append(&gap);
        }
        block.append(&line);
    }
    block.upcast()
}

/// Переключатели (Wi-Fi, Bluetooth и другие), ползунки звука и яркости, управление плеером и кнопки быстрого запуска.
/// Средняя колонка: переключатели и ползунки, под ними нагрузка, питание, службы и обновления.
fn middle(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/system::middle({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let all = column(10);
    all.append(&controls(app, data));
    all.append(&super::health::blocks(app));
    all.upcast()
}

fn controls(app: &Rc<App>, data: &Value) -> Widget {
    log::trace!("desk:pages/system::controls({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let block = column(8);
    block.add_css_class("block");
    let h = label("ПЕРЕКЛЮЧАТЕЛИ");
    h.add_css_class("head4");
    block.append(&h);
    for t in data["toggles"].as_array().into_iter().flatten() {
        let r = row(8);
        let n = label(&text_of(t, "name"));
        n.set_hexpand(true);
        n.set_xalign(0.0);
        r.append(&n);
        let sw = gtk4::Switch::new();
        sw.set_active(t["on"].as_bool().unwrap_or(false));
        let (a, name) = (app.clone(), text_of(t, "name"));
        sw.connect_state_set(move |_, on| {
            a.call_bg("control_toggle", json!({"name": name, "on": on}), |app, done| {
                if let Err(e) = done {
                    app.fail(&e);
                }
            });
            glib::Propagation::Proceed
        });
        r.append(&sw);
        block.append(&r);
    }
    for s in data["sliders"].as_array().into_iter().flatten().filter(|s| !s["value"].is_null()) {
        let r = row(8);
        let n = label(&text_of(s, "name"));
        n.set_hexpand(true);
        n.set_xalign(0.0);
        let v = label(&format!("{}%", s["value"]));
        v.add_css_class("muted");
        v.set_width_chars(4);
        v.set_xalign(1.0);
        r.append(&n);
        r.append(&v);
        // имя, процент и ползунок — одна группа с отступом от соседних строк
        let group = column(6);
        group.set_margin_top(8);
        group.append(&r);
        let low = s["low"].as_f64().unwrap_or(0.0);
        let scale = gtk4::Scale::with_range(gtk4::Orientation::Horizontal, low, 100.0, 1.0);
        scale.set_draw_value(false);
        scale.set_value(s["value"].as_f64().unwrap_or(0.0));
        let (a, name) = (app.clone(), text_of(s, "name"));
        scale.connect_value_changed(move |sc| {
            let val = sc.value().round() as i64;
            v.set_label(&format!("{val}%"));
            a.call_bg("control_slide", json!({"name": name, "value": val}), |app, done| {
                if let Err(e) = done {
                    app.fail(&e);
                }
            });
        });
        scale.set_margin_start(8);
        scale.set_margin_end(8);
        group.append(&scale);
        block.append(&group);
    }
    let music: Vec<String> = data["music"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect();
    let title = label(&music.first().map(|s| s.to_uppercase()).unwrap_or_else(|| "НИЧЕГО НЕ ВОСПРОИЗВОДИТСЯ".into()));
    title.add_css_class("head4");
    title.set_xalign(0.0);
    block.append(&title);
    if let Some(sub) = music.get(1).filter(|s| !s.is_empty()) {
        let l = label(sub);
        l.add_css_class("muted");
        l.set_xalign(0.0);
        block.append(&l);
    }
    let keys = row(8);
    for (sign, action) in [("⏮", "previous"), ("⏯", "play-pause"), ("⏭", "next")] {
        let b = button(sign);
        b.add_css_class("soft");
        let a = app.clone();
        b.connect_clicked(move |_| {
            a.call_bg("media", json!({"action": action}), |app, done| {
                if let Err(e) = done {
                    app.fail(&e);
                }
            })
        });
        keys.append(&b);
    }
    block.append(&keys);
    let launchers: Vec<String> = data["launchers"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect();
    if !launchers.is_empty() {
        let h = label("ЗАПУСТИТЬ");
        h.add_css_class("head4");
        block.append(&h);
        let flow = gtk4::FlowBox::new();
        flow.set_selection_mode(gtk4::SelectionMode::None);
        // у ячейки FlowBox свой отступ в 3 px: без обнуления кнопки стоят правее подписей
        flow.add_css_class("tight");
        flow.set_column_spacing(6);
        flow.set_row_spacing(6);
        for name in launchers {
            let b = button(&name);
            b.add_css_class("soft");
            let a = app.clone();
            b.connect_clicked(move |_| run_plain(&a, "launch", json!({"name": name}), None));
            flow.insert(&b, -1);
        }
        block.append(&flow);
    }
    block.upcast()
}
