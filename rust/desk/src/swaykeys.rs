//! Сочетания клавиш из конфига sway: читаем сам конфиг со всеми `include`, режимами и переопределениями.
//!
//! Описание берётся из пометок Manjaro (`## Раздел // Что делает // клавиши ##`), потом из комментария над строкой,
//! потом из самой команды. Файлы читает `Fs`, поэтому разбор проверяется тестами без настоящего sway.

use std::collections::HashMap;

use serde_json::{json, Value};

/// Откуда брать файлы: читать и раскрывать `dir/*`.
pub trait Fs {
    /// Прочитать файл целиком; None, если его нет.
    fn read(&self, path: &str) -> Option<String>;
    /// Файлы по шаблону пути со звёздочкой в имени (для `include dir/*`).
    fn list(&self, pattern: &str) -> Vec<String>;
}

/// Чтение настоящих файлов с диска.
pub struct Disk;

impl Fs for Disk {
    fn read(&self, path: &str) -> Option<String> {
        log::trace!("desk:swaykeys::read({})", [chernila_core::journal::arg("path", &path)].join(", "));
        std::fs::read_to_string(path).ok()
    }

    fn list(&self, pattern: &str) -> Vec<String> {
        log::trace!("desk:swaykeys::list({})", [chernila_core::journal::arg("pattern", &pattern)].join(", "));
        let Some((dir, mask)) = pattern.rsplit_once('/') else { return vec![pattern.to_string()] };
        if !mask.contains('*') {
            return vec![pattern.to_string()];
        }
        let (head, tail) = mask.split_once('*').unwrap_or((mask, ""));
        let mut found: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.starts_with(head) && n.ends_with(tail) && n.len() >= head.len() + tail.len())
            .map(|n| format!("{dir}/{n}"))
            .collect();
        found.sort();
        found
    }
}

/// Одна строка списка: сочетания (их может быть несколько с одним смыслом) и что они делают.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub keys: Vec<String>,
    pub what: String,
    pub cmd: String,
}

/// Группа сочетаний с заголовком («Запуск», «Навигация», режим…).
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub title: String,
    pub rows: Vec<Row>,
}

/// Одна привязка из конфига: режим, номер, клавиши, команда, группа и пояснение.
struct Bind {
    mode: String,
    id: String,
    keys: String,
    cmd: String,
    group: String,
    what: String,
    shown: Option<String>,
    note: usize,
}

/// Состояние разбора конфига: переменные `set`, привязки, текущий режим, пояснения из комментариев и прочитанные файлы.
#[derive(Default)]
struct Parser {
    vars: HashMap<String, String>,
    binds: Vec<Bind>,
    mode: String,
    note: usize,
    labels: HashMap<usize, (String, String, Option<String>)>,
    last: Option<(String, String, Option<String>, usize)>,
    comment: Option<String>,
    depth: usize,
    /// Какие файлы и папки прочитаны: по ним понятно, что конфиг поменялся.
    seen: Vec<String>,
}

/// Читает `~/.config/sway/config` и всё, что он подключает.
#[cfg(test)]
pub fn load(home: &str) -> Vec<Group> {
    parse_seen(&Disk, &format!("{home}/.config/sway/config"), home).0
}

/// Разобрать конфиг и вернуть группы и список реально прочитанных файлов.
fn parse_seen(fs: &dyn Fs, main: &str, home: &str) -> (Vec<Group>, Vec<String>) {
    let mut p = Parser { mode: "default".into(), ..Parser::default() };
    p.vars.insert("$HOME".into(), home.into());
    p.file(fs, main);
    let seen = std::mem::take(&mut p.seen);
    (p.finish(), seen)
}

/// Разобрать конфиг sway (с include и переменными) в группы сочетаний.
#[cfg(test)]
pub fn parse(fs: &dyn Fs, main: &str, home: &str) -> Vec<Group> {
    parse_seen(fs, main, home).0
}

/// Время изменения файла.
fn modified(path: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Время в наносекундах строкой (для сравнения без потери точности в JSON).
fn nanos(t: Option<std::time::SystemTime>) -> Value {
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(Value::Null, |d| json!(d.as_nanos().to_string()))
}

/// Сложить разбор и список файлов с временем изменения в JSON для памяти стола.
fn to_value(groups: &[Group], seen: &[String]) -> Value {
    let groups: Vec<Value> = groups
        .iter()
        .map(|g| json!({"title": g.title, "rows": g.rows.iter().map(|r| json!({"keys": r.keys, "what": r.what, "cmd": r.cmd})).collect::<Vec<_>>()}))
        .collect();
    json!({"groups": groups, "files": seen.iter().map(|f| json!([f, nanos(modified(f))])).collect::<Vec<_>>()})
}

/// Прочитать разбор обратно из JSON.
fn from_value(v: &Value) -> Option<Vec<Group>> {
    let text = |v: &Value| v.as_str().map(str::to_string);
    v["groups"]
        .as_array()?
        .iter()
        .map(|g| {
            let rows = g["rows"]
                .as_array()?
                .iter()
                .map(|r| Some(Row { keys: r["keys"].as_array()?.iter().filter_map(text).collect(), what: text(&r["what"])?, cmd: text(&r["cmd"])? }));
            Some(Group { title: text(&g["title"])?, rows: rows.collect::<Option<Vec<_>>>()? })
        })
        .collect()
}

/// Файлы не менялись с тех пор, как конфиг был разобран (читаем только время изменения).
fn unchanged(v: &Value) -> bool {
    v["files"].as_array().is_some_and(|files| files.iter().all(|f| f[0].as_str().is_some_and(|p| nanos(modified(p)) == f[1])))
}

/// Разобранный конфиг лежит в памяти стола (`state::SWAY_KEYS`) и не читается заново, пока файлы не изменились.
pub fn cached(home: &str) -> Vec<Group> {
    if let Some(v) = crate::state::get(crate::state::SWAY_KEYS) {
        if unchanged(&v) {
            if let Some(groups) = from_value(&v) {
                return groups;
            }
        }
    }
    let (groups, seen) = parse_seen(&Disk, &format!("{home}/.config/sway/config"), home);
    if crate::state::put(crate::state::SWAY_KEYS, to_value(&groups, &seen)).is_err() {
        log::warn!("sway config could not be cached, it will be read every time");
    }
    groups
}

/// Забыть разобранное: следующий показ прочитает файлы заново.
pub fn forget() {
    crate::state::forget(crate::state::SWAY_KEYS);
}

impl Parser {
    /// Подставить переменные sway (`$mod` и другие); длинные имена заменяются первыми.
    fn expand(&self, text: &str) -> String {
        let mut names: Vec<&String> = self.vars.keys().collect();
        names.sort_by_key(|n| std::cmp::Reverse(n.len()));
        let mut out = text.to_string();
        for n in names {
            out = out.replace(n.as_str(), &self.vars[n]);
        }
        out
    }

    /// Прочитать файл конфига построчно; include раскрывается глубиной не больше 8.
    fn file(&mut self, fs: &dyn Fs, path: &str) {
        if self.depth > 8 {
            return;
        }
        self.seen.push(path.to_string());
        let Some(text) = fs.read(path) else { return };
        self.depth += 1;
        self.last = None;
        self.comment = None;
        let (outer_mode, outer_depth) = (self.mode.clone(), self.depth);
        for raw in text.lines() {
            self.line(fs, path, raw.trim());
        }
        // режим не должен переходить из файла в файл
        self.mode = outer_mode;
        self.depth = outer_depth - 1;
    }

    /// Разобрать одну строку: пояснение Manjaro («## Категория // Описание // клавиши ##»), обычный комментарий (становится описанием следующей привязки), `set`, `include`, начало и конец `mode … {}` или привязка.
    fn line(&mut self, fs: &dyn Fs, path: &str, line: &str) {
        if line.is_empty() {
            self.comment = None;
            self.last = None;
            return;
        }
        if let Some(rest) = line.strip_prefix("##") {
            if let Some(note) = annotation(rest) {
                self.note += 1;
                self.last = Some((note.0, note.1, note.2, self.note));
            }
            return;
        }
        if let Some(rest) = line.strip_prefix('#') {
            let rest = rest.trim();
            let code = rest.starts_with("bindsym") || rest.starts_with("$bindsym") || rest.contains('$');
            self.comment = (!rest.is_empty() && !code).then(|| rest.to_string());
            return;
        }
        let mut words = line.split_whitespace();
        let first = words.next().unwrap_or("");
        match first {
            "set" => {
                if let Some(name) = words.next() {
                    let value = line.splitn(3, char::is_whitespace).nth(2).unwrap_or("").trim().to_string();
                    let value = self.expand(&value);
                    self.vars.insert(name.to_string(), value);
                }
            }
            "include" => {
                let target = self.expand(line["include".len()..].trim());
                if let Some((dir, _)) = target.rsplit_once('/') {
                    self.seen.push(dir.to_string());
                }
                for f in fs.list(&target) {
                    self.file(fs, &f);
                }
            }
            "mode" if line.ends_with('{') => {
                let name = line.trim_end_matches('{').split_whitespace().filter(|w| !w.starts_with("--")).nth(1).unwrap_or("").to_string();
                self.mode = mode_name(&name);
            }
            "}" => self.mode = "default".into(),
            _ => self.bind_or_other(path, line),
        }
    }

    /// Привязка (`bindsym`, `bindcode`, `unbindsym`) или другая строка; позднейшая привязка тех же клавиш заменяет прежнюю.
    fn bind_or_other(&mut self, path: &str, line: &str) {
        let expanded_head = {
            let mut it = line.splitn(2, char::is_whitespace);
            let head = it.next().unwrap_or("");
            format!("{} {}", self.expand(head), it.next().unwrap_or(""))
        };
        let mut words = expanded_head.split_whitespace();
        let Some(kind) = words.next() else { return };
        let unbind = match kind {
            "bindsym" | "bindcode" => false,
            "unbindsym" | "unbindcode" => true,
            _ => {
                self.last = None;
                self.comment = None;
                return;
            }
        };
        let rest: Vec<&str> = words.collect();
        let mut i = 0;
        while i < rest.len() && rest[i].starts_with("--") {
            i += 1;
        }
        let Some(key) = rest.get(i) else { return };
        let keys = self.expand(key);
        let id = format!("{}\u{1}{}", self.mode, keys.to_lowercase());
        self.binds.retain(|b| b.id != id);
        if unbind {
            return;
        }
        let cmd = rest[i + 1..].join(" ");
        let (group, what, shown, note) = match &self.last {
            Some((cat, what, shown, n)) => (cat.clone(), what.clone(), shown.clone(), *n),
            None => {
                let own = path.contains("/.config/sway/");
                let group = if own {
                    "Свои".to_string()
                } else if key.starts_with("XF86") {
                    "Кнопки".to_string()
                } else {
                    String::new()
                };
                (group, self.comment.take().unwrap_or_default(), None, 0)
            }
        };
        self.labels.entry(note).or_insert((group.clone(), what.clone(), shown.clone()));
        self.binds.push(Bind { mode: self.mode.clone(), id, keys, cmd, group, what, shown, note });
    }

    /// Собрать привязки в группы: пояснения, режимы, склейка рядов клавиш (H J K L).
    fn finish(self) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        let mut done_notes: Vec<usize> = Vec::new();
        // режим показываем, только если в него ещё можно войти; в заголовке — чем
        let mut entered: HashMap<String, String> = HashMap::new();
        for b in &self.binds {
            if b.mode == "default" {
                if let Some(m) = b.cmd.strip_prefix("mode ") {
                    entered.insert(mode_name(m.trim()), pretty_keys(&b.keys));
                }
            }
        }
        for b in &self.binds {
            if b.mode != "default" && !entered.contains_key(&b.mode) {
                continue;
            }
            let title = group_title(&b.mode, &b.group, entered.get(&b.mode));
            let moving = |w: &str| w.starts_with("фокус") || w.starts_with("сдвинуть окно") || w.starts_with("перенести рабочий стол");
            let cmd = self.expand(&b.cmd);
            let what = if let Some(known) = known_command(&b.cmd) {
                known.to_string()
            } else if !b.what.is_empty() && b.note > 0 {
                translate(&b.what)
            } else if let Some(h) = humanize(&cmd, false) {
                h
            } else if !b.what.is_empty() {
                translate(&b.what)
            } else if let Some(h) = humanize(&cmd, true) {
                h
            } else {
                cmd.clone()
            };
            let keys = match (&b.shown, b.note) {
                (Some(shown), n) if n > 0 => {
                    if done_notes.contains(&n) {
                        continue;
                    }
                    done_notes.push(n);
                    vec![pretty_shown(shown, &self.vars)]
                }
                _ => vec![pretty_keys(&b.keys)],
            };
            let title = if title == "Остальное" && moving(&what) { "Навигация".to_string() } else { title };
            let at = match groups.iter().position(|g| g.title == title) {
                Some(i) => i,
                None => {
                    groups.push(Group { title, rows: vec![] });
                    groups.len() - 1
                }
            };
            let rows = &mut groups[at].rows;
            match rows.iter_mut().find(|r| r.what == what) {
                Some(r) => r.keys.extend(keys),
                None => rows.push(Row { keys, what, cmd: b.cmd.clone() }),
            }
        }
        for g in &mut groups {
            collapse(&mut g.rows, "фокус ", "фокус на соседнее окно, как стрелками (vim)");
            collapse(&mut g.rows, "сдвинуть окно ", "сдвинуть окно, как стрелками (vim)");
            collapse(&mut g.rows, "перенести рабочий стол на монитор ", "перенести рабочий стол на другой монитор, как стрелками (vim)");
        }
        order(groups)
    }
}

/// H J K L вместо четырёх строк: «Super+H J K L».
fn collapse(rows: &mut Vec<Row>, prefix: &str, what: &str) {
    let hit = |r: &Row| {
        r.what.starts_with(prefix)
            && r.keys.len() == 1
            && r.keys[0].len() > 2
            && r.keys[0].rsplit_once('+').is_some_and(|(_, k)| k.chars().count() == 1 && "HJKL".contains(k))
    };
    if rows.iter().filter(|r| hit(r)).count() < 4 {
        return;
    }
    let (mine, rest): (Vec<Row>, Vec<Row>) = std::mem::take(rows).into_iter().partition(|r| hit(r));
    let base = mine[0].keys[0].rsplit_once('+').map(|(b, _)| b.to_string()).unwrap_or_default();
    let letters: Vec<String> = mine.iter().filter_map(|r| r.keys[0].rsplit_once('+').map(|(_, k)| k.to_string())).collect();
    let mut letters = letters;
    letters.sort_by_key(|k| "HJKL".find(k.as_str()));
    *rows = rest;
    rows.push(Row { keys: vec![format!("{base}+{}", letters.join(" "))], what: what.to_string(), cmd: mine[0].cmd.clone() });
}

/// `## Navigation // Move focus // $mod + ↑ ↓ ← → ##`
fn annotation(rest: &str) -> Option<(String, String, Option<String>)> {
    let body = rest.trim().trim_end_matches('#').trim();
    let parts: Vec<&str> = body.split(" // ").map(str::trim).collect();
    if parts.len() < 2 {
        return None;
    }
    let clean = |s: &str| s.trim_matches(|c: char| !c.is_alphanumeric() && c != '«' && c != '»').to_string();
    Some((parts[0].to_string(), clean(parts[1]), parts.get(2).filter(|s| !s.is_empty()).map(|s| s.to_string())))
}

/// Имя режима без кавычек, «$» и приставки «mode_».
fn mode_name(raw: &str) -> String {
    raw.trim_matches('"').trim_start_matches('$').trim_start_matches("mode_").to_string()
}

/// Заголовок группы; для режима — его название и чем в него входят.
fn group_title(mode: &str, group: &str, entered_by: Option<&String>) -> String {
    if mode != "default" {
        let name = match mode {
            "shutdown" => "выключение",
            "screenshot" => "снимок экрана",
            "recording" => "запись экрана",
            "resize" => "размер окна",
            other => other,
        };
        return match entered_by {
            Some(k) => format!("Режим «{name}» ({k})"),
            None => format!("Режим «{name}»"),
        };
    }
    match group {
        "Navigation" => "Навигация",
        "Action" => "Действия с окнами",
        "Launch" => "Запуск",
        "Setting" => "Раскладка",
        "Свои" => "Свои сочетания",
        "Кнопки" => "Мультимедиа и кнопки",
        "" => "Остальное",
        other => return other.to_string(),
    }
    .to_string()
}

/// Упорядочить группы: свои, запуск, навигация, действия с окнами и дальше.
fn order(mut groups: Vec<Group>) -> Vec<Group> {
    let rank = |t: &str| match t {
        "Свои сочетания" => 0,
        "Запуск" => 1,
        "Навигация" => 2,
        "Действия с окнами" => 3,
        "Раскладка" => 4,
        "Остальное" => 6,
        "Мультимедиа и кнопки" => 5,
        _ => 7,
    };
    groups.retain(|g| !g.rows.is_empty());
    groups.sort_by_key(|g| rank(&g.title));
    groups
}

/// Клавиши из пояснения в удобном виде (подставляет `$mod`).
fn pretty_shown(shown: &str, vars: &HashMap<String, String>) -> String {
    let mut text = shown.to_string();
    for (name, value) in vars {
        if name == "$mod" || name == "$alt_mod" {
            text = text.replace(name.as_str(), &pretty_keys(value));
        }
    }
    let text = text.replace("[number]", "1…0");
    text.split('+').map(|s| s.trim()).collect::<Vec<_>>().join("+")
}

/// `Mod4+Shift+Return` → `Super+Shift+Enter`.
pub fn pretty_keys(keys: &str) -> String {
    keys.split('+').map(pretty_key).collect::<Vec<_>>().join("+")
}

/// Одна клавиша в привычном написании: Mod4 → Super, Return → Enter.
fn pretty_key(k: &str) -> String {
    match k {
        "Mod4" | "mod4" | "Super_L" => "Super".into(),
        "Mod1" | "mod1" => "Alt".into(),
        "Return" => "Enter".into(),
        "Escape" => "Esc".into(),
        "plus" => "Plus".into(),
        "minus" => "Minus".into(),
        "equal" => "=".into(),
        "question" => "?".into(),
        "space" => "Space".into(),
        "Left" => "←".into(),
        "Right" => "→".into(),
        "Up" => "↑".into(),
        "Down" => "↓".into(),
        "XF86AudioRaiseVolume" => "Громкость+".into(),
        "XF86AudioLowerVolume" => "Громкость−".into(),
        "XF86AudioMute" => "Mute".into(),
        "XF86AudioMicMute" => "Mute микрофона".into(),
        "XF86MonBrightnessUp" => "Яркость+".into(),
        "XF86MonBrightnessDown" => "Яркость−".into(),
        "XF86AudioPlay" => "Play/Pause".into(),
        "XF86AudioNext" => "Next".into(),
        "XF86AudioPrev" => "Prev".into(),
        "XF86Search" => "Search".into(),
        "XF86PowerOff" => "Power".into(),
        "XF86TouchpadToggle" => "Touchpad".into(),
        s if s.chars().count() == 1 => s.to_uppercase(),
        s => s.to_string(),
    }
}

/// Собственные сочетания стола: описываем по команде, чтобы не зависеть от комментариев в конфиге.
fn known_command(cmd: &str) -> Option<&'static str> {
    if cmd.contains("chernila-app.lock") && cmd.contains("-HUP") {
        Some("«Рабочий стол»: поиск по всему поверх окон")
    } else if cmd.contains("chernila-app.lock") && cmd.contains("-USR2") {
        Some("«Рабочий стол»: поднять и опустить стол")
    } else if cmd.contains("chernila-desk --shot") {
        Some("«Рабочий стол»: снимок области в стикер")
    } else {
        None
    }
}

/// Перевести пояснение Manjaro с английского («Kill focused window» → «закрыть окно»).
fn translate(what: &str) -> String {
    let t = match what.trim() {
        "Kill focused window" => "закрыть окно",
        "Move focused window to a new workspace" => "перенести окно на новый рабочий стол",
        "Move focused window to a new workspace and switch there" => "перенести окно на новый рабочий стол и перейти туда",
        "Move focused window to workspace" => "перенести окно на рабочий стол по номеру",
        "Move window to scratchpad" => "убрать окно в scratchpad",
        "Reload Sway Configuration" => "перечитать конфиг sway",
        "Scale default" => "масштаб по умолчанию",
        "Scale down" => "уменьшить масштаб",
        "Scale up" => "увеличить масштаб",
        "Switch to window stacking" => "окна стопкой",
        "Switch to window tabbing" => "окна вкладками",
        "Switch to window tiling" => "окна плиткой",
        "Toggle floating" => "окно плавающее или в плитке",
        "Toggle fullscreen" => "на весь экран",
        "Toggle global fullscreen" => "на весь экран на всех мониторах",
        "Toggle scratchpad" => "показать или спрятать scratchpad",
        "Toggle Waybar" => "показать или спрятать панель",
        "Emoji Picker" => "выбор эмодзи",
        "Exit Menu" => "меню выключения",
        "Inhibit Idle" => "не засыпать",
        "Open clipboard" => "история буфера обмена",
        "Open launcher" => "запуск программ",
        "Open launcher in a new workspace" => "запуск программы на новом рабочем столе",
        "Open Support" => "страница поддержки Manjaro Sway",
        "Recording Mode" => "запись экрана",
        "Resize Mode" => "изменить размер окна",
        "Screenshot Mode" => "снимок экрана",
        "Stop Recording Mode" => "остановить запись",
        "Task Manager" => "диспетчер задач",
        "Terminal" => "терминал",
        "Toggle Help" => "справка по клавишам Manjaro Sway",
        "List all open windows in last-recently-used order" => "список окон, недавние первыми",
        "Move focus" => "фокус на соседнее окно",
        "Move focused window" => "сдвинуть окно",
        "Move focused workspace" => "перенести рабочий стол на другой монитор",
        "Swap focus to the parent window" => "фокус на родительский контейнер",
        "Switch to a new workspace" => "перейти на новый рабочий стол",
        "Switch to the last recently used window" => "прошлое окно или срочное",
        "Switch to the last recently used workspace" => "прошлый рабочий стол",
        "Switch workspace" => "перейти на рабочий стол по номеру",
        "Toggle focus between tiling and floating" => "фокус между плиткой и плавающими",
        "Split windows horizontally" => "следующее окно справа",
        "Split windows vertically" => "следующее окно снизу",
        "lock" => "заблокировать экран",
        "logout" => "выйти из сеанса",
        "suspend" => "спящий режим",
        "hibernate" => "гибернация",
        "shutdown" => "выключить",
        "reboot" => "перезагрузить",
        "Return to default mode." | "Return to default mode" => "выйти из режима",
        "Window Gaps" => "отступы между окнами",
        other => other,
    };
    t.to_string()
}

/// Разбивает `a, b` на команды sway, не трогая запятые внутри кавычек.
fn split_commands(cmd: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote) = (Vec::new(), String::new(), None::<char>);
    for c in cmd.chars() {
        match (c, quote) {
            ('"' | '\'', None) => {
                quote = Some(c);
                cur.push(c);
            }
            (q, Some(open)) if q == open => {
                quote = None;
                cur.push(c);
            }
            (',', None) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Объясняет команду sway по-человечески; для незнакомой возвращает `None`.
fn humanize(cmd: &str, generic: bool) -> Option<String> {
    let all = split_commands(cmd);
    if all.len() == 1 && all[0] == "mode \"default\"" {
        return Some("выйти из режима".into());
    }
    let mut parts: Vec<String> = all.iter().filter(|c| c.as_str() != "mode \"default\"").filter_map(|c| humanize_one(c, generic)).collect();
    parts.dedup();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Команда sway простыми словами; None, если не распознана (тогда остаётся сама команда).
fn humanize_one(c: &str, generic: bool) -> Option<String> {
    let c = c.trim();
    // условие окна `[app_id=...]` перед командой
    if let Some(rest) = c.strip_prefix('[').and_then(|r| r.split_once(']')).map(|(_, r)| r.trim()) {
        if c.contains("floating_shell") {
            return humanize_one(rest, generic).map(|h| format!("{h}: плавающее окно терминала"));
        }
        return humanize_one(rest, generic).map(|h| format!("{h} (для окон по условию)"));
    }
    let after = |s: &str| c.strip_prefix(s).map(|r| r.trim().to_string());
    let dir = |d: &str| {
        match d {
            "left" => "влево",
            "right" => "вправо",
            "up" => "вверх",
            "down" => "вниз",
            d => d,
        }
        .to_string()
    };
    if let Some(d) = after("focus ") {
        return Some(match d.as_str() {
            "parent" => "фокус на родительский контейнер".to_string(),
            "mode_toggle" => "фокус между плиткой и плавающими".to_string(),
            d => format!("фокус {}", dir(d)),
        });
    }
    if let Some(d) = after("move ") {
        if d.starts_with("scratchpad") {
            return Some("убрать окно в scratchpad".into());
        }
        if d.starts_with("workspace to output") {
            return Some(format!("перенести рабочий стол на монитор {}", dir(d.rsplit(' ').next().unwrap_or(""))));
        }
        if d.starts_with("container to workspace") {
            return Some("перенести окно на рабочий стол".into());
        }
        return Some(format!("сдвинуть окно {}", dir(&d)));
    }
    if let Some(r) = after("resize ") {
        let mut it = r.split_whitespace();
        let (how, what, by) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""));
        let axis = if what == "width" { "ширину" } else { "высоту" };
        return Some(format!("{} {axis} на {by}", if how == "grow" { "увеличить" } else { "уменьшить" }));
    }
    if let Some(r) = after("gaps ") {
        if r.starts_with("top") {
            return None;
        }
        let by = r.split_whitespace().last().unwrap_or("");
        return Some(if r.contains(" plus ") {
            format!("увеличить отступы между окнами на {by}")
        } else if r.contains(" minus ") {
            format!("уменьшить отступы между окнами на {by}")
        } else if r.contains(" set 0") {
            "убрать отступы на этом рабочем столе".to_string()
        } else {
            "вернуть отступы на этом рабочем столе".to_string()
        });
    }
    if let Some(r) = after("workspace ") {
        return Some(match r.as_str() {
            "back_and_forth" => "прошлый рабочий стол".to_string(),
            r => format!("рабочий стол {}", r.trim_start_matches("number").trim()),
        });
    }
    match c {
        "kill" => return Some("закрыть окно".into()),
        "reload" => return Some("перечитать конфиг sway".into()),
        "floating toggle" => return Some("окно плавающее или в плитке".into()),
        "fullscreen" => return Some("на весь экран".into()),
        "fullscreen global" => return Some("на весь экран на всех мониторах".into()),
        "splith" => return Some("следующее окно справа".into()),
        "splitv" => return Some("следующее окно снизу".into()),
        "layout stacking" => return Some("окна стопкой".into()),
        "layout tabbed" => return Some("окна вкладками".into()),
        "layout toggle split" => return Some("окна плиткой".into()),
        "scratchpad show" => return Some("показать или спрятать scratchpad".into()),
        _ => {}
    }
    if c.starts_with("mode ") {
        return Some("войти в режим".into());
    }
    if c.starts_with("input type:touchpad") {
        return Some("включить и выключить тачпад".into());
    }
    let run = after("exec ")?;
    let run = run.trim_matches('"');
    for (needle, what) in EXEC_WORDS {
        if run.contains(needle) {
            return Some(what.to_string());
        }
    }
    if run.starts_with("input type:touchpad") {
        return Some("включить и выключить тачпад".into());
    }
    if !generic {
        return None;
    }
    let first = run.split_whitespace().next().unwrap_or(run);
    Some(format!("запустить {}", first.rsplit('/').next().unwrap_or(first)))
}

/// По какому слову в команде понятно, что она делает.
const EXEC_WORDS: [(&str, &str); 25] = [
    ("rofi -show", "запуск программ"),
    ("$shutdown", "меню выключения"),
    ("power.sh", "меню выключения"),
    ("lock.sh", "заблокировать экран"),
    ("systemctl poweroff", "выключить компьютер"),
    ("systemctl reboot", "перезагрузить"),
    ("systemctl sleep", "спящий режим"),
    ("systemctl hibernate", "гибернация"),
    ("swaymsg exit", "выйти из сеанса"),
    ("set-volume @DEFAULT_AUDIO_SINK@ 5%+", "громче"),
    ("set-volume @DEFAULT_AUDIO_SINK@ 5%-", "тише"),
    ("set-mute @DEFAULT_AUDIO_SINK@", "выключить звук"),
    ("set-mute @DEFAULT_AUDIO_SOURCE@", "выключить микрофон"),
    ("brightness.sh up", "ярче"),
    ("brightness.sh down", "тусклее"),
    ("playerctl play-pause", "пауза и воспроизведение"),
    ("playerctl next", "следующий трек"),
    ("playerctl previous", "прошлый трек"),
    ("save output - | swappy", "снимок всего экрана в редактор"),
    ("save area - | swappy", "снимок области в редактор"),
    ("save output - | curl", "снимок всего экрана: загрузить и скопировать ссылку"),
    ("save area - | curl", "снимок области: загрузить и скопировать ссылку"),
    ("recorder.sh -a", "записать область экрана"),
    ("recorder.sh", "записать экран"),
    ("wob.sh", "изменить значение"),
];

#[cfg(test)]
mod tests {
    use super::*;

    struct Mem(HashMap<&'static str, &'static str>);

    impl Fs for Mem {
        fn read(&self, path: &str) -> Option<String> {
            self.0.get(path).map(|s| s.to_string())
        }

        fn list(&self, pattern: &str) -> Vec<String> {
            match pattern.strip_suffix('*') {
                Some(head) => {
                    let mut v: Vec<String> = self.0.keys().filter(|k| k.starts_with(head)).map(|k| k.to_string()).collect();
                    v.sort();
                    v
                }
                None => vec![pattern.to_string()],
            }
        }
    }

    fn run(files: &[(&'static str, &'static str)]) -> Vec<Group> {
        parse(&Mem(files.iter().copied().collect()), "/h/.config/sway/config", "/h")
    }

    /// Печатает разбор настоящего конфига: `cargo test -p chernila-desk dump_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn dump_real_config() {
        for g in load(&std::env::var("HOME").unwrap()) {
            println!("== {}", g.title);
            for r in g.rows {
                println!("  {:<34} {}   [{}]", r.keys.join(" · "), r.what, r.cmd.chars().take(60).collect::<String>());
            }
        }
    }

    fn find<'a>(g: &'a [Group], title: &str) -> &'a Group {
        g.iter().find(|g| g.title == title).unwrap_or_else(|| panic!("нет группы {title}: {:?}", g.iter().map(|g| &g.title).collect::<Vec<_>>()))
    }

    #[test]
    fn annotated_bindings_are_grouped_and_translated() {
        let g = run(&[(
            "/h/.config/sway/config",
            "set $mod Mod4\nset $bindsym bindsym --to-code\n## Action // Kill focused window ##\n$bindsym $mod+Shift+q kill\n",
        )]);
        let a = find(&g, "Действия с окнами");
        assert_eq!(a.rows, vec![Row { keys: vec!["Super+Shift+Q".into()], what: "закрыть окно".into(), cmd: "kill".into() }]);
    }

    #[test]
    fn one_annotation_with_shown_keys_is_one_row() {
        let g = run(&[(
            "/h/.config/sway/config",
            "set $mod Mod4\nset $bindsym bindsym\n## Navigation // Move focus // $mod + ↑ ↓ ← → ##\n$bindsym $mod+Left focus left\n$bindsym $mod+Right focus right\n",
        )]);
        let n = find(&g, "Навигация");
        assert_eq!(n.rows.len(), 1);
        assert_eq!(n.rows[0].keys, vec!["Super+↑ ↓ ← →".to_string()]);
    }

    #[test]
    fn later_binding_overrides_and_unbind_removes() {
        let g = run(&[(
            "/h/.config/sway/config",
            "set $mod Mod4\nbindsym $mod+a exec one\nbindsym $mod+a exec two\nbindsym $mod+b exec three\nunbindsym $mod+b\n",
        )]);
        let all: Vec<&Row> = g.iter().flat_map(|g| &g.rows).collect();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].cmd, "exec two");
    }

    #[test]
    fn includes_are_followed_and_modes_get_their_own_group() {
        let g = run(&[
            ("/h/.config/sway/config", "set $mod Mod4\nbindsym $mod+r mode $mode_resize\ninclude /h/modes/*\n"),
            ("/h/modes/resize", "set $mode_resize \"x\"\nmode --pango_markup $mode_resize {\n  bindsym Left resize shrink width 10px\n  bindsym h resize shrink width 10px\n}\n"),
        ]);
        let r = find(&g, "Режим «размер окна» (Super+R)");
        assert_eq!(r.rows.len(), 1);
        assert_eq!(r.rows[0].keys, vec!["←".to_string(), "H".to_string()]);
        assert_eq!(r.rows[0].what, "уменьшить ширину на 10px");
    }

    #[test]
    fn own_bindings_use_the_comment_or_a_known_command() {
        let g = run(&[(
            "/h/.config/sway/config",
            "set $mod Mod4\n# доска для набросков\nbindsym $mod+o exec ~/board.sh\nbindsym --no-repeat $mod+t exec kill -USR2 \"$(cat \"$XDG_RUNTIME_DIR/chernila-app.lock\")\"\n",
        )]);
        let own = find(&g, "Свои сочетания");
        assert_eq!(own.rows[0].what, "доска для набросков");
        assert_eq!(own.rows[1].what, "«Рабочий стол»: поднять и опустить стол");
    }
}
