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

/// Шапка зоны: ручка, свернуть, название, счётчик, удалить. Возвращает шапку, счётчик и кнопку «свернуть».
fn zone_head(app: &Rc<App>, z: &ZoneD) -> (GBox, gtk4::Label, gtk4::Button) {
    let head = row(4);
    head.add_css_class("zone-head");
    head.set_valign(Align::Start);
    head.set_halign(Align::Start);
    let handle = gtk4::Label::new(Some("⠿"));
    handle.add_css_class("muted");
    head.append(&handle);
    let fold = head_button(if z.folded { "▸" } else { "▾" }, if z.folded { "развернуть" } else { "свернуть" });
    head.append(&fold);
    head.append(&title_entry(app, z));
    let count = gtk4::Label::new(Some(&z.members.len().to_string()));
    count.add_css_class("chip");
    head.append(&count);
    let del = head_button("×", "удалить зону (карточки останутся)");
    let (a, zid) = (app.clone(), z.id.clone());
    del.connect_clicked(move |_| {
        a.act("delete_zone", a.in_space(json!({"zone": zid})));
    });
    head.append(&del);
    (head, count, fold)
}

/// Создать окно зоны: рамка с названием, числом карточек, кнопками, перетаскиванием и изменением размера; свёрнутая зона рисуется только заголовком.
pub(super) fn add_zone_widget(cv: &Rc<Cv>, fixed: &Fixed, z: &ZoneD) {
    let app = &cv.app;
    let ov = Overlay::new();
    ov.add_css_class("zone");
    if z.folded {
        ov.add_css_class("folded");
        ov.set_halign(Align::Start);
        ov.set_valign(Align::Start);
    }
    let (head, count, fold) = zone_head(app, z);
    ov.set_child(Some(&head));
    let g = if z.folded { None } else { Some(grip()) };
    if let Some(g) = &g {
        ov.add_overlay(g);
        ov.set_measure_overlay(g, false);
        ov.set_size_request(z.b[2], z.b[3]);
    }
    fixed.put(&ov, z.b[0] as f64, z.b[1] as f64);
    let zn = Rc::new(Zn { id: z.id.clone(), w: ov, b: Cell::new(z.b), folded: z.folded, members: z.members.clone(), count });
    cv.zones.borrow_mut().push(zn.clone());
    let ctx = Ctx { cv: Rc::downgrade(cv), zn, fixed: fixed.clone(), app: app.clone() };
    wire_fold(&ctx, &fold);
    wire_move(&ctx, &head);
    if let Some(g) = g {
        wire_resize(&ctx, &g);
    }
}

/// Свернуть и развернуть: в свёрнутой зоне запоминаются её карточки.
fn wire_fold(ctx: &Ctx, fold: &gtk4::Button) {
    let ctx = ctx.clone();
    fold.connect_clicked(move |_| {
        let Some(cv) = ctx.cv.upgrade() else { return };
        let members: Vec<String> = if ctx.zn.folded { vec![] } else { cv.inside(&ctx.zn.b.get()).iter().map(|c| c.id.clone()).collect() };
        let args = json!({"zone": ctx.zn.id, "folded": !ctx.zn.folded, "members": members});
        ctx.app.act("update_zone", ctx.app.in_space(args));
    });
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

/// Растяжение зоны за уголок.
fn wire_resize(ctx: &Ctx, grip: &gtk4::Label) {
    let size0 = Rc::new(Cell::new([0, 0]));
    let (begin, update, end) = (ctx.clone(), ctx.clone(), ctx.clone());
    let (s1, s2) = (size0.clone(), size0);
    dragger(
        grip,
        &ctx.fixed,
        move || {
            if begin.cv.upgrade().is_some() {
                s1.set([begin.zn.b.get()[2], begin.zn.b.get()[3]]);
            }
        },
        move |dx, dy| {
            let Some(cv) = update.cv.upgrade() else { return };
            let b = update.zn.b.get();
            let s = s2.get();
            let room = (cv.width - 16 - b[0]).max(200);
            let (w, h) = ((s[0] + dx as i32).clamp(200, room), (s[1] + dy as i32).max(120));
            update.zn.b.set([b[0], b[1], w, h]);
            update.zn.w.set_size_request(w, h);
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
