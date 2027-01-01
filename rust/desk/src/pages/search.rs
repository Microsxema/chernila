//! Поиск по всему и по тегам.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use chernila_backend::Client;
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib, Entry, FlowBox, ScrolledWindow, Widget};
use serde_json::{json, Value};

use super::{tasks, wish};
use crate::app::{button, clear, column, dispatch, label, row, text_of, App, TABS};

/// Порядок видов в результатах поиска по тегу.
const ORDER: [&str; 10] = ["задача", "заметка", "стикер", "зона", "вишлист", "долг", "проект", "сервер", "туннель", "клиент"];
/// Названия состояний записи вишлиста для показа.
const STATES: [(&str, &str); 5] = [("want", "в планах"), ("later", "отложено"), ("playing", "в процессе"), ("done", "пройдено"), ("bought", "куплено")];

/// Значок вида найденной вещи.
fn icon(kind: &str) -> &'static str {
    log::trace!("desk:pages/search::icon({})", [chernila_core::journal::arg("kind", &kind)].join(", "));
    match kind {
        "задача" => "▢",
        "заметка" => "≡",
        "вишлист" => "★",
        "долг" => "₽",
        "стикер" => "▤",
        "зона" => "▭",
        "проект" => "▸",
        "сервер" | "туннель" => "⇄",
        "клиент" => "◷",
        _ => "→",
    }
}

/// Что открыть при выборе результата: задачу, заметку, запись вишлиста или страницу.
enum Open {
    Task(Value),
    Note(String),
    Wish(Value),
    Page(String),
}

/// Найденная вещь: пространство, вид, название, где лежит, теги, строка для поиска (`hay`) и что открыть.
struct Item {
    space: String,
    kind: &'static str,
    title: String,
    place: String,
    tags: Vec<String>,
    hay: String,
    open: Open,
}

/// Собрать `Item`; строка для поиска (название, текст, #теги в нижнем регистре) готовится один раз.
fn item(space: &str, kind: &'static str, title: &str, place: &str, tags: Vec<String>, text: &str, open: Open) -> Item {
    log::trace!(
        "desk:pages/search::item({})",
        [
            chernila_core::journal::arg("space", &space),
            chernila_core::journal::arg("kind", &kind),
            chernila_core::journal::arg("title", &title),
            chernila_core::journal::arg("place", &place),
            chernila_core::journal::arg("tags", &tags),
            chernila_core::journal::arg("text", &text)
        ]
        .join(", ")
    );
    // строка для поиска готовится один раз, а не на каждое нажатие
    let hay = format!("{title} {text} {}", tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ")).to_lowercase();
    Item { space: space.into(), kind, title: title.into(), place: place.into(), tags, hay, open }
}

/// Теги из массива JSON.
fn tags_of(v: &Value) -> Vec<String> {
    log::trace!("desk:pages/search::tags_of({})", [chernila_core::journal::arg_json("v", v)].join(", "));
    v.as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect()
}

/// Теги, написанные прямо в тексте («#слово»).
fn inline_tags(text: &str) -> Vec<String> {
    log::trace!("desk:pages/search::inline_tags({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let re = regex::Regex::new(r"(?:^|\s)#([\p{L}\d_-]+)").unwrap();
    let mut out: Vec<String> = Vec::new();
    for m in re.captures_iter(text) {
        let t = m[1].to_lowercase();
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Первая строка текста для показа (до 60 знаков) или «без текста».
fn first_line(text: &str) -> String {
    log::trace!("desk:pages/search::first_line({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let line = text.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        "без текста".into()
    } else {
        line.chars().take(60).collect()
    }
}

/// Всё, что можно найти: пространства и общие разделы.
fn collect(backend: &Client, spaces: &[(String, String)]) -> Vec<Item> {
    let call = |method: &str, args: Value| dispatch(backend, method, &args).unwrap_or(Value::Null);
    let mut all = Vec::new();
    let mut shared: Option<Value> = None;
    for (id, name) in spaces {
        let state = call("state", json!({"space": id}));
        for t in state["tasks"].as_array().into_iter().flatten() {
            let tags = tags_of(&t["tags"]);
            let title = text_of(t, "title");
            all.push(item(id, "задача", &title, name, tags, "", Open::Task(t.clone())));
        }
        for n in state["notes"].as_array().into_iter().flatten() {
            let text = text_of(n, "text");
            all.push(item(id, "заметка", &text_of(n, "title"), name, inline_tags(&text), &text, Open::Note(text_of(n, "name"))));
        }
        for s in state["stickers"].as_array().into_iter().flatten() {
            let text = text_of(s, "text");
            all.push(item(id, "стикер", &first_line(&text), name, inline_tags(&text), &text, Open::Page("overview".into())));
        }
        for z in state["zones"].as_array().into_iter().flatten() {
            all.push(item(id, "зона", &text_of(z, "title"), name, tags_of(&z["tags"]), "", Open::Page("overview".into())));
        }
        shared.get_or_insert(state);
    }
    if let Some(state) = shared {
        for w in state["wishes"].as_array().into_iter().flatten() {
            let st = text_of(w, "state");
            let place = STATES.iter().find(|(k, _)| *k == st).map_or(st.as_str(), |(_, n)| n);
            all.push(item("", "вишлист", &text_of(w, "title"), place, tags_of(&w["tags"]), &text_of(w, "note"), Open::Wish(w.clone())));
        }
        for d in state["debts"].as_array().into_iter().flatten() {
            let left = wish::money(d["left"].as_f64().unwrap_or(0.0), &text_of(d, "currency"));
            let place = format!("{left}{}", if d["direction"] == "out" { " · я должен" } else { " · мне должны" });
            all.push(item("", "долг", &text_of(d, "who"), &place, tags_of(&d["tags"]), &text_of(d, "note"), Open::Page("debts".into())));
        }
    }
    let projects = call("projects", json!({}));
    for p in projects["items"].as_array().into_iter().flatten() {
        let text = format!("{} {}", text_of(p, "name"), text_of(p, "path"));
        all.push(item("", "проект", &text_of(p, "name"), &text_of(p, "short"), tags_of(&p["tags"]), &text, Open::Page("projects".into())));
    }
    let ssh = call("ssh_index", json!({}));
    for (field, kind) in [("servers", "сервер"), ("tunnels", "туннель")] {
        for connection in ssh[field].as_array().into_iter().flatten() {
            // запись принадлежит пространству; старые записи привязаны к папке проекта и показываются в его пространстве
            let path = text_of(connection, "workspace");
            let space = match projects["items"].as_array().into_iter().flatten().find(|p| p["path"] == path) {
                Some(owner) => text_of(owner, "space"),
                None => path,
            };
            if space.is_empty() {
                continue;
            }
            let server = text_of(connection, "server");
            let place = server.clone();
            let notes = format!("{server} {}", text_of(connection, "note"));
            all.push(item(&space, kind, &text_of(connection, "name"), &place, tags_of(&connection["tags"]), &notes, Open::Page("servers".into())));
        }
    }
    let work = call("work", json!({}));
    for c in work["clients"].as_array().into_iter().flatten() {
        let tag = text_of(c, "tag");
        all.push(item("", "клиент", &text_of(c, "name"), "часы и счета", vec![tag.clone()], &format!("#{tag}"), Open::Page("work".into())));
    }
    all
}

/// Пункты меню разделов, которые показываются, пока запрос пуст.
fn sections() -> Vec<Rc<Item>> {
    let extra = [("wish", "Вишлист"), ("system", "Система"), ("settings", "Настройки")];
    TABS.iter().chain(extra.iter()).map(|(key, name)| Rc::new(item("", "раздел", name, "", Vec::new(), "", Open::Page((*key).into())))).collect()
}

/// Запрос из одного #тега — точное совпадение по тегу, а не подстрока.
fn tag_query(query: &str) -> Option<String> {
    log::trace!("desk:pages/search::tag_query({})", [chernila_core::journal::arg("query", &query)].join(", "));
    let q = query.trim();
    let rest = q.strip_prefix('#')?;
    (!rest.is_empty() && rest.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')).then(|| rest.to_lowercase())
}

/// Результаты: запрос «#тег» — точное совпадение по тегу; слова — подстрока в готовой строке (до 30 результатов); пустой запрос — меню разделов.
fn hits(index: &[Rc<Item>], menu: &[Rc<Item>], query: &str) -> Vec<Rc<Item>> {
    log::trace!("desk:pages/search::hits({})", [chernila_core::journal::arg("query", &query)].join(", "));
    let words = query.trim().to_lowercase();
    if let Some(tag) = tag_query(query) {
        let mut found: Vec<Rc<Item>> = index.iter().filter(|i| i.tags.contains(&tag)).cloned().collect();
        found.sort_by_key(|i| ORDER.iter().position(|k| *k == i.kind).unwrap_or(99));
        return found;
    }
    if !words.is_empty() {
        return index.iter().filter(|i| i.hay.contains(&words)).take(30).cloned().collect();
    }
    menu.to_vec()
}

/// Открыть выбранное: при другом пространстве сначала переключиться на него.
fn open(app: &Rc<App>, item: &Item) {
    if !item.space.is_empty() && item.space != app.space() {
        app.load(Some(&item.space));
    }
    match &item.open {
        Open::Page(p) => app.show(p),
        Open::Note(name) => app.open_note(name),
        Open::Task(t) => {
            app.show("tasks");
            tasks::edit(app, t);
        }
        Open::Wish(w) => {
            app.show("wish");
            wish::edit(app, w);
        }
    }
}

/// Страница поиска: поле, список результатов со стрелками и Enter, Esc возвращает назад. Индекс собирается из пространств и системных списков.
pub fn page(app: &Rc<App>) -> Widget {
    let index: Rc<RefCell<Vec<Rc<Item>>>> = Rc::default();
    let pool: Rc<RefCell<Vec<String>>> = Rc::default();
    let menu = sections();
    let picked = Rc::new(Cell::new(0usize));
    let rows: Rc<RefCell<Vec<gtk4::Button>>> = Rc::default();

    let root = column(10);
    root.add_css_class("search");
    let entry = Entry::builder().placeholder_text("что найти: слово или #тег").build();
    entry.add_css_class("finder");
    entry.set_text(&app.flag("q"));
    root.append(&entry);
    let found = column(4);
    let scroll = ScrolledWindow::builder().child(&found).vexpand(true).hscrollbar_policy(gtk4::PolicyType::Never).build();
    root.append(&scroll);
    let hint = label("↑ ↓ выбрать · Enter открыть · Esc назад");
    hint.add_css_class("muted");
    root.append(&hint);

    let refresh: Rc<dyn Fn()> = {
        let (app, index, pool, menu, picked, rows) = (app.clone(), index.clone(), pool.clone(), menu.clone(), picked.clone(), rows.clone());
        let (entry, found, scroll) = (entry.clone(), found.clone(), scroll.clone());
        Rc::new(move || {
            let query = entry.text().to_string();
            let list = hits(&index.borrow(), &menu, &query);
            picked.set(picked.get().min(list.len().saturating_sub(1)));
            let tag = tag_query(&query);
            clear(&found);
            rows.borrow_mut().clear();
            if (query.trim().is_empty() && !pool.borrow().is_empty()) || tag.is_some() {
                let h = label("теги");
                h.add_css_class("head4");
                found.append(&h);
                let chips = FlowBox::new();
                chips.set_selection_mode(gtk4::SelectionMode::None);
                chips.set_column_spacing(6);
                chips.set_row_spacing(6);
                chips.set_homogeneous(false);
                for (n, t) in pool.borrow().iter().enumerate() {
                    let b = button(&format!("#{t}"));
                    b.add_css_class("chip");
                    b.set_halign(gtk4::Align::Start);
                    if tag.as_deref() == Some(t.as_str()) {
                        b.add_css_class("on");
                    }
                    let (e, t) = (entry.clone(), t.clone());
                    b.connect_clicked(move |_| {
                        e.set_text(&format!("#{t}"));
                        e.set_position(-1);
                    });
                    chips.insert(&b, n as i32);
                }
                found.append(&chips);
            }
            let head = if let Some(t) = &tag {
                format!("#{t}: найдено {}", list.len())
            } else if query.trim().is_empty() {
                "перейти".to_string()
            } else {
                format!("найдено: {}", list.len())
            };
            let h = label(&head);
            h.add_css_class("head4");
            found.append(&h);
            let mut per_kind: HashMap<&str, usize> = HashMap::new();
            for i in &list {
                *per_kind.entry(i.kind).or_default() += 1;
            }
            for (n, it) in list.iter().enumerate() {
                if tag.is_some() && (n == 0 || list[n - 1].kind != it.kind) {
                    let k = label(&format!("{} · {}", it.kind, per_kind[it.kind]));
                    k.add_css_class("head4");
                    found.append(&k);
                }
                let b = gtk4::Button::new();
                b.add_css_class("flat");
                b.add_css_class("hit");
                if n == picked.get() {
                    b.add_css_class("on");
                }
                let line = row(16);
                let ic = label(icon(it.kind));
                ic.set_width_chars(2);
                let name = label(&it.title);
                name.set_hexpand(true);
                name.set_ellipsize(gtk4::pango::EllipsizeMode::End);
                let place = label(&it.place);
                place.add_css_class("muted");
                let kind = label(it.kind);
                kind.add_css_class("muted");
                kind.set_width_chars(8);
                for w in [&ic, &name, &place, &kind] {
                    line.append(w);
                }
                b.set_child(Some(&line));
                let (a, it) = (app.clone(), it.clone());
                b.connect_clicked(move |_| open(&a, &it));
                found.append(&b);
                rows.borrow_mut().push(b);
            }
            if list.is_empty() {
                let l = label(if tag.is_some() {
                    "С этим тегом пока ничего нет."
                } else {
                    "Ничего не найдено. Enter создаст из этого задачу."
                });
                l.add_css_class("muted");
                found.append(&l);
            }
            // выбранная строка остаётся на виду
            let (scroll, rows, at, found) = (scroll.clone(), rows.clone(), picked.get(), found.clone());
            glib::idle_add_local_once(move || {
                let Some(b) = rows.borrow().get(at).cloned() else { return };
                let Some(r) = b.compute_bounds(&found) else { return };
                let adj = scroll.vadjustment();
                let (top, bottom) = (r.y() as f64, (r.y() + r.height()) as f64);
                if top < adj.value() {
                    adj.set_value(top);
                } else if bottom > adj.value() + adj.page_size() {
                    adj.set_value(bottom - adj.page_size());
                }
            });
        })
    };

    {
        let (app, refresh, picked) = (app.clone(), refresh.clone(), picked.clone());
        entry.connect_changed(move |e| {
            app.set_flag("q", e.text().as_str());
            picked.set(0);
            refresh();
        });
    }
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    {
        let (app, index, menu, picked, refresh, entry) = (app.clone(), index.clone(), menu.clone(), picked.clone(), refresh.clone(), entry.clone());
        keys.connect_key_pressed(move |_, k, _, _| {
            let query = entry.text().to_string();
            match k {
                gdk::Key::Down | gdk::Key::Up => {
                    let count = hits(&index.borrow(), &menu, &query).len();
                    let now = picked.get();
                    picked.set(if k == gdk::Key::Down { (now + 1).min(count.saturating_sub(1)) } else { now.saturating_sub(1) });
                    refresh();
                    glib::Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    let list = hits(&index.borrow(), &menu, &query);
                    if let Some(it) = list.get(picked.get()) {
                        open(&app, it);
                    } else if !query.trim().is_empty() {
                        app.act_then("add_task", app.in_space(json!({"text": query.trim()})), |app, _| {
                            app.set_flag("q", "");
                            app.show("tasks");
                        });
                    }
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }
    entry.add_controller(keys);

    refresh();
    let spaces: Vec<(String, String)> = app.data.borrow()["spaces"].as_array().into_iter().flatten().map(|s| (text_of(s, "id"), text_of(s, "name"))).collect();
    let backend = app.backend.clone();
    glib::spawn_future_local(async move {
        let all = gio::spawn_blocking(move || collect(&backend, &spaces)).await.unwrap_or_default();
        let mut counts: HashMap<String, usize> = HashMap::new();
        for i in &all {
            for t in &i.tags {
                *counts.entry(t.clone()).or_default() += 1;
            }
        }
        let mut top: Vec<(String, usize)> = counts.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        *pool.borrow_mut() = top.into_iter().take(20).map(|(t, _)| t).collect();
        *index.borrow_mut() = all.into_iter().map(Rc::new).collect();
        refresh();
    });
    let e = entry.clone();
    glib::idle_add_local_once(move || {
        if e.root().is_some() {
            e.grab_focus_without_selecting();
        }
    });
    root.upcast()
}

/// Все теги с числом объектов по разделам; частые первыми (для настроек).
pub(super) fn tag_table(backend: &Client, spaces: &[(String, String)]) -> Vec<(String, Vec<(&'static str, usize)>)> {
    let mut table: HashMap<String, Vec<(&'static str, usize)>> = HashMap::new();
    for i in collect(backend, spaces) {
        for t in &i.tags {
            let kinds = table.entry(t.clone()).or_default();
            match kinds.iter_mut().find(|k| k.0 == i.kind) {
                Some(k) => k.1 += 1,
                None => kinds.push((i.kind, 1)),
            }
        }
    }
    let mut all: Vec<_> = table.into_iter().collect();
    all.sort_by(|a, b| {
        let (x, y): (usize, usize) = (a.1.iter().map(|k| k.1).sum(), b.1.iter().map(|k| k.1).sum());
        y.cmp(&x).then(a.0.cmp(&b.0))
    });
    all
}
