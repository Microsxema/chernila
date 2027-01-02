//! Вишлист и деньги.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, DropDown, Entry, FlowBox, ScrolledWindow, StringList, Widget};
use serde_json::{json, Value};

use super::records::{section_add, section_head};
use crate::app::{button, column, label, row, text_of, App};
use crate::media;

/// Виды вишлиста для выбора: Nintendo, игры, вещи.
const KINDS: [(&str, &str); 3] = [("nintendo", "Nintendo"), ("game", "Игры"), ("thing", "Вещи")];
/// Состояния записи вишлиста: в планах, отложено, в процессе, пройдено, куплено.
const STATES: [(&str, &str); 5] = [("want", "в планах"), ("later", "отложено"), ("playing", "в процессе"), ("done", "пройдено"), ("bought", "куплено")];

/// Число по-русски: «30 000», «59,99».
fn number(n: f64) -> String {
    log::trace!("desk:pages/wish::number({})", [chernila_core::journal::arg("n", &n)].join(", "));
    let n = (n * 100.0).round() / 100.0;
    let whole = n.trunc() as i64;
    let digits = whole.abs().to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push('\u{a0}');
        }
        grouped.push(c);
    }
    let cents = ((n - whole as f64).abs() * 100.0).round() as i64;
    let sign = if n < 0.0 { "-" } else { "" };
    match cents {
        0 => format!("{sign}{grouped}"),
        c if c % 10 == 0 => format!("{sign}{grouped},{}", c / 10),
        c => format!("{sign}{grouped},{c:02}"),
    }
}

/// Сумма по-русски вместе с валютой (по умолчанию ₽).
pub fn money(n: f64, currency: &str) -> String {
    log::trace!("desk:pages/wish::money({})", [chernila_core::journal::arg("n", &n), chernila_core::journal::arg("currency", &currency)].join(", "));
    format!("{} {}", number(n), if currency.is_empty() { "₽" } else { currency })
}

/// Итог по валютам отдельно: «30 000 ₽ · 60 $».
pub fn totals(items: &[&Value]) -> String {
    let mut by: Vec<(String, f64)> = Vec::new();
    for w in items {
        let cur = match text_of(w, "currency") {
            c if c.is_empty() => "₽".to_string(),
            c => c,
        };
        let price = w["price"].as_f64().unwrap_or(0.0);
        match by.iter_mut().find(|(c, _)| *c == cur) {
            Some((_, s)) => *s += price,
            None => by.push((cur, price)),
        }
    }
    if by.is_empty() {
        return money(0.0, "₽");
    }
    by.iter().map(|(c, s)| money(*s, c)).collect::<Vec<_>>().join(" · ")
}

/// «На полке»: играю или пройдено.
fn on_shelf(w: &Value) -> bool {
    log::trace!("desk:pages/wish::on_shelf({})", [chernila_core::journal::arg_json("w", w)].join(", "));
    matches!(text_of(w, "state").as_str(), "playing" | "done")
}

/// Страница «Вишлист»: фильтры по состоянию, итог по валютам, обложки и добавление записи (Ctrl+V — из буфера, «+ без картинки»); отдельный блок «уже на полке».
pub fn page(app: &Rc<App>) -> Widget {
    let data = app.data.borrow().clone();
    let filter = app.wish_filter.borrow().clone();
    let wishes = data["wishes"].as_array().cloned().unwrap_or_default();
    let shown: Vec<&Value> = wishes
        .iter()
        .filter(|w| {
            let (state, kind) = (text_of(w, "state"), text_of(w, "kind"));
            match filter.as_str() {
                "all" => state != "bought",
                "bought" => state == "bought",
                f => kind == f && state != "bought",
            }
        })
        .collect();
    let wanted: Vec<&Value> = shown.iter().copied().filter(|w| text_of(w, "state") == "want").collect();

    let page = column(0);
    let head = section_head("Вишлист", shown.len());
    let a = app.clone();
    head.append(&section_add("Добавить без картинки", move || add_wish(&a, None)));
    page.append(&head);
    let bar = row(4);
    bar.set_margin_bottom(8);
    let mut filters = vec![("all", "Всё".to_string())];
    filters.extend(KINDS.iter().map(|(k, n)| (*k, n.to_string())));
    filters.push(("bought", "Куплено".into()));
    for (key, name) in filters {
        let b = button(&name);
        b.add_css_class("mode");
        if key == filter {
            b.add_css_class("on");
        }
        let a = app.clone();
        b.connect_clicked(move |_| {
            *a.wish_filter.borrow_mut() = key.to_string();
            a.render();
        });
        bar.append(&b);
    }
    let sum = label(&format!("в планах на {}", totals(&wanted)));
    sum.add_css_class("muted");
    sum.set_wrap(false);
    sum.set_hexpand(true);
    sum.set_halign(Align::End);
    sum.set_xalign(1.0);
    bar.append(&sum);
    page.append(&bar);
    let hint = label("Нажмите Ctrl+V, чтобы добавить снимок игры из буфера");
    hint.add_css_class("drop");
    hint.set_xalign(0.5);
    hint.set_justify(gtk4::Justification::Center);
    page.append(&hint);

    if shown.is_empty() {
        // пустой вишлист или пустой фильтр: одна строка и, если нечего фильтровать, действие
        let action = (filter == "all").then(|| {
            let a = app.clone();
            super::common::EmptyAction {
                icon: Some(crate::icons::ADD), label: "Добавить без картинки".into(), on_click: Box::new(move || add_wish(&a, None))
            }
        });
        page.append(&super::common::empty_state(if filter == "all" { "Вишлист пока пуст" } else { "В этом разделе пока ничего нет" }, action));
        return page.upcast();
    }
    let inner = column(10);
    let (shelf, rest): (Vec<&Value>, Vec<&Value>) = shown.iter().copied().partition(|w| on_shelf(w));
    inner.append(&covers(app, &rest));
    if !shelf.is_empty() {
        let h = label("УЖЕ НА ПОЛКЕ");
        h.add_css_class("head4");
        inner.append(&h);
        inner.append(&covers(app, &shelf));
    }
    let scroll = ScrolledWindow::builder().child(&inner).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    page.append(&scroll);
    page.upcast()
}

/// Сетка обложек записей.
fn covers(app: &Rc<App>, items: &[&Value]) -> FlowBox {
    let flow = FlowBox::new();
    flow.set_selection_mode(gtk4::SelectionMode::None);
    flow.set_homogeneous(true);
    flow.set_column_spacing(18);
    flow.set_row_spacing(18);
    flow.set_min_children_per_line(2);
    flow.set_max_children_per_line(8);
    flow.set_valign(Align::Start);
    for w in items {
        let kind = text_of(w, "kind");
        let card = column(0);
        card.add_css_class("cover");
        card.add_css_class(&format!("cover-{kind}"));
        card.set_size_request(240, -1);
        if kind == "nintendo" {
            let band = label("NINTENDO SWITCH");
            band.add_css_class("band");
            band.set_xalign(0.5);
            card.append(&band);
        }
        let pic = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        pic.add_css_class("pic");
        pic.add_css_class(&format!("pic-{kind}"));
        pic.set_size_request(220, 275);
        pic.set_halign(Align::Center);
        let image = text_of(w, "image");
        let shown = (!image.is_empty())
            .then(|| media::thumb(app.backend.root(), 480, &format!("wishlist/img/{image}")))
            .flatten()
            .and_then(|p| media::picture(&p, 240));
        match shown {
            Some(p) => {
                p.set_halign(Align::Fill);
                p.set_hexpand(true);
                p.set_vexpand(true);
                pic.append(&p);
            }
            None => {
                let letter = gtk4::Label::new(Some(&text_of(w, "title").chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()));
                letter.add_css_class("pic-letter");
                letter.set_vexpand(true);
                pic.append(&letter);
            }
        }
        card.append(&pic);
        let title = label(&text_of(w, "title"));
        title.add_css_class("cover-title");
        title.set_margin_top(10);
        card.append(&title);
        if w["price"].as_f64().unwrap_or(0.0) > 0.0 {
            let price = label(&money(w["price"].as_f64().unwrap_or(0.0), &text_of(w, "currency")));
            price.add_css_class("price");
            card.append(&price);
        }
        let tags: Vec<String> = w["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect();
        if !tags.is_empty() {
            let t = label(&tags.join(" "));
            t.add_css_class("price");
            card.append(&t);
        }
        let state = STATES.iter().find(|(k, _)| *k == text_of(w, "state")).map(|(_, n)| *n).unwrap_or("");
        let note = text_of(w, "note");
        let status = label(&format!("{state}{}", if note.is_empty() { String::new() } else { format!(" · {note}") }));
        status.add_css_class("muted");
        card.append(&status);
        let click = gtk4::GestureClick::new();
        let (a, wish) = (app.clone(), (*w).clone());
        click.connect_released(move |_, _, _, _| {
            let (a, wish) = (a.clone(), wish.clone());
            gtk4::glib::idle_add_local_once(move || edit(&a, &wish));
        });
        card.add_controller(click);
        flow.insert(&card, -1);
    }
    flow
}

/// Новая запись; `image` — снимок в base64 (из буфера), без него — пустая карточка.
pub fn add_wish(app: &Rc<App>, image: Option<String>) {
    log::debug!("desk:pages/wish::add_wish({})", [chernila_core::journal::arg("image", &image)].join(", "));
    let filter = app.wish_filter.borrow().clone();
    let kind = if KINDS.iter().any(|(k, _)| *k == filter) { filter } else { "thing".into() };
    let mut args = json!({"title": "", "price": 0, "kind": kind});
    if let Some(i) = image {
        args["image"] = i.into();
    }
    app.act_then("add_wish", args, |app, item| edit(app, &item));
}

/// Вставить картинку из буфера как новую запись вишлиста.
pub fn paste(app: &Rc<App>) {
    app.clipboard_image(|app, image| match image {
        Some(i) => add_wish(app, Some(i)),
        None => app.toast("В буфере нет картинки", true),
    });
}

/// Выпадающий список из пар «ключ, название» с выбранным ключом.
fn dropdown(items: &[(&str, &str)], current: &str) -> DropDown {
    log::trace!("desk:pages/wish::dropdown({})", [chernila_core::journal::arg("current", &current)].join(", "));
    let list = StringList::new(&items.iter().map(|(_, n)| *n).collect::<Vec<_>>());
    let d = DropDown::new(Some(list), gtk4::Expression::NONE);
    d.set_selected(items.iter().position(|(k, _)| *k == current).unwrap_or(0) as u32);
    d
}

/// Окно правки записи вишлиста.
pub fn edit(app: &Rc<App>, wish: &Value) {
    log::debug!("desk:pages/wish::edit({})", [chernila_core::journal::arg_json("wish", wish)].join(", "));
    let title_text = text_of(wish, "title");
    let title = Entry::builder().text(if title_text == "Без названия" { "" } else { &title_text }).placeholder_text("название").build();
    let price_now = wish["price"].as_f64().unwrap_or(0.0);
    let price = Entry::builder()
        .text(if price_now > 0.0 { number(price_now).replace('\u{a0}', "") } else { String::new() })
        .placeholder_text("0")
        .hexpand(true)
        .build();
    let currencies = [("₽", "₽"), ("$", "$"), ("€", "€")];
    let cur = dropdown(&currencies, &text_of(wish, "currency"));
    let kind = dropdown(&KINDS, &text_of(wish, "kind"));
    let state = dropdown(&STATES, &text_of(wish, "state"));
    let link = Entry::builder().text(text_of(wish, "link")).placeholder_text("https://…").build();
    let note = Entry::builder().text(text_of(wish, "note")).placeholder_text("примечание: дата выхода, условия покупки…").build();
    let tags = Entry::builder()
        .text(wish["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(|s| format!("#{s}"))).collect::<Vec<_>>().join(" "))
        .placeholder_text("теги: #проект #клиент")
        .build();
    let (a, wish) = (app.clone(), wish.clone());
    app.modal(move |b| {
        let field = |name: &str, w: &Widget| {
            let l = label(name);
            l.add_css_class("field-label");
            b.append(&l);
            b.append(w);
        };
        field("название", title.upcast_ref());
        let money_row = row(8);
        money_row.append(&price);
        money_row.append(&cur);
        field("цена", money_row.upcast_ref());
        field("раздел", kind.upcast_ref());
        field("статус", state.upcast_ref());
        field("теги", tags.upcast_ref());
        field("ссылка", link.upcast_ref());
        field("заметка", note.upcast_ref());
        let buttons = row(8);
        buttons.set_halign(Align::End);
        let delete = button("удалить");
        let (x, w) = (a.clone(), wish.clone());
        delete.connect_clicked(move |_| {
            x.close_modal();
            x.act("delete_wish", json!({"wish": w["id"]}));
        });
        buttons.append(&delete);
        if !text_of(&wish, "link").is_empty() {
            let open = button("открыть ссылку");
            let x = a.clone();
            let l = link.clone();
            open.connect_clicked(move |_| {
                x.call_bg("open", json!({"url": l.text().to_string()}), |app, done| {
                    if let Err(e) = done {
                        app.fail(&e);
                    }
                });
            });
            buttons.append(&open);
        }
        let cancel = button("отмена");
        let x = a.clone();
        cancel.connect_clicked(move |_| x.close_modal());
        let save = button("сохранить");
        save.add_css_class("main");
        let (x, w) = (a.clone(), wish.clone());
        save.connect_clicked(move |_| {
            x.close_modal();
            let name = match title.text().to_string() {
                t if t.is_empty() => "Без названия".to_string(),
                t => t,
            };
            let price_value: f64 =
                price.text().replace(',', ".").chars().filter(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or(0.0);
            let words: Vec<String> = regex::Regex::new(r"[\p{L}\d_-]+").unwrap().find_iter(&tags.text()).map(|m| m.as_str().to_lowercase()).collect();
            x.act(
                "update_wish",
                json!({"wish": w["id"], "title": name, "price": price_value, "currency": currencies[cur.selected() as usize].0,
                "kind": KINDS[kind.selected() as usize].0, "state": STATES[state.selected() as usize].0,
                "link": link.text().to_string(), "note": note.text().to_string(), "tags": words}),
            );
        });
        buttons.append(&cancel);
        buttons.append(&save);
        b.append(&buttons);
    });
}
