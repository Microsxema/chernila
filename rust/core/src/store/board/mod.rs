//! Доска и правила переходов между колонками.
pub(crate) mod commands;
use super::*;
mod model;
mod rules;
use rules::*;
pub use rules::{is_done, next_due};
/// Шаблон колонок: предлагается по выбору, сам по себе не применяется.
pub(crate) fn default_columns() -> Vec<Value> {
    vec![json!({"id": "todo", "name": "к выполнению"}), json!({"id": "doing", "name": "в работе"}), json!({"id": "done", "name": "выполнено"})]
}

impl Store {
    // --- дела

    /// Задачи пространства (tasks.json).
    pub fn tasks(&self, space: &str) -> Result<Vec<Value>> {
        log::trace!("core:store/board::tasks({})", [crate::journal::arg("space", &space)].join(", "));
        self.list(&Key::Tasks(self.space_id(space)?))
    }

    /// Сохранить задачи пространства.
    fn save_tasks(&self, writer: &dyn WriteSession, space: &str, items: &[Value]) -> Result<()> {
        log::debug!("core:store/board::save_tasks({})", [crate::journal::arg("space", &space), crate::journal::arg("items", &items)].join(", "));
        self.write(writer, &Key::Tasks(self.space_id(space)?), items)
    }

    /// Добавить задачу из строки: срок и #теги разбираются из текста; задача попадает в первую колонку, кроме «done»; пустая — ошибка.
    pub fn add_task(&self, space: &str, text: &str, now: Option<NaiveDateTime>) -> Result<Value> {
        log::debug!("core:store/board::add_task({})", [crate::journal::arg("space", &space), crate::journal::arg("text", &text)].join(", "));
        self.add_task_with(space, text, now, &Obj::new())
    }

    /// Создание из календаря и из заголовка колонки за одну запись.
    pub fn add_task_with(&self, space: &str, text: &str, now: Option<NaiveDateTime>, fields: &Obj) -> Result<Value> {
        log::debug!("core:store/board::add_task_with({})", [crate::journal::arg("space", &space), crate::journal::arg("text", &text)].join(", "));
        let writer = self.writer()?;
        let parsed = parse_task(text, now.unwrap_or_else(|| Local::now().naive_local()));
        if parsed.title.is_empty() {
            return Err(Problem::new("Пустая задача"));
        }
        let settings = self.columns(space)?;
        let column = fields.get("column").and_then(Value::as_str).unwrap_or(first_column(&settings));
        if column != CALENDAR_ONLY && !column.is_empty() && !settings.iter().any(|c| id_of(c) == column) {
            return Err(Problem::new("Колонка удалена"));
        }
        let mut task = serde_json::to_value(model::Record {
            title: parsed.title,
            tags: parsed.tags,
            due: parsed.due,
            id: crate::entity::EntityId::generate(),
            column: column.to_owned(),
            links: vec![],
            extra: Obj::new(),
        })?;
        apply_patch(&mut task, fields, &settings)?;
        add_default_tags(&mut task, &settings, column);
        let mut items = self.tasks(space)?;
        items.push(task.clone());
        self.save_tasks(writer.as_ref(), space, &items)?;
        Ok(task)
    }

    /// Изменить поля задачи: колонка (только существующая), название, теги, срок; неверный срок — ошибка.
    pub fn update_task(&self, space: &str, task: &str, fields: &Obj) -> Result<()> {
        log::debug!("core:store/board::update_task({})", [crate::journal::arg("space", &space), crate::journal::arg("task", &task)].join(", "));
        let writer = self.writer()?;
        let mut items = self.tasks(space)?;
        let columns = self.columns(space)?;
        let item = items.iter_mut().find(|t| id_of(t) == task).ok_or_else(|| Problem::new("Задача удалена"))?;
        if fields.get("expected").is_some_and(|snapshot| snapshot != item) {
            return Err(Problem::new("Задача изменилась. Обновите данные перед сохранением"));
        }
        apply_patch(item, fields, &columns)?;
        self.save_tasks(writer.as_ref(), space, &items)
    }

    /// Колонки доски задач. Нет файла (данные старой версии) — шаблон; файл с `[]` означает, что колонок нет.
    pub fn columns(&self, space: &str) -> Result<Vec<Value>> {
        log::trace!("core:store/board::columns({})", [crate::journal::arg("space", &space)].join(", "));
        let key = Key::Columns(self.space_id(space)?);
        if self.repository.get(&key)?.is_none() {
            return Ok(default_columns());
        }
        self.list(&key)
    }

    /// Весь список по порядку. Дела из убранной колонки переезжают в первую.
    pub fn set_columns(&self, space: &str, columns: &[Value]) -> Result<()> {
        log::debug!("core:store/board::set_columns({})", [crate::journal::arg("space", &space), crate::journal::arg("columns", &columns)].join(", "));
        self.set_columns_checked(space, columns, None)
    }

    /// Проверка снимка и замена под одной блокировкой.
    pub fn set_columns_checked(&self, space: &str, columns: &[Value], expected: Option<&Value>) -> Result<()> {
        log::debug!("core:store/board::set_columns_checked({})", [crate::journal::arg("space", &space), crate::journal::arg("columns", &columns)].join(", "));
        let writer = self.writer()?;
        let current = self.columns(space)?;
        if expected.is_some_and(|v| v.as_array() != Some(&current)) {
            return Err(Problem::new("Колонки изменились. Обновите доску перед сохранением"));
        }
        let result = prepare_columns(&current, columns)?;
        let ids: Vec<_> = result.iter().map(id_of).collect();
        let first = first_column(&result);
        let mut tasks = self.tasks(space)?;
        let mut moved = false;
        for task in tasks.iter_mut() {
            let column = text_of(task, "column");
            if column != CALENDAR_ONLY && !ids.contains(&column.as_str()) {
                moved = true;
                set(task, "column", first.into());
            }
        }

        let mut files = vec![(Key::Columns(space.into()), to_text(&result)?)];
        if moved {
            files.push((Key::Tasks(space.into()), to_text(&tasks)?));
        }
        writer.commit(files)
    }

    /// Удалить задачу.
    pub fn delete_task(&self, space: &str, task: &str) -> Result<()> {
        log::debug!("core:store/board::delete_task({})", [crate::journal::arg("space", &space), crate::journal::arg("task", &task)].join(", "));
        let writer = self.writer()?;
        let items: Vec<Value> = self.tasks(space)?.into_iter().filter(|t| id_of(t) != task).collect();
        self.save_tasks(writer.as_ref(), space, &items)
    }
}
