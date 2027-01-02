//! Удаление регистрации проекта и его связей. Каталог проекта остаётся на диске.
use super::*;

impl Store {
    pub(crate) fn remove_project(&self, id: &str) -> Result<()> {
        let writer = self.writer()?;
        let mut projects = self.list(&Key::Projects)?;
        if id.trim().is_empty() || projects.iter().filter(|p| id_of(p) == id).count() != 1 {
            return Err(Problem::new("Не удалось однозначно определить проект. Обновите список проектов"));
        }
        projects.retain(|p| id_of(p) != id);
        let mut changes = vec![(Key::Projects, to_text(&projects)?)];
        for space in self.spaces()? {
            let sid = id_of(&space);
            let mut tasks = self.tasks(sid)?;
            let mut changed = false;
            for task in tasks.iter_mut().filter_map(Value::as_object_mut) {
                if task.get("project_id").and_then(Value::as_str) == Some(id) {
                    task.shift_remove("project_id");
                    changed = true;
                }
            }
            if changed {
                changes.push((Key::Tasks(self.space_id(sid)?), to_text(&tasks)?));
            }
        }
        writer.commit(changes)
    }
}
