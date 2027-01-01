//! Markdown заметок: только то, что нужно заметкам.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{glib, Align, Box as GBox, Grid, Label};
use regex::Regex;

use crate::app::{column, label, row, App};
use crate::{highlight, math, media};

/// Экранировать текст для разметки Pango.
fn esc(text: &str) -> String {
    log::trace!("desk:md::esc({})", [chernila_core::journal::arg("text", &text)].join(", "));
    glib::markup_escape_text(text).to_string()
}

/// Правила строчной разметки: один разбор на всё приложение.
fn inline_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"!\[[^\]]*\]\((?P<limg>img/[\w.-]+)\)",
            r"|\[!\[(?P<ialt>[^\]]*)\]\([^)]*\)\]\((?P<iurl>https?://[^\s)]+)\)",
            r"|!\[(?P<ralt>[^\]]*)\]\((?P<rurl>https?://[^\s)]+)\)",
            r"|\[\[(?P<wiki>[^\]]+)\]\]",
            r"|\[(?P<ltext>[^\]]+)\]\((?P<lurl>https?://[^\s)]+)\)",
            r"|`(?P<code>[^`]+)`",
            r"|\*\*\*(?P<bi>[^*]+)\*\*\*",
            r"|\*\*(?P<bold>[^*]+)\*\*",
            r"|\*(?P<it>[^*\s][^*]*)\*",
            r"|~~(?P<del>[^~]+)~~",
            r"|<kbd>(?P<kbd>.*?)</kbd>",
            r"|<u>(?P<u>.*?)</u>",
            r"|<(?P<mail>[\w.+-]+@[\w.-]+)>",
            r"|(?P<url>https?://[^\s<>()]+)",
            r"|\$(?P<math>[^\s$](?:[^$\n]*[^\s$])?)\$"
        ))
        .unwrap()
    })
}

/// Строка → разметка Pango и имена картинок из неё.
fn inline(text: &str) -> (String, Vec<String>) {
    let (mut out, mut images, mut last) = (String::new(), Vec::new(), 0);
    for m in inline_re().captures_iter(text) {
        let whole = m.get(0).unwrap();
        out.push_str(&esc(&text[last..whole.start()]));
        let get = |n: &str| m.name(n).map(|g| g.as_str());
        let link = |url: &str, shown: &str| format!("<a href=\"{}\">{}</a>", esc(url), esc(shown));
        if let Some(img) = get("limg") {
            images.push(img.to_string());
        } else if let (Some(alt), Some(url)) = (get("ialt"), get("iurl")) {
            out.push_str(&link(url, &format!("изображение: {}", if alt.is_empty() { url } else { alt })));
        } else if let (Some(alt), Some(url)) = (get("ralt"), get("rurl")) {
            out.push_str(&link(url, &format!("изображение: {}", if alt.is_empty() { url } else { alt })));
        } else if let Some(t) = get("wiki") {
            out.push_str(&format!("<a href=\"note:{}\">{}</a>", esc(t), esc(t)));
        } else if let (Some(t), Some(u)) = (get("ltext"), get("lurl")) {
            out.push_str(&link(u, t));
        } else if let Some(c) = get("code") {
            out.push_str(&format!("<span font_family=\"monospace\" foreground=\"#879a39\" background=\"#100f0f\">{}</span>", esc(c)));
        } else if let Some(b) = get("bi") {
            out.push_str(&format!("<b><i>{}</i></b>", esc(b)));
        } else if let Some(b) = get("bold") {
            out.push_str(&format!("<b>{}</b>", esc(b)));
        } else if let Some(i) = get("it") {
            out.push_str(&format!("<i>{}</i>", esc(i)));
        } else if let Some(s) = get("del") {
            out.push_str(&format!("<span strikethrough=\"true\" foreground=\"#878580\">{}</span>", esc(s)));
        } else if let Some(k) = get("kbd") {
            out.push_str(&format!("<span font_family=\"monospace\" foreground=\"#cecdc3\" background=\"#343331\">\u{a0}{}\u{a0}</span>", esc(k)));
        } else if let Some(u) = get("u") {
            out.push_str(&format!("<u>{}</u>", esc(u)));
        } else if let Some(mail) = get("mail") {
            out.push_str(&link(&format!("mailto:{mail}"), mail));
        } else if let Some(u) = get("url") {
            out.push_str(&link(u, u));
        } else if let Some(f) = get("math") {
            out.push_str(&format!("<span font_family=\"monospace\" foreground=\"#4385be\">{}</span>", esc(&math::to_text(f))));
        }
        last = whole.end();
    }
    out.push_str(&esc(&text[last..]));
    (out, images)
}

/// Горизонтальная линия: три и больше одинаковых «-», «*» или «_», можно через пробелы.
fn is_rule(line: &str) -> bool {
    log::trace!("desk:md::is_rule({})", [chernila_core::journal::arg("line", &line)].join(", "));
    let marks: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3 && line.len() - line.trim_start().len() < 4 && ['-', '*', '_'].iter().any(|&m| marks.iter().all(|&c| c == m))
}

/// Выделяемая подпись с разметкой.
fn text_label(app: &Rc<App>, markup: &str) -> Label {
    log::trace!("desk:md::text_label({})", [chernila_core::journal::arg("markup", &markup)].join(", "));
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
    log::trace!("desk:md::images_into({})", [chernila_core::journal::arg("names", &names), chernila_core::journal::arg("max", &max)].join(", "));
    let space = app.space();
    for img in names {
        if let Ok(path) = chernila_core::store::Store::local_file(app.backend.root(), &format!("spaces/{space}/notes/{img}")) {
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
    log::trace!("desk:md::render({})", [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("max_image", &max_image)].join(", "));
    let root = column(8);
    let lines: Vec<&str> = text.split('\n').collect();
    let list_re = Regex::new(r"^(\s*)(?:([-*+])|(\d+)\.) (\[[ xX]\] )?(.*)$").unwrap();
    let head_re = Regex::new(r"^(#{1,6}) (.*)$").unwrap();
    let summary_re = Regex::new(r"(?s)<summary>(.*?)</summary>").unwrap();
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
            root.append(&table(app, &rows.iter().map(|r| r.iter().map(|c| esc(c)).collect()).collect::<Vec<_>>(), &[]));
        } else if line.trim().starts_with('|') {
            let mut rows = vec![line];
            while lines.get(i + 1).is_some_and(|l| l.trim().starts_with('|')) {
                i += 1;
                rows.push(lines[i]);
            }
            let split = |r: &str| r.trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect::<Vec<_>>();
            // выравнивание столбцов по строке-разделителю: «:---» слева, «:---:» по центру, «---:» справа
            let aligns: Vec<f32> = rows
                .iter()
                .find(|r| sep.is_match(r))
                .map(|r| {
                    split(r)
                        .iter()
                        .map(|c| {
                            if c.starts_with(':') && c.ends_with(':') {
                                0.5
                            } else if c.ends_with(':') {
                                1.0
                            } else {
                                0.0
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            let cells: Vec<Vec<String>> = rows.iter().filter(|r| !sep.is_match(r)).map(|r| split(r).iter().map(|c| inline(c).0).collect()).collect();
            root.append(&table(app, &cells, &aligns));
        } else if line.trim_start().starts_with('>') {
            // цитата: снять один уровень «>» и разобрать содержимое так же (вложенные цитаты, списки, код)
            let mut inner = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let rest = lines[i].trim_start().trim_start_matches('>');
                inner.push(rest.strip_prefix(' ').unwrap_or(rest));
                i += 1;
            }
            i -= 1;
            let quote = render(app, &inner.join("\n"), None, max_image);
            quote.add_css_class("md-quote");
            root.append(&quote);
        } else if line.trim().starts_with("<details") {
            let mut inner = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].contains("</details>") {
                inner.push(lines[i]);
                i += 1;
            }
            let body = inner.join("\n");
            let title = summary_re.captures(&body).map(|c| tag.replace_all(&c[1], "").trim().to_string()).unwrap_or_else(|| "подробнее".to_string());
            let rest = summary_re.replace(&body, "").to_string();
            let expander = gtk4::Expander::new(Some(&title));
            expander.add_css_class("md-details");
            expander.set_child(Some(&render(app, &rest, None, max_image)));
            root.append(&expander);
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
            let check = m.get(4).map(|c| c.as_str().chars().nth(1) != Some(' '));
            let mark = Label::new(Some(&match (check, m.get(3)) {
                (Some(true), _) => "☑".to_string(),
                (Some(false), _) => "☐".to_string(),
                (None, Some(n)) => format!("{}.", n.as_str()),
                (None, None) => "•".to_string(),
            }));
            mark.add_css_class("muted");
            mark.set_valign(Align::Start);
            item.append(&mark);
            let (markup, images) = inline(&m[5]);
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
                3 => ("large", "#da702c"),
                4 => ("medium", "#da702c"),
                5 => ("medium", "#cecdc3"),
                _ => ("small", "#878580"),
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

/// Нарисовать таблицу Markdown сеткой: первая строка — заголовок (жирный, под ним линия), `aligns` — выравнивание столбцов (0 слева, 0,5 по центру, 1 справа).
fn table(app: &Rc<App>, rows: &[Vec<String>], aligns: &[f32]) -> Grid {
    let grid = Grid::new();
    grid.add_css_class("md-table");
    grid.set_column_spacing(18);
    grid.set_row_spacing(4);
    let columns = rows.iter().map(|r| r.len()).max().unwrap_or(1) as i32;
    for (y, cells) in rows.iter().enumerate() {
        let at = if y == 0 { 0 } else { y as i32 + 1 };
        for (x, c) in cells.iter().enumerate() {
            let l = text_label(app, &if y == 0 { format!("<b>{c}</b>") } else { c.clone() });
            l.set_xalign(aligns.get(x).copied().unwrap_or(0.0));
            l.set_hexpand(false);
            grid.attach(&l, x as i32, at, 1, 1);
        }
        if y == 0 && rows.len() > 1 {
            let rule = gtk4::Separator::new(gtk4::Orientation::Horizontal);
            rule.add_css_class("md-rule");
            grid.attach(&rule, 0, 1, columns, 1);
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

    #[test]
    fn emphasis_kbd_mail_and_remote_images() {
        let (m, _) = inline("*курсив* ***оба*** ~~зачёрк~~ <u>под</u> <kbd>Ctrl</kbd> <demo@example.invalid>");
        for part in ["<i>курсив</i>", "<b><i>оба</i></b>", "strikethrough", "<u>под</u>", "Ctrl", "mailto:demo@example.invalid"] {
            assert!(m.contains(part), "{part}: {m}");
        }
        let (m, imgs) = inline("![Горы](https://e.org/a.jpg) [![Лого](https://e.org/l.png)](https://e.org)");
        assert!(imgs.is_empty() && m.contains("изображение: Горы") && m.contains("href=\"https://e.org\""), "{m}");
        // 5 * 3 * 2 — не курсив
        assert!(!inline("5 * 3 * 2").0.contains("<i>"));
    }
}
