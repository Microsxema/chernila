pub(crate) mod commands;
use super::*;

impl Store {
    // --- выборки

    /// Сохранённые выборки: название и строка запроса (views.json в корне данных).
    pub fn views(&self) -> Result<Vec<Value>> {
        self.list(&Key::Views)
    }

    /// Сохранить выборку; выборка с тем же названием (без учёта регистра) получает новый запрос.
    pub fn save_view(&self, name: &str, query: &str) -> Result<Value> {
        log::debug!("core:store/views::save_view({})", [crate::journal::arg("name", &name), crate::journal::arg("query", &query)].join(", "));
        let writer = self.writer()?;
        let name = squash(name);
        if name.is_empty() || name.chars().count() > 60 {
            return Err(Problem::new("Название выборки: от 1 до 60 знаков"));
        }
        let mut all = self.views()?;
        let found = all.iter().position(|v| text_of(v, "name").to_lowercase() == name.to_lowercase());
        let view = match found {
            Some(i) => {
                set(&mut all[i], "q", query.trim().into());
                all[i].clone()
            }
            None => {
                let v = json!({"id": new_id(), "name": name, "q": query.trim()});
                all.push(v.clone());
                v
            }
        };
        self.write(writer.as_ref(), &Key::Views, &all)?;
        Ok(view)
    }

    pub fn delete_view(&self, view: &str) -> Result<()> {
        log::debug!("core:store/views::delete_view({})", [crate::journal::arg("view", &view)].join(", "));
        let writer = self.writer()?;
        let mut all = self.views()?;
        all.retain(|v| id_of(v) != view);
        self.write(writer.as_ref(), &Key::Views, &all)
    }

    /// Дела всех пространств по строке запроса. Слова складываются через «и»: `#тег`, `-#тег`, `тип:созвон`, `проект:Имя`, `пространство:Имя`,
    /// `открытые`, `выполнено`, `просрочено`, `сегодня`, `завтра`, `неделя`, `без:срока`, `дата:ГГГГ-ММ-ДД`; остальное ищется в названии, проекте, описании и тегах.
    pub fn query(&self, q: &str) -> Result<Vec<Value>> {
        log::trace!("core:store/views::query({})", [crate::journal::arg("q", &q)].join(", "));
        let tokens = query_tokens(q);
        let now = Local::now();
        let today = now.date_naive();
        let mut found = Vec::new();
        for row in self.board()? {
            let task = <SearchTask as serde::Deserialize>::deserialize(&row)?;
            if tokens.iter().all(|k| matches_token(&task, k, today, now.naive_local())) {
                found.push(row)
            }
        }
        found.sort_by_key(|t| text_of(t, "due").replace(' ', "T"));
        // дела без срока уходят в конец
        found.sort_by_key(|t| text_of(t, "due").is_empty());
        Ok(found)
    }
}
/// Слова запроса в нижнем регистре; слова в кавычках не делятся.
fn query_tokens(q: &str) -> Vec<String> {
    log::trace!("core:store/views::query_tokens({})", [crate::journal::arg("q", &q)].join(", "));
    let mut out = Vec::new();
    let (mut word, mut quoted) = (String::new(), false);
    for c in q.to_lowercase().chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
            }
            c => word.push(c),
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct SearchTask<'a> {
    title: &'a str,
    project: &'a str,
    description: &'a str,
    sheet: &'a str,
    kind: &'a str,
    due: &'a str,
    column: &'a str,
    done: bool,
    tags: Vec<&'a str>,
    inherited_tags: Vec<&'a str>,
}
/// Подходит ли дело под одно слово запроса.
fn matches_token(t: &SearchTask, token: &str, today: chrono::NaiveDate, now: NaiveDateTime) -> bool {
    log::trace!("core:store/views::matches_token({})", [crate::journal::arg("token", &token)].join(", "));
    let due = t.due;
    let date = due.get(..10).unwrap_or("").to_string();
    let done = t.done;
    // свои теги и теги проекта: выборка по тегу находит и то, и другое
    let tags: Vec<String> = t.tags.iter().chain(&t.inherited_tags).map(|x| x.to_lowercase()).collect();
    let day = |n: u64| today.checked_add_days(chrono::Days::new(n)).map(|d| d.to_string()).unwrap_or_default();
    let kind = match t.kind {
        "reminder" => "напоминание",
        "call" => "созвон",
        "event" => "событие",
        _ => "задача",
    };
    if let Some(tag) = token.strip_prefix("-#") {
        return !tags.iter().any(|x| x == tag);
    }
    if let Some(tag) = token.strip_prefix('#') {
        return tags.iter().any(|x| x == tag);
    }
    if let Some(v) = token.strip_prefix("тип:") {
        return kind == v;
    }
    if let Some(v) = token.strip_prefix("проект:") {
        return t.project.to_lowercase() == v;
    }
    if let Some(v) = token.strip_prefix("пространство:") {
        return t.sheet.to_lowercase() == v;
    }
    if let Some(v) = token.strip_prefix("дата:") {
        return date == v;
    }
    match token {
        "открытые" => !done,
        "выполнено" => done,
        "без:срока" => due.is_empty(),
        "просрочено" => {
            let late = if due.len() > 10 {
                NaiveDateTime::parse_from_str(&due.replace(' ', "T"), "%Y-%m-%dT%H:%M").is_ok_and(|d| d < now)
            } else {
                date < today.to_string()
            };
            !done && !due.is_empty() && late
        }
        "сегодня" => date == today.to_string(),
        "завтра" => date == day(1),
        "неделя" => !date.is_empty() && date >= today.to_string() && date <= day(6),
        word => [t.title, t.project, t.description, &tags.join(" ")].join(" ").to_lowercase().contains(word),
    }
}
