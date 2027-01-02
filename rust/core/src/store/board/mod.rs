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
        let fields = &self.with_project_id(fields)?;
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
        add_tags(&mut task, &self.space_tags(space)?);
        let mut items = self.tasks(space)?;
        items.push(task.clone());
        self.save_tasks(writer.as_ref(), space, &items)?;
        Ok(task)
    }

    /// Изменить поля задачи: колонка (только существующая), название, теги, срок; неверный срок — ошибка.
    pub fn update_task(&self, space: &str, task: &str, fields: &Obj) -> Result<()> {
        log::debug!("core:store/board::update_task({})", [crate::journal::arg("space", &space), crate::journal::arg("task", &task)].join(", "));
        let writer = self.writer()?;
        let fields = self.with_project_id(fields)?;
        let mut items = self.tasks(space)?;
        let columns = self.columns(space)?;
        let item = items.iter_mut().find(|t| id_of(t) == task).ok_or_else(|| Problem::new("Задача удалена"))?;
        // снимок снят с прочитанной задачи, где название проекта добавлено при чтении; в файле его нет
        let unchanged = |snapshot: &Value| {
            let mut snapshot = snapshot.clone();
            if let Some(map) = snapshot.as_object_mut() {
                map.shift_remove("project");
            }
            snapshot == *item
        };
        if fields.get("expected").is_some_and(|snapshot| !unchanged(snapshot)) {
            return Err(Problem::new("Задача изменилась. Обновите данные перед сохранением"));
        }
        apply_patch(item, &fields, &columns)?;
        self.save_tasks(writer.as_ref(), space, &items)
    }

    /// Проекты с постоянным номером: (номер, название). Записи без номера на них сослаться не могут.
    pub fn project_pairs(&self) -> Result<Vec<(String, String)>> {
        log::trace!("core:store/board::project_pairs");
        Ok(self.list(&Key::Projects)?.iter().filter(|p| !id_of(p).is_empty()).map(|p| (id_of(p).to_owned(), text_of(p, "name"))).collect())
    }

    /// Проект из правки сводится к номеру: `project_id` проверяется, `project` (название) ищется без учёта регистра.
    /// Неизвестный проект — ошибка; пустое значение снимает проект.
    fn with_project_id(&self, fields: &Obj) -> Result<Obj> {
        log::trace!("core:store/board::with_project_id");
        if !fields.contains_key("project") && !fields.contains_key("project_id") {
            return Ok(fields.clone());
        }
        let projects = self.project_pairs()?;
        let by_id = fields.get("project_id").map(pystr).unwrap_or_default();
        let by_name = fields.get("project").map(pystr).unwrap_or_default();
        let (by_id, by_name) = (by_id.trim(), by_name.trim());
        let id = if !by_id.is_empty() {
            projects.iter().find(|p| p.0 == by_id).map(|p| p.0.clone()).ok_or_else(|| Problem::new("Проект не найден"))?
        } else if !by_name.is_empty() {
            projects
                .iter()
                .find(|p| p.1.to_lowercase() == by_name.to_lowercase())
                .map(|p| p.0.clone())
                .ok_or_else(|| Problem::new(format!("Проект «{by_name}» не найден")))?
        } else {
            String::new()
        };
        let mut out = fields.clone();
        out.shift_remove("project");
        out.insert("project_id".into(), id.into());
        Ok(out)
    }

    /// Добавить к делам название проекта по номеру (поле `project` только для чтения: в файл оно не пишется).
    /// Проект, которого больше нет, название не получает.
    pub(crate) fn name_projects(&self, tasks: &mut [Value]) -> Result<()> {
        log::trace!("core:store/board::name_projects({})", [crate::journal::arg("tasks", &tasks.len())].join(", "));
        if !tasks.iter().any(|t| !text_of(t, "project_id").is_empty()) {
            return Ok(());
        }
        let projects = self.list(&Key::Projects)?;
        for task in tasks {
            let Some(project) = projects.iter().find(|p| !id_of(p).is_empty() && id_of(p) == text_of(task, "project_id")) else { continue };
            set(task, "project", project["name"].clone());
            // теги проекта действуют и на его задачи: в файле задачи их нет, они лишь добавляются при чтении
            let own = norm_tags(task.get("tags").unwrap_or(&Value::Null));
            let inherited: Vec<String> = norm_tags(project.get("tags").unwrap_or(&Value::Null)).into_iter().filter(|t| !own.contains(t)).collect();
            if !inherited.is_empty() {
                set(task, "inherited_tags", tags_value(inherited));
            }
        }
        Ok(())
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
