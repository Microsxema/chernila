//! Линейные значки из дизайна: контуры в сетке 24×24, рисуются цветом текста кнопки.

use gtk4::prelude::*;
use gtk4::{Box as GBox, Button, DrawingArea, Label, Orientation};

/// Терминал (кнопка SSH).
pub const TERMINAL: &str = "M3 4h18v16H3z M6 8l4 4-4 4 M13 16h5";
/// Плюс (добавить).
pub const ADD: &str = "M12 4v16 M4 12h16";
/// Редактор (IDE).
pub const IDE: &str = "M5 4h14v16H5z M9 4v16";
/// Claude.
pub const CLAUDE: &str = "M12 3v18 M3 12h18 M5.6 5.6l12.8 12.8 M18.4 5.6L5.6 18.4";
/// Codex.
pub const CODEX: &str = "M8 3L3 8v8l5 5 M16 3l5 5v8l-5 5 M9 9l-3 3 3 3 M15 9l3 3-3 3";
/// Папка.
pub const FOLDER: &str = "M3 7h7l2 2h9v11H3z";
/// Лупа; «O x y r» — окружность (своё дополнение к контуру SVG).
pub const SEARCH: &str = "O10 10 7 M15 15l6 6";
/// Звезда (вишлист).
pub const STAR: &str = "M12 3L14.7 8.6L20.8 9.5L16.4 13.8L17.4 19.9L12 17L6.6 19.9L7.6 13.8L3.2 9.5L9.3 8.6Z";
/// Монитор (система).
pub const MONITOR: &str = "M3 4h18v12H3z M8 20h8 M12 16v4";
/// Ползунки (настройки).
pub const SLIDERS: &str = "M4 7h10 M18 7h2 M4 17h2 M10 17h10 M16 5v4 M8 15v4";
/// Колокол (уведомления).
pub const BELL: &str = "M6 17v-6l3-6h6l3 6v6l2 2H4z M10 21h4";
/// Круг с чертой (тихий режим).
pub const QUIET: &str = "O12 12 8 M8 12h8";
/// Кольцо (режим стримера).
pub const RING: &str = "O12 12 8 O12 12 3";

/// Обновить: почти замкнутая стрелка по кругу.
pub const REFRESH: &str = "M17.7 7.2 L19.4 10.7 L19 14.6 L16.8 17.7 L13.3 19.4 L9.4 19 L6.3 16.8 L4.6 13.3 L5 9.4 L7.2 6.3 M20 3.5V8.5h-5";
/// Галочка.
/// Часы (срок).
pub const CLOCK: &str = "O12 12 9 M12 7v5l3 2";
/// Ветка git.
pub const BRANCH: &str = "O7 5 2 O7 19 2 O17 7 2 M7 7V17 M17 9V11L7 14";
/// Календарь.
pub const CALENDAR: &str = "M4 6h16v14H4z M4 10h16 M8 3v4 M16 3v4";
pub const CHECK: &str = "M5 12l5 5 9-10";
/// Карандаш.
pub const EDIT: &str = "M4 20l1-4 11-11 3 3L8 19z";

/// Значок кнопки запуска по её названию.
pub fn for_launcher(title: &str) -> &'static str {
    log::trace!("desk:icons::for_launcher({})", [chernila_core::journal::arg("title", &title)].join(", "));
    let lower = title.to_lowercase();
    if lower.starts_with("claude") {
        CLAUDE
    } else if lower.starts_with("codex") {
        CODEX
    } else if lower == "терминал" || lower == "terminal" {
        TERMINAL
    } else if lower == "файлы" || lower == "files" {
        FOLDER
    } else {
        IDE
    }
}

/// Одна команда контура: ход к точке или линия; `close` замыкает фигуру.
#[derive(Debug, PartialEq)]
enum Step {
    Move(f64, f64),
    Line(f64, f64),
    Circle(f64, f64, f64),
    Close,
}

/// Разобрать контур: M/m, L/l, H/h, V/v, Z/z; числа через пробел, запятую или знак минуса.
fn parse(path: &str) -> Vec<Step> {
    log::trace!("desk:icons::parse({})", [chernila_core::journal::arg("path", &path)].join(", "));
    let mut steps = Vec::new();
    let (mut x, mut y, mut start) = (0.0, 0.0, (0.0, 0.0));
    let mut chars = path.chars().peekable();
    let mut command = ' ';
    let mut numbers: Vec<f64> = Vec::new();
    let flush = |command: char, numbers: &mut Vec<f64>, steps: &mut Vec<Step>, x: &mut f64, y: &mut f64, start: &mut (f64, f64)| {
        let rel = command.is_lowercase();
        let n = numbers.clone();
        numbers.clear();
        match command.to_ascii_uppercase() {
            'M' if n.len() >= 2 => {
                (*x, *y) = if rel { (*x + n[0], *y + n[1]) } else { (n[0], n[1]) };
                *start = (*x, *y);
                steps.push(Step::Move(*x, *y));
            }
            'L' if n.len() >= 2 => {
                (*x, *y) = if rel { (*x + n[0], *y + n[1]) } else { (n[0], n[1]) };
                steps.push(Step::Line(*x, *y));
            }
            'H' if !n.is_empty() => {
                *x = if rel { *x + n[0] } else { n[0] };
                steps.push(Step::Line(*x, *y));
            }
            'V' if !n.is_empty() => {
                *y = if rel { *y + n[0] } else { n[0] };
                steps.push(Step::Line(*x, *y));
            }
            'O' if n.len() >= 3 => steps.push(Step::Circle(n[0], n[1], n[2])),
            'Z' => {
                (*x, *y) = *start;
                steps.push(Step::Close);
            }
            _ => {}
        }
    };
    while let Some(&c) = chars.peek() {
        if c.is_alphabetic() {
            flush(command, &mut numbers, &mut steps, &mut x, &mut y, &mut start);
            command = c;
            chars.next();
            if c.eq_ignore_ascii_case(&'z') {
                flush(command, &mut numbers, &mut steps, &mut x, &mut y, &mut start);
                command = ' ';
            }
        } else if c == '-' || c.is_ascii_digit() || c == '.' {
            let mut text = String::new();
            text.push(c);
            chars.next();
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() || d == '.' {
                    text.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            numbers.push(text.parse().unwrap_or(0.0));
            // пара чисел сразу превращается в шаг, чтобы «l4 4-4 4» читалось как два отрезка
            let need = match command.to_ascii_uppercase() {
                'H' | 'V' => 1,
                'O' => 3,
                _ => 2,
            };
            if numbers.len() == need {
                flush(command, &mut numbers, &mut steps, &mut x, &mut y, &mut start);
                // следующая пара после «M» продолжается линией
                if command == 'M' {
                    command = 'L';
                } else if command == 'm' {
                    command = 'l';
                }
            }
        } else {
            chars.next();
        }
    }
    flush(command, &mut numbers, &mut steps, &mut x, &mut y, &mut start);
    steps
}

/// Значок нужного размера; цвет берётся у кнопки, в которой он лежит.
pub fn glyph(path: &'static str, size: i32) -> DrawingArea {
    log::trace!("desk:icons::glyph({})", [chernila_core::journal::arg("path", &path), chernila_core::journal::arg("size", &size)].join(", "));
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_valign(gtk4::Align::Center);
    let steps = parse(path);
    area.set_draw_func(move |area, cr, width, height| {
        let color = area.color();
        cr.set_source_rgba(f64::from(color.red()), f64::from(color.green()), f64::from(color.blue()), f64::from(color.alpha()));
        cr.scale(f64::from(width) / 24.0, f64::from(height) / 24.0);
        cr.set_line_width(1.8);
        cr.set_line_cap(gtk4::cairo::LineCap::Round);
        cr.set_line_join(gtk4::cairo::LineJoin::Round);
        for step in &steps {
            match step {
                Step::Move(x, y) => cr.move_to(*x, *y),
                Step::Line(x, y) => cr.line_to(*x, *y),
                Step::Circle(x, y, r) => {
                    cr.new_sub_path();
                    cr.arc(*x, *y, *r, 0.0, std::f64::consts::TAU);
                }
                Step::Close => cr.close_path(),
            }
        }
        let _ = cr.stroke();
    });
    area
}

/// Кнопка со значком и подписью.
pub fn icon_button(path: &'static str, text: &str) -> Button {
    log::trace!("desk:icons::icon_button({})", [chernila_core::journal::arg("path", &path), chernila_core::journal::arg("text", &text)].join(", "));
    let b = Button::new();
    b.add_css_class("flat");
    let inner = GBox::new(Orientation::Horizontal, 8);
    inner.set_halign(gtk4::Align::Center);
    inner.append(&glyph(path, 16));
    inner.append(&Label::new(Some(text)));
    b.set_child(Some(&inner));
    b
}

/// Пункт боковой панели: значок слева, подпись и необязательная подсказка справа.
pub fn side_button(path: &'static str, text: &str, hint: &str) -> Button {
    log::trace!(
        "desk:icons::side_button({})",
        [chernila_core::journal::arg("path", &path), chernila_core::journal::arg("text", &text), chernila_core::journal::arg("hint", &hint)].join(", ")
    );
    let b = Button::new();
    b.add_css_class("flat");
    let inner = GBox::new(Orientation::Horizontal, 10);
    inner.append(&glyph(path, 16));
    let name = Label::new(Some(text));
    name.set_xalign(0.0);
    name.set_hexpand(true);
    inner.append(&name);
    if !hint.is_empty() {
        let h = Label::new(Some(hint));
        h.add_css_class("muted");
        inner.append(&h);
    }
    b.set_child(Some(&inner));
    b
}

/// Сменить подпись пункта боковой панели, не трогая значок.
pub fn set_side_text(b: &Button, text: &str) {
    log::debug!("desk:icons::set_side_text({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let Some(inner) = b.child().and_then(|c| c.downcast::<GBox>().ok()) else { return };
    let mut child = inner.first_child();
    while let Some(w) = child {
        if let Some(l) = w.downcast_ref::<Label>() {
            l.set_text(text);
            return;
        }
        child = w.next_sibling();
    }
}

#[cfg(test)]
mod tests {
    use super::{for_launcher, parse, Step, ADD, CLAUDE, FOLDER, IDE, SEARCH, TERMINAL};

    #[test]
    fn paths_are_parsed() {
        assert_eq!(parse(ADD), [Step::Move(12.0, 4.0), Step::Line(12.0, 20.0), Step::Move(4.0, 12.0), Step::Line(20.0, 12.0)]);
        let t = parse(TERMINAL);
        assert_eq!(t[0], Step::Move(3.0, 4.0));
        assert_eq!(t[1], Step::Line(21.0, 4.0));
        assert_eq!(t[2], Step::Line(21.0, 20.0));
        assert_eq!(t[3], Step::Line(3.0, 20.0));
        assert_eq!(t[4], Step::Close);
        // «l4 4-4 4»: два отрезка вниз-вправо и вниз-влево
        assert_eq!(t[6], Step::Line(10.0, 12.0));
        assert_eq!(t[7], Step::Line(6.0, 16.0));
        assert_eq!(t.last(), Some(&Step::Line(18.0, 16.0)));
    }

    #[test]
    fn circle_and_launcher_icons() {
        assert_eq!(parse(SEARCH), [Step::Circle(10.0, 10.0, 7.0), Step::Move(15.0, 15.0), Step::Line(21.0, 21.0)]);
        assert_eq!(for_launcher("claude resume"), CLAUDE);
        assert_eq!(for_launcher("терминал"), TERMINAL);
        assert_eq!(for_launcher("файлы"), FOLDER);
        assert_eq!(for_launcher("WebStorm"), IDE);
    }
}
