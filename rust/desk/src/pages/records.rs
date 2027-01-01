//! Общие построители дизайн-кода: заголовок секции со счётчиком и «＋», поверхность списка с общей сеткой
//! колонок, кнопки команды строки и меню записи.

use gtk4::prelude::*;
use gtk4::{Align, Widget};

use crate::app::{button, column, label, row};

/// Ширина кнопки команды строки («SSH», «Команда», программа проекта) и сторона квадратных кнопок.
pub const COMMAND_WIDTH: i32 = 114;
pub const CONTROL: i32 = 36;

/// Заголовок секции: название и счётчик в рамке; кнопка `section_add` добавляется следом.
pub fn section_head(title: &str, count: usize) -> gtk4::Box {
    log::trace!(
        "desk:pages/records::section_head({})",
        [chernila_core::journal::arg("title", &title), chernila_core::journal::arg("count", &count)].join(", ")
    );
    let head = row(8);
    head.add_css_class("section-head");
    let t = label(title);
    t.add_css_class("section-title");
    t.set_wrap(false);
    let n = label(&count.to_string());
    n.add_css_class("count-chip");
    n.set_wrap(false);
    n.set_hexpand(false);
    n.set_valign(Align::Center);
    head.append(&t);
    head.append(&n);
    head
}

/// Оранжевый «＋» 36×36 без заливки; подсказка и доступное имя называют объект.
pub fn section_add(tip: &str, on_add: impl Fn() + 'static) -> gtk4::Button {
    log::trace!("desk:pages/records::section_add({})", [chernila_core::journal::arg("tip", &tip)].join(", "));
    let b = crate::icons::icon_button(crate::icons::ADD, "");
    if let Some(inner) = b.child().and_then(|c| c.downcast::<gtk4::Box>().ok()) {
        if let Some(last) = inner.last_child() {
            inner.remove(&last);
        }
    }
    b.add_css_class("section-add");
    b.set_tooltip_text(Some(tip));
    b.update_property(&[gtk4::accessible::Property::Label(tip)]);
    b.set_size_request(CONTROL, CONTROL);
    b.connect_clicked(move |_| on_add());
    b
}

/// Кнопка команды строки: значок и подпись, одна ширина у всей роли.
pub fn command_button(icon: &'static str, text: &str) -> gtk4::Button {
    log::trace!("desk:pages/records::command_button({})", [chernila_core::journal::arg("icon", &icon), chernila_core::journal::arg("text", &text)].join(", "));
    let b = crate::icons::icon_button(icon, text);
    b.add_css_class("outline");
    b.add_css_class("command");
    b.set_size_request(COMMAND_WIDTH, CONTROL);
    b
}

/// Кнопка меню записи «⋯» 36×36 с подсказкой.
pub fn menu_button(tip: &str, on: impl Fn() + 'static) -> gtk4::Button {
    log::trace!("desk:pages/records::menu_button({})", [chernila_core::journal::arg("tip", &tip)].join(", "));
    let b = button("⋯");
    b.add_css_class("dots");
    b.set_tooltip_text(Some(tip));
    b.update_property(&[gtk4::accessible::Property::Label(tip)]);
    b.set_size_request(CONTROL, CONTROL);
    b.connect_clicked(move |_| on());
    b
}

/// Общая сетка таблиц страницы: гибкие колонки одной ширины, затем колонка фиксированной ширины и действия.
pub struct Grid {
    fixed: i32,
    actions: i32,
    /// Узкое окно: шапка скрыта, значения идут столбиком слева, кнопки справа.
    compact: bool,
}

/// Колонка справа: команда, зазор 8 и «⋯».
pub const ACTIONS_WIDTH: i32 = COMMAND_WIDTH + 8 + CONTROL;

impl Grid {
    pub fn new() -> Grid {
        Grid { fixed: 160, actions: ACTIONS_WIDTH, compact: false }
    }

    /// Сетка с заданными ширинами колонки состояния и колонки действий.
    pub fn sized(fixed: i32, actions: i32) -> Grid {
        log::trace!(
            "desk:pages/records::sized({})",
            [chernila_core::journal::arg("fixed", &fixed), chernila_core::journal::arg("actions", &actions)].join(", ")
        );
        Grid { fixed, actions, compact: false }
    }

    /// Подстроить сетку под ширину окна: до 1100 px таблица компактная.
    pub fn adaptive(mut self, app: &crate::app::App) -> Grid {
        self.compact = !matches!(app.flag("layout").as_str(), "" | "wide");
        self
    }

    /// Поверхность списка: рамка, радиус 9, внутри шапка и строки с линией между ними.
    pub fn surface(&self) -> gtk4::Box {
        let s = column(0);
        s.add_css_class("data-table");
        s.set_overflow(gtk4::Overflow::Hidden);
        s
    }

    /// Строка: ячейки по растягиваемым колонкам, затем ячейка шириной `fixed` и кнопки справа.
    pub fn line(&self, class: &str, cells: &[&Widget], fixed: &Widget, actions: &gtk4::Box) -> gtk4::Box {
        log::trace!("desk:pages/records::line({})", [chernila_core::journal::arg("class", &class)].join(", "));
        let line = row(16);
        line.add_css_class(class);
        // подписи ячеек не переносятся по буквам: длинное значение обрезается с многоточием
        for cell in cells.iter().chain(std::iter::once(&fixed)) {
            if let Some(l) = cell.downcast_ref::<gtk4::Label>() {
                l.set_wrap(false);
                l.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            }
        }
        if self.compact {
            let stack = column(2);
            stack.set_hexpand(true);
            stack.set_valign(Align::Center);
            for cell in cells {
                stack.append(*cell);
            }
            fixed.set_halign(Align::Start);
            stack.append(fixed);
            line.append(&stack);
            actions.set_halign(Align::End);
            actions.set_valign(Align::Center);
            line.append(actions);
            return line;
        }
        let flex = row(16);
        flex.set_homogeneous(true);
        flex.set_hexpand(true);
        for cell in cells {
            let wrap = column(0);
            wrap.set_valign(Align::Center);
            wrap.append(*cell);
            flex.append(&wrap);
        }
        line.append(&flex);
        fixed.set_valign(Align::Center);
        fixed.set_size_request(self.fixed, -1);
        line.append(fixed);
        actions.set_size_request(self.actions, -1);
        actions.set_halign(Align::End);
        actions.set_valign(Align::Center);
        line.append(actions);
        line
    }

    /// Шапка с подписями колонок; пустые подписи оставляют место.
    pub fn head(&self, titles: &[&str], fixed: &str) -> gtk4::Box {
        log::trace!("desk:pages/records::head({})", [chernila_core::journal::arg("titles", &titles), chernila_core::journal::arg("fixed", &fixed)].join(", "));
        if self.compact {
            let hidden = row(0);
            hidden.set_visible(false);
            return hidden;
        }
        let cells: Vec<gtk4::Label> = titles.iter().map(|t| caption(t)).collect();
        let refs: Vec<&Widget> = cells.iter().map(|c| c.upcast_ref::<Widget>()).collect();
        let fixed = caption(fixed);
        self.line("rec-head", &refs, fixed.upcast_ref(), &row(0))
    }
}

fn caption(text: &str) -> gtk4::Label {
    log::trace!("desk:pages/records::caption({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = label(text);
    l.add_css_class("field-caption");
    l.set_xalign(0.0);
    l.set_wrap(false);
    l
}
