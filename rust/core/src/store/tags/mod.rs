pub(crate) mod commands;
use super::*;

impl Store {
    // --- теги: общий слой для всех разделов

    /// Реестр тегов (tags.json): название и описание. Тег, которого в реестре нет, всё равно работает: реестр лишь дополняет его.
    pub fn tag_registry(&self) -> Result<Vec<Value>> {
        log::trace!("core:store/tags::tag_registry");
        self.list(&Key::Tags)
    }

    /// Создать тег в реестре или изменить его описание (до 200 знаков).
    pub fn tag_save(&self, name: &str, description: &str) -> Result<Value> {
        log::debug!("core:store/tags::tag_save({})", [crate::journal::arg("name", &name), crate::journal::arg("description", &description)].join(", "));
        let writer = self.writer()?;
        let (name, _) = tag_pair(name, name)?;
        let description = squash(description);
        if description.chars().count() > 200 {
            return Err(Problem::new("Описание тега: не длиннее 200 знаков"));
        }
        let mut all = self.tag_registry()?;
        let entry = json!({"name": name, "description": description});
        match all.iter().position(|t| text_of(t, "name") == name) {
            Some(i) => all[i] = entry.clone(),
            None => all.push(entry.clone()),
        }
        all.sort_by_key(|t| text_of(t, "name"));
        self.write(writer.as_ref(), &Key::Tags, &all)?;
        Ok(entry)
    }

    /// Убрать тег из реестра. Записи с этим тегом не меняются: тег остаётся в них и в списке как незарегистрированный.
    pub fn tag_delete(&self, name: &str) -> Result<()> {
        log::debug!("core:store/tags::tag_delete({})", [crate::journal::arg("name", &name)].join(", "));
        let writer = self.writer()?;
        let (name, _) = tag_pair(name, name)?;
        let mut all = self.tag_registry()?;
        all.retain(|t| text_of(t, "name") != name);
        self.write(writer.as_ref(), &Key::Tags, &all)
    }

    /// Теги по умолчанию пространства: получают новые записи этого пространства.
    pub fn space_tags(&self, space: &str) -> Result<Vec<String>> {
        log::trace!("core:store/tags::space_tags({})", [crate::journal::arg("space", &space)].join(", "));
        Ok(self.spaces()?.iter().find(|s| id_of(s) == space).map(|s| norm_tags(s.get("tags").unwrap_or(&Value::Null))).unwrap_or_default())
    }

    /// Переименовывает тег везде, где он записан в данных стола; если новый уже есть — теги сливаются.
    /// Возвращает, сколько объектов изменилось.
    pub fn tag_rename(&self, old: &str, new: &str) -> Result<usize> {
        log::debug!("core:store/tags::tag_rename({})", [crate::journal::arg("old", &old), crate::journal::arg("new", &new)].join(", "));
        let writer = self.writer()?;
        let (old, new) = tag_pair(old, new)?;
        if old == new {
            return Ok(0);
        }
        let mut changes = Vec::new();
        let inline = inline_tag(&old);
        let replacement = format!("#{new}");
        let mut changed = 0;
        for space in self.spaces()? {
            let sid = id_of(&space).to_string();
            let mut tasks = self.tasks(&sid)?;
            let n = swap_tag(&mut tasks, &old, &new);
            if n > 0 {
                changes.push((Key::Tasks(self.space_id(&sid)?), to_text(&tasks)?));
                changed += n;
            }
            let mut zones = self.zones(&sid)?;
            let n = swap_tag(&mut zones, &old, &new);
            if n > 0 {
                changes.push((Key::Zones(self.space_id(&sid)?), to_text(&zones)?));
                changed += n;
            }
            let mut stickers = self.stickers(&sid)?;
            let mut hit = 0;
            for t in stickers.iter_mut() {
                let text = text_of(t, "text");
                if inline.is_match(&text).unwrap_or(false) {
                    set(t, "text", inline.replace_all(&text, fancy_regex::NoExpand(&replacement)).into_owned().into());
                    hit += 1;
                }
            }
            if hit > 0 {
                changes.push((Key::Stickers(self.space_id(&sid)?), to_text(&stickers)?));
                changed += hit;
            }
            for (name, _) in self.repository.notes(&sid)? {
                let key = Key::Note { space: sid.clone(), name };
                let text = self.read_note(&key)?;
                if inline.is_match(&text).unwrap_or(false) {
                    changes.push((key, inline.replace_all(&text, fancy_regex::NoExpand(&replacement)).into_owned()));
                    changed += 1;
                }
            }
        }
        let mut wishes = self.wishes()?;
        let n = swap_tag(&mut wishes, &old, &new);
        if n > 0 {
            changes.push((Key::Wishes, to_text(&wishes)?));
            changed += n;
        }
        let mut debts = self.debts()?;
        let n = swap_tag(&mut debts, &old, &new);
        if n > 0 {
            changes.push((Key::Debts, to_text(&Self::stored_debts(&debts))?));
            changed += n;
        }
        // реестр следует за переименованием: у слияния остаётся запись нового тега, а пустое описание берётся у прежнего
        let mut registry = self.tag_registry()?;
        if let Some(at) = registry.iter().position(|t| text_of(t, "name") == old) {
            let prior = registry.remove(at);
            match registry.iter().position(|t| text_of(t, "name") == new) {
                Some(i) if text_of(&registry[i], "description").is_empty() => set(&mut registry[i], "description", prior["description"].clone()),
                Some(_) => {}
                None => registry.push(json!({"name": new, "description": text_of(&prior, "description")})),
            }
            registry.sort_by_key(|t| text_of(t, "name"));
            changes.push((Key::Tags, to_text(&registry)?));
        }
        // теги по умолчанию у пространств переименовываются так же
        let mut spaces = self.spaces()?;
        if swap_tag_lists(&mut spaces, &old, &new) > 0 {
            changes.push((Key::Spaces, to_text(&spaces)?));
        }
        writer.commit(changes)?;
        Ok(changed)
    }
}

/// Заменить тег в поле `tags` у записей (пространства хранят теги по умолчанию так же, как задачи).
fn swap_tag_lists(items: &mut [Value], old: &str, new: &str) -> usize {
    swap_tag(items, old, new)
}
