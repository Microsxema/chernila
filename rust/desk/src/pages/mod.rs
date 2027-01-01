//! Страницы стола.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Widget;

use crate::app::{label, App};

mod calendar;
mod views;
pub(crate) use calendar::{add_on_day as add_record_on_day, money_line, open_task as open_task_page};
pub(crate) use tasks::{kind_name, patch_board, BoardView, KINDS};
mod common;
mod connection_forms;
mod debts;
mod disk;
mod health;
mod launchers;
mod notes;
pub(crate) mod overview;
mod projects;
mod records;
mod search;
mod servers;
mod settings;
mod settings_ui;
pub(crate) mod system;
mod tasks;
pub(crate) mod wish;
mod work;
#[cfg(test)]
mod workflow_tests;

/// Вставить картинку из буфера в вишлист.
pub fn paste_wish(app: &Rc<App>) {
    wish::paste(app);
}

/// Добавить колонку на доску задач.
pub fn add_column(app: &Rc<App>, name: &str, entry: &gtk4::Entry) {
    tasks::add_column(app, name, entry)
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

pub fn open_connections_for_alert(app: &Rc<App>, path: String) {
    if path.is_empty() {
        app.show("servers");
        return;
    }
    app.call_bg("projects", serde_json::json!({}), move |app, result| match result {
        Ok(data) => {
            // запись принадлежит пространству; старая — папке проекта, тогда берём пространство проекта
            let owner = data["items"].as_array().into_iter().flatten().find(|p| p["path"] == path);
            let space = owner.map_or_else(|| path.clone(), |p| crate::app::text_of(p, "space"));
            if !space.is_empty() && app.space() != space {
                app.load(Some(&space));
            }
            app.show("servers");
        }
        Err(message) => app.fail(&message),
    });
}

/// Построить страницу по её имени.
pub fn build(app: &Rc<App>) -> Widget {
    match app.page_name().as_str() {
        "overview" => overview::page(app),
        "tasks" => tasks::page(app),
        "notes" => notes::page(app),
        "wish" => wish::page(app),
        "today" => calendar::today(app),
        "calendar" => calendar::page(app),
        "views" => views::page(app),
        "debts" => debts::page(app),
        "projects" => projects::page(app),
        "servers" => servers::page(app),
        "work" => work::page(app),
        "system" => system::page(app),
        "search" => search::page(app),
        "settings" => settings::page(app),
        "tags" => settings::tags_page(app),
        other => {
            let l = label(&format!("Раздел «{other}» ещё не перенесён на GTK4."));
            l.add_css_class("muted");
            l.upcast()
        }
    }
}
