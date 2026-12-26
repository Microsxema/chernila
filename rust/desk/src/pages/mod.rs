//! Страницы стола.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Widget;

use crate::app::{label, App};

mod common;
mod debts;
mod disk;
mod health;
mod notes;
pub(crate) mod overview;
mod projects;
mod search;
mod servers;
mod settings;
pub(crate) mod system;
mod tasks;
pub(crate) mod wish;
mod work;

/// Вставить картинку из буфера в вишлист.
pub fn paste_wish(app: &Rc<App>) {
    wish::paste(app);
}

/// Добавить запись в вишлист (при необходимости с картинкой).
pub fn add_wish(app: &Rc<App>, image: Option<String>) {
    wish::add_wish(app, image);
}

/// Вставить картинку в открытую заметку.
pub fn insert_image_data(app: &Rc<App>, image: String) {
    notes::insert_data_open(app, image);
}

/// Вставка картинки из буфера в открытую заметку.
pub fn insert_image(app: &Rc<App>) {
    notes::insert_image(app, None);
}

/// Построить страницу по её имени.
pub fn build(app: &Rc<App>) -> Widget {
    match app.page_name().as_str() {
        "overview" => overview::page(app),
        "tasks" => tasks::page(app),
        "notes" => notes::page(app),
        "wish" => wish::page(app),
        "debts" => debts::page(app),
        "projects" => projects::page(app),
        "servers" => servers::page(app),
        "work" => work::page(app),
        "system" => system::page(app),
        "search" => search::page(app),
        "settings" => settings::page(app),
        other => {
            let l = label(&format!("Раздел «{other}» ещё не перенесён на GTK4."));
            l.add_css_class("muted");
            l.upcast()
        }
    }
}
