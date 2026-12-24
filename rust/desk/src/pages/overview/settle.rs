//! Расстановка при загрузке: что куда ложится и что сохраняется.

use super::*;

pub(super) fn save_place(app: &Rc<App>, id: &str, b: Option<B>) {
    app.data.borrow_mut()["canvas"][id] = match b {
        Some(b) => json!(b),
        None => Value::Null,
    };
    app.call_bg("place", app.in_space(json!({"card": id, "box": b})), |app, done| match done {
        Ok(_) => app.refresh_git(),
        Err(e) => app.fail(&e),
    });
}

pub(super) fn save_zone(app: &Rc<App>, id: &str, b: B) {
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

/// Карточки вне зон не налезают друг на друга и не уходят за край; зона с карточками уезжает вниз, если на неё налезли.
pub(super) fn settle(app: &Rc<App>, lay: &mut Lay, width: i32) {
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
