//! Один захват писателя на весь цикл чтение → изменение → подтверждение.
//! Текстовые документы публикуются группой после записи новых вложений.
use super::{Key, Repository, WriteSession};
use crate::{store::Obj, Problem, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    time::SystemTime,
};

#[derive(Serialize, Deserialize)]
struct Receipt {
    method: String,
    args: Obj,
    result: Value,
}

pub(crate) fn run(repo: &Arc<dyn Repository>, method: &str, args: &Obj, perform: impl FnOnce(Arc<dyn Repository>, &Obj) -> Result<Value>) -> Result<Value> {
    log::debug!("core:repository/transaction::run({})", [crate::journal::arg("method", &method)].join(", "));
    let mut args = args.clone();
    let key = if crate::api::replayable(method) {
        args.remove("operation_id")
            .map(|v| v.as_str().and_then(|s| uuid::Uuid::parse_str(s).ok()).map(Key::Operation).ok_or_else(|| Problem::new("Для операции нужен UUID")))
            .transpose()?
    } else {
        None
    };
    let writer = super::writer(repo.as_ref())?;
    let started = std::time::Instant::now();
    if let Some(key) = &key {
        if let Some(bytes) = repo.get(key)? {
            let receipt: Receipt = serde_json::from_slice(&bytes)?;
            if receipt.method != method || receipt.args != args {
                log::warn!("operation {method}: id already used for different data, rejected");
                return Err(Problem::new("Идентификатор операции уже использован для других данных"));
            }
            log::info!("operation {method}: replay, returning the stored receipt without writing");
            return Ok(receipt.result);
        }
    }
    let batch = Arc::new(Batch { base: repo.clone(), changes: Mutex::default(), images: Mutex::default() });
    let result = perform(batch.clone(), &args)?;
    let mut changes = std::mem::take(&mut *batch.changes.lock().unwrap());
    if let Some(key) = key {
        changes.push((key, serde_json::to_string(&Receipt { method: method.into(), args, result: result.clone() })?));
    }
    // Сначала неизменяемые вложения. Даже при сбое запись не укажет на отсутствующий файл.
    for (key, bytes) in batch.images.lock().unwrap().iter() {
        if repo.get(key)?.is_some() {
            return Err(Problem::new("Имя вложения уже занято"));
        }
        writer.put(key, bytes)?;
    }
    let (documents, images) = (changes.len(), batch.images.lock().unwrap().len());
    writer.commit(changes)?;
    log::debug!("operation {method}: committed, documents {documents}, attachments {images}, {} ms", started.elapsed().as_millis());
    Ok(result)
}

struct Batch {
    base: Arc<dyn Repository>,
    images: Mutex<Vec<(Key, Vec<u8>)>>,
    changes: Mutex<Vec<(Key, String)>>,
}
impl Repository for Batch {
    fn get(&self, key: &Key) -> Result<Option<Vec<u8>>> {
        if let Some((_, s)) = self.changes.lock().unwrap().iter().find(|(k, _)| k == key) {
            return Ok(Some(s.as_bytes().to_vec()));
        }
        self.base.get(key)
    }
    fn notes(&self, space: &str) -> Result<Vec<(String, SystemTime)>> {
        log::trace!("core:repository/transaction::notes({})", [crate::journal::arg("space", &space)].join(", "));
        self.base.notes(space)
    }
    fn writer(&self) -> Result<Box<dyn WriteSession + '_>> {
        Ok(Box::new(Staged(self)))
    }
}
struct Staged<'a>(&'a Batch);
impl WriteSession for Staged<'_> {
    fn put(&self, key: &Key, bytes: &[u8]) -> Result<()> {
        if matches!(key, Key::Image { .. }) {
            self.0.images.lock().unwrap().push((key.clone(), bytes.to_vec()));
            return Ok(());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| Problem::new("Ожидался текстовый документ"))?;
        self.commit(vec![(key.clone(), text.into())])
    }
    fn delete(&self, _: &Key) -> Result<()> {
        Err(Problem::new("Удаление файла внутри группы записей не поддерживается"))
    }
    fn commit(&self, changes: Vec<(Key, String)>) -> Result<()> {
        let mut entries = self.0.changes.lock().unwrap();
        for (key, text) in changes {
            if let Some((_, old)) = entries.iter_mut().find(|(k, _)| *k == key) {
                *old = text
            } else {
                entries.push((key, text))
            }
        }
        Ok(())
    }
}
