//! Холст: размеры, перенос и растяжение, страница обзора.

use super::*;

/// Карточка на холсте: номер, окно и текущее положение.
pub(super) struct Cd {
    pub(super) id: String,
    pub(super) w: Overlay,
    pub(super) b: Cell<B>,
}

/// Зона на холсте: номер, окно, положение и свёрнута ли.
pub(super) struct Zn {
    pub(super) id: String,
    pub(super) w: Overlay,
    pub(super) b: Cell<B>,
    pub(super) folded: bool,
    pub(super) members: Vec<String>,
    pub(super) count: gtk4::Label,
}

impl Zn {
    /// Сколько места зона занимает на холсте: развёрнутая — всю рамку, свёрнутая — только полосу шапки той же ширины.
    pub(super) fn footprint(&self) -> B {
        let b = self.b.get();
        if self.folded {
            [b[0], b[1], b[2], ZONE_HEAD]
        } else {
            b
        }
    }
}

/// Холст: ссылка на приложение, поле `Fixed`, списки карточек и зон; общее состояние перетаскивания и размера.
pub(super) struct Cv {
    pub(super) app: Rc<App>,
    pub(super) fixed: glib::WeakRef<Fixed>,
    pub(super) cards: RefCell<Vec<Rc<Cd>>>,
    pub(super) zones: RefCell<Vec<Rc<Zn>>>,
    pub(super) defaults: HashMap<String, B>,
    pub(super) width: i32,
    pub(super) height: i32,
}

impl Cv {
    /// Всё, во что карточка упирается при переносе: соседние карточки и шапки зон.
    /// В зону карточка входит только через её тело: за шапку (название, ручка, счётчик) она не цепляется.
    pub(super) fn others(&self, id: &str) -> Vec<B> {
        log::trace!("desk:pages/overview/canvas::others({})", [chernila_core::journal::arg("id", &id)].join(", "));
        let heads = self
            .zones
            .borrow()
            .iter()
            .map(|z| {
                let b = z.b.get();
                [b[0], b[1], b[2], ZONE_HEAD - GAP]
            })
            .collect::<Vec<_>>();
        self.cards.borrow().iter().filter(|c| c.id != id).map(|c| c.b.get()).chain(heads).collect()
    }

    /// Развёрнутая зона, в которую попадает центр рамки.
    pub(super) fn zone_at(&self, b: &B) -> Option<Rc<Zn>> {
        self.zones.borrow().iter().find(|z| !z.folded && centre_in(&z.b.get(), b)).cloned()
    }

    /// Карточки, центр которых лежит внутри рамки.
    pub(super) fn inside(&self, z: &B) -> Vec<Rc<Cd>> {
        let zd = ZoneD { id: String::new(), b: *z, folded: false, members: vec![], title: String::new(), tags: Value::Null };
        self.cards.borrow().iter().filter(|c| in_zone_box(&zd, &c.b.get())).cloned().collect()
    }

    /// Обновить числа карточек в заголовках зон.
    pub(super) fn recount(&self) {
        for z in self.zones.borrow().iter().filter(|z| !z.folded) {
            z.count.set_text(&self.inside(&z.b.get()).len().to_string());
        }
    }

    /// Подогнать размер холста под самую дальнюю карточку или зону, чтобы прокрутка доставала до всех.
    pub(super) fn extent(&self) {
        let Some(f) = self.fixed.upgrade() else { return };
        let boxes = self.cards.borrow().iter().map(|c| c.b.get()).chain(self.zones.borrow().iter().map(|z| z.b.get())).collect::<Vec<_>>();
        let right = boxes.iter().map(|b| b[0] + b[2]).max().unwrap_or(0);
        let bottom = boxes.iter().map(|b| b[1] + b[3]).max().unwrap_or(0);
        // пока всё помещается, холст не навязывает размер: он занимает окно и полос прокрутки нет
        // запас у края (по раскладке карточка не ближе 16 px) полосу не вызывает: она нужна, только когда карточка вышла за окно
        f.set_size_request(if right > self.width - 8 { right + 24 } else { -1 }, if bottom > self.height - 8 { bottom + 24 } else { -1 });
    }

    /// Подсветить зону, над которой сейчас находится перетаскиваемая карточка.
    pub(super) fn mark_zone(&self, card: Option<B>) {
        log::debug!("desk:pages/overview/canvas::mark_zone");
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

/// Ручка изменения размера в правом нижнем углу карточки.
pub(super) fn grip() -> gtk4::Label {
    let g = gtk4::Label::new(Some("◢"));
    g.add_css_class("grip");
    g.set_halign(Align::End);
    g.set_valign(Align::End);
    g
}

/// Маленькая кнопка в заголовке карточки с подсказкой.
pub(super) fn head_button(text: &str, tip: &str) -> gtk4::Button {
    log::trace!(
        "desk:pages/overview/canvas::head_button({})",
        [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("tip", &tip)].join(", ")
    );
    let b = button(text);
    b.add_css_class("cardbtn");
    crate::mask::tip(&b, tip);
    b
}

/// Прокрутка холста по вертикали: нужна, чтобы карточку нельзя было утащить ниже видимой области.
pub(super) fn view_top(fixed: &Fixed) -> i32 {
    fixed
        .parent()
        .and_then(|p| p.downcast::<gtk4::Viewport>().ok())
        .map_or(0, |v| gtk4::prelude::ScrollableExt::vadjustment(&v).unwrap_or_default().value() as i32)
}

/// Подключить перетаскивание левой кнопкой: `begin` при нажатии, `update(dx, dy)` после сдвига больше 5 пикселей (смещение считается в координатах `stable`, чтобы не дрожать, когда сам виджет двигается), `end(было_ли_движение)` при отпускании.
pub(super) fn dragger(
    widget: &impl IsA<Widget>,
    stable: &impl IsA<Widget>,
    begin: impl Fn() + 'static,
    update: impl Fn(f64, f64) + 'static,
    end: impl Fn(bool) + 'static,
) {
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

/// Окно подтверждения с вопросом и действием по «да».
pub(super) fn confirm(app: &Rc<App>, question: &str, action: impl Fn() + 'static) {
    log::trace!("desk:pages/overview/canvas::confirm({})", [chernila_core::journal::arg("question", &question)].join(", "));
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

/// Выполнить действие один раз, когда у окна прокрутки появился размер (до этого холст расставлять нельзя).
pub(super) fn when_sized(w: &ScrolledWindow, f: impl FnOnce(i32, i32) + 'static) {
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
    /// Размер холста с прошлого показа: по нему страница строится сразу, без пустого кадра в ожидании размера.
    static LAST_SIZE: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

/// Страница «Обзор»: строка инструментов и холст с карточками и зонами.
pub fn page(app: &Rc<App>) -> Widget {
    let root = column(8);
    let tools = row(6);
    // кнопки живут в строке записи, справа от поля: отдельная строка холсту не нужна.
    // В узком окне они прокручиваются, а не распирают окно шире экрана
    let strip = ScrolledWindow::builder()
        .child(&tools)
        .hscrollbar_policy(gtk4::PolicyType::External)
        .vscrollbar_policy(gtk4::PolicyType::Never)
        .propagate_natural_width(true)
        .build();
    strip.add_css_class("canvas-tools");
    drop_tools(app);
    app.quick_row.append(&strip);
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

/// Наполнить холст: собрать расстановку, привести её в порядок (`settle`), создать окна карточек и зон.
pub(super) fn populate(app: &Rc<App>, scroll: &ScrolledWindow, tools: &GBox, width: i32, height: i32) {
    log::trace!(
        "desk:pages/overview/canvas::populate({})",
        [chernila_core::journal::arg("width", &width), chernila_core::journal::arg("height", &height)].join(", ")
    );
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
            // «задачи» и «вишлист» — основные карточки: их возвращают через «закрепить», а не через «скрытые»
            if !BUILTIN.contains(&spec.id.as_str()) {
                hidden.push(spec);
            }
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
    tool(
        "+ стикер",
        Box::new(move || {
            a.act("add_sticker", a.in_space(json!({})));
        }),
    );
    let a = app.clone();
    tool("+ карточка", Box::new(move || pin_picker(&a)));
    let (a, c) = (app.clone(), Rc::downgrade(&cv));
    tool(
        "+ зона",
        Box::new(move || {
            let Some(cv) = c.upgrade() else { return };
            let bottom = cv.cards.borrow().iter().map(|c| c.b.get()).chain(cv.zones.borrow().iter().map(|z| z.b.get())).map(|b| b[1] + b[3]).max().unwrap_or(0);
            a.act("add_zone", a.in_space(json!({"title": "зона", "box": [20, bottom + 20, 520, 320]})));
        }),
    );
    let c = Rc::downgrade(&cv);
    tool(
        "⊞ выровнять",
        Box::new(move || {
            if let Some(cv) = c.upgrade() {
                arrange(&cv);
            }
        }),
    );
    if !hidden.is_empty() {
        let items: Vec<(String, String, B)> = hidden.iter().map(|c| (c.id.clone(), c.title.clone(), c.b)).collect();
        let a = app.clone();
        tool(
            &format!("скрытые · {}", items.len()),
            Box::new(move || {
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
            }),
        );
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

/// Выравнивание: карточки вне зон раскладываются заново, зоны встают под ними целиком (их размер и карточки внутри не меняются).
pub(super) fn arrange(cv: &Rc<Cv>) {
    log::debug!("desk:pages/overview/canvas::arrange");
    let app = &cv.app;
    let data = app.data.borrow().clone();
    let (width, height) = (cv.width.max(720), cv.height);
    /// Зона вместе с её карточками при выравнивании: размер и состав.
    struct Group {
        id: String,
        at: [i32; 2],
        folded: bool,
        w: i32,
        h: i32,
        members: Vec<(String, B)>,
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
        groups.push(Group { id, at: [b[0], b[1]], folded: node.folded, w: b[2], h: b[3], members });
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
        // внутри зоны ничего не перестраивается: размер зоны и положение карточек в ней сохраняются, зона переезжает целиком
        let (w, h) = (g.w, g.h);
        // свёрнутая зона занимает только полосу шапки: под неё место не резервируется
        let seen = if g.folded { ZONE_HEAD } else { h };
        let put: Vec<(String, B)> = g.members.iter().map(|(id, b)| (id.clone(), [b[0] - g.at[0], b[1] - g.at[1], b[2], b[3]])).collect();
        let mut lefts: Vec<i32> = std::iter::once(16).chain(placed.iter().map(|r| r[0] + r[2] + GAP)).collect();
        let mut tops: Vec<i32> = std::iter::once(16).chain(placed.iter().map(|r| r[1] + r[3] + GAP)).collect();
        lefts.sort();
        tops.sort();
        let mut at = [16, *tops.last().unwrap_or(&16)];
        'found: for &top in &tops {
            for &left in &lefts {
                if left + w <= width - 16 && !placed.iter().any(|r| near(&[left, top, w, seen], r)) {
                    at = [left, top];
                    break 'found;
                }
            }
        }
        placed.push([at[0], at[1], w, seen]);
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
