//! Обзор: холст с карточками, стикерами, зонами и закреплёнными панелями.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gio, glib, Align, Box as GBox, Entry, Fixed, GestureDrag, Overlay, PolicyType, ScrolledWindow, TextView, Widget};
use serde_json::{json, Value};

use self::geometry::{edge_resize, flow, free_spot, keep_inside, near, slide, B, GAP};

/// Высота шапки зоны: карточки внутри ложатся ниже неё, а не на ручку и название.
const ZONE_HEAD: i32 = 38;
use super::{common, notes, tasks, wish};
use crate::app::{button, column, dispatch, label, row, text_of, App};

mod canvas;
mod card;
mod geometry;
mod model;
mod picker;
mod pins;
mod settle;
mod zone;

use canvas::*;
pub use canvas::{drop_tools, page};
use card::*;
use model::*;
use picker::*;
use settle::*;
use zone::*;
