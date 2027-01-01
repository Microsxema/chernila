//! Состояние машины на странице «Система»: нагрузка за час, питание и сеть, упавшие службы, обновления.
//! Данные приносит ядро (`chernila_core::health`) и история из `loadstat`; страница только показывает.

use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use serde_json::{json, Value};

use super::common::run_plain;
use super::system::meter;
use crate::app::{button, column, label, row, App};
use crate::loadstat;
use crate::procstat::spark;

/// Как часто обновляются батарея, сеть и службы (секунды).
const EVERY: u32 = 5;
/// Через сколько секунд список обновлений считается устаревшим.
const UPDATES_STALE: i64 = 1800;
/// Сколько обновлений показывать списком.
const SHOW: usize = 8;
/// Ширина текстового графика в символах.
const WIDTH: usize = 44;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Скорость или размер: КБ, МБ или ГБ.
fn bytes(v: f64) -> String {
    log::trace!("desk:pages/health::bytes({})", [chernila_core::journal::arg("v", &v)].join(", "));
    let (kib, mib, gib) = (1024.0, 1024f64.powi(2), 1024f64.powi(3));
    if v >= gib {
        format!("{:.1} ГБ", v / gib)
    } else if v >= mib {
        format!("{:.1} МБ", v / mib)
    } else {
        format!("{:.0} КБ", v / kib)
    }
}

/// «2 ч 10 мин» или «45 мин».
fn minutes(m: f64) -> String {
    log::trace!("desk:pages/health::minutes({})", [chernila_core::journal::arg("m", &m)].join(", "));
    let m = m.round() as u64;
    if m >= 60 {
        format!("{} ч {:02} мин", m / 60, m % 60)
    } else {
        format!("{m} мин")
    }
}

fn head(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/health::head({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = label(&text.to_uppercase());
    l.add_css_class("head4");
    l
}

fn muted(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/health::muted({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = label(text);
    l.add_css_class("muted");
    l.set_xalign(0.0);
    l.set_wrap(true);
    l
}

/// Блок с заголовком.
fn block(title: &str) -> gtk4::Box {
    log::trace!("desk:pages/health::block({})", [chernila_core::journal::arg("title", &title)].join(", "));
    let b = column(8);
    b.add_css_class("block");
    b.append(&head(title));
    b
}

/// Строка «название — значение» с графиком под ней.
fn graph(name: &str, now_text: &str, values: &[u64]) -> gtk4::Box {
    log::trace!("desk:pages/health::graph({})", [chernila_core::journal::arg("name", &name), chernila_core::journal::arg("now_text", &now_text)].join(", "));
    let b = column(2);
    let r = row(8);
    let n = label(name);
    n.set_hexpand(true);
    n.set_xalign(0.0);
    let t = label(now_text);
    t.add_css_class("muted");
    r.append(&n);
    r.append(&t);
    b.append(&r);
    let g = label(&spark(values, WIDTH));
    g.add_css_class("spark");
    g.set_xalign(0.0);
    b.append(&g);
    b
}

/// Три блока под переключателями: питание и сеть, службы и обновления, нагрузка за час (самый длинный — в конце).
pub fn blocks(app: &Rc<App>) -> gtk4::Box {
    let cache = |key: &str| app.cache.borrow().get(key).cloned().unwrap_or(Value::Null);
    let (health, updates) = (cache("health"), cache("updates"));
    let all = column(10);
    all.append(&power_net(&health));
    all.append(&services(app, &health, &updates));
    all.append(&load());
    all
}

/// Нагрузка за последний час: процессор, память, температура, сеть.
fn load() -> gtk4::Box {
    let b = block("нагрузка за последний час");
    let h = loadstat::history();
    if h.len() < 2 {
        b.append(&muted("Замеры идут раз в 10 секунд, график появится через полминуты."));
        return b;
    }
    let col = |f: fn(&loadstat::Point) -> u64| -> Vec<u64> { h.iter().map(f).collect() };
    let last = h[h.len() - 1];
    let stat = |v: &[u64], unit: &str| {
        let avg = v.iter().sum::<u64>() / v.len().max(1) as u64;
        format!("{}{unit}, среднее {avg}{unit}, пик {}{unit}", v[v.len() - 1], v.iter().max().copied().unwrap_or(0))
    };
    let (cpu, mem, temp, rx, tx) = (col(|p| p.cpu), col(|p| p.mem), col(|p| p.temp), col(|p| p.rx), col(|p| p.tx));
    b.append(&graph("процессор", &stat(&cpu, "%"), &cpu));
    b.append(&graph("память", &stat(&mem, "%"), &mem));
    if temp.iter().any(|t| *t > 0) {
        b.append(&graph("температура", &stat(&temp, "°"), &temp));
    }
    b.append(&graph("сеть: приём", &format!("{}/с", bytes(last.rx as f64)), &rx));
    b.append(&graph("сеть: отдача", &format!("{}/с", bytes(last.tx as f64)), &tx));
    let (down, up) = loadstat::traffic();
    b.append(&muted(&format!("с запуска стола: принято {}, отправлено {}", bytes(down as f64), bytes(up as f64))));
    b
}

/// Батарея и сеть.
fn power_net(health: &Value) -> gtk4::Box {
    log::trace!("desk:pages/health::power_net({})", [chernila_core::journal::arg_json("health", health)].join(", "));
    let b = block("питание и сеть");
    let bat = &health["battery"];
    if let Some(percent) = bat["percent"].as_f64() {
        let state = match bat["status"].as_str().unwrap_or("") {
            "Charging" => "заряжается",
            "Discharging" => "разряжается",
            "Full" => "заряжена",
            "Not charging" => "от сети, не заряжается",
            _ => "состояние неизвестно",
        };
        b.append(&meter("батарея", percent / 100.0, &format!("{percent:.0}% · {state}")));
        let mut facts: Vec<String> = Vec::new();
        if let Some(w) = bat["watts"].as_f64() {
            facts.push(format!("потребление {w:.1} Вт"));
        }
        if let Some(m) = bat["minutes"].as_f64() {
            let what = if bat["status"] == "Charging" { "до полной" } else { "хватит на" };
            facts.push(format!("{what} {}", minutes(m)));
        }
        if let Some(h) = bat["health"].as_f64() {
            let cycles = bat["cycles"].as_f64().map(|c| format!(", циклов {c:.0}")).unwrap_or_default();
            facts.push(format!("ёмкость {h:.0}% от проектной{cycles}"));
        }
        if !facts.is_empty() {
            b.append(&muted(&facts.join(" · ")));
        }
    } else if health.is_null() {
        b.append(&muted("Чтение…"));
    } else {
        b.append(&muted("Батареи нет."));
    }
    let net = &health["network"];
    if let Some(device) = net["device"].as_str() {
        match (net["ssid"].as_str(), net["signal"].as_f64()) {
            (Some(ssid), Some(signal)) => b.append(&meter(&format!("Wi-Fi · {ssid}"), signal / 100.0, &format!("сигнал {signal:.0}%"))),
            _ if net["kind"] == "wifi" => b.append(&muted(&format!("Wi-Fi · {device}"))),
            _ => b.append(&muted(&format!("проводная сеть · {device}"))),
        }
    } else if !health.is_null() {
        b.append(&muted("Сеть не подключена."));
    }
    b
}

/// Упавшие службы и обновления пакетов.
fn services(app: &Rc<App>, health: &Value, updates: &Value) -> gtk4::Box {
    log::trace!(
        "desk:pages/health::services({})",
        [chernila_core::journal::arg_json("health", health), chernila_core::journal::arg_json("updates", updates)].join(", ")
    );
    let b = block("службы и обновления");
    let failed = health["failed"].as_array().cloned().unwrap_or_default();
    if failed.is_empty() {
        b.append(&muted(if health.is_null() { "Чтение…" } else { "Упавших служб нет." }));
    }
    for unit in &failed {
        let name = unit["name"].as_str().unwrap_or("").to_string();
        let r = row(8);
        let n = label(&name);
        n.set_hexpand(true);
        n.set_xalign(0.0);
        n.set_ellipsize(gtk4::pango::EllipsizeMode::Middle);
        r.append(&n);
        if unit["user"].as_bool().unwrap_or(false) {
            let go = button("перезапустить");
            go.add_css_class("soft");
            let (a, name) = (app.clone(), name.clone());
            go.connect_clicked(move |_| {
                run_plain(&a, "unit_restart", json!({"name": name}), Some("Служба перезапущена"));
                pull(&a, "health");
            });
            r.append(&go);
        } else {
            let t = label("системная · нужны права администратора");
            t.add_css_class("muted");
            r.append(&t);
        }
        b.append(&r);
    }

    b.append(&head("обновления пакетов"));
    let busy = app.flag("updates-busy") == "1";
    if updates.is_null() {
        b.append(&muted("Проверяю… это занимает несколько секунд."));
    } else if updates["available"] != true {
        b.append(&muted("Проверка недоступна: нужна программа checkupdates (пакет pacman-contrib)."));
    } else if updates["failed"] == true {
        b.append(&muted("Не удалось проверить: зеркало не ответило. Повторю позже."));
    } else {
        let items = updates["items"].as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            b.append(&muted("Всё свежее: обновлений нет."));
        } else {
            b.append(&label(&format!("Ждут обновления: {}", items.len())));
            for item in items.iter().take(SHOW) {
                let t =
                    muted(&format!("{} {} → {}", item["name"].as_str().unwrap_or(""), item["from"].as_str().unwrap_or(""), item["to"].as_str().unwrap_or("")));
                t.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                t.set_wrap(false);
                b.append(&t);
            }
            if items.len() > SHOW {
                b.append(&muted(&format!("и ещё {}", items.len() - SHOW)));
            }
        }
    }
    let foot = row(8);
    let when = updates["at"].as_i64().map(|at| format!("проверено {} мин назад", ((now() - at) / 60).max(0))).unwrap_or_default();
    let info = muted(&when);
    info.set_hexpand(true);
    foot.append(&info);
    let again = button(if busy { "проверяю…" } else { "↻ проверить" });
    again.add_css_class("soft");
    again.set_sensitive(!busy);
    let a = app.clone();
    again.connect_clicked(move |_| pull(&a, "updates"));
    foot.append(&again);
    b.append(&foot);
    b
}

/// Запросить данные в фоне и положить в общий кэш стола; страница подхватит их при ближайшей перерисовке.
fn pull(app: &Rc<App>, method: &'static str) {
    log::debug!("desk:pages/health::pull({})", [chernila_core::journal::arg("method", &method)].join(", "));
    if method == "updates" {
        if app.flag("updates-busy") == "1" {
            return;
        }
        app.set_flag("updates-busy", "1");
    }
    app.call_bg(method, json!({}), move |app, done| {
        if method == "updates" {
            app.set_flag("updates-busy", "");
        }
        match done {
            // неудачная проверка обновлений не стирает прошлый результат
            Ok(v) if v["failed"] == true && app.cache.borrow().get(method).is_some_and(|old| old["failed"] != true) => {}
            Ok(mut v) => {
                v["at"] = json!(now());
                app.cache.borrow_mut().insert(method.into(), v);
            }
            Err(e) => app.fail(&e),
        }
    });
}

/// Обновляет данные, пока `anchor` (страница) существует: службы и батарею часто, обновления пакетов — редко.
pub fn keep(app: &Rc<App>, anchor: &impl IsA<gtk4::Widget>) {
    let stale = || app.cache.borrow().get("updates").and_then(|u| u["at"].as_i64()).is_none_or(|at| now() - at > UPDATES_STALE);
    pull(app, "health");
    if stale() {
        pull(app, "updates");
    }
    let (weak, app) = (anchor.downgrade(), app.clone());
    glib::timeout_add_local(Duration::from_secs(EVERY as u64), move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        pull(&app, "health");
        if app.cache.borrow().get("updates").and_then(|u| u["at"].as_i64()).is_none_or(|at| now() - at > UPDATES_STALE) {
            pull(&app, "updates");
        }
        glib::ControlFlow::Continue
    });
}
