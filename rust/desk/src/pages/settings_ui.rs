//! Общие части страниц настроек: двухпанельная сетка, заголовок раздела, карточка, строка параметра,
//! раскрывающаяся форма и сворачиваемая справка. Размеры и цвета лежат в style.css (классы `settings-*`).

use gtk4::prelude::*;
use gtk4::{Align, Box as GBox, Button, Label, Orientation, PolicyType, Revealer, RevealerTransitionType, ScrolledWindow, Separator, Widget};

use crate::app::{column, label, row};
use crate::icons;

/// Ширина левой панели навигации.
const NAV_WIDTH: i32 = 220;
/// Расстояние между панелями и между карточками в панели.
const PANEL_GAP: i32 = 16;
/// Время раскрытия формы или справки, мс.
const REVEAL_MS: u32 = 140;

/// Ниже этой ширины окна меню разделов ложится полосой над содержимым (как в прототипе при ширине до 800 px).
pub const NARROW_WINDOW: i32 = 820;

/// Двухпанельная сетка: слева навигация из кнопок, справа панель содержимого. Панели растянуты на одну высоту.
/// В узком окне меню становится горизонтальной полосой над панелью. Возвращает сетку и правую панель,
/// куда кладут заголовок раздела и содержимое.
pub fn settings_layout(nav: &[Button], narrow: bool) -> (GBox, GBox) {
    log::trace!(
        "desk:pages/settings_ui::settings_layout({})",
        [chernila_core::journal::arg("items", &nav.len()), chernila_core::journal::arg("narrow", &narrow)].join(", ")
    );
    let layout = GBox::new(if narrow { Orientation::Vertical } else { Orientation::Horizontal }, PANEL_GAP);
    layout.set_vexpand(true);
    layout.add_css_class("settings-layout");
    let menu = GBox::new(if narrow { Orientation::Horizontal } else { Orientation::Vertical }, 4);
    menu.add_css_class("settings-nav");
    for button in nav {
        menu.append(button);
    }
    // меню лежит в прокрутке: в узком окне оно не шире экрана, а лишние пункты уходят за край
    let holder = ScrolledWindow::builder().child(&menu).vscrollbar_policy(PolicyType::Never).build();
    if narrow {
        menu.add_css_class("narrow");
        holder.set_hscrollbar_policy(PolicyType::Automatic);
        holder.set_propagate_natural_height(true);
    } else {
        menu.set_vexpand(true);
        holder.set_hscrollbar_policy(PolicyType::Never);
        holder.set_size_request(NAV_WIDTH, -1);
        holder.set_hexpand(false);
        holder.set_valign(Align::Fill);
    }
    layout.append(&holder);
    let panel = column(0);
    panel.add_css_class("settings-panel");
    panel.set_hexpand(true);
    panel.set_vexpand(true);
    panel.set_valign(Align::Fill);
    layout.append(&panel);
    (layout, panel)
}

/// Заголовок раздела: крупный текст и действия сразу за ним.
pub fn section_header(title: &str, actions: &[&Button]) -> GBox {
    log::trace!("desk:pages/settings_ui::section_header({})", [chernila_core::journal::arg("title", &title)].join(", "));
    let header = row(8);
    header.add_css_class("settings-head");
    let name = Label::new(Some(title));
    name.add_css_class("settings-title");
    name.set_valign(Align::Center);
    name.set_xalign(0.0);
    header.append(&name);
    for action in actions {
        action.set_valign(Align::Center);
        header.append(*action);
    }
    header
}

/// Плоская кнопка «Обновить» со значком.
pub fn refresh_button(on_click: impl Fn() + 'static) -> Button {
    let button = icons::icon_button(icons::REFRESH, "Обновить");
    button.add_css_class("refresh");
    button.connect_clicked(move |_| on_click());
    button
}

/// Колонка карточек: одинаковый интервал между ними.
pub fn cards() -> GBox {
    let holder = column(PANEL_GAP - 4);
    holder.set_hexpand(true);
    holder
}

/// Стандартная карточка.
pub fn settings_card() -> GBox {
    let card = column(0);
    card.add_css_class("settings-card");
    card
}

/// Заголовок группы карточек внутри раздела.
pub fn group_title(text: &str) -> Label {
    let title = label(text);
    title.add_css_class("group-title");
    title
}

/// Горизонтальный разделитель внутри карточки.
pub fn rule() -> Separator {
    let line = Separator::new(Orientation::Horizontal);
    line.add_css_class("settings-rule");
    line
}

/// Строка параметра: название и значение слева, действие справа. Длинное значение переносится по символам.
pub fn preference_row(title: &str, value: &str, action: Option<&Widget>) -> GBox {
    log::trace!(
        "desk:pages/settings_ui::preference_row({})",
        [chernila_core::journal::arg("title", &title), chernila_core::journal::arg("value", &value)].join(", ")
    );
    let line = row(12);
    line.add_css_class("pref-row");
    let text = column(2);
    text.set_hexpand(true);
    text.set_valign(Align::Center);
    let name = label(title);
    name.add_css_class("pref-title");
    text.append(&name);
    if !value.is_empty() {
        let shown = label(value);
        shown.add_css_class("pref-value");
        text.append(&shown);
    }
    line.append(&text);
    if let Some(action) = action {
        action.set_valign(Align::Center);
        action.set_halign(Align::End);
        action.set_hexpand(false);
        line.append(action);
    }
    line
}

/// Раскрывающаяся форма внутри карточки: кнопка переключает её, содержимое кладут в `body`.
pub fn inline_editor() -> (Revealer, GBox) {
    let body = column(10);
    body.add_css_class("inline-editor");
    let revealer = Revealer::new();
    revealer.set_transition_type(RevealerTransitionType::SlideDown);
    revealer.set_transition_duration(REVEAL_MS);
    revealer.set_child(Some(&body));
    (revealer, body)
}

/// Связать кнопку с раскрывающейся формой: повторное нажатие закрывает форму.
pub fn toggles(button: &Button, revealer: &Revealer) {
    let revealer = revealer.clone();
    button.connect_clicked(move |_| revealer.set_reveal_child(!revealer.reveals_child()));
}

/// Сворачиваемая справка: строка с названием, необязательным числом и пояснением; `on_toggle` получает новое состояние.
pub fn disclosure(title: &str, count: Option<usize>, note: &str, open: bool, on_toggle: impl Fn(bool) + 'static, body: &impl IsA<Widget>) -> GBox {
    log::trace!(
        "desk:pages/settings_ui::disclosure({})",
        [chernila_core::journal::arg("title", &title), chernila_core::journal::arg("open", &open)].join(", ")
    );
    let root = column(0);
    let head = Button::new();
    head.add_css_class("flat");
    head.add_css_class("disclosure-head");
    let line = row(8);
    let arrow = Label::new(Some(if open { "▾" } else { "▸" }));
    arrow.add_css_class("muted");
    line.append(&arrow);
    let name = Label::new(Some(title));
    name.set_xalign(0.0);
    line.append(&name);
    if let Some(count) = count {
        let badge = Label::new(Some(&count.to_string()));
        badge.add_css_class("count-badge");
        line.append(&badge);
    }
    if !note.is_empty() {
        let hint = Label::new(Some(&format!("· {note}")));
        hint.add_css_class("muted");
        hint.set_xalign(0.0);
        hint.set_ellipsize(gtk4::pango::EllipsizeMode::End);
        line.append(&hint);
    }
    head.set_child(Some(&line));
    head.set_halign(Align::Start);
    root.append(&head);
    let revealer = Revealer::new();
    revealer.set_transition_type(RevealerTransitionType::SlideDown);
    revealer.set_transition_duration(REVEAL_MS);
    revealer.set_reveal_child(open);
    revealer.set_child(Some(body));
    root.append(&revealer);
    head.connect_clicked(move |_| {
        let now = !revealer.reveals_child();
        revealer.set_reveal_child(now);
        arrow.set_text(if now { "▾" } else { "▸" });
        on_toggle(now);
    });
    root
}
