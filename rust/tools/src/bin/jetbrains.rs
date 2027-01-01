//! Собирает тему chernila для WebStorm и GoLand: jetbrains/chernila.jar
use std::{fs::File, io::Write, path::PathBuf};

use serde_json::{json, Value};
use zip::{write::SimpleFileOptions, ZipWriter};

/// Палитра Flexoki (hex без «#»), из неё собирается тема. BG — самый тёмный фон.
const BG: &str = "100f0f";
/// Фон чуть светлее.
const BG2: &str = "1c1b1a";
/// Тёмно-серый для элементов интерфейса.
const UI: &str = "282726";
/// Серый светлее.
const UI2: &str = "343331";
/// Серый ещё светлее.
const UI3: &str = "403e3c";
/// Основной светлый текст.
const TX: &str = "cecdc3";
/// Приглушённый серый текст.
const TX2: &str = "878580";
/// Тёмно-серый слабый текст.
const TX3: &str = "575653";
/// Почти белый «бумажный».
const PAPER: &str = "fffcf0";
/// Красный.
const RED: &str = "d14d41";
/// Оранжевый, основной акцент.
const ORANGE: &str = "da702c";
/// Жёлтый.
const YELLOW: &str = "d0a215";
/// Зелёный.
const GREEN: &str = "879a39";
/// Бирюзовый.
const CYAN: &str = "3aa99f";
/// Синий.
const BLUE: &str = "4385be";
/// Фиолетовый.
const PURPLE: &str = "8b7ec8";
/// Пурпурный.
const MAGENTA: &str = "ce5d97";

/// Один параметр схемы IDE в виде XML: имя и набор пар «параметр — значение».
fn attribute(name: &str, values: &[(&str, &str)]) -> String {
    let inner: String = values.iter().map(|(k, v)| format!("<option name=\"{k}\" value=\"{v}\"/>")).collect();
    format!("<option name=\"{name}\"><value>{inner}</value></option>")
}

/// Собрать файлы темы (цвета редактора и интерфейса) и упаковать их в jetbrains/chernila.jar.
fn main() {
    let colors = [
        ("CARET_COLOR", ORANGE),
        ("CARET_ROW_COLOR", BG2),
        ("SELECTION_BACKGROUND", UI3),
        ("GUTTER_BACKGROUND", BG),
        ("LINE_NUMBERS_COLOR", TX3),
        ("LINE_NUMBER_ON_CARET_ROW_COLOR", TX),
        ("INDENT_GUIDE", UI),
        ("SELECTED_INDENT_GUIDE", UI3),
        ("RIGHT_MARGIN_COLOR", UI),
        ("CONSOLE_BACKGROUND_KEY", BG),
        ("ADDED_LINES_COLOR", GREEN),
        ("MODIFIED_LINES_COLOR", BLUE),
        ("DELETED_LINES_COLOR", RED),
        ("DOCUMENTATION_COLOR", UI),
    ];
    // цвет: имена атрибутов (по таблице https://stephango.com/flexoki)
    let mut syntax: Vec<(&str, String)> = Vec::new();
    let mut put = |color: &'static str, names: &str| match syntax.iter_mut().find(|(c, _)| *c == color) {
        Some((_, e)) => {
            e.push(' ');
            e.push_str(names);
        }
        None => syntax.push((color, names.to_string())),
    };
    put(GREEN, "DEFAULT_KEYWORD");
    put(CYAN, "DEFAULT_STRING");
    put(PURPLE, "DEFAULT_NUMBER");
    put(TX3, "DEFAULT_LINE_COMMENT DEFAULT_BLOCK_COMMENT DEFAULT_DOC_COMMENT");
    put(TX2, "DEFAULT_OPERATION_SIGN DEFAULT_BRACES DEFAULT_PARENTHS DEFAULT_BRACKETS DEFAULT_COMMA DEFAULT_DOT DEFAULT_SEMICOLON");
    put(ORANGE, "DEFAULT_FUNCTION_DECLARATION DEFAULT_FUNCTION_CALL DEFAULT_STATIC_METHOD DEFAULT_INSTANCE_METHOD");
    put(YELLOW, "DEFAULT_CLASS_NAME DEFAULT_CLASS_REFERENCE DEFAULT_INTERFACE_NAME DEFAULT_CONSTANT");
    put(BLUE, "DEFAULT_INSTANCE_FIELD DEFAULT_STATIC_FIELD DEFAULT_TAG DEFAULT_ATTRIBUTE DEFAULT_IDENTIFIER DEFAULT_LOCAL_VARIABLE DEFAULT_PARAMETER DEFAULT_GLOBAL_VARIABLE");
    put(MAGENTA, "DEFAULT_METADATA DEFAULT_PREDEFINED_SYMBOL");
    put(RED, "BAD_CHARACTER CONSOLE_ERROR_OUTPUT CONSOLE_RED_OUTPUT CONSOLE_RED_BRIGHT_OUTPUT");
    for (name, color) in [("BLACK", TX3), ("GREEN", GREEN), ("YELLOW", YELLOW), ("BLUE", BLUE), ("MAGENTA", MAGENTA), ("CYAN", CYAN), ("GRAY", TX2)] {
        put(color, &format!("CONSOLE_{name}_OUTPUT"));
    }

    let mut attrs = vec![
        attribute("TEXT", &[("FOREGROUND", TX), ("BACKGROUND", BG)]),
        attribute("SEARCH_RESULT_ATTRIBUTES", &[("BACKGROUND", "5c331b")]),
        attribute("TEXT_SEARCH_RESULT_ATTRIBUTES", &[("BACKGROUND", "5c331b")]),
        attribute("IDENTIFIER_UNDER_CARET_ATTRIBUTES", &[("BACKGROUND", UI2)]),
    ];
    for (color, names) in &syntax {
        attrs.extend(names.split_whitespace().map(|n| attribute(n, &[("FOREGROUND", color)])));
    }
    let scheme = format!(
        "<scheme name=\"chernila\" version=\"142\" parent_scheme=\"Darcula\"><colors>{}</colors><attributes>{}</attributes></scheme>",
        colors.iter().map(|(k, v)| format!("<option name=\"{k}\" value=\"{v}\"/>")).collect::<String>(),
        attrs.concat()
    );

    let h = |c: &str| format!("#{c}");
    let theme: Value = json!({
        "name": "chernila", "dark": true, "author": "Microsxema", "editorScheme": "/chernila.xml",
        "ui": {
            "*": {"background": h(BG2), "foreground": h(TX), "infoForeground": h(TX2), "disabledForeground": h(TX3),
                  "selectionBackground": h(UI2), "selectionForeground": h(PAPER), "selectionInactiveBackground": h(UI),
                  "borderColor": h(UI), "separatorColor": h(UI)},
            "Component": {"focusColor": h(ORANGE), "focusedBorderColor": h(ORANGE), "borderColor": h(UI3), "arc": 0},
            "Button": {"arc": 0, "startBackground": h(UI), "endBackground": h(UI),
                       "default": {"startBackground": h(ORANGE), "endBackground": h(ORANGE), "foreground": h(BG), "borderColor": h(ORANGE)}},
            "Link": {"activeForeground": h(BLUE), "hoverForeground": h(BLUE)},
            "EditorTabs": {"underlinedTabBackground": h(UI), "underlineColor": h(ORANGE), "underlinedTabForeground": h(PAPER), "background": h(BG2)},
            "ToolWindow": {"background": h(BG2), "HeaderTab": {"underlineColor": h(ORANGE)}},
            "MainToolbar": {"background": h(BG2)},
            "TitlePane": {"background": h(BG2)},
            "StatusBar": {"background": h(BG2)},
            "ProgressBar": {"progressColor": h(ORANGE)}
        }
    });

    let plugin = "<idea-plugin>\n  <id>com.microsxema.chernila</id>\n  <name>chernila</name>\n  <version>1.0</version>\n  <vendor>Microsxema</vendor>\n  <description>Dark ink theme based on the Flexoki palette.</description>\n  <idea-version since-build=\"233\"/>\n  <depends>com.intellij.modules.platform</depends>\n  <extensions defaultExtensionNs=\"com.intellij\">\n    <themeProvider id=\"com.microsxema.chernila.ink\" path=\"/chernila.theme.json\"/>\n  </extensions>\n</idea-plugin>\n";

    let out = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("jetbrains/chernila.jar"));
    let mut jar = ZipWriter::new(File::create(&out).expect("не создать jar"));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in
        [("META-INF/plugin.xml", plugin.to_string()), ("chernila.theme.json", serde_json::to_string_pretty(&theme).unwrap()), ("chernila.xml", scheme)]
    {
        jar.start_file(name, options).unwrap();
        jar.write_all(body.as_bytes()).unwrap();
    }
    jar.finish().unwrap();
    println!("{}", out.display());
}
