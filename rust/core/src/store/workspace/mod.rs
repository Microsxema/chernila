pub(crate) mod commands;
use super::*;

#[derive(serde::Serialize, serde::Deserialize)]
struct Workspace {
    id: crate::entity::EntityId,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    color: String,
    /// Теги по умолчанию: получают новые записи пространства.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(flatten)]
    extra: Obj,
}
impl Store {
    fn workspaces(&self) -> Result<Vec<Workspace>> {
        self.repository.get(&Key::Spaces)?.map(|b| serde_json::from_slice(&b)).transpose().map(Option::unwrap_or_default).map_err(Into::into)
    }

    // --- пространства

    /// Список пространств (spaces.json).
    pub fn spaces(&self) -> Result<Vec<Value>> {
        self.list(&Key::Spaces)
    }

    /// Создать пространство: название, цвет по очереди из палитры, своя папка.
    pub fn add_space(&self, name: &str) -> Result<Value> {
        log::debug!("core:store/workspace::add_space({})", [crate::journal::arg("name", &name)].join(", "));
        let writer = self.writer()?;
        self.insert_space(writer.as_ref(), name)
    }

    pub(super) fn insert_space(&self, writer: &dyn WriteSession, name: &str) -> Result<Value> {
        log::debug!("core:store/workspace::insert_space({})", [crate::journal::arg("name", &name)].join(", "));
        let name = squash(name);
        if name.is_empty() {
            return Err(Problem::new("Пустое название"));
        }
        let mut items = self.workspaces()?;
        let record =
            Workspace { id: crate::entity::EntityId::generate(), name, color: COLORS[items.len() % COLORS.len()].into(), tags: Vec::new(), extra: Obj::new() };
        let item = serde_json::to_value(&record)?;
        let id = record.id.as_str().to_owned();
        items.push(record);
        // Новое пространство открывается без колонок; пустой файл отличает это от данных старой версии.
        writer.commit(vec![(Key::Spaces, to_text(&items)?), (Key::Columns(id), to_text(&Vec::<Value>::new())?)])?;
        Ok(item)
    }

    /// Переименовать пространство; пустое имя игнорируется.
    pub fn rename_space(&self, space: &str, name: &str) -> Result<()> {
        log::debug!("core:store/workspace::rename_space({})", [crate::journal::arg("space", &space), crate::journal::arg("name", &name)].join(", "));
        let writer = self.writer()?;
        let mut items = self.workspaces()?;
        for item in items.iter_mut().filter(|i| i.id.as_str() == space) {
            if !name.trim().is_empty() {
                item.name = squash(name);
            }
        }
        self.write(writer.as_ref(), &Key::Spaces, &items)
    }

    /// Сменить цвет пространства на один из COLORS.
    pub fn color_space(&self, space: &str, color: &str) -> Result<()> {
        log::debug!("core:store/workspace::color_space({})", [crate::journal::arg("space", &space), crate::journal::arg("color", &color)].join(", "));
        let writer = self.writer()?;
        if !COLORS.contains(&color) {
            return Err(Problem::new("Неизвестный цвет"));
        }
        let mut items = self.workspaces()?;
        for item in items.iter_mut().filter(|i| i.id.as_str() == space) {
            item.color = color.into();
        }
        self.write(writer.as_ref(), &Key::Spaces, &items)
    }

    /// Задать теги по умолчанию пространства: слова через пробел или запятую, как в других местах; пустой список убирает их.
    pub fn set_space_tags(&self, space: &str, tags: &Value) -> Result<()> {
        log::debug!("core:store/workspace::set_space_tags({})", [crate::journal::arg("space", &space), crate::journal::arg_json("tags", tags)].join(", "));
        let writer = self.writer()?;
        let mut items = self.workspaces()?;
        let item = items.iter_mut().find(|i| i.id.as_str() == space).ok_or_else(|| Problem::new("Пространство не найдено"))?;
        item.tags = norm_tags(tags);
        self.write(writer.as_ref(), &Key::Spaces, &items)
    }
}
