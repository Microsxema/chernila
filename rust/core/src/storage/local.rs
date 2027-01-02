//! Отображение ключей на существующую структуру Git-репозитория.
use super::{replace, Writer};
use crate::repository::{Key, Repository, WriteSession};
use crate::{Problem, Result};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(crate) struct LocalRepository(PathBuf);

fn segment(name: &str) -> Result<&str> {
    log::trace!("core:storage/local::segment({})", [crate::journal::arg("name", &name)].join(", "));
    if matches!(name, "" | "." | ".." | ".git") || name.contains('/') {
        return Err(Problem::new("Недопустимое имя документа"));
    }
    Ok(name)
}

fn folder(root: &Path, space: &str) -> Result<PathBuf> {
    log::trace!("core:storage/local::folder({})", [crate::journal::arg("root", &root), crate::journal::arg("space", &space)].join(", "));
    Ok(root.join("spaces").join(segment(space)?))
}

fn path(root: &Path, key: &Key) -> Result<PathBuf> {
    log::trace!("core:storage/local::path({})", [crate::journal::arg("root", &root)].join(", "));
    use Key::*;
    Ok(match key {
        Schema => root.join("schema.json"),
        Projects => root.join("projects.json"),
        Servers => root.join("servers.json"),
        Tunnels => root.join("tunnels.json"),
        Work => root.join("work.json"),
        Invoice(name) => root.join("invoices").join(segment(name)?),
        Operation(id) => root.join(format!(".op-{id}.tmp")),
        Spaces => root.join("spaces.json"),
        Views => root.join("views.json"),
        Tags => root.join("tags.json"),
        Wishes => root.join("wishlist/items.json"),
        Debts => root.join("debts.json"),
        Tasks(s) => folder(root, s)?.join("tasks.json"),
        Columns(s) => folder(root, s)?.join("columns.json"),
        Pins(s) => folder(root, s)?.join("pins.json"),
        Canvas(s) => folder(root, s)?.join("canvas.json"),
        Stickers(s) => folder(root, s)?.join("stickers.json"),
        Zones(s) => folder(root, s)?.join("zones.json"),
        Note { space, name } => folder(root, space)?.join("notes").join(format!("{}.md", segment(name)?)),
        Image { space: Some(s), name } => folder(root, s)?.join("notes/img").join(segment(name)?),
        Image { space: None, name } => root.join("wishlist/img").join(segment(name)?),
    })
}

impl LocalRepository {
    pub(crate) fn at(root: &Path) -> Self {
        log::trace!("core:storage/local::at({})", [crate::journal::arg("root", &root)].join(", "));
        Self(root.to_owned())
    }
    pub(crate) fn open(root: &Path) -> Result<Self> {
        log::debug!("core:storage/local::open({})", [crate::journal::arg("root", &root)].join(", "));
        fs::create_dir_all(root)?;
        let lock = Writer::acquire(root)?;
        super::migrate::run(&lock)?;
        super::prune_receipts(root, std::time::SystemTime::now(), super::RECEIPT_TTL, super::RECEIPT_MAX);
        crate::repository::check_version(&Self::at(root))?;
        let ignore = root.join(".gitignore");
        if !ignore.try_exists()? {
            replace(&ignore, crate::store::IGNORE.as_bytes(), false)?;
        }
        Ok(Self(root.to_owned()))
    }
}

impl Repository for LocalRepository {
    fn describe(&self, key: &Key) -> String {
        path(Path::new(""), key).unwrap_or_default().display().to_string()
    }
    fn get(&self, key: &Key) -> Result<Option<Vec<u8>>> {
        match fs::read(path(&self.0, key)?) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    fn notes(&self, space: &str) -> Result<Vec<(String, SystemTime)>> {
        log::trace!("core:storage/local::notes({})", [crate::journal::arg("space", &space)].join(", "));
        let entries = match fs::read_dir(folder(&self.0, space)?.join("notes")) {
            Ok(items) => items,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
            Err(e) => return Err(e.into()),
        };
        let mut notes = Vec::new();
        for entry in entries {
            let item = entry?;
            let file = item.path();
            if file.extension().is_some_and(|x| x == "md") && item.file_type()?.is_file() {
                let name = file.file_stem().and_then(|x| x.to_str()).ok_or_else(|| Problem::new("Недопустимое имя заметки"))?;
                notes.push((name.to_owned(), item.metadata()?.modified()?));
            }
        }
        Ok(notes)
    }
    fn writer(&self) -> Result<Box<dyn WriteSession + '_>> {
        Ok(Box::new(Writer::acquire(&self.0)?))
    }
}

impl WriteSession for Writer<'_> {
    fn put(&self, key: &Key, bytes: &[u8]) -> Result<()> {
        replace(&path(self.root, key)?, bytes, matches!(key, Key::Servers | Key::Tunnels | Key::Work | Key::Invoice(_) | Key::Operation(_)))
    }
    fn delete(&self, key: &Key) -> Result<()> {
        match fs::remove_file(path(self.root, key)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
    fn commit(&self, changes: Vec<(Key, String)>) -> Result<()> {
        let files = changes.into_iter().map(|(key, text)| Ok((path(self.root, &key)?, text))).collect::<Result<_>>()?;
        self.commit(files)
    }
}
