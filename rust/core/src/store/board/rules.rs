//! Правила доски. Изменяем только известные поля исходной записи.
use super::model::{Column, Task, Transition};
use super::*;

fn apply_fields(item: &mut Value, fields: &Obj) -> Result<()> {
    log::debug!("core:store/board/rules::apply_fields({})", [crate::journal::arg_json("item", item)].join(", "));
    if let Some(raw) = fields.get("links") {
        let links: Vec<crate::entity::EntityRef> = serde_json::from_value(raw.clone())?;
        let mut unique = std::collections::HashSet::new();
        for link in &links {
            link.validate()?;
            if !unique.insert(link) {
                return Err(Problem::new("Ссылка уже добавлена"));
            }
        }
        set(item, "links", serde_json::to_value(links)?);
    }
    let title = fields.get("title").map(pystr).unwrap_or_default();
    if !title.trim().is_empty() {
        set(item, "title", title.trim().into());
    }
    if let Some(tags) = fields.get("tags") {
        set(item, "tags", tags_value(norm_tags(tags)));
    }
    if let Some(due) = fields.get("due") {
        let due = pystr(due);
        if !due.is_empty() && !valid_due(&due) {
            return Err(Problem::new("Срок: дата вида 2027-01-31 или 2027-01-31T15:00"));
        }
        // новый срок снимает отсрочку: напоминания идут от нового срока
        if pystr(&item["due"]) != due {
            if let Some(map) = item.as_object_mut() {
                map.shift_remove("snooze_until");
            }
        }
        set(item, "due", due.into());
    }
    // за сколько минут до срока напоминать: пусто — одно напоминание в срок, «нет» — без напоминаний
    if let Some(raw) = fields.get("reminders") {
        match crate::reminders::parse_offsets(raw)? {
            Some(list) => set(item, "reminders", json!(list)),
            None => {
                if let Some(map) = item.as_object_mut() {
                    map.shift_remove("reminders");
                }
            }
        }
    }
    // отложить напоминания на столько минут (0 — вернуть); точный момент хранится по UTC
    if let Some(minutes) = fields.get("snooze").and_then(Value::as_i64) {
        if !(0..=crate::reminders::MAX_SNOOZE_MINUTES).contains(&minutes) {
            return Err(Problem::new("Отсрочка: от 0 минут до 30 суток"));
        }
        if minutes == 0 {
            if let Some(map) = item.as_object_mut() {
                map.shift_remove("snooze_until");
            }
        } else {
            set(item, "snooze_until", (chrono::Utc::now() + chrono::Duration::minutes(minutes)).to_rfc3339().into());
        }
    }
    // описание: пустое значение стирает поле
    if let Some(v) = fields.get("description") {
        let text = pystr(v).trim().to_string();
        if text.chars().count() > 2000 {
            return Err(Problem::new("Поле «description» не длиннее 2000 знаков"));
        }
        set_or_clear(item, "description", text);
    }
    // проект хранится только номером (`project_id`); название берётся из проектов при чтении
    if let Some(v) = fields.get("project_id") {
        set_or_clear(item, "project_id", pystr(v).trim().to_string());
        if let Some(map) = item.as_object_mut() {
            map.shift_remove("project");
        }
    }
    // тип записи: задача (по умолчанию, поле не хранится), напоминание, созвон или событие
    if let Some(v) = fields.get("kind") {
        let kind = pystr(v);
        if !["", "task", "reminder", "call", "event"].contains(&kind.as_str()) {
            return Err(Problem::new("Тип записи: task, reminder, call или event"));
        }
        set_or_clear(item, "kind", if kind == "task" { String::new() } else { kind });
    }
    if let Some(v) = fields.get("repeat") {
        let rule = pystr(v);
        if !["", "daily", "weekly", "monthly", "yearly"].contains(&rule.as_str()) {
            return Err(Problem::new("Повтор: daily, weekly, monthly, yearly или пусто"));
        }
        set_or_clear(item, "repeat", rule);
    }
    if let Some(v) = fields.get("priority") {
        let level = pystr(v);
        if !["", "low", "high"].contains(&level.as_str()) {
            return Err(Problem::new("Приоритет: low, high или пусто"));
        }
        set_or_clear(item, "priority", level);
    }
    Ok(())
}
/// Записать текстовое поле; пустой текст убирает поле совсем.
fn set_or_clear(v: &mut Value, key: &str, text: String) {
    log::debug!(
        "core:store/board/rules::set_or_clear({})",
        [crate::journal::arg_json("v", v), crate::journal::arg("key", &key), crate::journal::arg("text", &text)].join(", ")
    );
    if text.is_empty() {
        if let Some(o) = v.as_object_mut() {
            o.remove(key);
        }
    } else {
        set(v, key, text.into());
    }
}

/// Срок дела: дата или дата со временем, как принимает Python `fromisoformat`.
fn valid_due(text: &str) -> bool {
    log::trace!("core:store/board/rules::valid_due({})", [crate::journal::arg("text", &text)].join(", "));
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
        || ["%Y-%m-%dT%H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S"].iter().any(|f| NaiveDateTime::parse_from_str(text, f).is_ok())
}

/// Следующий срок повторяющегося дела: от текущего срока, пока не станет позже сегодняшнего дня; время сохраняется.
pub fn next_due(due: &str, rule: &str) -> Option<String> {
    log::trace!("core:store/board/rules::next_due({})", [crate::journal::arg("due", &due), crate::journal::arg("rule", &rule)].join(", "));
    if !valid_due(due) {
        return None;
    }
    let (date, time) = match due.split_once(['T', ' ']) {
        Some((d, t)) => (d, Some(t)),
        None => (due, None),
    };
    let mut day = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let today = Local::now().date_naive();
    loop {
        day = match rule {
            "daily" => day.checked_add_days(chrono::Days::new(1))?,
            "weekly" => day.checked_add_days(chrono::Days::new(7))?,
            "monthly" => day.checked_add_months(chrono::Months::new(1))?,
            "yearly" => day.checked_add_months(chrono::Months::new(12))?,
            _ => return None,
        };
        if day > today {
            break;
        }
    }
    Some(match time {
        Some(t) => format!("{day}T{}", &t[..t.len().min(5)]),
        None => day.to_string(),
    })
}

pub(super) fn prepare_columns(current: &[Value], columns: &[Value]) -> Result<Vec<Value>> {
    log::trace!("core:store/board/rules::prepare_columns({})", [crate::journal::arg("current", &current), crate::journal::arg("columns", &columns)].join(", "));
    let known: Vec<_> = current.iter().map(id_of).collect();
    let mut result: Vec<Value> = Vec::new();
    for item in columns {
        let name = squash(&item.get("name").map(pystr).unwrap_or_default());
        if name.is_empty() {
            return Err(Problem::new("У колонки должно быть название"));
        }
        let ident = match item.get("id").and_then(Value::as_str) {
            Some(i) if known.contains(&i) => i.to_string(),
            _ => new_id(),
        };
        if !result.iter().any(|c| id_of(c) == ident) {
            let mut column = current.iter().find(|c| id_of(c) == ident).cloned().unwrap_or(json!({}));
            // GTK присылает только редактируемые поля. Расширения сохраняем из исходной записи.
            let map = column.as_object_mut().ok_or_else(|| Problem::new("Повреждена колонка"))?;
            map.extend(item.as_object().cloned().unwrap_or_default());
            for key in ["sort", "display", "color", "defaults", "target", "reopen", "limit", "width", "collapsed"] {
                map.shift_remove(key);
            }
            set(&mut column, "id", ident.into());
            set(&mut column, "name", name.into());
            copy_column_settings(item, &mut column)?;
            result.push(column);
        }
    }
    Ok(result)
}
/// Допустимая ширина колонки, px.
const MIN_WIDTH: i64 = 160;
const MAX_WIDTH: i64 = 640;

/// Настройки колонки доски: цвет, ширина, свёрнутость, теги по умолчанию, порядок, перенос при завершении, показ завершённых, возврат и лимит открытых. Пустое значение не хранится.
fn copy_column_settings(from: &Value, to: &mut Value) -> Result<()> {
    log::trace!("core:store/board/rules::copy_column_settings({})", [crate::journal::arg_json("from", from), crate::journal::arg_json("to", to)].join(", "));
    for (key, allowed) in [("sort", &["due", "priority"][..]), ("display", &["last", "hide"][..])] {
        let value = text_of(from, key);
        if !value.is_empty() {
            if !allowed.contains(&value.as_str()) {
                return Err(Problem::new(format!("Колонка: неверное значение «{key}»")));
            }
            set(to, key, value.into());
        }
    }
    let color = text_of(from, "color");
    if !color.is_empty() {
        let hex = color.strip_prefix('#').unwrap_or("");
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(Problem::new("Цвет колонки: вид #aabbcc"));
        }
        set(to, "color", color.into());
    }
    for key in ["defaults", "target"] {
        let value = squash(&text_of(from, key));
        if !value.is_empty() {
            set(to, key, value.into());
        }
    }
    if from.get("reopen").and_then(Value::as_bool) == Some(true) {
        set(to, "reopen", true.into());
    }
    if let Some(limit) = from.get("limit").and_then(Value::as_i64).filter(|l| *l > 0) {
        set(to, "limit", limit.min(999).into());
    }
    // ширина в пикселях; 0 или пусто — обычная ширина
    if let Some(width) = from.get("width").and_then(Value::as_i64).filter(|w| *w > 0) {
        if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) {
            return Err(Problem::new(format!("Ширина колонки: от {MIN_WIDTH} до {MAX_WIDTH}")));
        }
        set(to, "width", width.into());
    }
    if from.get("collapsed").and_then(Value::as_bool) == Some(true) {
        set(to, "collapsed", true.into());
    }
    Ok(())
}

/// Дописать к делу теги по умолчанию колонки, в которую оно попало.
/// Добавить теги, которых у записи ещё нет.
pub(super) fn add_tags(item: &mut Value, extra: &[String]) {
    log::trace!("core:store/board/rules::add_tags({})", [crate::journal::arg("extra", &extra)].join(", "));
    if extra.is_empty() {
        return;
    }
    let mut tags = norm_tags(item.get("tags").unwrap_or(&Value::Null));
    for tag in extra {
        if !tags.contains(tag) {
            tags.push(tag.clone());
        }
    }
    set(item, "tags", tags_value(tags));
}

pub(super) fn add_default_tags(item: &mut Value, columns: &[Value], column: &str) {
    log::debug!(
        "core:store/board/rules::add_default_tags({})",
        [crate::journal::arg_json("item", item), crate::journal::arg("columns", &columns), crate::journal::arg("column", &column)].join(", ")
    );
    let Some(defaults) = columns.iter().find(|c| id_of(c) == column).map(|c| text_of(c, "defaults")).filter(|d| !d.is_empty()) else { return };
    let mut tags = norm_tags(item.get("tags").unwrap_or(&Value::Null));
    for tag in norm_tags(&Value::String(defaults)) {
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    set(item, "tags", tags_value(tags));
}

impl<'a> From<&'a Value> for Task<'a> {
    fn from(row: &'a Value) -> Self {
        log::trace!("core:store/board/rules::from({})", [crate::journal::arg_json("row", row)].join(", "));
        let column = row["column"].as_str().unwrap_or_default();
        Self { column, done: row["done"] == true, return_to: row["return_column"].as_str() }
    }
}

impl<'a> From<&'a Value> for Column<'a> {
    fn from(row: &'a Value) -> Self {
        log::trace!("core:store/board/rules::from({})", [crate::journal::arg_json("row", row)].join(", "));
        Self { id: id_of(row), target: row["target"].as_str(), reopen: row["reopen"] == true }
    }
}

/// Задача выполнена, если стоит флаг; колонка не важна.
pub fn is_done(row: &Value) -> bool {
    log::trace!("core:store/board/rules::is_done({})", [crate::journal::arg_json("row", row)].join(", "));
    Task::from(row).completed()
}

/// Первая колонка доски; без колонок задача лежит вне колонок (пустой идентификатор).
pub(super) fn first_column(columns: &[Value]) -> &str {
    log::trace!("core:store/board/rules::first_column({})", [crate::journal::arg("columns", &columns)].join(", "));
    columns.first().map(id_of).unwrap_or("")
}

fn move_task(item: &mut Value, columns: &[Value], column: &str) {
    log::debug!(
        "core:store/board/rules::move_task({})",
        [crate::journal::arg_json("item", item), crate::journal::arg("columns", &columns), crate::journal::arg("column", &column)].join(", ")
    );
    set(item, "column", column.into());
    add_default_tags(item, columns, column);
}

pub(super) fn apply_patch(item: &mut Value, fields: &Obj, columns: &[Value]) -> Result<()> {
    log::debug!("core:store/board/rules::apply_patch({})", [crate::journal::arg_json("item", item), crate::journal::arg("columns", &columns)].join(", "));
    // Сначала поля формы. Автоматические теги и новый срок имеют приоритет над прежними значениями.
    apply_fields(item, fields)?;
    let models: Vec<_> = columns.iter().map(Column::from).collect();
    let before = Task::from(&*item);
    let requested = fields
        .get("column")
        .and_then(Value::as_str)
        .filter(|id| *id != before.column && (*id == CALENDAR_ONLY || id.is_empty() || models.iter().any(|c| c.id == *id)));
    let checked = fields.get("done").and_then(Value::as_bool);
    let change = before.transition(&models, requested, checked, || next_due(&text_of(item, "due"), &text_of(item, "repeat")));
    // Перенос в другую рабочую колонку может добавить теги даже при одновременном завершении.
    if let Some(column) = requested {
        set_or_clear(item, "return_column", String::new());
        move_task(item, columns, column);
    }
    match change {
        Transition::Stay => {}
        Transition::Repeat(next) => {
            set(item, "due", next.into());
            if let Some(map) = item.as_object_mut() {
                map.shift_remove("snooze_until");
            }
        }
        Transition::Finish { target, return_to } => {
            set_or_clear(item, "return_column", return_to.unwrap_or_default());
            if let Some(dest) = target {
                move_task(item, columns, &dest);
            }
            set(item, "done", true.into());
        }
        Transition::Reopen(destination) => {
            if let Some(dest) = destination {
                move_task(item, columns, &dest);
            }
            if let Some(map) = item.as_object_mut() {
                map.shift_remove("done");
                map.shift_remove("return_column");
            }
        }
    }
    Ok(())
}
