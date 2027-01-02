//! Форматы разделов системы. Пути, блокировки и журнал принадлежат адаптеру Repository.
use super::*;
use crate::repository::Key;

impl System {
    fn records<T>(&self, key: Key, decode: impl Fn(&Value) -> Option<Option<T>>) -> Result<Vec<T>> {
        let Some(bytes) = self.repository.get(&key)? else { return Ok(vec![]) };
        let rows: Vec<Value> = serde_json::from_slice(&bytes)?;
        rows.iter().map(|v| decode(v).flatten().ok_or_else(|| Problem::new(format!("Повреждена запись в {}", self.repository.describe(&key))))).collect()
    }
    /// `plain` приводит запись к виду для сравнения (например, раскрывает «~/»), `stored` — к виду для файла.
    fn save_records<T: serde::Serialize>(
        &self,
        key: Key,
        items: &[T],
        identity: &[&str],
        optional: &[&str],
        plain: &dyn Fn(&mut Value),
        stored: &dyn Fn(&mut Value),
    ) -> Result<()> {
        log::debug!(
            "core:system/documents::save_records({})",
            [crate::journal::arg("identity", &identity), crate::journal::arg("optional", &optional)].join(", ")
        );
        let old: Vec<Value> = self.repository.get(&key)?.map(|b| serde_json::from_slice(&b)).transpose()?.unwrap_or_default();
        let mut rows = items.iter().map(serde_json::to_value).collect::<std::result::Result<Vec<_>, _>>()?;
        let compared: Vec<Value> = old
            .iter()
            .cloned()
            .map(|mut r| {
                plain(&mut r);
                r
            })
            .collect();
        for row in &mut rows {
            // Постоянный номер важнее остальных признаков: путь и название можно менять.
            let by_id = row.get("id").filter(|id| !id.is_null()).and_then(|id| compared.iter().position(|r| r.get("id") == Some(id)));
            let found = by_id.or_else(|| compared.iter().position(|r| identity.iter().all(|k| r[*k] == row[*k])));
            if let Some(original) = found.map(|i| &old[i]) {
                for (k, v) in original.as_object().ok_or_else(|| Problem::new("Повреждена запись"))? {
                    if !optional.contains(&k.as_str()) && row.get(k).is_none() {
                        row[k] = v.clone()
                    }
                }
            }
        }
        rows.iter_mut().for_each(stored);
        self.repository.writer()?.put(&key, crate::store::to_text(&rows)?.as_bytes())
    }
    pub(super) fn load_projects(&self) -> Result<Vec<projects::Project>> {
        log::debug!("core:system/documents::load_projects");
        let home = self.home.to_string_lossy().into_owned();
        let mut items = self.records(Key::Projects, projects::decode)?;
        for item in &mut items {
            item.path = crate::storage::migrate::expand_home(&item.path, &home);
        }
        Ok(items)
    }
    pub(super) fn load_servers(&self) -> Result<Vec<servers::Server>> {
        log::debug!("core:system/documents::load_servers");
        self.records(Key::Servers, servers::decode)
    }
    pub(super) fn load_tunnels(&self) -> Result<Vec<tunnels::Tunnel>> {
        log::debug!("core:system/documents::load_tunnels");
        self.records(Key::Tunnels, tunnels::decode)
    }
    pub(super) fn save_projects(&self, items: &[projects::Project]) -> Result<()> {
        log::debug!("core:system/documents::save_projects");
        let home = self.home.to_string_lossy().into_owned();
        let mut items: Vec<projects::Project> = items.to_vec();
        for item in &mut items {
            item.id.get_or_insert_with(crate::store::new_id);
        }
        let expand = |row: &mut Value| {
            if let Some(full) = row.get("path").and_then(Value::as_str).map(|p| crate::storage::migrate::expand_home(p, &home)) {
                row["path"] = full.into();
            }
        };
        let collapse = |row: &mut Value| {
            if let Some(short) = row.get("path").and_then(Value::as_str).and_then(|p| crate::storage::migrate::collapse_home(p, &home)) {
                row["path"] = short.into();
            }
        };
        self.save_records(Key::Projects, &items, &["path"], &["space", "launchers"], &expand, &collapse)
    }
    pub(super) fn save_servers(&self, items: &[servers::Server]) -> Result<()> {
        log::debug!("core:system/documents::save_servers");
        self.save_records(Key::Servers, items, &["workspace", "server"], &["workspace", "hidden"], &|_| {}, &|_| {})
    }
    pub(super) fn save_tunnels(&self, items: &[tunnels::Tunnel]) -> Result<()> {
        log::debug!("core:system/documents::save_tunnels");
        self.save_records(Key::Tunnels, items, &["workspace", "id"], &["workspace"], &|_| {}, &|_| {})
    }
    pub(super) fn load_work(&self) -> Result<work::Work> {
        log::debug!("core:system/documents::load_work");
        let Some(bytes) = self.repository.get(&Key::Work)? else { return Ok(work::Work::default()) };
        let data = serde_json::from_slice::<Obj>(&bytes)?;
        let mut work: work::Work = serde_json::from_value(Value::Object(data))?;
        // файлы счетов лежат в данных как «~/…», в памяти это полные пути
        let home = self.home.to_string_lossy().into_owned();
        for bill in &mut work.invoices {
            if let Some(full) = bill.get("file").and_then(Value::as_str).map(|p| crate::storage::migrate::expand_home(p, &home)) {
                bill["file"] = full.into();
            }
        }
        Ok(work)
    }
    pub(super) fn save_work(&self, data: &work::Work) -> Result<()> {
        log::debug!("core:system/documents::save_work");
        let mut doc: Obj = self.repository.get(&Key::Work)?.map(|b| serde_json::from_slice(&b)).transpose()?.unwrap_or_default();
        let mut data = data.clone();
        let home = self.home.to_string_lossy().into_owned();
        for bill in &mut data.invoices {
            if let Some(short) = bill.get("file").and_then(Value::as_str).and_then(|p| crate::storage::migrate::collapse_home(p, &home)) {
                bill["file"] = short.into();
            }
        }
        doc.extend(to_obj(&data));
        self.repository.writer()?.put(&Key::Work, crate::store::to_text(&doc)?.as_bytes())
    }
}
