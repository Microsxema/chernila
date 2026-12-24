//! Страницы стола.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::Widget;

use crate::app::{label, App};

mod tasks;

pub fn build(app: &Rc<App>) -> Widget {
    match app.page_name().as_str() {
        "overview" | "tasks" => tasks::page(app),
        other => {
            let l = label(&format!("Раздел «{other}» ещё не перенесён на GTK4."));
            l.add_css_class("muted");
            l.upcast()
        }
    }
}
