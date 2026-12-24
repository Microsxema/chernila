//! Страницы стола.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Widget;

use crate::app::{label, App};

mod common;
mod debts;
mod notes;
mod overview;
mod projects;
mod search;
mod settings;
mod servers;
pub(crate) mod system;
mod work;
mod tasks;
pub(crate) mod wish;

pub fn paste_wish(app: &Rc<App>) {
    wish::paste(app);
}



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
