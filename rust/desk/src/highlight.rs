//! Подсветка кода в блоках Markdown: разбор готовой библиотекой (`syntect`), цвета — палитра Flexoki.

use std::sync::OnceLock;

use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

/// Блоки длиннее не подсвечиваются: разбор нужен для чтения, а не для больших выгрузок.
const MAX_LINES: usize = 400;

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// Язык по подписи после тройного апострофа; схожие языки подменяются тем, что есть в наборе (TypeScript разбирается как JavaScript).
fn syntax_for(lang: &str) -> Option<&'static SyntaxReference> {
    log::trace!("desk:highlight::syntax_for({})", [chernila_core::journal::arg("lang", &lang)].join(", "));
    let lang = lang.trim().to_lowercase();
    let token = match lang.as_str() {
        "" => return None,
        "ts" | "tsx" | "jsx" | "mjs" | "typescript" | "javascript" => "js",
        "sh" | "zsh" | "shell" | "console" => "bash",
        "rust" => "rs",
        "yml" => "yaml",
        "python" => "py",
        other => other,
    };
    syntaxes().find_syntax_by_token(token)
}

/// Слова TypeScript, которых нет в разборе JavaScript: объявления типов и встроенные типы.
const TS_KEYWORDS: [&str; 16] = [
    "interface",
    "type",
    "enum",
    "implements",
    "readonly",
    "declare",
    "namespace",
    "abstract",
    "private",
    "public",
    "protected",
    "as",
    "is",
    "keyof",
    "typeof",
    "satisfies",
];
const TS_TYPES: [&str; 9] = ["number", "string", "boolean", "void", "any", "unknown", "never", "object", "symbol"];

/// Текст без цвета в коде TypeScript: служебные слова зелёные, встроенные типы и имена с заглавной буквы жёлтые.
fn typescript_words(part: &str) -> String {
    log::trace!("desk:highlight::typescript_words({})", [chernila_core::journal::arg("part", &part)].join(", "));
    let mut out = String::new();
    let mut word = String::new();
    let flush = |out: &mut String, word: &mut String| {
        if word.is_empty() {
            return;
        }
        let colour = if TS_KEYWORDS.contains(&word.as_str()) {
            Some("#879a39")
        } else if TS_TYPES.contains(&word.as_str()) || word.chars().next().is_some_and(|c| c.is_uppercase()) {
            Some("#d0a215")
        } else {
            None
        };
        match colour {
            Some(c) => out.push_str(&format!("<span foreground=\"{c}\">{word}</span>")),
            None => out.push_str(word),
        }
        word.clear();
    };
    // строка в кавычках целиком: разбор JavaScript не всегда помечает её как строку
    let mut quote: Option<(char, String)> = None;
    for c in part.chars() {
        if let Some((q, text)) = quote.as_mut() {
            text.push(c);
            if c == *q {
                out.push_str(&format!("<span foreground=\"#3aa99f\">{}</span>", gtk4::glib::markup_escape_text(text)));
                quote = None;
            }
        } else if matches!(c, '"' | '\'' | '`') {
            flush(&mut out, &mut word);
            quote = Some((c, c.to_string()));
        } else if c.is_alphanumeric() || c == '_' || c == '$' {
            word.push(c);
        } else {
            flush(&mut out, &mut word);
            out.push_str(&gtk4::glib::markup_escape_text(&c.to_string()));
        }
    }
    // незакрытая кавычка (строка продолжается в другом куске): остаётся как есть
    if let Some((_, text)) = quote {
        out.push_str(&gtk4::glib::markup_escape_text(&text));
    }
    flush(&mut out, &mut word);
    out
}

/// Цвет по областям токена: внутренние областям важнее внешних.
fn color(stack: &ScopeStack) -> Option<&'static str> {
    for scope in stack.as_slice().iter().rev() {
        let name = scope.build_string();
        let is = |p: &str| name.starts_with(p);
        let c = if is("comment") {
            "#878580"
        } else if is("string") {
            "#3aa99f"
        } else if is("constant.numeric") || is("constant.language") || is("constant.character") {
            "#8b7ec8"
        } else if is("keyword.operator") || is("punctuation") {
            "#cecdc3"
        } else if is("entity.name.type") || is("entity.name.class") || is("support.type") || is("support.class") || is("entity.other.inherited-class") {
            "#d0a215"
        } else if is("keyword") || is("storage") {
            "#879a39"
        } else if is("entity.name.function") || is("support.function") || is("variable.function") || is("support.macro") || is("entity.name.macro") {
            "#da702c"
        } else if is("entity.name.tag") || is("support.constant") || is("variable.language") {
            "#4385be"
        } else {
            continue;
        };
        return Some(c);
    }
    None
}

/// Разметка Pango для кода на языке `lang`; None, если язык неизвестен или блок слишком длинный.
pub fn markup(lang: &str, code: &str) -> Option<String> {
    log::trace!("desk:highlight::markup({})", [chernila_core::journal::arg("lang", &lang), chernila_core::journal::arg("code", &code)].join(", "));
    let syntax = syntax_for(lang)?;
    if code.lines().count() > MAX_LINES {
        return None;
    }
    let set = syntaxes();
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    // лигатуры шрифта (=> как ⟹) в коде только мешают
    let mut out = String::from("<span foreground=\"#cecdc3\" font_features=\"calt=0,liga=0\">");
    let ts = matches!(lang.trim().to_lowercase().as_str(), "ts" | "tsx" | "typescript");
    let push = |out: &mut String, stack: &ScopeStack, part: &str| {
        if part.is_empty() {
            return;
        }
        match color(stack) {
            Some(c) => out.push_str(&format!("<span foreground=\"{c}\">{}</span>", gtk4::glib::markup_escape_text(part))),
            None if ts => out.push_str(&typescript_words(part)),
            None => out.push_str(&gtk4::glib::markup_escape_text(part)),
        }
    };
    for (n, line) in code.lines().enumerate() {
        if n > 0 {
            out.push('\n');
        }
        // разбору нужен перевод строки в конце; в разметку он не попадает
        let text = format!("{line}\n");
        let Ok(ops) = state.parse_line(&text, set) else { return None };
        let mut at = 0;
        for (pos, op) in ops {
            push(&mut out, &stack, text[at..pos].trim_end_matches('\n'));
            at = pos;
            if stack.apply(&op).is_err() {
                return None;
            }
        }
        push(&mut out, &stack, text[at..].trim_end_matches('\n'));
    }
    out.push_str("</span>");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_keywords_strings_and_comments_get_colours() {
        let m = markup("rust", "fn main() {\n    let s = \"hi\"; // note\n}").unwrap();
        assert!(m.contains("#879a39"), "ключевые слова: {m}");
        assert!(m.contains("#3aa99f"), "строки: {m}");
        assert!(m.contains("#878580"), "комментарии: {m}");
        assert!(m.contains("fn") && m.contains("main"));
    }

    #[test]
    fn text_is_escaped_and_unknown_languages_are_left_alone() {
        let m = markup("js", "const a = '<b>' && 1;").unwrap();
        assert!(m.contains("&lt;b&gt;") && m.contains("&amp;&amp;"), "{m}");
        assert!(markup("klingon", "x").is_none());
        assert!(markup("", "x").is_none());
    }

    #[test]
    fn typescript_gets_its_own_keywords_and_types() {
        let m = markup("ts", "interface User { id: number }").unwrap();
        assert!(m.contains("<span foreground=\"#879a39\">interface</span>"), "{m}");
        assert!(m.contains("<span foreground=\"#d0a215\">number</span>") && m.contains(">User</span>"), "{m}");
    }

    #[test]
    fn quoted_text_in_typescript_stays_a_string_not_a_type_name() {
        let m = typescript_words("name: \"Alice\" };");
        assert!(m.contains("#3aa99f\">&quot;Alice&quot;"), "{m}");
        assert!(!m.contains("#d0a215\">Alice"), "{m}");
        assert!(typescript_words("x = \"open").contains("&quot;open"));
    }

    #[test]
    fn function_calls_colour_only_the_name_not_the_arguments() {
        let m = markup("js", "greeting(name)").unwrap();
        assert!(m.contains("#da702c\">greeting"), "{m}");
        assert!(!m.contains("#da702c\">(name"), "{m}");
        assert!(!m.contains("liga=1"));
    }

    #[test]
    fn typescript_and_shell_aliases_resolve() {
        assert!(markup("typescript", "interface User { id: number }").is_some());
        assert!(markup("bash", "echo \"hi\"\npnpm install").is_some());
        assert!(markup("json", "{\"a\": 1}").is_some());
    }
}
