//! Обзор: холст с карточками, стикерами, зонами и закреплёнными панелями.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib, Align, Box as GBox, Entry, Fixed, GestureDrag, Overlay, PolicyType, ScrolledWindow, TextView, Widget};
use serde_json::{json, Value};

use self::geometry::{free_spot, near, slide, B, GAP};

/// Высота шапки зоны: карточки внутри ложатся ниже неё, а не на ручку и название.
const ZONE_HEAD: i32 = 38;
use super::{notes, tasks, wish};
use crate::app::{button, column, dispatch, label, row, text_of, App};

mod geometry;
mod pins;

const PIN_COLOR: [(&str, &str); 9] = [("server", "#4385be"), ("servers", "#4385be"), ("tunnel", "#8b7ec8"), ("tunnels", "#8b7ec8"), ("project", "#879a39"),
    ("projects", "#879a39"), ("client", "#d0a215"), ("system", "#3aa99f"), ("controls", "#ce5d97")];
const PIN_ICON: [(&str, &str); 9] = [("server", "▣"), ("tunnel", "⇄"), ("project", "▸"), ("client", "◷"), ("servers", "▣"), ("tunnels", "⇄"), ("projects", "▸"),
    ("system", "▤"), ("controls", "◐")];
const PIN_HEIGHT: [(&str, i32); 9] = [("server", 170), ("tunnel", 150), ("project", 150), ("client", 190), ("servers", 300), ("tunnels", 260), ("projects", 320),
    ("system", 320), ("controls", 360)];
const STICKER: [&str; 4] = ["#d0a215", "#879a39", "#4385be", "#ce5d97"];
const NOTE_COLORS: [&str; 4] = ["#4385be", "#d0a215", "#879a39", "#8b7ec8"];

enum Kind {
    Tasks,
    Note { name: String, text: String },
    Sticker(Value),
    Pin(Value),
    Wish,
}

struct Spec {
    id: String,
    title: String,
    color: String,
    kind: Kind,
    b: B,
}

struct ZoneD {
    id: String,
    b: B,
    folded: bool,
    members: Vec<String>,
    title: String,
    tags: Value,
}

struct Lay {
    specs: Vec<Spec>,
    saved: HashMap<String, Option<B>>,
    zones: Vec<ZoneD>,
}

fn box_of(v: &Value) -> Option<B> {
    let a = v.as_array()?;
    (a.len() >= 4).then(|| [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap_or(0.0).round() as i32))
}

fn lookup<'a>(table: &'a [(&str, &str)], key: &str) -> Option<&'a str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn color_class(hex: &str) -> String {
    format!("c-{}", hex.trim_start_matches('#'))
}

fn specs_of(data: &Value) -> Vec<Spec> {
    let arr = |k: &str| data[k].as_array().cloned().unwrap_or_default();
    let mut list = vec![Spec { id: "tasks".into(), title: "задачи".into(), color: "#da702c".into(), kind: Kind::Tasks, b: [16, 16, 300, 220] }];
    for (i, n) in arr("notes").iter().enumerate() {
        list.push(Spec { id: format!("note:{}", text_of(n, "name")), title: text_of(n, "title"), color: NOTE_COLORS[i % 4].into(),
            kind: Kind::Note { name: text_of(n, "name"), text: text_of(n, "text") }, b: [16, 16, 300, 220] });
    }
    for s in arr("stickers") {
        let c = s["color"].as_i64().unwrap_or(0).rem_euclid(4) as usize;
        list.push(Spec { id: format!("sticker:{}", text_of(&s, "id")), title: String::new(), color: STICKER[c].into(), kind: Kind::Sticker(s), b: [16, 16, 300, 220] });
    }
    for p in arr("pins") {
        let color = lookup(&PIN_COLOR, &text_of(&p, "kind")).unwrap_or("#878580").to_string();
        list.push(Spec { id: format!("pin:{}", text_of(&p, "id")), title: text_of(&p, "title"), color, kind: Kind::Pin(p), b: [16, 16, 300, 220] });
    }
    list.push(Spec { id: "wish".into(), title: "★ вишлист".into(), color: "#d14d41".into(), kind: Kind::Wish, b: [16, 16, 300, 220] });
    list
}

/// Раскладка по умолчанию — под размер экрана: дела и заметки слева, остальное колонками справа.
fn layout(data: &Value, list: &[&Spec], width: i32, height: i32) -> HashMap<String, B> {
    let (width, height) = (width.max(720), height.max(500));
    let (gap, side) = (16, 300);
    let wanted = data["wishes"].as_array().map_or(0, |w| w.iter().filter(|x| text_of(x, "state") == "want").count() as i32);
    let right: Vec<(&Spec, i32)> = list.iter().filter_map(|c| {
        let h = match &c.kind {
            Kind::Sticker(s) => if text_of(s, "image").is_empty() { 180 } else { 260 },
            Kind::Pin(p) => lookup_h(&text_of(p, "kind")),
            Kind::Wish => (100 + wanted * 21).clamp(140, 320),
            _ => return None,
        };
        Some((*c, h))
    }).collect();
    let mut across = 1;
    while across < 3 && right.iter().fold(gap, |s, r| s + r.1 + gap) > height * across {
        across += 1;
    }
    let left = width - across * (side + gap) - gap * 2;
    let mut boxes = HashMap::new();
    let columns = data["columns"].as_array().cloned().unwrap_or_default();
    let tasks = data["tasks"].as_array().cloned().unwrap_or_default();
    let most = columns.iter().map(|c| tasks.iter().filter(|t| text_of(t, "column") == text_of(c, "id")).count() as i32).max().unwrap_or(0);
    let mut top = gap;
    if list.iter().any(|c| c.id == "tasks") {
        let tall = (120 + most * 68).clamp(220, 440);
        boxes.insert("tasks".to_string(), [gap, top, left, tall]);
        top += tall + gap;
    }
    let notes: Vec<&&Spec> = list.iter().filter(|c| c.id.starts_with("note:")).collect();
    if !notes.is_empty() {
        let per = ((left + gap) / 340).min(notes.len() as i32).max(1);
        let down = (notes.len() as i32 + per - 1) / per;
        let wide = (left + gap) / per - gap;
        let tall = ((height - top) / down - gap).max(230).min(440);
        for (i, c) in notes.iter().enumerate() {
            let i = i as i32;
            boxes.insert(c.id.clone(), [gap + (i % per) * (wide + gap), top + (i / per) * (tall + gap), wide, tall]);
        }
    }
    let (mut column, mut y) = (0, gap);
    for (c, h) in right {
        if y + h > height && column < across - 1 && y > gap {
            column += 1;
            y = gap;
        }
        boxes.insert(c.id.clone(), [left + gap * 2 + column * (side + gap), y, side, h]);
        y += h + gap;
    }
    boxes
}

fn lookup_h(kind: &str) -> i32 {
    PIN_HEIGHT.iter().find(|(k, _)| *k == kind).map_or(200, |p| p.1)
}

fn in_zone_box(z: &ZoneD, b: &B) -> bool {
    let (x, y) = (b[0] as f64 + b[2] as f64 / 2.0, b[1] as f64 + b[3] as f64 / 2.0);
    x > z.b[0] as f64 && x < (z.b[0] + z.b[2]) as f64 && y > z.b[1] as f64 && y < (z.b[1] + z.b[3]) as f64
}

fn save_place(app: &Rc<App>, id: &str, b: Option<B>) {
    app.data.borrow_mut()["canvas"][id] = match b {
        Some(b) => json!(b),
        None => Value::Null,
    };
    app.call_bg("place", app.in_space(json!({"card": id, "box": b})), |app, done| match done {
        Ok(_) => app.refresh_git(),
        Err(e) => app.fail(&e),
    });
}

fn save_zone(app: &Rc<App>, id: &str, b: B) {
    if let Some(zones) = app.data.borrow_mut()["zones"].as_array_mut() {
        if let Some(z) = zones.iter_mut().find(|z| z["id"] == id) {
            z["box"] = json!(b);
        }
    }
    app.call_bg("update_zone", app.in_space(json!({"zone": id, "box": b})), |app, done| match done {
        Ok(_) => app.refresh_git(),
        Err(e) => app.fail(&e),
    });
}

/// Новые и нерасставленные карточки не ложатся поверх тех, что человек уже поставил сам.
fn spread(lay: &mut Lay, width: i32) {
    let width = width.max(720);
    let mut taken: Vec<B> = lay.saved.values().flatten().copied().collect();
    for c in &mut lay.specs {
        if lay.saved.contains_key(&c.id) {
            continue;
        }
        if taken.iter().any(|t| near(&c.b, t)) {
            if let Some(p) = free_spot(&taken, c.b[2], c.b[3], width, 4000) {
                c.b = [p[0], p[1], c.b[2], c.b[3]];
            }
        }
        taken.push(c.b);
    }
}

/// Карточки вне зон не налезают друг на друга и не уходят за край; зона с карточками уезжает вниз, если на неё налезли.
fn settle(app: &Rc<App>, lay: &mut Lay, width: i32) {
    for c in &mut lay.specs {
        if let Some(Some(b)) = lay.saved.get(&c.id) {
            c.b = *b;
        }
    }
    let width = width.max(720);
    let hidden = |lay: &Lay, id: &str| lay.saved.get(id) == Some(&None);
    let mut free: Vec<usize> = (0..lay.specs.len())
        .filter(|&i| !hidden(lay, &lay.specs[i].id) && !lay.zones.iter().any(|z| !z.folded && in_zone_box(z, &lay.specs[i].b)))
        .collect();
    free.sort_by_key(|&i| std::cmp::Reverse(lay.specs[i].b[2] * lay.specs[i].b[3]));
    let mut kept: Vec<B> = Vec::new();
    for i in free {
        let [x, y, w, tall] = lay.specs[i].b;
        let w = w.min(width - 32);
        let x = x.min(width - 16 - w).max(0);
        let mut b = [x, y, w, tall];
        if kept.iter().any(|k| near(&b, k)) {
            if let Some(p) = free_spot(&kept, w, tall, width, 6000) {
                b = [p[0], p[1], w, tall];
            }
        }
        if b != lay.specs[i].b {
            lay.specs[i].b = b;
            let id = lay.specs[i].id.clone();
            if matches!(lay.saved.get(&id), Some(Some(_))) {
                lay.saved.insert(id.clone(), Some(b));
                save_place(app, &id, Some(b));
            }
        }
        kept.push(lay.specs[i].b);
    }
    let mut zone_rects: Vec<B> = Vec::new();
    let mut order: Vec<usize> = (0..lay.zones.len()).filter(|&i| !lay.zones[i].folded).collect();
    order.sort_by_key(|&i| lay.zones[i].b[1]);
    for zi in order {
        let [zx, zy, zw, zh] = lay.zones[zi].b;
        let members: Vec<usize> = (0..lay.specs.len())
            .filter(|&i| matches!(lay.saved.get(&lay.specs[i].id), Some(Some(_))) && in_zone_box(&lay.zones[zi], &lay.specs[i].b))
            .collect();
        // зона не уходит за правый край окна: вместе с карточками возвращается внутрь
        let zx = {
            let maxx = (width - 16 - zw).max(0);
            if zx > maxx {
                let d = maxx - zx;
                lay.zones[zi].b[0] = maxx;
                save_zone(app, &lay.zones[zi].id.clone(), lay.zones[zi].b);
                for &m in &members {
                    lay.specs[m].b[0] += d;
                    let (id, b) = (lay.specs[m].id.clone(), lay.specs[m].b);
                    lay.saved.insert(id.clone(), Some(b));
                    save_place(app, &id, Some(b));
                }
                maxx
            } else {
                zx
            }
        };
        // внутри зоны карточки тоже не налезают друг на друга и не выходят за её ширину
        let mut zh = zh;
        let mut order = members.clone();
        order.sort_by_key(|&i| (lay.specs[i].b[1], lay.specs[i].b[0]));
        let mut placed: Vec<B> = Vec::new();
        for i in order {
            let [x, y, w, t] = lay.specs[i].b;
            let w = w.min(zw - GAP * 2).max(120);
            let mut b = [x.max(zx + GAP).min(zx + zw - GAP - w), y.max(zy + ZONE_HEAD), w, t];
            while let Some(k) = placed.iter().find(|k| near(&b, k)) {
                b[1] = k[1] + k[3] + GAP;
            }
            placed.push(b);
            if b != lay.specs[i].b {
                lay.specs[i].b = b;
                let id = lay.specs[i].id.clone();
                lay.saved.insert(id.clone(), Some(b));
                save_place(app, &id, Some(b));
            }
            zh = zh.max(b[1] + b[3] + GAP - zy);
        }
        if zh != lay.zones[zi].b[3] {
            lay.zones[zi].b[3] = zh;
            save_zone(app, &lay.zones[zi].id.clone(), lay.zones[zi].b);
        }
        let member_boxes: Vec<B> = members.iter().map(|&i| lay.specs[i].b).collect();
        let mut shift = 0;
        for _ in 0..30 {
            let rect = [zx, zy + shift, zw, zh];
            let blockers: Vec<B> = kept.iter().filter(|k| !member_boxes.contains(k)).chain(zone_rects.iter()).filter(|k| near(&rect, k)).copied().collect();
            if blockers.is_empty() {
                break;
            }
            shift = blockers.iter().map(|k| k[1] + k[3]).max().unwrap_or(0) + GAP - zy;
        }
        if shift != 0 {
            lay.zones[zi].b = [zx, zy + shift, zw, zh];
            save_zone(app, &lay.zones[zi].id.clone(), lay.zones[zi].b);
            for &m in &members {
                lay.specs[m].b[1] += shift;
                let (id, b) = (lay.specs[m].id.clone(), lay.specs[m].b);
                lay.saved.insert(id.clone(), Some(b));
                save_place(app, &id, Some(b));
            }
        }
        zone_rects.push([zx, lay.zones[zi].b[1], zw, zh]);
    }
}

fn build_lay(data: &Value, width: i32, height: i32, app: &Rc<App>) -> Lay {
    let mut specs = specs_of(data);
    let mut saved = HashMap::new();
    if let Some(obj) = data["canvas"].as_object() {
        for (k, v) in obj {
            match v {
                Value::Null => {
                    saved.insert(k.clone(), None);
                }
                other => {
                    if let Some(b) = box_of(other) {
                        saved.insert(k.clone(), Some(b));
                    }
                }
            }
        }
    }
    let boxes = {
        let shown: Vec<&Spec> = specs.iter().filter(|c| saved.get(&c.id) != Some(&None)).collect();
        layout(data, &shown, width, height)
    };
    for c in &mut specs {
        c.b = boxes.get(&c.id).copied().unwrap_or([16, 16, 300, 220]);
    }
    let zones = data["zones"].as_array().into_iter().flatten().map(|z| ZoneD {
        id: text_of(z, "id"),
        b: box_of(&z["box"]).unwrap_or([20, 20, 520, 320]),
        folded: z["folded"] == true,
        members: z["members"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect(),
        title: text_of(z, "title"),
        tags: z["tags"].clone(),
    }).collect();
    let mut lay = Lay { specs, saved, zones };
    spread(&mut lay, width);
    settle(app, &mut lay, width);
    lay
}

// --- виджеты

struct Cd {
    id: String,
    w: Overlay,
    b: Cell<B>,
}

struct Zn {
    id: String,
    w: Overlay,
    b: Cell<B>,
    folded: bool,
    members: Vec<String>,
    count: gtk4::Label,
}

struct Cv {
    app: Rc<App>,
    fixed: glib::WeakRef<Fixed>,
    cards: RefCell<Vec<Rc<Cd>>>,
    zones: RefCell<Vec<Rc<Zn>>>,
    defaults: HashMap<String, B>,
    width: i32,
    height: i32,
}

impl Cv {
    /// Всё, во что карточка упирается при переносе: соседние карточки и шапки развёрнутых зон.
    /// В зону карточка входит только через её тело: за шапку (название, ручка, счётчик) она не цепляется.
    fn others(&self, id: &str) -> Vec<B> {
        let heads = self.zones.borrow().iter().filter(|z| !z.folded).map(|z| {
            let b = z.b.get();
            [b[0], b[1], b[2], ZONE_HEAD - GAP]
        }).collect::<Vec<_>>();
        self.cards.borrow().iter().filter(|c| c.id != id).map(|c| c.b.get()).chain(heads).collect()
    }

    fn inside(&self, z: &B) -> Vec<Rc<Cd>> {
        let zd = ZoneD { id: String::new(), b: *z, folded: false, members: vec![], title: String::new(), tags: Value::Null };
        self.cards.borrow().iter().filter(|c| in_zone_box(&zd, &c.b.get())).cloned().collect()
    }

    fn recount(&self) {
        for z in self.zones.borrow().iter().filter(|z| !z.folded) {
            z.count.set_text(&self.inside(&z.b.get()).len().to_string());
        }
    }

    fn extent(&self) {
        let Some(f) = self.fixed.upgrade() else { return };
        let boxes = self.cards.borrow().iter().map(|c| c.b.get()).chain(self.zones.borrow().iter().map(|z| z.b.get())).collect::<Vec<_>>();
        let right = boxes.iter().map(|b| b[0] + b[2]).max().unwrap_or(0);
        let bottom = boxes.iter().map(|b| b[1] + b[3]).max().unwrap_or(0);
        // пока всё помещается, холст не навязывает размер: он занимает окно и полос прокрутки нет
        // запас у края (по раскладке карточка не ближе 16 px) полосу не вызывает: она нужна, только когда карточка вышла за окно
        f.set_size_request(if right > self.width - 8 { right + 24 } else { -1 }, if bottom > self.height - 8 { bottom + 24 } else { -1 });
    }

    fn mark_zone(&self, card: Option<B>) {
        for z in self.zones.borrow().iter().filter(|z| !z.folded) {
            let on = card.is_some_and(|b| {
                let zd = ZoneD { id: String::new(), b: z.b.get(), folded: false, members: vec![], title: String::new(), tags: Value::Null };
                in_zone_box(&zd, &b)
            });
            if on {
                z.w.add_css_class("target");
            } else {
                z.w.remove_css_class("target");
            }
        }
    }
}

fn grip() -> gtk4::Label {
    let g = gtk4::Label::new(Some("◢"));
    g.add_css_class("grip");
    g.set_halign(Align::End);
    g.set_valign(Align::End);
    g
}

fn head_button(text: &str, tip: &str) -> gtk4::Button {
    let b = button(text);
    b.add_css_class("cardbtn");
    b.set_tooltip_text(Some(tip));
    b
}

/// Перенос и растяжение с порогом в 5 пикселей: короткий щелчок ничего не двигает. Смещение считается в координатах неподвижного холста `stable`: виджет под жестом
/// сам едет за курсором, и в его собственных координатах смещение дрожало бы.
/// Прокрутка холста по вертикали: нужна, чтобы карточку нельзя было утащить ниже видимой области.
fn view_top(fixed: &Fixed) -> i32 {
    fixed.parent().and_then(|p| p.downcast::<gtk4::Viewport>().ok()).map_or(0, |v| gtk4::prelude::ScrollableExt::vadjustment(&v).unwrap_or_default().value() as i32)
}

fn dragger(widget: &impl IsA<Widget>, stable: &impl IsA<Widget>, begin: impl Fn() + 'static, update: impl Fn(f64, f64) + 'static, end: impl Fn(bool) + 'static) {
    let g = GestureDrag::new();
    g.set_button(1);
    let moved = Rc::new(Cell::new(false));
    let origin = Rc::new(Cell::new((0.0f64, 0.0f64, 0.0f64, 0.0f64))); // начало в координатах виджета и холста
    let (w, st) = (widget.as_ref().clone(), stable.as_ref().clone());
    let at = move |x: f64, y: f64| w.compute_point(&st, &gtk4::graphene::Point::new(x as f32, y as f32)).map_or((x, y), |p| (p.x() as f64, p.y() as f64));
    let (m, o, a) = (moved.clone(), origin.clone(), at.clone());
    g.connect_drag_begin(move |_, x, y| {
        m.set(false);
        let (sx, sy) = a(x, y);
        o.set((x, y, sx, sy));
        begin();
    });
    let (m, o) = (moved.clone(), origin);
    g.connect_drag_update(move |_, dx, dy| {
        let (x, y, sx, sy) = o.get();
        let (cx, cy) = at(x + dx, y + dy);
        let (dx, dy) = (cx - sx, cy - sy);
        if !m.get() && dx.hypot(dy) < 5.0 {
            return;
        }
        m.set(true);
        update(dx, dy);
    });
    g.connect_drag_end(move |_, _, _| end(moved.get()));
    widget.add_controller(g);
}

fn confirm(app: &Rc<App>, question: &str, action: impl Fn() + 'static) {
    let (a, q) = (app.clone(), question.to_string());
    app.modal(move |b| {
        b.append(&label(&q));
        let r = row(8);
        r.set_halign(Align::End);
        let no = button("отмена");
        let yes = button("удалить");
        yes.add_css_class("main");
        let a1 = a.clone();
        no.connect_clicked(move |_| a1.close_modal());
        let a2 = a.clone();
        yes.connect_clicked(move |_| {
            a2.close_modal();
            action();
        });
        r.append(&no);
        r.append(&yes);
        b.append(&r);
    });
}

fn sticker_body(app: &Rc<App>, s: &Value) -> Widget {
    let out = column(6);
    let image = text_of(s, "image");
    if !image.is_empty() {
        let space = app.space();
        if let Ok(path) = app.api.store.file(&format!("spaces/{space}/notes/img/{image}")) {
            if let Some(p) = crate::media::picture(&path, 600) {
                p.set_height_request(120);
                p.set_tooltip_text(Some("открыть крупно"));
                let (a, path) = (app.clone(), path.clone());
                let click = gtk4::GestureClick::new();
                click.connect_released(move |_, _, _, _| {
                    let (a, path) = (a.clone(), path.clone());
                    glib::idle_add_local_once(move || {
                        let a2 = a.clone();
                        a.modal(move |b| {
                            if let Some(big) = crate::media::picture(&path, 1400) {
                                big.set_height_request(560);
                                b.append(&big);
                            }
                            let close = button("закрыть");
                            let a3 = a2.clone();
                            close.connect_clicked(move |_| a3.close_modal());
                            b.append(&close);
                        });
                    });
                });
                p.add_controller(click);
                out.append(&p);
            }
        }
    }
    let view = TextView::new();
    view.set_wrap_mode(gtk4::WrapMode::WordChar);
    view.set_vexpand(true);
    view.set_size_request(-1, 50);
    view.add_css_class("sticker-text");
    view.buffer().set_text(&text_of(s, "text"));
    let (id, gen) = (text_of(s, "id"), Rc::new(Cell::new(0u32)));
    let a = app.clone();
    view.buffer().connect_changed(move |buf| {
        let n = gen.get() + 1;
        gen.set(n);
        let (a, id, gen, text) = (a.clone(), id.clone(), gen.clone(), buf.text(&buf.start_iter(), &buf.end_iter(), false).to_string());
        glib::timeout_add_local_once(Duration::from_millis(500), move || {
            if gen.get() == n {
                a.call_bg("update_sticker", a.in_space(json!({"sticker": id, "text": text})), |app, done| match done {
                    Ok(_) => app.refresh_git(),
                    Err(e) => app.fail(&e),
                });
            }
        });
    });
    out.append(&view);
    out.upcast()
}

fn wish_body(app: &Rc<App>) -> Widget {
    let data = app.data.borrow().clone();
    let wanted: Vec<&Value> = data["wishes"].as_array().into_iter().flatten().filter(|w| text_of(w, "state") == "want").collect();
    let out = column(3);
    for w in wanted.iter().take(8) {
        let r = row(6);
        let t = label(&text_of(w, "title"));
        r.append(&t);
        if w["price"].as_f64().unwrap_or(0.0) > 0.0 {
            let p = label(&wish::money(w["price"].as_f64().unwrap_or(0.0), &text_of(w, "currency")));
            p.add_css_class("muted");
            r.append(&p);
        }
        out.append(&r);
    }
    if wanted.is_empty() {
        let l = label("пусто");
        l.add_css_class("muted");
        out.append(&l);
    } else {
        let l = label(&wish::totals(&wanted));
        l.add_css_class("price");
        l.set_margin_top(4);
        out.append(&l);
    }
    out.upcast()
}

fn card_body(app: &Rc<App>, spec: &Spec) -> (Widget, bool) {
    match &spec.kind {
        Kind::Tasks => (tasks::board(app), true),
        Kind::Note { text, .. } => (crate::md::render(app, text, None, (spec.b[2] - 40).max(120)).upcast(), false),
        Kind::Sticker(s) => (sticker_body(app, s), false),
        Kind::Pin(p) => (pins::body(app, p), false),
        Kind::Wish => (wish_body(app), false),
    }
}

fn add_card(cv: &Rc<Cv>, fixed: &Fixed, spec: &Spec) {
    let app = &cv.app;
    let ov = Overlay::new();
    ov.add_css_class("card");
    ov.add_css_class(&color_class(&spec.color));
    ov.set_overflow(gtk4::Overflow::Hidden);
    let inner = column(0);
    let head = row(2);
    head.add_css_class("card-head");
    let title = gtk4::Label::new(Some(&spec.title));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    head.append(&title);
    let id = spec.id.clone();
    if let Kind::Sticker(s) = &spec.kind {
        let b = head_button("◐", "другой цвет");
        let (a, sid, color) = (app.clone(), text_of(s, "id"), s["color"].as_i64().unwrap_or(0));
        b.connect_clicked(move |_| {
            a.act("update_sticker", a.in_space(json!({"sticker": sid, "color": color + 1})));
        });
        head.append(&b);
    }
    let open: Option<Rc<dyn Fn()>> = match &spec.kind {
        Kind::Note { name, .. } => {
            let (a, n) = (app.clone(), name.clone());
            Some(Rc::new(move || a.open_note(&n)))
        }
        Kind::Wish => {
            let a = app.clone();
            Some(Rc::new(move || a.show("wish")))
        }
        _ => None,
    };
    if let Some(open) = open {
        let b = head_button("↗", "открыть");
        b.connect_clicked(move |_| open());
        head.append(&b);
    }
    let hide = head_button("−", "скрыть с холста (вернуть: «скрытые»)");
    let (a, hid) = (app.clone(), id.clone());
    hide.connect_clicked(move |_| {
        save_place(&a, &hid, None);
        a.redraw_page();
    });
    head.append(&hide);
    let remove: Option<Rc<dyn Fn()>> = match &spec.kind {
        Kind::Note { name, .. } => {
            let (a, n, t) = (app.clone(), name.clone(), spec.title.clone());
            Some(Rc::new(move || {
                let (a, n) = (a.clone(), n.clone());
                confirm(&a.clone(), &format!("Удалить заметку «{t}»?"), move || {
                    a.act("delete_note", a.in_space(json!({"name": n})));
                });
            }))
        }
        Kind::Sticker(s) => {
            let (a, sid) = (app.clone(), text_of(s, "id"));
            Some(Rc::new(move || {
                let (a, sid) = (a.clone(), sid.clone());
                confirm(&a.clone(), "Удалить стикер?", move || {
                    a.act("delete_sticker", a.in_space(json!({"sticker": sid})));
                });
            }))
        }
        Kind::Pin(p) => {
            let (a, pid) = (app.clone(), text_of(p, "id"));
            Some(Rc::new(move || {
                a.act("remove_pin", a.in_space(json!({"pin": pid})));
            }))
        }
        _ => None,
    };
    if let Some(remove) = remove {
        let b = head_button("×", if matches!(spec.kind, Kind::Pin(_)) { "закрыть карточку" } else { "удалить" });
        b.connect_clicked(move |_| remove());
        head.append(&b);
    }
    inner.append(&head);
    let (body, sideways) = card_body(app, spec);
    let scroll = ScrolledWindow::builder().child(&body).vexpand(true).hscrollbar_policy(if sideways { PolicyType::Automatic } else { PolicyType::Never }).build();
    scroll.add_css_class("card-body");
    inner.append(&scroll);
    ov.set_child(Some(&inner));
    let g = grip();
    ov.add_overlay(&g);
    ov.set_measure_overlay(&g, false);
    let cd = Rc::new(Cd { id: id.clone(), w: ov.clone(), b: Cell::new(spec.b) });
    ov.set_size_request(spec.b[2], spec.b[3]);
    // колесо над карточкой крутит только её содержимое: дойдя до края, оно не должно дёргать весь холст
    let wheel = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
    wheel.connect_scroll(|_, _, _| glib::Propagation::Stop);
    ov.add_controller(wheel);
    fixed.put(&ov, spec.b[0] as f64, spec.b[1] as f64);
    cv.cards.borrow_mut().push(cd.clone());

    // перенос за заголовок: карточка плавно догоняет цель, а не прыгает, когда отпускает препятствие
    let start = Rc::new(Cell::new([0, 0]));
    let goal = Rc::new(Cell::new([0, 0]));
    let tick: Rc<RefCell<Option<gtk4::TickCallbackId>>> = Rc::new(RefCell::new(None));
    let weak: Weak<Cv> = Rc::downgrade(cv);
    let (w1, c1, s1, f1, g1, t1) = (weak.clone(), cd.clone(), start.clone(), fixed.clone(), goal.clone(), tick.clone());
    let (w2, c2, s2, f2, g2) = (weak.clone(), cd.clone(), start.clone(), fixed.clone(), goal.clone());
    let (w3, c3, app3, f3, g3, t3) = (weak.clone(), cd.clone(), app.clone(), fixed.clone(), goal, tick);
    dragger(&head, fixed, move || {
        let b = c1.b.get();
        s1.set([b[0], b[1]]);
        g1.set([b[0], b[1]]);
        if w1.upgrade().is_some() {
            c1.w.insert_before(&f1, None::<&Widget>);
        }
        let (c, f, g, w) = (c1.clone(), f1.clone(), g1.clone(), w1.clone());
        if let Some(old) = t1.borrow_mut().take() {
            old.remove();
        }
        *t1.borrow_mut() = Some(c1.w.add_tick_callback(move |_, _| {
            let (b, to) = (c.b.get(), g.get());
            let ease = |d: i32| if d.abs() <= 2 { d } else { (d as f64 * 0.45).round() as i32 };
            let (nx, ny) = (b[0] + ease(to[0] - b[0]), b[1] + ease(to[1] - b[1]));
            if [nx, ny] != [b[0], b[1]] {
                c.b.set([nx, ny, b[2], b[3]]);
                f.move_(&c.w, nx as f64, ny as f64);
                if let Some(cv) = w.upgrade() {
                    cv.mark_zone(Some(c.b.get()));
                }
            }
            glib::ControlFlow::Continue
        }));
    }, move |dx, dy| {
        let Some(cv) = w2.upgrade() else { return };
        let b = c2.b.get();
        let others = cv.others(&c2.id);
        let ok = |p: [i32; 2]| !others.iter().any(|o| near(&[p[0], p[1], b[2], b[3]], o));
        let s = s2.get();
        let right = (cv.width - 16 - b[2]).max(0);
        let low = (view_top(&f2) + cv.height - 16 - b[3]).max(s[1]).max(0);
        g2.set(slide(&ok, [b[0], b[1]], [(s[0] + dx as i32).clamp(0, right), (s[1] + dy as i32).clamp(0, low)]));
    }, move |moved| {
        if let Some(t) = t3.borrow_mut().take() {
            t.remove();
        }
        let Some(cv) = w3.upgrade() else { return };
        // в конце карточка встаёт ровно в цель
        let (b, to) = (c3.b.get(), g3.get());
        if moved && [b[0], b[1]] != to {
            c3.b.set([to[0], to[1], b[2], b[3]]);
            f3.move_(&c3.w, to[0] as f64, to[1] as f64);
        }
        cv.mark_zone(None);
        if moved {
            save_place(&app3, &c3.id, Some(c3.b.get()));
            cv.recount();
            cv.extent();
        }
    });

    // размер за уголок
    let size0 = Rc::new(Cell::new([0, 0]));
    let (w1, c1, s1) = (weak.clone(), cd.clone(), size0.clone());
    let (w2, c2, s2) = (weak.clone(), cd.clone(), size0.clone());
    let (w3, c3, app3) = (weak, cd, app.clone());
    dragger(&g, fixed, move || {
        if w1.upgrade().is_some() {
            s1.set([c1.b.get()[2], c1.b.get()[3]]);
        }
    }, move |dx, dy| {
        let Some(cv) = w2.upgrade() else { return };
        let b = c2.b.get();
        let others = cv.others(&c2.id);
        let ok = |p: [i32; 2]| !others.iter().any(|o| near(&[b[0], b[1], p[0], p[1]], o));
        let s = s2.get();
        let room = (cv.width - 16 - b[0]).max(180);
        let p = slide(&ok, [b[2], b[3]], [(s[0] + dx as i32).clamp(180, room), (s[1] + dy as i32).max(100)]);
        c2.b.set([b[0], b[1], p[0], p[1]]);
        c2.w.set_size_request(p[0], p[1]);
    }, move |moved| {
        let Some(cv) = w3.upgrade() else { return };
        if moved {
            save_place(&app3, &c3.id, Some(c3.b.get()));
            cv.recount();
            cv.extent();
        }
    });
}

fn add_zone_widget(cv: &Rc<Cv>, fixed: &Fixed, z: &ZoneD) {
    let app = &cv.app;
    let ov = Overlay::new();
    ov.add_css_class("zone");
    if z.folded {
        ov.add_css_class("folded");
        ov.set_halign(Align::Start);
        ov.set_valign(Align::Start);
    }
    let head = row(4);
    head.add_css_class("zone-head");
    let handle = gtk4::Label::new(Some("⠿"));
    handle.add_css_class("muted");
    head.append(&handle);
    let zid = z.id.clone();
    let count = gtk4::Label::new(Some(&z.members.len().to_string()));
    count.add_css_class("chip");
    let fold = head_button(if z.folded { "▸" } else { "▾" }, if z.folded { "развернуть" } else { "свернуть" });
    head.append(&fold);
    let text = {
        let tags = super::common::tag_text(&z.tags);
        if tags.is_empty() { z.title.clone() } else { format!("{} {tags}", z.title) }
    };
    let title = Entry::builder().text(&text).placeholder_text("название зоны #тег").build();
    title.add_css_class("zone-title");
    title.set_width_chars((text.chars().count() as i32 + 1).max(6));
    title.set_max_width_chars(40);
    let last = Rc::new(RefCell::new(text));
    let save_title: Rc<dyn Fn()> = {
        let (a, zid, e, last) = (app.clone(), zid.clone(), title.clone(), last.clone());
        Rc::new(move || {
            let now = e.text().to_string();
            if now == *last.borrow() || now.trim().is_empty() {
                return;
            }
            *last.borrow_mut() = now.clone();
            let a = a.clone();
            a.clone().call_bg("update_zone", a.in_space(json!({"zone": zid, "title": now})), move |app, done| match done {
                Ok(_) => app.load(None),
                Err(e) => app.fail(&e),
            });
        })
    };
    let s = save_title.clone();
    title.connect_activate(move |_| s());
    let focus = gtk4::EventControllerFocus::new();
    let s = save_title.clone();
    focus.connect_leave(move |_| s());
    title.add_controller(focus);
    head.append(&title);
    head.append(&count);
    let del = head_button("×", "удалить зону (карточки останутся)");
    let (a, zid2) = (app.clone(), zid.clone());
    del.connect_clicked(move |_| {
        a.act("delete_zone", a.in_space(json!({"zone": zid2})));
    });
    head.append(&del);
    ov.set_child(Some(&head));
    head.set_valign(Align::Start);
    head.set_halign(Align::Start);
    let g = if z.folded { None } else { Some(grip()) };
    if let Some(g) = &g {
        ov.add_overlay(g);
        ov.set_measure_overlay(g, false);
    }
    if !z.folded {
        ov.set_size_request(z.b[2], z.b[3]);
    }
    fixed.put(&ov, z.b[0] as f64, z.b[1] as f64);
    let zn = Rc::new(Zn { id: zid.clone(), w: ov, b: Cell::new(z.b), folded: z.folded, members: z.members.clone(), count });
    cv.zones.borrow_mut().push(zn.clone());

    let (a, zn2, weak) = (app.clone(), zn.clone(), Rc::downgrade(cv));
    fold.connect_clicked(move |_| {
        let Some(cv) = weak.upgrade() else { return };
        let members: Vec<String> = if zn2.folded { vec![] } else { cv.inside(&zn2.b.get()).iter().map(|c| c.id.clone()).collect() };
        let id = zn2.id.clone();
        let folded = !zn2.folded;
        a.act("update_zone", a.in_space(json!({"zone": id, "folded": folded, "members": members})));
    });

    // перенос зоны вместе с карточками
    let weak = Rc::downgrade(cv);
    let state: Rc<RefCell<(B, Vec<(Rc<Cd>, B)>)>> = Rc::new(RefCell::new(([0; 4], vec![])));
    let (w1, z1, st1) = (weak.clone(), zn.clone(), state.clone());
    let (w2, z2, st2, f2) = (weak.clone(), zn.clone(), state.clone(), fixed.clone());
    let (w3, z3, st3, app3) = (weak, zn.clone(), state, app.clone());
    dragger(&head, fixed, move || {
        let Some(cv) = w1.upgrade() else { return };
        let carried = if z1.folded { vec![] } else { cv.inside(&z1.b.get()).into_iter().map(|c| { let b = c.b.get(); (c, b) }).collect() };
        *st1.borrow_mut() = (z1.b.get(), carried);
    }, move |dx, dy| {
        let Some(cv) = w2.upgrade() else { return };
        let st = st2.borrow();
        let (start, carried) = (&st.0, &st.1);
        let left = carried.iter().map(|c| c.1[0]).chain([start[0]]).min().unwrap_or(0);
        let top = carried.iter().map(|c| c.1[1]).chain([start[1]]).min().unwrap_or(0);
        let side = (cv.width - 16 - start[0] - start[2]).max(-left);
        let down = (view_top(&f2) + cv.height - 16 - start[1] - start[3]).max(0);
        let (mx, my) = ((dx as i32).clamp(-left, side), (dy as i32).clamp(-top, down));
        z2.b.set([start[0] + mx, start[1] + my, start[2], start[3]]);
        f2.move_(&z2.w, (start[0] + mx) as f64, (start[1] + my) as f64);
        for (c, b) in carried {
            c.b.set([b[0] + mx, b[1] + my, b[2], b[3]]);
            f2.move_(&c.w, (b[0] + mx) as f64, (b[1] + my) as f64);
        }
    }, move |moved| {
        let Some(cv) = w3.upgrade() else { return };
        if !moved {
            return;
        }
        let st = st3.borrow();
        let now = z3.b.get();
        let (mx, my) = (now[0] - st.0[0], now[1] - st.0[1]);
        let a = &app3;
        save_zone(a, &z3.id, now);
        for (c, _) in &st.1 {
            save_place(a, &c.id, Some(c.b.get()));
        }
        if z3.folded {
            for id in &z3.members {
                let saved = box_of(&a.data.borrow()["canvas"][id.as_str()]);
                if let Some(at) = saved.or_else(|| cv.defaults.get(id).copied()) {
                    save_place(a, id, Some([at[0] + mx, at[1] + my, at[2], at[3]]));
                }
            }
        }
        drop(st);
        cv.recount();
        cv.extent();
    });

    if let Some(g) = g {
        let size0 = Rc::new(Cell::new([0, 0]));
        let (w1, z1, s1) = (Rc::downgrade(cv), zn.clone(), size0.clone());
        let (w2, z2, s2) = (Rc::downgrade(cv), zn.clone(), size0);
        let (w3, z3, app3) = (Rc::downgrade(cv), zn, app.clone());
        dragger(&g, fixed, move || {
            if w1.upgrade().is_some() {
                s1.set([z1.b.get()[2], z1.b.get()[3]]);
            }
        }, move |dx, dy| {
            let Some(cv) = w2.upgrade() else { return };
            let b = z2.b.get();
            let s = s2.get();
            let room = (cv.width - 16 - b[0]).max(200);
            let (w, h) = ((s[0] + dx as i32).clamp(200, room), (s[1] + dy as i32).max(120));
            z2.b.set([b[0], b[1], w, h]);
            z2.w.set_size_request(w, h);
        }, move |moved| {
            let Some(cv) = w3.upgrade() else { return };
            if moved {
                save_zone(&app3, &z3.id, z3.b.get());
                cv.recount();
                cv.extent();
            }
        });
    }
}

/// Выравнивание: карточки раскладываются заново, зоны с содержимым встают под ними.
fn arrange(cv: &Rc<Cv>) {
    let app = &cv.app;
    let data = app.data.borrow().clone();
    let (width, height) = (cv.width.max(720), cv.height);
    struct Group {
        id: String,
        w: i32,
        h: i32,
        members: Vec<(String, B)>,
        tall: i32,
    }
    let zones = data["zones"].as_array().cloned().unwrap_or_default();
    let mut groups = Vec::new();
    for z in &zones {
        let id = text_of(z, "id");
        let node = cv.zones.borrow().iter().find(|n| n.id == id).cloned();
        let Some(node) = node else { continue };
        let members: Vec<(String, B)> = if node.folded {
            node.members.iter().filter_map(|m| box_of(&data["canvas"][m.as_str()]).or_else(|| cv.defaults.get(m).copied()).map(|b| (m.clone(), b))).collect()
        } else {
            cv.inside(&node.b.get()).iter().map(|c| (c.id.clone(), c.b.get())).collect()
        };
        let b = box_of(&z["box"]).unwrap_or(node.b.get());
        groups.push(Group { id, w: b[2], h: b[3], members, tall: node.b.get()[3] });
    }
    let taken: HashSet<String> = groups.iter().flat_map(|g| g.members.iter().map(|m| m.0.clone())).collect();
    let hidden: Vec<String> = data["canvas"].as_object().into_iter().flatten().filter(|(_, v)| v.is_null()).map(|(k, _)| k.clone()).collect();
    let mut fail = None;
    let mut call = |method: &str, args: Value| {
        if fail.is_none() {
            if let Err(e) = app.call(method, args) {
                fail = Some(e);
            }
        }
    };
    call("arrange", app.in_space(json!({})));
    for id in &hidden {
        call("place", app.in_space(json!({"card": id, "box": null})));
    }
    let all = specs_of(&data);
    let list: Vec<&Spec> = all.iter().filter(|c| !taken.contains(&c.id) && !hidden.contains(&c.id)).collect();
    let boxes = layout(&data, &list, width, height);
    for (id, b) in &boxes {
        call("place", app.in_space(json!({"card": id, "box": b})));
    }
    let mut placed: Vec<B> = boxes.values().copied().collect();
    for g in groups {
        let pad = 12;
        let (mut cx, mut cy, mut row_h, mut used) = (pad, 44, 0, 0);
        let mut sorted = g.members.clone();
        sorted.sort_by_key(|m| (m.1[1], m.1[0]));
        let mut put: Vec<(String, B)> = Vec::new();
        for (id, b) in &sorted {
            if cx > pad && cx + b[2] > g.w - pad {
                cx = pad;
                cy += row_h + GAP;
                row_h = 0;
            }
            put.push((id.clone(), [cx, cy, b[2], b[3]]));
            cx += b[2] + GAP;
            row_h = row_h.max(b[3]);
            used = used.max(cx - GAP + pad);
        }
        let w = if put.is_empty() { g.w } else { used.max(260) };
        let h = if put.is_empty() { g.h.max(g.tall) } else { (cy + row_h + pad).max(120) };
        let mut lefts: Vec<i32> = std::iter::once(16).chain(placed.iter().map(|r| r[0] + r[2] + GAP)).collect();
        let mut tops: Vec<i32> = std::iter::once(16).chain(placed.iter().map(|r| r[1] + r[3] + GAP)).collect();
        lefts.sort();
        tops.sort();
        let mut at = [16, *tops.last().unwrap_or(&16)];
        'found: for &top in &tops {
            for &left in &lefts {
                if left + w <= width - 16 && !placed.iter().any(|r| near(&[left, top, w, h], r)) {
                    at = [left, top];
                    break 'found;
                }
            }
        }
        placed.push([at[0], at[1], w, h]);
        call("update_zone", app.in_space(json!({"zone": g.id, "box": [at[0], at[1], w, h]})));
        for (id, r) in put {
            call("place", app.in_space(json!({"card": id, "box": [at[0] + r[0], at[1] + r[1], r[2], r[3]]})));
        }
    }
    if let Some(e) = fail {
        app.fail(&e);
    }
    app.load(None);
}

// --- выбор закрепляемой карточки

fn pin_picker(app: &Rc<App>) {
    let (api, system) = (app.api.clone(), app.system.clone());
    let app = app.clone();
    glib::spawn_future_local(async move {
        let got = gio::spawn_blocking(move || {
            let call = |m: &str| dispatch(&api, &system, m, &json!({})).unwrap_or(Value::Null);
            (call("servers"), call("projects"), call("work"))
        }).await;
        let Ok((ssh, proj, work)) = got else { return };
        let arr = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
        let item = |kind: &str, r: String, title: String, note: String| json!({"kind": kind, "ref": r, "title": title, "note": note});
        let mut groups: Vec<(&str, Vec<Value>)> = vec![("панели", [("servers", "все сервера", "список со входом"), ("tunnels", "все туннели", "переключатели"),
            ("projects", "все проекты", "открыть в программе"), ("system", "система", "процессор и память"), ("controls", "переключатели", "яркость, звук, плеер")]
            .iter().map(|(k, t, n)| item(k, String::new(), t.to_string(), n.to_string())).collect())];
        groups.push(("сервера", arr(&ssh, "servers").iter().map(|s| {
            let note = if text_of(s, "server") != text_of(s, "name") { text_of(s, "server") } else { text_of(s, "note") };
            item("server", text_of(s, "server"), text_of(s, "name"), note)
        }).collect()));
        groups.push(("туннели", arr(&ssh, "tunnels").iter().map(|t| {
            let note = if text_of(t, "note").is_empty() { text_of(t, "describe") } else { text_of(t, "note") };
            item("tunnel", text_of(t, "id"), text_of(t, "name"), note)
        }).collect()));
        groups.push(("проекты", arr(&proj, "items").iter().map(|p| item("project", text_of(p, "path"), text_of(p, "name"), text_of(p, "short"))).collect()));
        groups.push(("клиенты", arr(&work, "clients").iter().map(|c| item("client", text_of(c, "id"), text_of(c, "name"), "часы и таймер".into())).collect()));
        let have: HashSet<String> = app.data.borrow()["pins"].as_array().into_iter().flatten().map(|p| format!("{}\n{}", text_of(p, "kind"), text_of(p, "ref"))).collect();
        let a = app.clone();
        app.modal(move |b| {
            let top = row(8);
            let h = label("Добавить на холст");
            h.set_hexpand(true);
            top.append(&h);
            let close = button("×");
            close.add_css_class("soft");
            let a1 = a.clone();
            close.connect_clicked(move |_| a1.close_modal());
            top.append(&close);
            b.append(&top);
            let find = Entry::builder().placeholder_text("найти: сервер, туннель, проект…").build();
            b.append(&find);
            let list = column(10);
            let mut tiles: Vec<(gtk4::Button, String)> = Vec::new();
            let mut sections: Vec<(GBox, Vec<usize>)> = Vec::new();
            for (name, items) in groups.iter().filter(|g| !g.1.is_empty()) {
                let sec = column(4);
                let t = label(&name.to_uppercase());
                t.add_css_class("head4");
                t.set_margin_start(0);
                t.set_margin_top(6);
                sec.append(&t);
                let mut ids = Vec::new();
                for it in items {
                    let kind = text_of(it, "kind");
                    let taken = have.contains(&format!("{kind}\n{}", text_of(it, "ref")));
                    let tile = button(&format!("{}  {}   {}", lookup(&PIN_ICON, &kind).unwrap_or("▣"), text_of(it, "title"), if taken { "уже на холсте".to_string() } else { text_of(it, "note") }));
                    tile.add_css_class("soft");
                    tile.set_sensitive(!taken);
                    let (a2, it2) = (a.clone(), it.clone());
                    tile.connect_clicked(move |_| {
                        a2.close_modal();
                        a2.act("add_pin", a2.in_space(json!({"kind": it2["kind"], "ref": it2["ref"], "title": it2["title"]})));
                    });
                    sec.append(&tile);
                    ids.push(tiles.len());
                    tiles.push((tile, format!("{} {} {name}", text_of(it, "title"), text_of(it, "note")).to_lowercase()));
                }
                list.append(&sec);
                sections.push((sec, ids));
            }
            if sections.is_empty() {
                list.append(&label("Нет данных."));
            }
            let scroll = ScrolledWindow::builder().child(&list).min_content_height(360).max_content_height(520).propagate_natural_height(true).build();
            b.append(&scroll);
            find.connect_changed(move |e| {
                let words = e.text().trim().to_lowercase();
                for (tile, text) in &tiles {
                    tile.set_visible(words.is_empty() || text.contains(&words));
                }
                for (sec, ids) in &sections {
                    sec.set_visible(ids.iter().any(|&i| tiles[i].0.is_visible()));
                }
            });
            find.grab_focus();
        });
    });
}

// --- страница

fn when_sized(w: &ScrolledWindow, f: impl FnOnce(i32, i32) + 'static) {
    let f = RefCell::new(Some(f));
    w.add_tick_callback(move |w, _| {
        if w.width() > 1 && w.height() > 1 {
            if let Some(f) = f.borrow_mut().take() {
                f(w.width(), w.height());
            }
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    });
}

thread_local! {
    static LAST_SIZE: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

pub fn page(app: &Rc<App>) -> Widget {
    let root = column(8);
    let tools = row(6);
    tools.add_css_class("canvas-tools");
    // кнопки живут в строке записи, справа от поля: отдельная строка холсту не нужна
    drop_tools(app);
    app.quick_row.append(&tools);
    let scroll = ScrolledWindow::builder().vexpand(true).hexpand(true).build();
    scroll.add_css_class("canvas");
    root.append(&scroll);
    // размер холста известен с прошлого раза: строим сразу, без пустого кадра при каждой пересборке страницы
    let known = LAST_SIZE.with(|l| l.get());
    if known.0 > 1 {
        populate(app, &scroll, &tools, known.0, known.1);
        when_sized(&scroll, |w, h| LAST_SIZE.with(|l| l.set((w, h))));
    } else {
        let (app, s) = (app.clone(), scroll.clone());
        when_sized(&scroll, move |w, h| {
            LAST_SIZE.with(|l| l.set((w, h)));
            populate(&app, &s, &tools, w, h);
        });
    }
    root.upcast()
}

fn populate(app: &Rc<App>, scroll: &ScrolledWindow, tools: &GBox, width: i32, height: i32) {
    let data = app.data.borrow().clone();
    let lay = build_lay(&data, width, height, app);
    let defaults: HashMap<String, B> = lay.specs.iter().map(|c| (c.id.clone(), c.b)).collect();
    let fixed = Fixed::new();
    scroll.set_child(Some(&fixed));
    // после переноса карточки вниз холст не должен сам прыгать к ней: прокрутка к виджету в фокусе выключена
    if let Some(v) = scroll.child().and_then(|c| c.downcast::<gtk4::Viewport>().ok()) {
        v.set_scroll_to_focus(false);
    }
    let cv = Rc::new(Cv { app: app.clone(), fixed: fixed.downgrade(), cards: RefCell::new(vec![]), zones: RefCell::new(vec![]), defaults, width, height });
    let keep = cv.clone();
    fixed.connect_destroy(move |_| {
        let _ = &keep;
    });
    let folded: HashSet<&String> = lay.zones.iter().filter(|z| z.folded).flat_map(|z| z.members.iter()).collect();
    for z in &lay.zones {
        add_zone_widget(&cv, &fixed, z);
    }
    let mut hidden: Vec<&Spec> = Vec::new();
    for spec in &lay.specs {
        if lay.saved.get(&spec.id) == Some(&None) {
            hidden.push(spec);
            continue;
        }
        if folded.contains(&spec.id) {
            continue;
        }
        add_card(&cv, &fixed, spec);
    }
    cv.recount();
    cv.extent();

    // кнопки
    crate::app::clear(tools);
    let tool = |text: &str, on: Box<dyn Fn()>| {
        let b = button(text);
        b.add_css_class("soft");
        b.connect_clicked(move |_| on());
        tools.append(&b);
    };
    let a = app.clone();
    tool("+ заметка", Box::new(move || notes::new_note(&a)));
    let a = app.clone();
    tool("+ стикер", Box::new(move || {
        a.act("add_sticker", a.in_space(json!({})));
    }));
    let a = app.clone();
    tool("+ карточка", Box::new(move || pin_picker(&a)));
    let (a, c) = (app.clone(), Rc::downgrade(&cv));
    tool("+ зона", Box::new(move || {
        let Some(cv) = c.upgrade() else { return };
        let bottom = cv.cards.borrow().iter().map(|c| c.b.get()).chain(cv.zones.borrow().iter().map(|z| z.b.get())).map(|b| b[1] + b[3]).max().unwrap_or(0);
        a.act("add_zone", a.in_space(json!({"title": "зона", "box": [20, bottom + 20, 520, 320]})));
    }));
    let c = Rc::downgrade(&cv);
    tool("⊞ выровнять", Box::new(move || {
        if let Some(cv) = c.upgrade() {
            arrange(&cv);
        }
    }));
    if !hidden.is_empty() {
        let items: Vec<(String, String, B)> = hidden.iter().map(|c| (c.id.clone(), c.title.clone(), c.b)).collect();
        let a = app.clone();
        tool(&format!("скрытые · {}", items.len()), Box::new(move || {
            let (a, items) = (a.clone(), items.clone());
            let a2 = a.clone();
            a.modal(move |b| {
                b.append(&label("убранные с холста"));
                for (id, title, bx) in items {
                    let t = button(if title.is_empty() { "стикер" } else { title.as_str() });
                    t.add_css_class("soft");
                    let a3 = a2.clone();
                    t.connect_clicked(move |_| {
                        a3.close_modal();
                        a3.act("place", a3.in_space(json!({"card": id, "box": bx})));
                    });
                    b.append(&t);
                }
            });
        }));
    }
    pins::refresh(app);
    pins::keep_fresh(app, &fixed);
}

/// Убирает кнопки холста из строки записи (на других страницах они не нужны).
pub fn drop_tools(app: &Rc<App>) {
    let mut child = app.quick_row.first_child();
    while let Some(w) = child {
        child = w.next_sibling();
        if w.has_css_class("canvas-tools") {
            app.quick_row.remove(&w);
        }
    }
}
