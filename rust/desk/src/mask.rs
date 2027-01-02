//! Режим стримера: названия остаются на своих местах, но скрыты размытием, как содержимое карточек.
//!
//! Текст, данные, идентификаторы и черновики не меняются. Размытие даёт правило `window.desk.stream .blurable`:
//! названиям пространств и проектов достаточно класса, а включение и выключение режима меняет только класс окна.
//! Подсказки с содержимым (названия, пути, команды, суммы) на время показа не ставятся: размытый текст нельзя раскрывать при наведении.

use gtk4::prelude::*;
use gtk4::Widget;
use serde_json::Value;

/// Пометить виджет как скрываемый в режиме стримера. Вне режима класс ничего не меняет.
pub fn veil(widget: &impl IsA<Widget>) {
    widget.add_css_class("blurable");
}

/// Снять пометку, когда виджет показывает не название (например, заголовок страницы «Настройки»).
pub fn unveil(widget: &impl IsA<Widget>) {
    widget.remove_css_class("blurable");
}

/// Список выбора с названиями нельзя раскрыть: всплывающий список рисуется отдельным окном и не размывается.
/// Выбранное значение остаётся размытым и не меняется, пока режим включён.
pub fn lock_list(list: &gtk4::DropDown) {
    veil(list);
    list.set_sensitive(!is_on());
}

/// Включён ли режим стримера (по настройке).
pub fn is_on() -> bool {
    STREAM.with(|c| c.get())
}

thread_local! {
    static STREAM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Запомнить состояние режима. Страницы перерисовывает вызывающий: подсказки ставятся при построении.
pub fn set_on(on: bool) {
    log::debug!("desk:mask::set_on({})", [chernila_core::journal::arg("on", &on)].join(", "));
    STREAM.with(|c| c.set(on));
}

/// Подсказка для виджета; в режиме стримера её нет.
pub fn tip(widget: &impl IsA<Widget>, text: &str) {
    widget.set_tooltip_text((!is_on()).then_some(text));
}

/// Текст для системного уведомления: в режиме стримера без названий и содержимого, иначе как есть.
pub fn notice(title: &str, body: &str) -> (String, String) {
    if chernila_core::config::settings().get("stream") == Some(&Value::Bool(true)) {
        ("Напоминание".to_string(), String::new())
    } else {
        (title.to_string(), body.to_string())
    }
}
