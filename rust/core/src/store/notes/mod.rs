pub(crate) mod commands;
use super::*;

impl Store {
    // --- заметки: md-файлы, картинки рядом в img/

    fn note_key(&self, space: &str, name: &str) -> Result<Key> {
        log::trace!("core:store/notes::note_key({})", [crate::journal::arg("space", &space), crate::journal::arg("name", &name)].join(", "));
        if !is_one_word(name) {
            return Err(Problem::new("Недопустимое имя заметки"));
        }
        Ok(Key::Note { space: self.space_id(space)?, name: name.into() })
    }

    pub(super) fn read_note(&self, key: &Key) -> Result<String> {
        let bytes = self.repository.get(key)?.ok_or_else(|| Problem::new("Заметка удалена"))?;
        Ok(String::from_utf8_lossy(&bytes).replace("\r\n", "\n").replace('\r', "\n"))
    }

    pub fn notes(&self, space: &str) -> Result<Vec<Value>> {
        log::trace!("core:store/notes::notes({})", [crate::journal::arg("space", &space)].join(", "));
        let mut files = self.repository.notes(&self.space_id(space)?)?;
        files.sort_by_key(|a| std::cmp::Reverse(a.1));
        let mut found = Vec::new();
        for (stem, modified) in files {
            let text = self.read_note(&Key::Note { space: space.into(), name: stem.clone() })?;
            let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
            let heading = first.trim_start_matches(['#', ' ']).trim();
            let seconds = modified.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            found.push(json!({"name": stem, "title": if heading.is_empty() { stem.as_str() } else { heading },
                              "text": text, "changed": seconds}));
        }
        Ok(found)
    }

    /// Создать заметку (название по умолчанию «Без названия»); возвращает её имя.
    pub fn add_note(&self, space: &str, title: &str, body: &str) -> Result<String> {
        log::debug!(
            "core:store/notes::add_note({})",
            [crate::journal::arg("space", &space), crate::journal::arg("title", &title), crate::journal::arg("body", &body)].join(", ")
        );
        let writer = self.writer()?;
        let title = match squash(title) {
            t if t.is_empty() => "Без названия".to_string(),
            t => t,
        };
        let base = slug(&title).unwrap_or_else(new_id);
        let (mut name, mut n) = (base.clone(), 1);
        while self.repository.get(&self.note_key(space, &name)?)?.is_some() {
            n += 1;
            name = format!("{base}-{n}");
        }
        writer.put(&self.note_key(space, &name)?, format!("# {title}\n\n{body}").as_bytes())?;
        Ok(name)
    }

    /// Сохранить текст заметки; если файл уже удалён — ошибка, чтобы не воскресить её.
    pub fn save_note(&self, space: &str, name: &str, text: &str) -> Result<()> {
        log::debug!(
            "core:store/notes::save_note({})",
            [crate::journal::arg("space", &space), crate::journal::arg("name", &name), crate::journal::arg("text", &text)].join(", ")
        );
        self.save_note_checked(space, name, text, None)
    }
    pub fn save_note_checked(&self, space: &str, name: &str, text: &str, expected: Option<&str>) -> Result<()> {
        log::debug!(
            "core:store/notes::save_note_checked({})",
            [
                crate::journal::arg("space", &space),
                crate::journal::arg("name", &name),
                crate::journal::arg("text", &text),
                crate::journal::arg("expected", &expected)
            ]
            .join(", ")
        );
        let writer = self.writer()?;
        let path = self.note_key(space, name)?;
        let current = self.read_note(&path)?;
        if expected.is_some_and(|s| s != current && text != current) {
            return Err(Problem::new("Заметка изменена. Черновик можно открыть отдельно"));
        }
        writer.put(&path, text.as_bytes())
    }

    /// Удалить заметку; отсутствие файла не ошибка.
    pub fn delete_note(&self, space: &str, name: &str) -> Result<()> {
        log::debug!("core:store/notes::delete_note({})", [crate::journal::arg("space", &space), crate::journal::arg("name", &name)].join(", "));
        let writer = self.writer()?;
        writer.delete(&self.note_key(space, name)?)
    }

    // --- картинки

    /// Сохранить картинку в папку: формат по первым байтам (png, jpg, gif, webp), предел MAX_IMAGE; возвращает имя файла.
    pub(super) fn save_image(&self, writer: &dyn WriteSession, space: Option<String>, data: &[u8]) -> Result<String> {
        log::debug!("core:store/notes::save_image({})", [crate::journal::arg("space", &space)].join(", "));
        if data.len() > MAX_IMAGE {
            return Err(Problem::new("Картинка больше 20 МБ"));
        }
        let ext = [(&b"\x89PNG"[..], "png"), (&b"\xff\xd8\xff"[..], "jpg"), (&b"GIF8"[..], "gif"), (&b"RIFF"[..], "webp")]
            .iter()
            .find(|(magic, _)| data.starts_with(magic))
            .map(|(_, e)| *e)
            .ok_or_else(|| Problem::new("Это не картинка (нужны png, jpg, gif или webp)"))?;

        let name = format!("{}-{}.{ext}", Local::now().format("%Y%m%d"), new_id());
        writer.put(&Key::Image { space, name: name.clone() }, data)?;
        Ok(name)
    }

    /// data — base64; возвращает путь, который пишется в md.
    pub fn note_image(&self, space: &str, data: &str) -> Result<String> {
        log::trace!("core:store/notes::note_image({})", [crate::journal::arg("space", &space), crate::journal::arg("data", &data)].join(", "));
        let writer = self.writer()?;
        let name = self.save_image(writer.as_ref(), Some(self.space_id(space)?), &decode_image(data)?)?;
        Ok(format!("img/{name}"))
    }

    /// Картинка из папки данных по пути из интерфейса; наружу выйти нельзя.
    pub fn file(&self, relative: &str) -> Result<PathBuf> {
        log::trace!("core:store/notes::file({})", [crate::journal::arg("relative", &relative)].join(", "));
        Self::local_file(&self.root, relative)
    }

    pub fn local_file(root: &Path, relative: &str) -> Result<PathBuf> {
        log::trace!("core:store/notes::local_file({})", [crate::journal::arg("root", &root), crate::journal::arg("relative", &relative)].join(", "));
        let missing = || Problem::new("Файл не найден");
        let path = root.join(relative).canonicalize().map_err(|_| missing())?;
        let root = resolve_dir(root);
        let inside = path.ancestors().skip(1).any(|a| a == root);
        if !inside || !path.is_file() || path.components().any(|c| c.as_os_str() == ".git") {
            return Err(missing());
        }
        Ok(path)
    }
}
