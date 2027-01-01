//! Зоны на холсте.

use super::*;

/// Старт переноса зоны: её место и карточки, которые едут вместе с ней, с их местами.
type Carry = (B, Vec<(Rc<Cd>, B)>);

/// Что нужно обработчикам переноса и растяжения зоны.
#[derive(Clone)]
struct Ctx {
    cv: Weak<Cv>,
    zn: Rc<Zn>,
    fixed: Fixed,
    app: Rc<App>,
}

/// Поле названия: сохраняется по Enter и при уходе фокуса, пустое название не принимается.
fn title_entry(app: &Rc<App>, z: &ZoneD) -> Entry {
    let text = {
        let tags = common::tag_text(&z.tags);
        if tags.is_empty() {
            z.title.clone()
        } else {
            format!("{} {tags}", z.title)
        }
    };
    let title = Entry::builder().text(&text).placeholder_text("название зоны #тег").build();
    title.add_css_class("zone-title");
    title.set_width_chars((text.chars().count() as i32 + 1).max(6));
    title.set_max_width_chars(40);
    let last = Rc::new(RefCell::new(text));
    let save: Rc<dyn Fn()> = {
        let (a, zid, e) = (app.clone(), z.id.clone(), title.clone());
        Rc::new(move || {
            let now = e.text().to_string();
            if now == *last.borrow() || now.trim().is_empty() {
                return;
            }
            *last.borrow_mut() = now.clone();
            a.call_bg("update_zone", a.in_space(json!({"zone": zid, "title": now})), move |app, done| match done {
                Ok(_) => app.load(None),
                Err(e) => app.fail(&e),
            });
        })
    };
    let s = save.clone();
    title.connect_activate(move |_| s());
    let focus = gtk4::EventControllerFocus::new();
    focus.connect_leave(move |_| save());
    title.add_controller(focus);
    title
}

/// Шапка зоны: ручка, свернуть, название, счётчик, удалить. Возвращает шапку, счётчик и кнопки «свернуть» и «выровнять».
fn zone_head(app: &Rc<App>, z: &ZoneD) -> (GBox, gtk4::Label, gtk4::Button, gtk4::Button) {
    let head = row(4);
    head.add_css_class("zone-head");
    head.set_valign(Align::Start);
    // шапка на всю ширину зоны (и у свёрнутой тоже): счётчик и «×» у правого края
    head.set_halign(Align::Fill);
    let handle = gtk4::Label::new(Some("⠿"));
    handle.add_css_class("muted");
    head.append(&handle);
    let fold = head_button(if z.folded { "▸" } else { "▾" }, if z.folded { "развернуть" } else { "свернуть" });
    head.append(&fold);
    head.append(&title_entry(app, z));
    let spacer = gtk4::Label::new(None);
    spacer.set_hexpand(true);
    head.append(&spacer);
    let align = head_button("▦", "выровнять карточки рядами");
    if !z.folded {
        head.append(&align);
    }
    let count = gtk4::Label::new(Some(&z.members.len().to_string()));
    count.add_css_class("chip");
    head.append(&count);
    let del = head_button("×", "удалить зону (карточки останутся)");
    let (a, zid) = (app.clone(), z.id.clone());
    del.connect_clicked(move |_| {
        a.act("delete_zone", a.in_space(json!({"zone": zid})));
    });
    head.append(&del);
    (head, count, fold, align)
}

/// Создать окно зоны: рамка с названием, числом карточек, кнопками, перетаскиванием и изменением размера; свёрнутая зона рисуется только заголовком.
pub(super) fn add_zone_widget(cv: &Rc<Cv>, fixed: &Fixed, z: &ZoneD) {
    log::debug!("desk:pages/overview/zone::add_zone_widget");
    let app = &cv.app;
    let ov = Overlay::new();
    ov.add_css_class("zone");
    if z.folded {
        ov.add_css_class("folded");
        // свёрнутая зона занимает полосу той же ширины, что и развёрнутая
        ov.set_halign(Align::Start);
        ov.set_valign(Align::Start);
        ov.set_size_request(z.b[2], -1);
    }
    let (head, count, fold, align) = zone_head(app, z);
    ov.set_child(Some(&head));
    let handles = if z.folded { vec![] } else { edge_handles(&ov) };
    if !z.folded {
        ov.set_size_request(z.b[2], z.b[3]);
    }
    fixed.put(&ov, z.b[0] as f64, z.b[1] as f64);
    let zn = Rc::new(Zn { id: z.id.clone(), w: ov, b: Cell::new(z.b), folded: z.folded, members: z.members.clone(), count });
    cv.zones.borrow_mut().push(zn.clone());
    let ctx = Ctx { cv: Rc::downgrade(cv), zn, fixed: fixed.clone(), app: app.clone() };
    wire_fold(&ctx, &fold);
    let run = wire_align(&ctx);
    align.connect_clicked(move |_| run());
    wire_move(&ctx, &head);
    for (h, sides) in handles {
        wire_resize(&ctx, &h, sides);
    }
}

/// Край зоны: выравнивание по x и y, стороны растяжения, курсор, ширина и высота.
type Edge = (Align, Align, [i32; 2], &'static str, i32, i32);

/// Невидимые края и углы зоны, за которые её тянут: список (виджет, стороны по x и y).
fn edge_handles(ov: &Overlay) -> Vec<(GBox, [i32; 2])> {
    const THIN: i32 = 7;
    const CORNER: i32 = 16;
    let spec: [Edge; 8] = [
        (Align::Fill, Align::Start, [0, -1], "ns-resize", -1, THIN),
        (Align::Fill, Align::End, [0, 1], "ns-resize", -1, THIN),
        (Align::Start, Align::Fill, [-1, 0], "ew-resize", THIN, -1),
        (Align::End, Align::Fill, [1, 0], "ew-resize", THIN, -1),
        (Align::Start, Align::Start, [-1, -1], "nwse-resize", CORNER, CORNER),
        (Align::End, Align::Start, [1, -1], "nesw-resize", CORNER, CORNER),
        (Align::Start, Align::End, [-1, 1], "nesw-resize", CORNER, CORNER),
        (Align::End, Align::End, [1, 1], "nwse-resize", CORNER, CORNER),
    ];
    spec.into_iter()
        .map(|(h, v, sides, cursor, w, hgt)| {
            let e = GBox::new(gtk4::Orientation::Vertical, 0);
            e.set_halign(h);
            e.set_valign(v);
            e.set_size_request(w, hgt);
            e.set_cursor_from_name(Some(cursor));
            ov.add_overlay(&e);
            ov.set_measure_overlay(&e, false);
            (e, sides)
        })
        .collect()
}

/// Свернуть и развернуть: в свёрнутой зоне запоминаются её карточки. Всё, что лежит под зоной, смещается на разницу высот,
/// как в раскрывающемся списке: при сворачивании пустое место закрывается, при разворачивании зоне освобождается место.
fn wire_fold(ctx: &Ctx, fold: &gtk4::Button) {
    let ctx = ctx.clone();
    fold.connect_clicked(move |_| {
        let Some(cv) = ctx.cv.upgrade() else { return };
        let zb = ctx.zn.b.get();
        let members: Vec<String> = if ctx.zn.folded { vec![] } else { cv.inside(&zb).iter().map(|c| c.id.clone()).collect() };
        let (was, now) = if ctx.zn.folded { (ZONE_HEAD, zb[3]) } else { (zb[3], ZONE_HEAD) };
        shift_below(&cv, &ctx, &members, zb[1] + was, now - was);
        let args = json!({"zone": ctx.zn.id, "folded": !ctx.zn.folded, "members": members});
        ctx.app.act("update_zone", ctx.app.in_space(args));
    });
}

/// Сдвинуть по вертикали на `dy` всё, что лежит под зоной ниже линии `line` и пересекается с ней по ширине: свободные карточки и другие зоны с их карточками.
/// Сначала записывается новое положение, потом зона сворачивается или разворачивается.
fn shift_below(cv: &Rc<Cv>, ctx: &Ctx, own: &[String], line: i32, dy: i32) {
    log::trace!(
        "desk:pages/overview/zone::shift_below({})",
        [chernila_core::journal::arg("own", &own), chernila_core::journal::arg("line", &line), chernila_core::journal::arg("dy", &dy)].join(", ")
    );
    if dy == 0 {
        return;
    }
    let zb = ctx.zn.b.get();
    let below = |b: &B| b[1] >= line && b[0] < zb[0] + zb[2] && b[0] + b[2] > zb[0];
    let moved = |b: B| [b[0], (b[1] + dy).max(0), b[2], b[3]];
    let calls: RefCell<Vec<(&str, Value)>> = RefCell::new(Vec::new());
    let mut carried: HashSet<String> = own.iter().cloned().collect();
    let place = |id: &str, b: B| calls.borrow_mut().push(("place", ctx.app.in_space(json!({"card": id, "box": moved(b)}))));
    for z in cv.zones.borrow().iter().filter(|z| z.id != ctx.zn.id && below(&z.footprint())) {
        let inside = if z.folded { vec![] } else { cv.inside(&z.b.get()) };
        for c in &inside {
            carried.insert(c.id.clone());
            place(&c.id, c.b.get());
        }
        for id in z.members.iter().filter(|_| z.folded) {
            carried.insert(id.clone());
            let saved = box_of(&ctx.app.data.borrow()["canvas"][id.as_str()]);
            if let Some(b) = saved.or_else(|| cv.defaults.get(id).copied()) {
                place(id, b);
            }
        }
        calls.borrow_mut().push(("update_zone", ctx.app.in_space(json!({"zone": z.id, "box": moved(z.b.get())}))));
    }
    let in_zone: HashSet<String> = cv.zones.borrow().iter().filter(|z| !z.folded).flat_map(|z| cv.inside(&z.b.get())).map(|c| c.id.clone()).collect();
    for c in cv.cards.borrow().iter().filter(|c| !carried.contains(&c.id) && !in_zone.contains(&c.id) && below(&c.b.get())) {
        place(&c.id, c.b.get());
    }
    for (method, args) in calls.into_inner() {
        if let Err(e) = ctx.app.call(method, args) {
            ctx.app.fail(&e);
            return;
        }
    }
}

/// Кнопка «выровнять»: карточки встают рядами в порядке чтения внутри зоны. Размер зоны не меняется; если карточки не помещаются, ничего не двигается.
fn wire_align(ctx: &Ctx) -> impl Fn() {
    let ctx = ctx.clone();
    move || {
        let Some(cv) = ctx.cv.upgrade() else { return };
        let order = members_in_order(&cv, &ctx.zn, None);
        if order.is_empty() {
            return;
        }
        let zb = ctx.zn.b.get();
        let sizes: Vec<[i32; 2]> = order.iter().map(|c| [c.b.get()[2], c.b.get()[3]]).collect();
        if sizes.iter().any(|s| s[0] + 2 * GAP > zb[2]) || flow(zb[2], ZONE_HEAD, &sizes).height > zb[3] {
            ctx.app.toast("карточки не помещаются в зону: растяните её", true);
            return;
        }
        relayout(&cv, &ctx.app, &ctx.zn, &order, true);
    }
}

/// Перенос зоны вместе с карточками, которые в ней лежат.
fn wire_move(ctx: &Ctx, head: &GBox) {
    let state: Rc<RefCell<Carry>> = Rc::new(RefCell::new(([0; 4], vec![])));
    let (begin, update, end) = (ctx.clone(), ctx.clone(), ctx.clone());
    let (st1, st2, st3) = (state.clone(), state.clone(), state);
    dragger(
        head,
        &ctx.fixed,
        move || {
            let Some(cv) = begin.cv.upgrade() else { return };
            let carried = if begin.zn.folded {
                vec![]
            } else {
                cv.inside(&begin.zn.b.get())
                    .into_iter()
                    .map(|c| {
                        let b = c.b.get();
                        (c, b)
                    })
                    .collect()
            };
            *st1.borrow_mut() = (begin.zn.b.get(), carried);
        },
        move |dx, dy| {
            let Some(cv) = update.cv.upgrade() else { return };
            let st = st2.borrow();
            let (start, carried) = (&st.0, &st.1);
            let left = carried.iter().map(|c| c.1[0]).chain([start[0]]).min().unwrap_or(0);
            let top = carried.iter().map(|c| c.1[1]).chain([start[1]]).min().unwrap_or(0);
            let side = (cv.width - 16 - start[0] - start[2]).max(-left);
            let down = (view_top(&update.fixed) + cv.height - 16 - start[1] - start[3]).max(0);
            let (mx, my) = ((dx as i32).clamp(-left, side), (dy as i32).clamp(-top, down));
            // зона не наезжает на чужие карточки и другие зоны; если уже наехала, двигать можно свободно, чтобы выбраться
            let blockers: Vec<B> = cv
                .cards
                .borrow()
                .iter()
                .filter(|c| !carried.iter().any(|(m, _)| m.id == c.id))
                .map(|c| c.b.get())
                .chain(cv.zones.borrow().iter().filter(|z| z.id != update.zn.id).map(|z| z.footprint()))
                .collect();
            let fits = |p: [i32; 2]| !blockers.iter().any(|o| near(&[p[0], p[1], start[2], start[3]], o));
            let (mx, my) = if fits([start[0], start[1]]) {
                let now = update.zn.b.get();
                let to = slide(&fits, [now[0], now[1]], [start[0] + mx, start[1] + my]);
                (to[0] - start[0], to[1] - start[1])
            } else {
                (mx, my)
            };
            update.zn.b.set([start[0] + mx, start[1] + my, start[2], start[3]]);
            update.fixed.move_(&update.zn.w, (start[0] + mx) as f64, (start[1] + my) as f64);
            for (c, b) in carried {
                c.b.set([b[0] + mx, b[1] + my, b[2], b[3]]);
                update.fixed.move_(&c.w, (b[0] + mx) as f64, (b[1] + my) as f64);
            }
        },
        move |moved| {
            let Some(cv) = end.cv.upgrade() else { return };
            if !moved {
                return;
            }
            let st = st3.borrow();
            let now = end.zn.b.get();
            let (mx, my) = (now[0] - st.0[0], now[1] - st.0[1]);
            let a = &end.app;
            save_zone(a, &end.zn.id, now);
            for (c, _) in &st.1 {
                save_place(a, &c.id, Some(c.b.get()));
            }
            if end.zn.folded {
                // карточки свёрнутой зоны скрыты: переезжают на то же смещение, где бы ни лежали
                for id in &end.zn.members {
                    let saved = box_of(&a.data.borrow()["canvas"][id.as_str()]);
                    if let Some(at) = saved.or_else(|| cv.defaults.get(id).copied()) {
                        save_place(a, id, Some([at[0] + mx, at[1] + my, at[2], at[3]]));
                    }
                }
            }
            drop(st);
            cv.recount();
            cv.extent();
        },
    );
}

/// Что запоминается в начале растяжения: рамка зоны, карточки внутри и то, во что зона упирается.
#[derive(Default)]
struct Grow {
    start: B,
    members: Vec<B>,
    blockers: Vec<B>,
}

/// Всё, на что зона `zone` не должна заходить: карточки не из `members` и другие зоны.
pub(super) fn blockers_for(cv: &Cv, zone: &Zn, members: &[Rc<Cd>]) -> Vec<B> {
    let cards = cv.cards.borrow().iter().filter(|c| !members.iter().any(|m| m.id == c.id)).map(|c| c.b.get()).collect::<Vec<_>>();
    let zones = cv.zones.borrow().iter().filter(|z| z.id != zone.id).map(|z| z.footprint()).collect::<Vec<_>>();
    cards.into_iter().chain(zones).collect()
}

/// Карточки зоны в порядке чтения: ряд за рядом, слева направо. Карточка `except` (её сейчас несут) не считается.
pub(super) fn members_in_order(cv: &Cv, zone: &Zn, except: Option<&str>) -> Vec<Rc<Cd>> {
    log::trace!("desk:pages/overview/zone::members_in_order({})", [chernila_core::journal::arg("except", &except)].join(", "));
    let mut list: Vec<Rc<Cd>> = cv.inside(&zone.b.get()).into_iter().filter(|c| Some(c.id.as_str()) != except).collect();
    list.sort_by_key(|c| {
        let b = c.b.get();
        (b[1], b[0])
    });
    list
}

/// Уложить карточки зоны рядами в заданном порядке. `save` — записать новые места.
pub(super) fn relayout(cv: &Rc<Cv>, app: &Rc<App>, zone: &Rc<Zn>, order: &[Rc<Cd>], save: bool) {
    log::trace!("desk:pages/overview/zone::relayout({})", [chernila_core::journal::arg("save", &save)].join(", "));
    let Some(fixed) = cv.fixed.upgrade() else { return };
    let zb = zone.b.get();
    let sizes: Vec<[i32; 2]> = order.iter().map(|c| [c.b.get()[2], c.b.get()[3]]).collect();
    for (c, p) in order.iter().zip(&flow(zb[2], ZONE_HEAD, &sizes).at) {
        let b = c.b.get();
        let now = [zb[0] + p[0], zb[1] + p[1], b[2], b[3]];
        if now != b {
            c.b.set(now);
            fixed.move_(&c.w, now[0] as f64, now[1] as f64);
            if save {
                save_place(app, &c.id, Some(now));
            }
        }
    }
    cv.recount();
    if save {
        cv.extent();
    }
}

/// Растяжение зоны за край или угол вручную: размер любой, но карточки остаются внутри, и поверх чужих карточек и зон зона не растёт.
fn wire_resize(ctx: &Ctx, handle: &GBox, sides: [i32; 2]) {
    let state = Rc::new(RefCell::new(Grow::default()));
    let (begin, update, end) = (ctx.clone(), ctx.clone(), ctx.clone());
    let (s1, s2) = (state.clone(), state);
    dragger(
        handle,
        &ctx.fixed,
        move || {
            let Some(cv) = begin.cv.upgrade() else { return };
            let b = begin.zn.b.get();
            let members = cv.inside(&b);
            *s1.borrow_mut() = Grow { start: b, members: members.iter().map(|c| c.b.get()).collect(), blockers: blockers_for(&cv, &begin.zn, &members) };
        },
        move |dx, dy| {
            let Some(cv) = update.cv.upgrade() else { return };
            let g = s2.borrow();
            let cur = update.zn.b.get();
            let d = [dx as i32, dy as i32];
            let want = edge_resize(&g.start, d, sides, &g.members, ZONE_HEAD, [160, 100], cv.width - 16);
            // на чужое растить нельзя (сжимать и двигать край назад можно); если упёрлись, пробуем только одну из осей
            let hits = |r: &B| g.blockers.iter().any(|o| near(r, o));
            let inside = |r: &B| r[0] >= cur[0] && r[1] >= cur[1] && r[0] + r[2] <= cur[0] + cur[2] && r[1] + r[3] <= cur[1] + cur[3];
            let alt_x = edge_resize(&g.start, [d[0], 0], sides, &g.members, ZONE_HEAD, [160, 100], cv.width - 16);
            let alt_y = edge_resize(&g.start, [0, d[1]], sides, &g.members, ZONE_HEAD, [160, 100], cv.width - 16);
            let Some(now) = [want, alt_x, alt_y].into_iter().find(|r| !hits(r) || inside(r)) else { return };
            update.zn.b.set(now);
            update.zn.w.set_size_request(now[2], now[3]);
            update.fixed.move_(&update.zn.w, now[0] as f64, now[1] as f64);
            cv.recount();
        },
        move |moved| {
            let Some(cv) = end.cv.upgrade() else { return };
            if moved {
                save_zone(&end.app, &end.zn.id, end.zn.b.get());
                cv.recount();
                cv.extent();
            }
        },
    );
}
