#!/usr/bin/env python3
"""Собирает тему chernila для WebStorm и GoLand: chernila.jar"""
import json
import pathlib
import zipfile
from xml.dom import minidom

BG, BG2, UI, UI2, UI3 = "100f0f", "1c1b1a", "282726", "343331", "403e3c"
TX, TX2, TX3, PAPER = "cecdc3", "878580", "575653", "fffcf0"
RED, ORANGE, YELLOW, GREEN = "d14d41", "da702c", "d0a215", "879a39"
CYAN, BLUE, PURPLE, MAGENTA = "3aa99f", "4385be", "8b7ec8", "ce5d97"

colors = {
    "CARET_COLOR": ORANGE, "CARET_ROW_COLOR": BG2, "SELECTION_BACKGROUND": UI3,
    "GUTTER_BACKGROUND": BG, "LINE_NUMBERS_COLOR": TX3, "LINE_NUMBER_ON_CARET_ROW_COLOR": TX,
    "INDENT_GUIDE": UI, "SELECTED_INDENT_GUIDE": UI3, "RIGHT_MARGIN_COLOR": UI,
    "CONSOLE_BACKGROUND_KEY": BG, "ADDED_LINES_COLOR": GREEN, "MODIFIED_LINES_COLOR": BLUE,
    "DELETED_LINES_COLOR": RED, "DOCUMENTATION_COLOR": UI,
}

# цвет: имена атрибутов (по таблице https://stephango.com/flexoki)
syntax = {
    GREEN: "DEFAULT_KEYWORD",
    CYAN: "DEFAULT_STRING",
    PURPLE: "DEFAULT_NUMBER",
    TX3: "DEFAULT_LINE_COMMENT DEFAULT_BLOCK_COMMENT DEFAULT_DOC_COMMENT",
    TX2: "DEFAULT_OPERATION_SIGN "
         "DEFAULT_BRACES DEFAULT_PARENTHS DEFAULT_BRACKETS DEFAULT_COMMA DEFAULT_DOT DEFAULT_SEMICOLON",
    ORANGE: "DEFAULT_FUNCTION_DECLARATION DEFAULT_FUNCTION_CALL DEFAULT_STATIC_METHOD "
            "DEFAULT_INSTANCE_METHOD",
    YELLOW: "DEFAULT_CLASS_NAME DEFAULT_CLASS_REFERENCE DEFAULT_INTERFACE_NAME DEFAULT_CONSTANT",
    BLUE: "DEFAULT_INSTANCE_FIELD DEFAULT_STATIC_FIELD DEFAULT_TAG DEFAULT_ATTRIBUTE "
          "DEFAULT_IDENTIFIER DEFAULT_LOCAL_VARIABLE DEFAULT_PARAMETER DEFAULT_GLOBAL_VARIABLE",
    MAGENTA: "DEFAULT_METADATA DEFAULT_PREDEFINED_SYMBOL",
    RED: "BAD_CHARACTER CONSOLE_ERROR_OUTPUT CONSOLE_RED_OUTPUT CONSOLE_RED_BRIGHT_OUTPUT",
}
ansi = {"BLACK": TX3, "GREEN": GREEN, "YELLOW": YELLOW, "BLUE": BLUE,
        "MAGENTA": MAGENTA, "CYAN": CYAN, "GRAY": TX2}
for name, color in ansi.items():
    syntax[color] = syntax.get(color, "") + f" CONSOLE_{name}_OUTPUT"


def attribute(name, **values):
    inner = "".join(f'<option name="{k}" value="{v}"/>' for k, v in values.items())
    return f'<option name="{name}"><value>{inner}</value></option>'


attrs = [attribute("TEXT", FOREGROUND=TX, BACKGROUND=BG),
         attribute("SEARCH_RESULT_ATTRIBUTES", BACKGROUND="5c331b"),
         attribute("TEXT_SEARCH_RESULT_ATTRIBUTES", BACKGROUND="5c331b"),
         attribute("IDENTIFIER_UNDER_CARET_ATTRIBUTES", BACKGROUND=UI2)]
for color, names in syntax.items():
    attrs += [attribute(n, FOREGROUND=color) for n in names.split()]

scheme = ('<scheme name="chernila" version="142" parent_scheme="Darcula"><colors>'
          + "".join(f'<option name="{k}" value="{v}"/>' for k, v in colors.items())
          + "</colors><attributes>" + "".join(attrs) + "</attributes></scheme>")
minidom.parseString(scheme)

theme = {
    "name": "chernila", "dark": True, "author": "Microsxema", "editorScheme": "/chernila.xml",
    "ui": {
        "*": {
            "background": "#" + BG2, "foreground": "#" + TX,
            "infoForeground": "#" + TX2, "disabledForeground": "#" + TX3,
            "selectionBackground": "#" + UI2, "selectionForeground": "#" + PAPER,
            "selectionInactiveBackground": "#" + UI,
            "borderColor": "#" + UI, "separatorColor": "#" + UI,
        },
        "Component": {"focusColor": "#" + ORANGE, "focusedBorderColor": "#" + ORANGE,
                      "borderColor": "#" + UI3, "arc": 0},
        "Button": {"arc": 0, "startBackground": "#" + UI, "endBackground": "#" + UI,
                   "default": {"startBackground": "#" + ORANGE, "endBackground": "#" + ORANGE,
                               "foreground": "#" + BG, "borderColor": "#" + ORANGE}},
        "Link": {"activeForeground": "#" + BLUE, "hoverForeground": "#" + BLUE},
        "EditorTabs": {"underlinedTabBackground": "#" + UI, "underlineColor": "#" + ORANGE,
                       "underlinedTabForeground": "#" + PAPER, "background": "#" + BG2},
        "ToolWindow": {"background": "#" + BG2,
                       "HeaderTab": {"underlineColor": "#" + ORANGE}},
        "MainToolbar": {"background": "#" + BG2},
        "TitlePane": {"background": "#" + BG2},
        "StatusBar": {"background": "#" + BG2},
        "ProgressBar": {"progressColor": "#" + ORANGE},
    },
}

plugin = """<idea-plugin>
  <id>com.microsxema.chernila</id>
  <name>chernila</name>
  <version>1.0</version>
  <vendor>Microsxema</vendor>
  <description>Dark ink theme based on the Flexoki palette.</description>
  <idea-version since-build="233"/>
  <depends>com.intellij.modules.platform</depends>
  <extensions defaultExtensionNs="com.intellij">
    <themeProvider id="com.microsxema.chernila.ink" path="/chernila.theme.json"/>
  </extensions>
</idea-plugin>
"""
minidom.parseString(plugin)

out = pathlib.Path(__file__).parent / "chernila.jar"
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as jar:
    jar.writestr("META-INF/plugin.xml", plugin)
    jar.writestr("chernila.theme.json", json.dumps(theme, indent=2))
    jar.writestr("chernila.xml", scheme)
print(out)
