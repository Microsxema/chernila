//! Карточки на холсте: тело, перенос, размер.

use super::*;

/// Содержимое стикера: картинка (если есть) и текст.
pub(super) fn sticker_body(app: &Rc<App>, s: &Value) -> Widget {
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

/// Содержимое карточки вишлиста: до восьми записей в состоянии «хочу».
pub(super) fn wish_body(app: &Rc<App>) -> Widget {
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

/// Содержимое карточки по её виду; второе значение — нужна ли карточке своя прокрутка.
pub(super) fn card_body(app: &Rc<App>, spec: &Spec) -> (Widget, bool) {
    match &spec.kind {
        Kind::Tasks => (tasks::board(app), true),
        Kind::Note { text, .. } => (crate::md::render(app, text, None, (spec.b[2] - 40).max(120)).upcast(), false),
        Kind::Sticker(s) => (sticker_body(app, s), false),
        Kind::Pin(p) => (pins::body(app, p), false),
        Kind::Wish => (wish_body(app), false),
    }
}

/// Что нужно обработчикам переноса и растяжения: холст, карточка и то, на чём она лежит.
#[derive(Clone)]
struct Ctx {
    cv: Weak<Cv>,
    cd: Rc<Cd>,
    fixed: Fixed,
    app: Rc<App>,
}

/// Кнопка «открыть» в заголовке: у заметки и вишлиста есть своя страница.
fn open_action(app: &Rc<App>, spec: &Spec) -> Option<Rc<dyn Fn()>> {
    match &spec.kind {
        Kind::Note { name, .. } => {
            let (a, n) = (app.clone(), name.clone());
            Some(Rc::new(move || a.open_note(&n)))
        }
        Kind::Wish => {
            let a = app.clone();
            Some(Rc::new(move || a.show("wish")))
        }
        _ => None,
    }
}

/// Кнопка «×»: заметку и стикер удаляют после вопроса, закреплённую панель просто убирают.
fn remove_action(app: &Rc<App>, spec: &Spec) -> Option<Rc<dyn Fn()>> {
    match &spec.kind {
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
    }
}

/// Заголовок карточки: название и кнопки (цвет стикера, открыть, скрыть, удалить).
fn card_head(app: &Rc<App>, spec: &Spec) -> GBox {
    let head = row(2);
    head.add_css_class("card-head");
    let title = gtk4::Label::new(Some(&spec.title));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
    head.append(&title);
    if let Kind::Sticker(s) = &spec.kind {
        let b = head_button("◐", "другой цвет");
        let (a, sid, color) = (app.clone(), text_of(s, "id"), s["color"].as_i64().unwrap_or(0));
        b.connect_clicked(move |_| {
            a.act("update_sticker", a.in_space(json!({"sticker": sid, "color": color + 1})));
        });
        head.append(&b);
    }
    if let Some(open) = open_action(app, spec) {
        let b = head_button("↗", "открыть");
        b.connect_clicked(move |_| open());
        head.append(&b);
    }
    // у задач и вишлиста нечего удалять (данные общие): их просто убирают с обзора этого пространства
    let removable = remove_action(app, spec).is_some();
    let hide = if removable {
        head_button("−", "скрыть с холста (вернуть: «скрытые»)")
    } else {
        head_button("×", "убрать с обзора этого пространства: данные не удаляются, вернуть можно через «+ карточка»")
    };
    let (a, id) = (app.clone(), spec.id.clone());
    hide.connect_clicked(move |_| {
        save_place(&a, &id, None);
        a.redraw_page();
    });
    head.append(&hide);
    if let Some(remove) = remove_action(app, spec) {
        let b = head_button("×", if matches!(spec.kind, Kind::Pin(_)) { "закрыть карточку" } else { "удалить" });
        b.connect_clicked(move |_| remove());
        head.append(&b);
    }
    head
}

/// Создать окно карточки: заголовок, кнопки, содержимое, перетаскивание и изменение размера — и поставить на холст.
pub(super) fn add_card(cv: &Rc<Cv>, fixed: &Fixed, spec: &Spec) {
    let app = &cv.app;
    let ov = Overlay::new();
    ov.add_css_class("card");
    ov.add_css_class(&color_class(&spec.color));
    ov.set_overflow(gtk4::Overflow::Hidden);
    let inner = column(0);
    let head = card_head(app, spec);
    inner.append(&head);
    let (body, sideways) = card_body(app, spec);
    let scroll =
        ScrolledWindow::builder().child(&body).vexpand(true).hscrollbar_policy(if sideways { PolicyType::Automatic } else { PolicyType::Never }).build();
    scroll.add_css_class("card-body");
    inner.append(&scroll);
    ov.set_child(Some(&inner));
    let g = grip();
    ov.add_overlay(&g);
    ov.set_measure_overlay(&g, false);
    ov.set_size_request(spec.b[2], spec.b[3]);
    // колесо над карточкой крутит только её содержимое: дойдя до края, оно не должно дёргать весь холст
    let wheel = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::VERTICAL);
    wheel.connect_scroll(|_, _, _| glib::Propagation::Stop);
    ov.add_controller(wheel);
    fixed.put(&ov, spec.b[0] as f64, spec.b[1] as f64);
    let cd = Rc::new(Cd { id: spec.id.clone(), w: ov, b: Cell::new(spec.b) });
    cv.cards.borrow_mut().push(cd.clone());
    let ctx = Ctx { cv: Rc::downgrade(cv), cd, fixed: fixed.clone(), app: app.clone() };
    wire_move(&ctx, &head);
    wire_resize(&ctx, &g);
}

/// Перенос за заголовок: карточка плавно догоняет цель, а не прыгает, когда отпускает препятствие.
fn wire_move(ctx: &Ctx, head: &GBox) {
    let start = Rc::new(Cell::new([0, 0]));
    let goal = Rc::new(Cell::new([0, 0]));
    let tick: Rc<RefCell<Option<gtk4::TickCallbackId>>> = Rc::new(RefCell::new(None));
    let (begin, update, end) = (ctx.clone(), ctx.clone(), ctx.clone());
    let (s1, g1, t1) = (start.clone(), goal.clone(), tick.clone());
    let (s2, g2) = (start, goal.clone());
    dragger(
        head,
        &ctx.fixed,
        move || {
            let b = begin.cd.b.get();
            s1.set([b[0], b[1]]);
            g1.set([b[0], b[1]]);
            if begin.cv.upgrade().is_some() {
                begin.cd.w.insert_before(&begin.fixed, None::<&Widget>);
            }
            if let Some(old) = t1.borrow_mut().take() {
                old.remove();
            }
            let (c, f, g, w) = (begin.cd.clone(), begin.fixed.clone(), g1.clone(), begin.cv.clone());
            *t1.borrow_mut() = Some(begin.cd.w.add_tick_callback(move |_, _| {
                ease_toward(&c, &f, g.get(), &w);
                glib::ControlFlow::Continue
            }));
        },
        move |dx, dy| {
            let Some(cv) = update.cv.upgrade() else { return };
            let b = update.cd.b.get();
            let others = cv.others(&update.cd.id);
            let ok = |p: [i32; 2]| !others.iter().any(|o| near(&[p[0], p[1], b[2], b[3]], o));
            let s = s2.get();
            let right = (cv.width - 16 - b[2]).max(0);
            let low = (view_top(&update.fixed) + cv.height - 16 - b[3]).max(s[1]).max(0);
            g2.set(slide(&ok, [b[0], b[1]], [(s[0] + dx as i32).clamp(0, right), (s[1] + dy as i32).clamp(0, low)]));
        },
        move |moved| {
            if let Some(t) = tick.borrow_mut().take() {
                t.remove();
            }
            let Some(cv) = end.cv.upgrade() else { return };
            // в конце карточка встаёт ровно в цель
            let (b, to) = (end.cd.b.get(), goal.get());
            if moved && [b[0], b[1]] != to {
                end.cd.b.set([to[0], to[1], b[2], b[3]]);
                end.fixed.move_(&end.cd.w, to[0] as f64, to[1] as f64);
            }
            cv.mark_zone(None);
            if moved {
                finish(&cv, &end);
            }
        },
    );
}

/// Шаг к цели: за кадр проходится около половины оставшегося пути, у цели — сразу в неё.
fn ease_toward(c: &Rc<Cd>, fixed: &Fixed, to: [i32; 2], cv: &Weak<Cv>) {
    let b = c.b.get();
    let ease = |d: i32| if d.abs() <= 2 { d } else { (d as f64 * 0.45).round() as i32 };
    let (nx, ny) = (b[0] + ease(to[0] - b[0]), b[1] + ease(to[1] - b[1]));
    if [nx, ny] != [b[0], b[1]] {
        c.b.set([nx, ny, b[2], b[3]]);
        fixed.move_(&c.w, nx as f64, ny as f64);
        if let Some(cv) = cv.upgrade() {
            cv.mark_zone(Some(c.b.get()));
        }
    }
}

/// Растяжение за уголок.
fn wire_resize(ctx: &Ctx, grip: &gtk4::Label) {
    let size0 = Rc::new(Cell::new([0, 0]));
    let (begin, update, end) = (ctx.clone(), ctx.clone(), ctx.clone());
    let (s1, s2) = (size0.clone(), size0);
    dragger(
        grip,
        &ctx.fixed,
        move || {
            if begin.cv.upgrade().is_some() {
                s1.set([begin.cd.b.get()[2], begin.cd.b.get()[3]]);
            }
        },
        move |dx, dy| {
            let Some(cv) = update.cv.upgrade() else { return };
            let b = update.cd.b.get();
            let others = cv.others(&update.cd.id);
            let ok = |p: [i32; 2]| !others.iter().any(|o| near(&[b[0], b[1], p[0], p[1]], o));
            let s = s2.get();
            let room = (cv.width - 16 - b[0]).max(180);
            let p = slide(&ok, [b[2], b[3]], [(s[0] + dx as i32).clamp(180, room), (s[1] + dy as i32).max(100)]);
            update.cd.b.set([b[0], b[1], p[0], p[1]]);
            update.cd.w.set_size_request(p[0], p[1]);
        },
        move |moved| {
            let Some(cv) = end.cv.upgrade() else { return };
            if moved {
                finish(&cv, &end);
            }
        },
    );
}

/// Конец переноса или растяжения: записать место и пересчитать зоны и размер холста.
fn finish(cv: &Rc<Cv>, ctx: &Ctx) {
    save_place(&ctx.app, &ctx.cd.id, Some(ctx.cd.b.get()));
    cv.recount();
    cv.extent();
}
