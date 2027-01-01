//! Память стола: небольшое хранилище «ключ — значение», общее для всего приложения.
//!
//! Зачем: чтобы не читать с диска одно и то же при каждом открытии страницы. Сюда кладут то, что
//! дорого собирать и редко меняется (разобранный конфиг sway, прошлый ответ страницы настроек).
//!
//! Правила:
//! * хранится только в оперативной памяти, на диск ничего не пишется; после перезапуска стола пусто;
//! * кладём мало: не больше `MAX_ENTRIES` записей, значение не больше `MAX_VALUE_BYTES`,
//!   всё вместе не больше `MAX_TOTAL_BYTES` (размер считается по JSON-тексту значения);
//! * слишком большое значение не принимается, а при переполнении вытесняется запись,
//!   к которой давно не обращались;
//! * доступно из любого потока; значение отдаётся как `Arc`, без копирования;
//! * ключи, которые знает приложение, перечислены ниже, новые добавляйте туда же.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

/// Не больше столько записей в памяти стола; сверх этого вытесняется самая давно не читавшаяся.
pub const MAX_ENTRIES: usize = 32;
/// Одна запись не больше 256 КБ в JSON; крупнее отклоняется.
pub const MAX_VALUE_BYTES: usize = 256 * 1024;
/// Всё вместе не больше 1 МБ.
pub const MAX_TOTAL_BYTES: usize = 1024 * 1024;

/// Разобранный конфиг sway со списком файлов и их временем изменения («Настройки → Клавиши»).
pub const SWAY_KEYS: &str = "sway-keys";

/// Прошлый ответ страницы настроек: «Значки в панели», «Данные и git».
pub fn page_key(method: &str) -> String {
    log::trace!("desk:state::page_key({})", [chernila_core::journal::arg("method", &method)].join(", "));
    format!("page-{method}")
}

/// Почему запись не принята.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// Значение больше `MAX_VALUE_BYTES`.
    TooBig(usize),
}

/// Запись в памяти: значение, его размер и «время» последнего чтения (для вытеснения).
struct Entry {
    value: Arc<Value>,
    bytes: usize,
    used: u64,
}

/// Хранилище ключ-значение: записи, счётчик обращений и общий размер. Не знает о потоках, замок в `shared`.
#[derive(Default)]
pub struct Store {
    items: HashMap<String, Entry>,
    clock: u64,
    total: usize,
}

impl Store {
    /// Прочитать запись (и отметить, что она свежая).
    pub fn get(&mut self, key: &str) -> Option<Arc<Value>> {
        log::trace!("desk:state::get({})", [chernila_core::journal::arg("key", &key)].join(", "));
        self.clock += 1;
        let now = self.clock;
        self.items.get_mut(key).map(|e| {
            e.used = now;
            e.value.clone()
        })
    }

    /// Положить запись; перезапись не считается дважды; при превышении числа или суммы размера вытесняются давно не читавшиеся.
    pub fn put(&mut self, key: &str, value: Value) -> Result<(), Refused> {
        log::debug!("desk:state::put({})", [chernila_core::journal::arg("key", &key), chernila_core::journal::arg_json("value", &value)].join(", "));
        let bytes = value.to_string().len();
        if bytes > MAX_VALUE_BYTES {
            return Err(Refused::TooBig(bytes));
        }
        self.forget(key);
        self.clock += 1;
        self.items.insert(key.to_string(), Entry { value: Arc::new(value), bytes, used: self.clock });
        self.total += bytes;
        while self.items.len() > MAX_ENTRIES || self.total > MAX_TOTAL_BYTES {
            // вытесняем ту, к которой давно не обращались; только что положенную не трогаем
            let oldest = self.items.iter().filter(|(k, _)| k.as_str() != key).min_by_key(|(_, e)| e.used).map(|(k, _)| k.clone());
            match oldest {
                Some(k) => self.forget(&k),
                None => break,
            }
        }
        Ok(())
    }

    /// Забыть запись.
    pub fn forget(&mut self, key: &str) {
        log::trace!("desk:state::forget({})", [chernila_core::journal::arg("key", &key)].join(", "));
        if let Some(e) = self.items.remove(key) {
            self.total -= e.bytes;
        }
    }

    /// Забыть всё.
    pub fn clear(&mut self) {
        log::debug!("desk:state::clear");
        self.items.clear();
        self.total = 0;
    }

    /// Сколько записей и сколько байт занято.
    pub fn stats(&self) -> (usize, usize) {
        (self.items.len(), self.total)
    }
}

/// Единственное хранилище программы, создаётся при первом обращении.
fn shared() -> &'static Mutex<Store> {
    /// Единственное хранилище программы; создаётся при первом обращении.
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Store::default()))
}

/// Выполнить действие над хранилищем под замком.
fn with<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    // паника в другом потоке не должна ломать память стола: данные тут просто кэш
    let mut guard = shared().lock().unwrap_or_else(|e| e.into_inner());
    f(&mut guard)
}

/// Прочитать запись из общей памяти стола.
pub fn get(key: &str) -> Option<Arc<Value>> {
    log::trace!("desk:state::get({})", [chernila_core::journal::arg("key", &key)].join(", "));
    with(|s| s.get(key))
}

/// Положить запись в общую память стола.
pub fn put(key: &str, value: Value) -> Result<(), Refused> {
    log::debug!("desk:state::put({})", [chernila_core::journal::arg("key", &key), chernila_core::journal::arg_json("value", &value)].join(", "));
    with(|s| s.put(key, value))
}

/// Забыть запись в общей памяти стола.
pub fn forget(key: &str) {
    log::trace!("desk:state::forget({})", [chernila_core::journal::arg("key", &key)].join(", "));
    with(|s| s.forget(key));
}

/// Очистить общую память стола.
pub fn clear() {
    log::debug!("desk:state::clear");
    with(Store::clear);
}

/// (число записей, занято байт) в общей памяти стола.
pub fn stats() -> (usize, usize) {
    with(|s| s.stats())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn put_get_forget() {
        let mut s = Store::default();
        s.put("a", json!({"x": 1})).unwrap();
        assert_eq!(s.get("a").as_deref(), Some(&json!({"x": 1})));
        s.forget("a");
        assert!(s.get("a").is_none());
        assert_eq!(s.stats(), (0, 0));
    }

    #[test]
    fn too_big_value_is_refused_and_nothing_is_stored() {
        let mut s = Store::default();
        let big = Value::String("x".repeat(MAX_VALUE_BYTES));
        assert!(matches!(s.put("big", big), Err(Refused::TooBig(_))));
        assert_eq!(s.stats(), (0, 0));
    }

    #[test]
    fn overwriting_a_key_does_not_double_count() {
        let mut s = Store::default();
        s.put("a", json!("12345")).unwrap();
        let once = s.stats();
        s.put("a", json!("12345")).unwrap();
        assert_eq!(s.stats(), once);
    }

    #[test]
    fn entry_limit_evicts_the_least_recently_used() {
        let mut s = Store::default();
        for i in 0..MAX_ENTRIES {
            s.put(&format!("k{i}"), json!(i)).unwrap();
        }
        s.get("k0"); // k0 теперь свежая, самая старая — k1
        s.put("new", json!(1)).unwrap();
        assert_eq!(s.stats().0, MAX_ENTRIES);
        assert!(s.get("k0").is_some() && s.get("new").is_some());
        assert!(s.get("k1").is_none());
    }

    #[test]
    fn total_size_limit_evicts_old_entries_but_keeps_the_new_one() {
        let mut s = Store::default();
        let chunk = || Value::String("x".repeat(MAX_VALUE_BYTES - 16));
        for i in 0..6 {
            s.put(&format!("k{i}"), chunk()).unwrap();
        }
        assert!(s.stats().1 <= MAX_TOTAL_BYTES);
        assert!(s.get("k5").is_some());
        assert!(s.get("k0").is_none());
    }
}
