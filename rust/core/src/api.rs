//! Всё, что интерфейс может попросить у стола: имя метода и аргументы в JSON -> ответ.
//! Без окон и GTK: так же будет отвечать и сервер MCP.

mod desktop;
use crate::store::{
    board::commands as board, canvas::commands as canvas, debts::commands as debts, entities, notes::commands as notes, tags::commands as tags,
    views::commands as views, wishlist::commands as wishlist, workspace::commands as workspace,
};

use crate::config::{self, ZOOMS};
use crate::store::{Obj, Store, COLORS};
use crate::sync::{commands as git, Sync};
use crate::text::{pystr, truthy};
use crate::{journal, Problem, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Входная точка ядра для данных и git: хранилище и синхронизация. Принимает вызовы по имени метода и аргументам в JSON.
pub struct Api {
    pub store: Store,
    pub sync: Sync,
}

/// Аргументы вызова как объект JSON; не объект — пустой.
pub(crate) fn args_obj(args: &Value) -> Obj {
    log::trace!("core:api::args_obj({})", [crate::journal::arg_json("args", args)].join(", "));
    args.as_object().cloned().unwrap_or_default()
}

/// Обязательное поле аргументов или ошибка «Не хватает поля».
pub(crate) fn need<'a>(args: &'a Obj, key: &str) -> Result<&'a Value> {
    log::trace!("core:api::need({})", [crate::journal::arg("key", &key)].join(", "));
    args.get(key).ok_or_else(|| Problem::new(format!("Не хватает поля «{key}»")))
}

/// Обязательное поле как текст.
pub(crate) fn text(args: &Obj, key: &str) -> Result<String> {
    log::trace!("core:api::text({})", [crate::journal::arg("key", &key)].join(", "));
    Ok(pystr(need(args, key)?))
}

/// Поле как текст или значение по умолчанию.
pub(crate) fn text_or(args: &Obj, key: &str, default: &str) -> String {
    log::trace!("core:api::text_or({})", [crate::journal::arg("key", &key), crate::journal::arg("default", &default)].join(", "));
    args.get(key).map(pystr).unwrap_or_else(|| default.to_string())
}

/// Необязательное поле; null считается «не задано».
pub(crate) fn opt<'a>(args: &'a Obj, key: &str) -> Option<&'a Value> {
    log::trace!("core:api::opt({})", [crate::journal::arg("key", &key)].join(", "));
    args.get(key).filter(|v| !v.is_null())
}

/// Копия аргументов без перечисленных ключей.
pub(crate) fn without(args: &Obj, keys: &[&str]) -> Obj {
    log::trace!("core:api::without({})", [crate::journal::arg("keys", &keys)].join(", "));
    args.iter().filter(|(k, _)| !keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
}

/// Значение как массив; не массив — None.
pub(crate) fn list(value: Option<&Value>) -> Option<Vec<Value>> {
    value.and_then(Value::as_array).cloned()
}

/// Файл в каталоге времени выполнения ($XDG_RUNTIME_DIR, иначе /tmp): chernila-<имя>.
pub(crate) fn runtime(name: &str) -> PathBuf {
    log::trace!("core:api::runtime({})", [crate::journal::arg("name", &name)].join(", "));
    PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()).unwrap_or_else(|| "/tmp".into())).join(format!("chernila-{name}"))
}

impl Api {
    /// Открыть хранилище и синхронизацию для папки данных.
    pub fn new(root: impl AsRef<Path>) -> Result<Api> {
        Ok(Api { store: Store::new(&root)?, sync: Sync::new(&root) })
    }

    pub fn knows(method: &str) -> bool {
        log::trace!("core:api::knows({})", [crate::journal::arg("method", &method)].join(", "));
        store_handler(method).is_some() || git_handler(method).is_some() || desktop_handler(method).is_some()
    }

    /// Совместимый с GTK вход. Разбор аргументов выполняет адаптер конкретной операции.
    pub fn call(&self, method: &str, args: &Value) -> Result<Value> {
        log::trace!("core:api::call({})", [crate::journal::arg("method", &method), crate::journal::arg_json("args", args)].join(", "));
        let empty = Obj::new();
        let args = args.as_object().unwrap_or(&empty);
        if let Some(handler) = store_handler(method) {
            if replayable(method) && args.contains_key("operation_id") {
                return crate::repository::transaction::run(&self.store.repository, method, args, |repository, args| {
                    handler(&Store { root: self.store.root.clone(), repository }, args)
                });
            }
            return handler(&self.store, args);
        }
        if let Some(handler) = git_handler(method) {
            return handler(&self.sync, args);
        }
        if let Some(handler) = desktop_handler(method) {
            return handler(self, args);
        }
        Err(Problem::new("Неизвестная команда"))
    }
}

pub(crate) fn unit(done: Result<()>) -> Result<Value> {
    done.map(|_| Value::Null)
}

// Одно объявление задаёт имена протокола и проверяемые компилятором обработчики.
// Сохраняем публичный массив STORE_CALLS и его прежний порядок.
type Handler<T> = fn(&T, &Obj) -> Result<Value>;
macro_rules! routes {
    ($lookup:ident, $context:ty, $names:ident, $($module:ident::$method:ident),+ $(,)?) => {
        pub const $names: [&str; [$(stringify!($method)),+].len()] = [$(stringify!($method)),+];
        fn $lookup(name:&str)->Option<Handler<$context>> {
            match name {
                $(stringify!($method) => Some($module::$method),)+
                _=>None,
            }
        }
    };
}

routes!(
    store_handler,
    Store,
    STORE_CALLS,
    views::views,
    views::save_view,
    views::delete_view,
    views::query,
    tags::tag_rename,
    tags::tags,
    tags::tag_save,
    tags::tag_delete,
    workspace::space_tags,
    entities::resolve,
    workspace::add_space,
    workspace::rename_space,
    board::add_task,
    board::update_task,
    board::delete_task,
    notes::add_note,
    notes::save_note,
    notes::delete_note,
    notes::note_image,
    wishlist::add_wish,
    wishlist::update_wish,
    wishlist::delete_wish,
    canvas::place,
    canvas::arrange,
    canvas::add_sticker,
    canvas::update_sticker,
    canvas::delete_sticker,
    canvas::add_zone,
    canvas::update_zone,
    canvas::delete_zone,
    workspace::color_space,
    board::set_columns,
    canvas::add_pin,
    canvas::remove_pin,
    debts::debts,
    debts::add_debt,
    debts::pay_debt,
    debts::more_debt,
    debts::edit_debt,
    debts::delete_debt,
);

routes!(
    desktop_handler,
    Api,
    DESKTOP_CALLS,
    desktop::state,
    desktop::calendar,
    desktop::log,
    desktop::log_read,
    desktop::log_clear,
    desktop::settings,
    desktop::set_setting,
);

routes!(git_handler, Sync, SLOW, git::push, git::pull, git::set_remote, git::set_author, git::status);

pub fn call_git(sync: &Sync, method: &str, args: &Value) -> Result<Value> {
    log::trace!("core:api::call_git({})", [crate::journal::arg("method", &method), crate::journal::arg_json("args", args)].join(", "));
    let handler = git_handler(method).ok_or_else(|| Problem::new("Неизвестная команда Git"))?;
    handler(sync, args.as_object().unwrap_or(&Obj::new()))
}

pub fn replayable(method: &str) -> bool {
    log::trace!("core:api::replayable({})", [crate::journal::arg("method", &method)].join(", "));
    [board::REPLAYABLE, canvas::REPLAYABLE, debts::REPLAYABLE, notes::REPLAYABLE, workspace::REPLAYABLE, wishlist::REPLAYABLE]
        .iter()
        .any(|group| group.contains(&method))
        || crate::system::replayable(method)
}
