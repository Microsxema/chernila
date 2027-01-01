pub(crate) mod commands;
use super::*;

impl Store {
    // --- теги: общий слой для всех разделов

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
        writer.commit(changes)?;
        Ok(changed)
    }
}
