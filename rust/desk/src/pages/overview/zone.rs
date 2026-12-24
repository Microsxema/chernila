//! Зоны на холсте.

use super::*;

pub(super) fn add_zone_widget(cv: &Rc<Cv>, fixed: &Fixed, z: &ZoneD) {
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
        let tags = common::tag_text(&z.tags);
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
