// Образец на GTK4 + layer-shell: ввод на русском, редактор, прокрутка карточек и холст с зазорами.
use std::{cell::RefCell, rc::Rc};

use gtk4::prelude::*;
use gtk4::{gdk, glib, Align, Application, ApplicationWindow, Box as HBox, Button, Entry, EventControllerKey,
           Fixed, GestureDrag, Label, Orientation, ScrolledWindow, TextView, WrapMode};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

/// Зазор между карточками.
const GAP: f64 = 14.0;

/// Прямоугольник (x, y, ширина, высота).
type Rect = (f64, f64, f64, f64);
/// Ближе ли два прямоугольника друг к другу, чем GAP.
fn near(a: Rect, b: Rect) -> bool {
    a.0 < b.0 + b.2 + GAP && b.0 < a.0 + a.2 + GAP && a.1 < b.1 + b.3 + GAP && b.1 < a.1 + a.3 + GAP
}

/// Карточка-образец с текстом и размером.
fn card(text: &str, w: i32, h: i32) -> Label {
    let l = Label::new(Some(text));
    l.set_size_request(w, h);
    l.add_css_class("card");
    l
}

/// Окно-образец: слой layer-shell, поле ввода, редактор, прокрутка и холст с карточками.
fn build(app: &Application) {
    let win = ApplicationWindow::new(app);
    win.init_layer_shell();
    win.set_layer(Layer::Top);
    win.set_keyboard_mode(KeyboardMode::OnDemand);
    win.set_namespace(Some("proto-gtk"));
    for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] { win.set_anchor(edge, false); }
    win.set_default_size(900, 640);

    let css = gtk4::CssProvider::new();
    css.load_from_data(
        "window { background: #1c1b1a; color: #cecdc3; } .card { background: #282726; border-radius: 10px; padding: 12px; } \
         entry, textview { background: #282726; color: #cecdc3; } .canvas { background: #141413; border-radius: 10px; }");
    gtk4::style_context_add_provider_for_display(&gdk::Display::default().unwrap(), &css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);

    let root = HBox::new(Orientation::Vertical, 12);
    root.set_margin_top(16); root.set_margin_bottom(16); root.set_margin_start(16); root.set_margin_end(16);
    root.append(&Label::builder().label("Образец GTK4 + layer-shell (Esc — выход)").halign(Align::Start).build());

    let row = HBox::new(Orientation::Horizontal, 10);
    let entry = Entry::builder().placeholder_text("строка ввода: проверьте русский и Alt+Shift").hexpand(true).build();
    let echo = Label::new(Some("введено: "));
    let clicks = Rc::new(RefCell::new(0));
    let btn = Button::with_label("нажатий: 0");
    { let btn2 = btn.clone(); let c = clicks.clone();
      btn.connect_clicked(move |_| { *c.borrow_mut() += 1; btn2.set_label(&format!("нажатий: {}", c.borrow())); }); }
    { let echo = echo.clone(); entry.connect_changed(move |e| echo.set_text(&format!("введено: {}", e.text()))); }
    row.append(&entry); row.append(&btn);
    root.append(&row); root.append(&echo);

    let editor = TextView::new();
    editor.set_wrap_mode(WrapMode::Word);
    editor.buffer().set_text("# Заметка\nПривет, мир. Проверка кириллицы и переноса строк.");
    let editor_scroll = ScrolledWindow::builder().child(&editor).min_content_height(110).build();
    root.append(&editor_scroll);

    // холст: карточки тянутся мышью, но не ближе зазора друг к другу
    let canvas = Fixed::new();
    canvas.add_css_class("canvas");
    canvas.set_size_request(-1, 230);
    let rects: Rc<RefCell<Vec<Rect>>> = Rc::new(RefCell::new(vec![(20.0, 20.0, 200.0, 80.0), (260.0, 40.0, 200.0, 80.0), (500.0, 20.0, 200.0, 80.0)]));
    for (i, r) in rects.borrow().clone().into_iter().enumerate() {
        let c = card(&format!("карточка {}\nтяните мышью", i + 1), r.2 as i32, r.3 as i32);
        canvas.put(&c, r.0, r.1);
        let drag = GestureDrag::new();
        let start: Rc<RefCell<(f64, f64)>> = Rc::new(RefCell::new((0.0, 0.0)));
        { let (rects, start) = (rects.clone(), start.clone());
          drag.connect_drag_begin(move |_, _, _| { let r = rects.borrow()[i]; *start.borrow_mut() = (r.0, r.1); }); }
        { let (rects, start, canvas, c) = (rects.clone(), start.clone(), canvas.clone(), c.clone());
          drag.connect_drag_update(move |_, dx, dy| {
              let s = *start.borrow();
              let mut list = rects.borrow_mut();
              let cur = list[i];
              let want = ((s.0 + dx).max(0.0), (s.1 + dy).max(0.0), cur.2, cur.3);
              // идём от прежнего места к желаемому, пока не упрёмся в соседа
              let ok = |p: Rect| list.iter().enumerate().all(|(j, o)| j == i || !near(p, *o));
              let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
              let at = |t: f64| (cur.0 + (want.0 - cur.0) * t, cur.1 + (want.1 - cur.1) * t, cur.2, cur.3);
              if ok(want) { lo = 1.0 } else { for _ in 0..12 { let mid = (lo + hi) / 2.0; if ok(at(mid)) { lo = mid } else { hi = mid } } }
              let p = at(lo);
              list[i] = p;
              canvas.move_(&c, p.0, p.1);
          });
        }
        c.add_controller(drag);
    }
    root.append(&canvas);

    let list = HBox::new(Orientation::Vertical, 14);
    for i in 0..60 { list.append(&card(&format!("карточка {i}: задача #{} · срок завтра", i % 7), -1, -1)); }
    root.append(&ScrolledWindow::builder().child(&list).vexpand(true).build());

    let key = EventControllerKey::new();
    { let app = app.clone(); key.connect_key_pressed(move |_, k, _, _| { if k == gdk::Key::Escape { app.quit(); } glib::Propagation::Proceed }); }
    win.add_controller(key);
    win.set_child(Some(&root));
    win.present();
}

/// Запуск образца.
fn main() -> glib::ExitCode {
    let app = Application::builder().application_id("local.proto.gtk").build();
    app.connect_activate(build);
    app.run()
}
