//! Модель обзора: карточки, зоны, раскладка по умолчанию.

use super::*;

/// Цвет рамки закреплённой карточки по её виду.
pub(super) const PIN_COLOR: [(&str, &str); 9] = [
    ("server", "#4385be"),
    ("servers", "#4385be"),
    ("tunnel", "#8b7ec8"),
    ("tunnels", "#8b7ec8"),
    ("project", "#879a39"),
    ("projects", "#879a39"),
    ("client", "#d0a215"),
    ("system", "#3aa99f"),
    ("controls", "#ce5d97"),
];

/// Значок в заголовке закреплённой карточки по её виду.
pub(super) const PIN_ICON: [(&str, &str); 9] = [
    ("server", "▣"),
    ("tunnel", "⇄"),
    ("project", "▸"),
    ("client", "◷"),
    ("servers", "▣"),
    ("tunnels", "⇄"),
    ("projects", "▸"),
    ("system", "▤"),
    ("controls", "◐"),
];

/// Высота закреплённой карточки по умолчанию по её виду.
pub(super) const PIN_HEIGHT: [(&str, i32); 9] = [
    ("server", 170),
    ("tunnel", 150),
    ("project", 150),
    ("client", 190),
    ("servers", 300),
    ("tunnels", 260),
    ("projects", 320),
    ("system", 320),
    ("controls", 360),
];

/// Основные карточки, которые есть в каждом пространстве по умолчанию; убранные возвращаются через «+ карточка».
pub(super) const BUILTIN: [&str; 2] = ["tasks", "wish"];
/// Цвета стикеров (четыре, выбираются по номеру).
pub(super) const STICKER: [&str; 4] = ["#d0a215", "#879a39", "#4385be", "#ce5d97"];

/// Цвета карточек заметок: по очереди из четырёх.
pub(super) const NOTE_COLORS: [&str; 4] = ["#4385be", "#d0a215", "#879a39", "#8b7ec8"];

/// Что лежит в карточке: задачи, заметка, стикер или закреплённая вещь или панель.
pub(super) enum Kind {
    Tasks,
    Note { name: String, text: String },
    Sticker(Value),
    Pin(Value),
    Wish,
}

/// Описание карточки: номер, заголовок, цвет, содержимое и положение [x, y, ширина, высота].
pub(super) struct Spec {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) color: String,
    pub(super) kind: Kind,
    pub(super) b: B,
}

/// Описание зоны: номер, положение, свёрнута ли, какие карточки в ней, название и теги.
pub(super) struct ZoneD {
    pub(super) id: String,
    pub(super) b: B,
    pub(super) folded: bool,
    pub(super) members: Vec<String>,
    pub(super) title: String,
    pub(super) tags: Value,
}

/// Расстановка холста: все карточки, их сохранённые положения (None — убрана с холста) и зоны.
pub(super) struct Lay {
    pub(super) specs: Vec<Spec>,
    pub(super) saved: HashMap<String, Option<B>>,
    pub(super) zones: Vec<ZoneD>,
}

/// Положение из JSON-массива [x, y, ширина, высота]; None, если в нём меньше четырёх чисел.
pub(super) fn box_of(v: &Value) -> Option<B> {
    log::trace!("desk:pages/overview/model::box_of({})", [chernila_core::journal::arg_json("v", v)].join(", "));
    let a = v.as_array()?;
    (a.len() >= 4).then(|| [0, 1, 2, 3].map(|i| a[i].as_f64().unwrap_or(0.0).round() as i32))
}

/// Значение из таблицы пар по ключу.
pub(super) fn lookup<'a>(table: &'a [(&str, &str)], key: &str) -> Option<&'a str> {
    log::trace!("desk:pages/overview/model::lookup({})", [chernila_core::journal::arg("key", &key)].join(", "));
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// Имя стилевого класса цвета: «c-» и hex без решётки.
pub(super) fn color_class(hex: &str) -> String {
    log::debug!("desk:pages/overview/model::color_class({})", [chernila_core::journal::arg("hex", &hex)].join(", "));
    format!("c-{}", hex.trim_start_matches('#'))
}

/// Карточки пространства по его данным: задачи, заметки, стикеры, закреплённое; у каждой положение по умолчанию.
pub(super) fn specs_of(data: &Value) -> Vec<Spec> {
    log::trace!("desk:pages/overview/model::specs_of({})", [chernila_core::journal::arg_json("data", data)].join(", "));
    let arr = |k: &str| data[k].as_array().cloned().unwrap_or_default();
    let mut list = vec![Spec { id: "tasks".into(), title: "задачи".into(), color: "#da702c".into(), kind: Kind::Tasks, b: [16, 16, 300, 220] }];
    for (i, n) in arr("notes").iter().enumerate() {
        list.push(Spec {
            id: format!("note:{}", text_of(n, "name")),
            title: text_of(n, "title"),
            color: NOTE_COLORS[i % 4].into(),
            kind: Kind::Note { name: text_of(n, "name"), text: text_of(n, "text") },
            b: [16, 16, 300, 220],
        });
    }
    for s in arr("stickers") {
        let c = s["color"].as_i64().unwrap_or(0).rem_euclid(4) as usize;
        list.push(Spec {
            id: format!("sticker:{}", text_of(&s, "id")),
            title: String::new(),
            color: STICKER[c].into(),
            kind: Kind::Sticker(s),
            b: [16, 16, 300, 220],
        });
    }
    for p in arr("pins") {
        let color = lookup(&PIN_COLOR, &text_of(&p, "kind")).unwrap_or("#878580").to_string();
        list.push(Spec { id: format!("pin:{}", text_of(&p, "id")), title: text_of(&p, "title"), color, kind: Kind::Pin(p), b: [16, 16, 300, 220] });
    }
    list.push(Spec { id: "wish".into(), title: "★ вишлист".into(), color: "#d14d41".into(), kind: Kind::Wish, b: [16, 16, 300, 220] });
    list
}

/// Раскладка по умолчанию — под размер экрана: дела и заметки слева, остальное колонками справа.
pub(super) fn layout(data: &Value, list: &[&Spec], width: i32, height: i32) -> HashMap<String, B> {
    log::trace!(
        "desk:pages/overview/model::layout({})",
        [chernila_core::journal::arg_json("data", data), chernila_core::journal::arg("width", &width), chernila_core::journal::arg("height", &height)]
            .join(", ")
    );
    let (width, height) = (width.max(720), height.max(500));
    let (gap, side) = (16, 300);
    let wanted = data["wishes"].as_array().map_or(0, |w| w.iter().filter(|x| text_of(x, "state") == "want").count() as i32);
    let right: Vec<(&Spec, i32)> = list
        .iter()
        .filter_map(|c| {
            let h = match &c.kind {
                Kind::Sticker(s) => {
                    if text_of(s, "image").is_empty() {
                        180
                    } else {
                        260
                    }
                }
                Kind::Pin(p) => lookup_h(&text_of(p, "kind")),
                Kind::Wish => (100 + wanted * 21).clamp(140, 320),
                _ => return None,
            };
            Some((*c, h))
        })
        .collect();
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
        let tall = ((height - top) / down - gap).clamp(230, 440);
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

/// Высота закреплённой карточки по виду; 200, если вид неизвестен.
pub(super) fn lookup_h(kind: &str) -> i32 {
    log::trace!("desk:pages/overview/model::lookup_h({})", [chernila_core::journal::arg("kind", &kind)].join(", "));
    PIN_HEIGHT.iter().find(|(k, _)| *k == kind).map_or(200, |p| p.1)
}

/// Лежит ли центр рамки внутри зоны: так определяется, что карточка «в зоне».
pub(super) fn in_zone_box(z: &ZoneD, b: &B) -> bool {
    centre_in(&z.b, b)
}

/// Центр рамки `b` лежит строго внутри рамки `zone`.
pub(super) fn centre_in(zone: &B, b: &B) -> bool {
    let (x, y) = (b[0] as f64 + b[2] as f64 / 2.0, b[1] as f64 + b[3] as f64 / 2.0);
    x > zone[0] as f64 && x < (zone[0] + zone[2]) as f64 && y > zone[1] as f64 && y < (zone[1] + zone[3]) as f64
}

/// Новые и нерасставленные карточки не ложатся поверх тех, что человек уже поставил сам.
pub(super) fn spread(lay: &mut Lay, width: i32) {
    log::trace!("desk:pages/overview/model::spread({})", [chernila_core::journal::arg("width", &width)].join(", "));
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

/// Собрать расстановку: карточки и зоны, подставить сохранённые положения, расставить несохранённые так, чтобы не лечь поверх чужих.
pub(super) fn build_lay(data: &Value, width: i32, height: i32, app: &Rc<App>) -> Lay {
    log::trace!(
        "desk:pages/overview/model::build_lay({})",
        [chernila_core::journal::arg_json("data", data), chernila_core::journal::arg("width", &width), chernila_core::journal::arg("height", &height)]
            .join(", ")
    );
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
    let zones = data["zones"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|z| ZoneD {
            id: text_of(z, "id"),
            b: box_of(&z["box"]).unwrap_or([20, 20, 520, 320]),
            folded: z["folded"] == true,
            members: z["members"].as_array().into_iter().flatten().filter_map(|m| m.as_str().map(String::from)).collect(),
            title: text_of(z, "title"),
            tags: z["tags"].clone(),
        })
        .collect();
    let mut lay = Lay { specs, saved, zones };
    spread(&mut lay, width);
    settle(app, &mut lay, width);
    lay
}

// --- виджеты
