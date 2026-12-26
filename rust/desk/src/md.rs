//! Markdown заметок: только то, что нужно заметкам.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{glib, Align, Box as GBox, Grid, Label};
use regex::Regex;

use crate::app::{column, label, row, App};
use crate::{highlight, math, media};

/// Экранировать текст для разметки Pango.
fn esc(text: &str) -> String {
    glib::markup_escape_text(text).to_string()
}

/// Строка → разметка Pango и имена картинок из неё.
fn inline(text: &str) -> (String, Vec<String>) {
    let re = Regex::new(r"!\[([^\]]*)\]\((img/[\w.-]+)\)|\[\[([^\]]+)\]\]|\[([^\]]+)\]\((https?://[^\s)]+)\)|`([^`]+)`|\*\*([^*]+)\*\*|(https?://[^\s<>()]+)|\$([^\s$](?:[^$\n]*[^\s$])?)\$")
        .unwrap();
    let (mut out, mut images, mut last) = (String::new(), Vec::new(), 0);
    for m in re.captures_iter(text) {
        let whole = m.get(0).unwrap();
        out.push_str(&esc(&text[last..whole.start()]));
        if let Some(img) = m.get(2) {
            images.push(img.as_str().to_string());
        } else if let Some(t) = m.get(3) {
            out.push_str(&format!("<a href=\"note:{}\">{}</a>", esc(t.as_str()), esc(t.as_str())));
        } else if let Some(u) = m.get(5) {
            out.push_str(&format!("<a href=\"{}\">{}</a>", esc(u.as_str()), esc(&m[4])));
        } else if let Some(c) = m.get(6) {
            out.push_str(&format!("<span font_family=\"monospace\" foreground=\"#879a39\" background=\"#100f0f\">{}</span>", esc(c.as_str())));
        } else if let Some(b) = m.get(7) {
            out.push_str(&format!("<b>{}</b>", esc(b.as_str())));
        } else if let Some(u) = m.get(8) {
            out.push_str(&format!("<a href=\"{}\">{}</a>", esc(u.as_str()), esc(u.as_str())));
        } else if let Some(f) = m.get(9) {
            out.push_str(&format!("<span font_family=\"monospace\" foreground=\"#4385be\">{}</span>", esc(&math::to_text(f.as_str()))));
        }
        last = whole.end();
    }
    out.push_str(&esc(&text[last..]));
    (out, images)
}

/// Горизонтальная линия: три и больше одинаковых «-», «*» или «_», можно через пробелы.
fn is_rule(line: &str) -> bool {
    let marks: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3 && line.len() - line.trim_start().len() < 4 && ['-', '*', '_'].iter().any(|&m| marks.iter().all(|&c| c == m))
}

/// Выделяемая подпись с разметкой.
fn text_label(app: &Rc<App>, markup: &str) -> Label {
    let l = label("");
    l.set_markup(markup);
    l.set_selectable(true);
    let app = app.clone();
    l.connect_activate_link(move |_, uri| {
        if let Some(title) = uri.strip_prefix("note:") {
            app.open_by_title(title);
        } else {
            let url = uri.to_string();
            app.call_bg("open", serde_json::json!({"url": url}), |a, done| {
                if let Err(e) = done {
                    a.fail(&e);
                }
            });
        }
        glib::Propagation::Stop
    });
    l
}

/// Положить в ящик картинки заметки (до ширины `max`); файлы берутся из папки заметок пространства.
fn images_into(app: &Rc<App>, into: &GBox, names: &[String], max: i32) {
    let space = app.space();
    for img in names {
        if let Ok(path) = app.api.store.file(&format!("spaces/{space}/notes/{img}")) {
            if let Some(p) = media::picture(&path, max) {
                p.set_margin_top(6);
                p.set_margin_bottom(6);
                into.append(&p);
            }
        }
    }
}

/// `on_check(номер строки)` вызывается по щелчку на пункте с галочкой.
pub fn render(app: &Rc<App>, text: &str, on_check: Option<Rc<dyn Fn(usize)>>, max_image: i32) -> GBox {
    let root = column(8);
    let lines: Vec<&str> = text.split('\n').collect();
    let list_re = Regex::new(r"^(\s*)[-*] (\[[ xX]\] )?(.*)$").unwrap();
    let head_re = Regex::new(r"^(#{1,3}) (.*)$").unwrap();
    let tr = Regex::new(r"(?s)<tr[^>]*>(.*?)</tr>").unwrap();
    let td = Regex::new(r"(?s)<t[dh][^>]*>(.*?)</t[dh]>").unwrap();
    let tag = Regex::new(r"<[^>]*>").unwrap();
    let sep = Regex::new(r"^[\s|:-]+$").unwrap();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().starts_with("<table") {
            let mut source = line.to_string();
            while !source.contains("</table>") && i + 1 < lines.len() {
                i += 1;
                source.push_str(lines[i]);
            }
            let rows: Vec<Vec<String>> =
                tr.captures_iter(&source).map(|r| td.captures_iter(&r[1]).map(|c| tag.replace_all(&c[1], "").to_string()).collect()).collect();
            root.append(&table(app, &rows.iter().map(|r| r.iter().map(|c| esc(c)).collect()).collect::<Vec<_>>()));
        } else if line.trim().starts_with('|') {
            let mut rows = vec![line];
            while lines.get(i + 1).is_some_and(|l| l.trim().starts_with('|')) {
                i += 1;
                rows.push(lines[i]);
            }
            let cells: Vec<Vec<String>> =
                rows.iter().filter(|r| !sep.is_match(r)).map(|r| r.trim().trim_matches('|').split('|').map(|c| inline(c.trim()).0).collect()).collect();
            root.append(&table(app, &cells));
        } else if line.starts_with("```") {
            let lang = line.trim_start_matches('`').trim().to_string();
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            let code = code.join("\n");
            let l = label("");
            match highlight::markup(&lang, &code) {
                Some(markup) => l.set_markup(&markup),
                None => l.set_text(&code),
            }
            l.add_css_class("md-code");
            l.set_selectable(true);
            l.set_xalign(0.0);
            root.append(&l);
        } else if line.trim().starts_with("$$") {
            // формула на отдельных строках: от «$$» до «$$»
            let first = line.trim().trim_start_matches('$');
            let mut body = vec![first.to_string()];
            while !body.last().is_some_and(|l| l.trim_end().ends_with("$$")) && i + 1 < lines.len() {
                i += 1;
                body.push(lines[i].trim().to_string());
            }
            let tex = body.join(" ");
            let tex = tex.trim().trim_end_matches('$');
            let l = label("");
            l.set_markup(&format!("<span font_family=\"monospace\">{}</span>", esc(&math::to_text(tex))));
            l.add_css_class("md-math");
            l.set_selectable(true);
            l.set_xalign(0.0);
            root.append(&l);
        } else if is_rule(line) {
            let rule = gtk4::Separator::new(gtk4::Orientation::Horizontal);
            rule.add_css_class("md-rule");
            root.append(&rule);
        } else if let Some(m) = list_re.captures(line) {
            let item = row(6);
            item.set_margin_start((m[1].len() * 8) as i32);
            let check = m.get(2).map(|c| c.as_str().chars().nth(1) != Some(' '));
            let mark = Label::new(Some(match check {
                Some(true) => "☑",
                Some(false) => "☐",
                None => "•",
            }));
            mark.add_css_class("muted");
            mark.set_valign(Align::Start);
            item.append(&mark);
            let (markup, images) = inline(&m[3]);
            let body = column(2);
            body.append(&text_label(app, &markup));
            images_into(app, &body, &images, max_image);
            item.append(&body);
            if let (Some(_), Some(on)) = (check, on_check.clone()) {
                let click = gtk4::GestureClick::new();
                let at = i;
                click.connect_released(move |_, _, _, _| on(at));
                item.add_controller(click);
            }
            root.append(&item);
        } else if let Some(m) = head_re.captures(line) {
            let (markup, _) = inline(&m[2]);
            let (size, color) = match m[1].len() {
                1 => ("xx-large", "#fffcf0"),
                2 => ("x-large", "#da702c"),
                _ => ("large", "#da702c"),
            };
            let l = text_label(app, &format!("<span size=\"{size}\" foreground=\"{color}\" weight=\"bold\">{markup}</span>"));
            l.set_margin_top(10);
            root.append(&l);
        } else if !line.trim().is_empty() {
            let (markup, images) = inline(line);
            if !markup.is_empty() {
                root.append(&text_label(app, &markup));
            }
            images_into(app, &root, &images, max_image);
        }
        i += 1;
    }
    root
}

/// Нарисовать таблицу Markdown сеткой.
fn table(app: &Rc<App>, rows: &[Vec<String>]) -> Grid {
    let grid = Grid::new();
    grid.set_column_spacing(18);
    grid.set_row_spacing(4);
    for (y, cells) in rows.iter().enumerate() {
        for (x, c) in cells.iter().enumerate() {
            let l = text_label(app, c);
            l.set_hexpand(false);
            grid.attach(&l, x as i32, y as i32, 1, 1);
        }
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_rules_are_three_or_more_of_one_mark() {
        for l in ["---", "***", "___", "- - -", "-----", "  ***"] {
            assert!(is_rule(l), "{l}");
        }
        for l in ["--", "-*-", "- пункт", "    ---", "a---"] {
            assert!(!is_rule(l), "{l}");
        }
    }

    #[test]
    fn inline_formulas_turn_into_text_but_prices_stay() {
        let (m, _) = inline("Формула $E = mc^2$ и всё");
        assert!(m.contains("mc²"), "{m}");
        let (m, _) = inline("Цена 5$ и 10$ вместе");
        assert!(!m.contains("<span"), "{m}");
    }
}
