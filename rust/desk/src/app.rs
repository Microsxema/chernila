//! Состояние стола, вызовы ядра, окна поверх страницы, подсказки.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chernila_backend::Client;
use chernila_core::config;
use gtk4::prelude::*;
use gtk4::{glib, Align, ApplicationWindow, Box as GBox, Button, Entry, Label, Orientation, Overlay, Widget};
use serde_json::{json, Value};

use crate::{pages, shell};

/// Вкладки главной панели: ключ страницы и подпись.
pub const TABS: [(&str, &str); 7] = [
    ("overview", "Обзор"),
    ("tasks", "Задачи"),
    ("notes", "Заметки"),
    ("projects", "Проекты"),
    ("servers", "Сервера"),
    ("work", "Часы и счета"),
    ("debts", "Долги"),
];

/// Состояние окна стола: ядро, текущие данные пространства, текущая страница, ссылки на части окна и мелкие флаги. Один экземпляр на программу, общий через `Rc`.
pub struct App {
    pub backend: Arc<Client>,
    /// Ключи тревог, о которых уже сказали системным уведомлением (чтобы не повторять).
    pub notified: Arc<Mutex<HashSet<String>>>,
    /// Последний ответ метода `state`: пространства, задачи, заметки и остальное для отрисовки.
    pub data: RefCell<Value>,
    pub page: RefCell<String>,
    /// Страница, с которой открыли поиск: сюда ведёт «назад».
    pub back: RefCell<String>,
    pub window: ApplicationWindow,
    pub overlay: Overlay,
    pub title: Label,
    pub tabs: GBox,
    pub spaces: GBox,
    /// Полоса срочного в левой панели.
    pub urgent: GBox,
    pub content: GBox,
    /// Строка быстрого ввода над страницей; страницы добавляют в неё свои кнопки.
    pub quick_row: GBox,
    /// Поле быстрого ввода.
    pub quick: Entry,
    /// Кнопка «commit & push» с числом ожидающих изменений.
    pub push: Button,
    pub time: Label,
    pub date: Label,
    /// Список «общее» внизу левой панели.
    pub common: GBox,
    /// Группа «Рабочий стол» в боковой панели: сегодня, календарь, теги.
    pub desk_menu: GBox,
    pub toast_label: Label,
    pub modal_widget: RefCell<Option<Widget>>,
    /// Номер последней подсказки: старая подсказка не скрывает новую.
    pub toast_id: Rc<Cell<u32>>,
    /// Номер последнего запроса состояния и последнего применённого ответа: старый ответ не затирает новый.
    pub load_asked: Cell<u64>,
    pub load_applied: Cell<u64>,
    /// Текущие тревоги (сигналы ядра).
    pub alerts: RefCell<Vec<Value>>,
    /// Отложенные тревоги: ключ и момент (мс), до которого они скрыты.
    pub snoozed: RefCell<HashMap<String, i64>>,
    /// Поднят ли стол над окнами.
    pub raised: Cell<bool>,
    /// Когда стол подняли в последний раз (чтобы не опускать его от собственного события фокуса).
    pub raised_at: Cell<Instant>,
    /// Работает ли стол слоем layer-shell; без него это обычное окно (режим разработки и тестов).
    pub layer: bool,
    /// Включена ли правка колонок задач.
    pub editing_columns: Cell<bool>,
    /// Имя открытой заметки.
    pub note_name: RefCell<Option<String>>,
    /// Заметка открыта на правку, а не на чтение.
    pub editing: Cell<bool>,
    /// Выбранный фильтр вишлиста («all» — все).
    pub wish_filter: RefCell<String>,
    /// Заметка с несохранёнными правками (пространство, имя, текст).
    pub pending_note: RefCell<Option<Value>>,
    /// Таймер отложенного сохранения заметки (500 мс после последней правки).
    pub save_timer: RefCell<Option<glib::SourceId>>,
    /// Набранное в полях переживает перерисовку страницы.
    /// Страница и пространство, нарисованные в последний раз: при той же странице прокрутка сохраняется.
    pub drawn: RefCell<(String, String)>,
    /// Нарисованная доска задач: колонки обновляются по отдельности.
    pub board_view: RefCell<crate::pages::BoardView>,
    pub drafts: RefCell<HashMap<String, String>>,
    /// Последнее прочитанное страницами, чтобы они не мигали.
    pub cache: RefCell<HashMap<String, Value>>,
    /// Прочие мелкие состояния страниц (какая панель открыта и т. п.).
    pub flags: RefCell<HashMap<String, String>>,
    /// Карточки-панели на холсте, которые обновляются сами.
    pub pin_roots: RefCell<Vec<(glib::WeakRef<GBox>, Value)>>,
}

/// Поле JSON как текст: строка как есть, null — пустая строка, остальное в записи JSON.
pub fn text_of(v: &Value, key: &str) -> String {
    log::trace!("desk:app::text_of({})", [chernila_core::journal::arg_json("v", v), chernila_core::journal::arg("key", &key)].join(", "));
    match &v[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Подпись с переносом по словам, прижатая влево.
pub fn label(text: &str) -> Label {
    log::trace!("desk:app::label({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let l = Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    l
}

/// Плоская кнопка с текстом, прижатым влево.
pub fn button(text: &str) -> Button {
    log::trace!("desk:app::button({})", [chernila_core::journal::arg("text", &text)].join(", "));
    let b = Button::with_label(text);
    b.add_css_class("flat");
    if let Some(l) = b.child().and_then(|c| c.downcast::<Label>().ok()) {
        l.set_xalign(0.0);
    }
    b
}

/// Горизонтальный ящик с заданным промежутком.
pub fn row(spacing: i32) -> GBox {
    log::trace!("desk:app::row({})", [chernila_core::journal::arg("spacing", &spacing)].join(", "));
    GBox::new(Orientation::Horizontal, spacing)
}

/// Все области прокрутки внутри виджета в порядке обхода.
fn scrollers(w: &Widget, out: &mut Vec<gtk4::ScrolledWindow>) {
    if let Ok(s) = w.clone().downcast::<gtk4::ScrolledWindow>() {
        out.push(s);
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        scrollers(&c, out);
        child = c.next_sibling();
    }
}

/// Положения прокрутки всех областей виджета.
pub fn scroll_state(w: &Widget) -> Vec<f64> {
    let mut all = Vec::new();
    scrollers(w, &mut all);
    all.iter().map(|s| s.vadjustment().value()).collect()
}

/// Вернуть положения после перестройки. У новой области высоты ещё нет, а сразу после неё страницу
/// перестраивает фоновое чтение, поэтому позиция выставляется на каждом кадре в течение короткого окна.
pub fn restore_scroll(w: &Widget, at: &[f64]) {
    log::debug!("desk:app::restore_scroll");
    let mut all = Vec::new();
    scrollers(w, &mut all);
    let until = Instant::now() + Duration::from_millis(900);
    for (s, &at) in all.iter().zip(at) {
        if at <= 0.0 {
            continue;
        }
        s.add_tick_callback(move |s, _| {
            let adj = s.vadjustment();
            if adj.value() != at && adj.upper() - adj.page_size() >= at {
                adj.set_value(at);
            }
            if Instant::now() < until {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
    }
}

/// Вертикальный ящик с заданным промежутком.
pub fn column(spacing: i32) -> GBox {
    log::trace!("desk:app::column({})", [chernila_core::journal::arg("spacing", &spacing)].join(", "));
    GBox::new(Orientation::Vertical, spacing)
}

/// Убрать из ящика всё содержимое.
pub fn clear(container: &GBox) {
    log::debug!("desk:app::clear");
    while let Some(c) = container.first_child() {
        container.remove(&c);
    }
}

/// Разрешённые ссылки открывает GTK. Остальные команды принимает клиент служб.
pub fn dispatch(backend: &Client, method: &str, args: &Value) -> Result<Value, String> {
    log::trace!("desk:app::dispatch({})", [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", args)].join(", "));
    if method == "open" {
        // только http(s): остальное из текста заметки открывать нельзя
        let url = args.get("url").and_then(Value::as_str).unwrap_or("");
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("Допустимы только ссылки http и https".into());
        }
        let _ = chernila_core::proc::detached(Command::new("xdg-open").arg(url));
        return Ok(Value::Null);
    }
    backend.call(method, args)
}

impl App {
    /// Ответ ядра; ошибка — текст для показа.
    pub fn call(&self, method: &str, args: Value) -> Result<Value, String> {
        log::trace!("desk:app::call({})", [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", &args)].join(", "));
        let started = Instant::now();
        let done = dispatch(&self.backend, method, &args);
        if started.elapsed() > Duration::from_millis(500) {
            log::warn!("slow request {method}: {} ms", started.elapsed().as_millis());
        }
        log::trace!("request {method} (window thread): {} ms", started.elapsed().as_millis());
        if let Err(e) = &done {
            log::warn!("request {method} refused: {e}");
        }
        done
    }

    /// Вызов в фоне: git и проверки системы могут думать долго.
    pub fn call_bg(self: &Rc<Self>, method: &str, args: Value, then: impl FnOnce(&Rc<App>, Result<Value, String>) + 'static) {
        log::trace!("desk:app::call_bg({})", [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", &args)].join(", "));
        let (backend, method) = (self.backend.clone(), method.to_string());
        let app = self.clone();
        glib::spawn_future_local(async move {
            let started = Instant::now();
            let name = method.clone();
            let done = gtk4::gio::spawn_blocking(move || dispatch(&backend, &method, &args)).await.unwrap_or_else(|_| Err("поток запроса упал".into()));
            match &done {
                Ok(_) => log::trace!("request {name} (background): {} ms", started.elapsed().as_millis()),
                Err(e) => log::warn!("request {name} (background) refused after {} ms: {e}", started.elapsed().as_millis()),
            }
            then(&app, done);
        });
    }

    /// Изменение данных в фоне: при успехе состояние перечитывается, при отказе показывается ошибка.
    pub fn act(self: &Rc<Self>, method: &str, args: Value) {
        log::debug!("desk:app::act({})", [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", &args)].join(", "));
        self.act_then(method, args, |_, _| {});
    }

    /// То же; `then` получает ответ службы после того, как свежее состояние уже загружено.
    pub fn act_then(self: &Rc<Self>, method: &str, args: Value, then: impl FnOnce(&Rc<App>, Value) + 'static) {
        log::debug!("action: {method}");
        self.call_bg(method, args, move |app, done| match done {
            Ok(v) => app.load_then(None, move |app| then(app, v)),
            Err(e) => app.fail(&e),
        });
    }

    /// Добавить к аргументам текущее пространство.
    pub fn in_space(&self, mut args: Value) -> Value {
        log::trace!("desk:app::in_space({})", [chernila_core::journal::arg_json("args", &args)].join(", "));
        args["space"] = self.data.borrow()["space"].clone();
        args
    }

    /// Номер текущего пространства.
    pub fn space(&self) -> String {
        text_of(&self.data.borrow(), "space")
    }

    /// Перечитать данные пространства без ожидания: ответ службы приходит в фоне, затем окно перерисовывается.
    pub fn load(self: &Rc<Self>, space: Option<&str>) {
        log::debug!("desk:app::load({})", [chernila_core::journal::arg("space", &space)].join(", "));
        self.load_then(space, |_| {});
    }

    /// То же, но `then` вызывается после того, как новые данные уже лежат в `data` и окно перерисовано.
    pub fn load_then(self: &Rc<Self>, space: Option<&str>, then: impl FnOnce(&Rc<App>) + 'static) {
        log::debug!("desk:app::load_then({})", [chernila_core::journal::arg("space", &space)].join(", "));
        self.load_inner(space, false, then);
    }

    /// Обновление по событию службы: если данные не изменились, окно не трогается, а при наборе заметки данные меняются без перерисовки.
    pub fn load_on_event(self: &Rc<Self>) {
        log::debug!("desk:app::load_on_event");
        self.load_inner(None, true, |_| {});
    }

    fn load_inner(self: &Rc<Self>, space: Option<&str>, from_event: bool, then: impl FnOnce(&Rc<App>) + 'static) {
        log::debug!(
            "desk:app::load_inner({})",
            [chernila_core::journal::arg("space", &space), chernila_core::journal::arg("from_event", &from_event)].join(", ")
        );
        let wanted = space.map(String::from).unwrap_or_else(|| self.space());
        let ask = self.load_asked.get() + 1;
        self.load_asked.set(ask);
        log::debug!("state: request #{ask}, space {wanted}{}", if from_event { ", on event" } else { "" });
        self.call_bg("state", json!({"space": wanted}), move |app, done| match done {
            Ok(v) => {
                // более новый запрос уже применён: этот ответ устарел
                if ask > app.load_applied.get() {
                    app.load_applied.set(ask);
                    if let Some(warning) = v["warnings"][0].as_str() {
                        app.fail(warning);
                    }
                    log::debug!("state: response #{ask} applied");
                    if from_event {
                        let old = std::mem::replace(&mut *app.data.borrow_mut(), v);
                        app.apply_changes(&old);
                    } else {
                        *app.data.borrow_mut() = v;
                        app.render();
                    }
                    app.refresh_git();
                } else {
                    log::debug!("state: response #{ask} is stale, skipped");
                }
                then(app);
            }
            Err(e) => app.fail(&e),
        });
    }

    /// Обновить окно по разнице между прежними и новыми данными: боковая панель, доска или вся страница, и только если изменилось нужное ей.
    fn apply_changes(self: &Rc<Self>, old: &Value) {
        log::debug!("desk:app::apply_changes({})", [chernila_core::journal::arg_json("old", old)].join(", "));
        let new = self.data.borrow().clone();
        let keys: Vec<&str> = new.as_object().into_iter().flat_map(|o| o.keys()).filter(|k| old[k.as_str()] != new[k.as_str()]).map(String::as_str).collect();
        log::debug!("changed sections: {}", if keys.is_empty() { "none".into() } else { keys.join(", ") });
        if keys.is_empty() {
            return;
        }
        if keys.iter().any(|k| ["spaces", "space"].contains(k)) {
            log::debug!("redraw: space list and title");
            shell::render_spaces(self);
            shell::render_title(self);
        }
        // за набираемой заметкой перерисовка не должна гнаться
        if self.pending_note.borrow().is_some() {
            log::debug!("page redraw deferred: a note is being typed");
            return;
        }
        let page = self.page_name();
        let depends: Option<&[&str]> = match page.as_str() {
            "tasks" => Some(&["tasks", "columns"]),
            "notes" => Some(&["notes"]),
            "wish" => Some(&["wishes"]),
            "debts" => Some(&["debts"]),
            _ => None,
        };
        if !depends.is_none_or(|d| keys.iter().any(|k| d.contains(k))) {
            log::debug!("page {page} does not depend on the changed sections, left alone");
            return;
        }
        if page == "tasks" && keys.iter().all(|k| ["tasks", "spaces"].contains(k)) && pages::patch_board(self) {
            log::debug!("redraw: board patched partially");
            return;
        }
        log::debug!("redraw: page {page} in full");
        self.redraw_page();
    }

    /// Служба данных сообщила об изменениях: перечитать то, что видно на экране.
    pub fn on_events(self: &Rc<Self>, topics: &[String]) {
        log::debug!("data service event: {}", topics.join(", "));
        let mine = format!("space:{}", self.space());
        let shared = ["spaces", "views", "debts", "wishes"];
        if topics.iter().any(|t| *t == mine || t.starts_with("space:") || shared.contains(&t.as_str())) {
            self.load_on_event();
        } else {
            self.refresh_git();
        }
        if topics.iter().any(|t| t == "system") && matches!(self.page_name().as_str(), "servers" | "projects" | "work") && !self.modal_open() {
            self.redraw_page();
        }
        self.refresh_alerts();
    }

    /// Перечитать данные и перерисовать окно, дожидаясь ответа (только при запуске).
    pub fn load_now(self: &Rc<Self>, space: Option<&str>) {
        log::debug!("desk:app::load_now({})", [chernila_core::journal::arg("space", &space)].join(", "));
        let wanted = space.map(String::from).unwrap_or_else(|| self.space());
        match self.call("state", json!({"space": wanted})) {
            Ok(v) => {
                if let Some(warning) = v["warnings"][0].as_str() {
                    self.fail(warning);
                }
                *self.data.borrow_mut() = v;
            }
            Err(e) => return self.fail(&e),
        }
        self.render();
        self.refresh_git();
    }

    /// Перейти на страницу.
    pub fn show(self: &Rc<Self>, page: &str) {
        log::debug!("desk:app::show({})", [chernila_core::journal::arg("page", &page)].join(", "));
        self.flush();
        log::debug!("navigate: {page}");
        if page == "search" && self.page_name() != "search" {
            *self.back.borrow_mut() = self.page_name();
        }
        *self.page.borrow_mut() = page.to_string();
        self.render();
    }

    /// Перерисовать окно целиком.
    pub fn render(self: &Rc<Self>) {
        shell::render(self);
    }

    /// Показать ошибку красной подсказкой.
    pub fn fail(&self, message: &str) {
        log::debug!("desk:app::fail({})", [chernila_core::journal::arg("message", &message)].join(", "));
        log::warn!("error shown to the user: {message}");
        self.toast(message, true);
    }

    /// Показать подсказку: 3 секунды, ошибку — 7.
    pub fn toast(&self, text: &str, bad: bool) {
        log::debug!("desk:app::toast({})", [chernila_core::journal::arg("text", &text), chernila_core::journal::arg("bad", &bad)].join(", "));
        self.toast_label.set_text(text);
        if bad {
            self.toast_label.add_css_class("bad");
        } else {
            self.toast_label.remove_css_class("bad");
        }
        self.toast_label.set_visible(true);
        let id = self.toast_id.get() + 1;
        self.toast_id.set(id);
        let (label, counter) = (self.toast_label.clone(), self.toast_id.clone());
        glib::timeout_add_local_once(Duration::from_millis(if bad { 7000 } else { 3000 }), move || {
            // подсказку скрывает только её собственный таймер
            if counter.get() == id {
                label.set_visible(false);
            }
        });
    }

    /// Окно поверх страницы: возвращает ящик, куда складывается содержимое.
    pub fn modal(self: &Rc<Self>, build: impl FnOnce(&GBox)) -> GBox {
        log::debug!("modal window opened");
        self.close_modal();
        let scrim = GBox::new(Orientation::Vertical, 0);
        scrim.add_css_class("scrim");
        scrim.set_hexpand(true);
        scrim.set_vexpand(true);
        let boxed = column(10);
        boxed.add_css_class("modal-box");
        boxed.set_size_request(640, -1);
        boxed.set_halign(Align::Center);
        boxed.set_valign(Align::Start);
        // тень окна не должна обрезаться прокруткой
        boxed.set_margin_end(8);
        boxed.set_margin_bottom(8);
        build(&boxed);
        // высокое окно прокручивается и не уходит за край экрана вместе с кнопками
        let top = 110;
        let room = (self.overlay.height() - top - 16).max(240);
        let scroll = gtk4::ScrolledWindow::builder()
            .child(&boxed)
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(room)
            .halign(Align::Center)
            .valign(Align::Start)
            .margin_top(top)
            .build();
        scrim.append(&scroll);
        let click = gtk4::GestureClick::new();
        let app = self.clone();
        let target = boxed.clone();
        click.connect_pressed(move |g, _, x, y| {
            if let Some(w) = g.widget() {
                if w.pick(x, y, gtk4::PickFlags::DEFAULT).is_some_and(|p| p == w) {
                    app.close_modal();
                }
            }
            let _ = &target;
        });
        scrim.add_controller(click);
        self.overlay.add_overlay(&scrim);
        *self.modal_widget.borrow_mut() = Some(scrim.upcast());
        boxed
    }

    /// Закрыть окно поверх страницы.
    pub fn close_modal(&self) {
        log::debug!("desk:app::close_modal");
        if let Some(w) = self.modal_widget.borrow_mut().take() {
            log::debug!("modal window closed");
            self.overlay.remove_overlay(&w);
        }
    }

    /// Открыто ли окно поверх страницы.
    pub fn modal_open(&self) -> bool {
        self.modal_widget.borrow().is_some()
    }

    /// Узнать состояние git в фоне и обновить число на кнопке «commit & push».
    pub fn refresh_git(self: &Rc<Self>) {
        self.call_bg("status", json!({}), |app, done| {
            if let Ok(state) = done {
                let count = state["changes"].as_array().map_or(0, Vec::len).max(state["ahead"].as_i64().unwrap_or(0) as usize);
                app.push.set_label(&format!("⇡ commit & push{}", if count > 0 { format!(" · {count}") } else { String::new() }));
            }
        });
    }

    /// Пересчитать тревоги в фоне и обновить полосу срочного и значок.
    pub fn refresh_alerts(self: &Rc<Self>) {
        let (backend, notified) = (self.backend.clone(), self.notified.clone());
        let app = self.clone();
        glib::spawn_future_local(async move {
            let found = gtk4::gio::spawn_blocking(move || signals(&backend, &notified)).await.unwrap_or_default();
            *app.alerts.borrow_mut() = found;
            shell::render_urgent(&app);
        });
    }

    /// Записать заметку, которую человек ещё печатает.
    pub fn flush(self: &Rc<Self>) {
        log::debug!("desk:app::flush");
        if let Some(t) = self.save_timer.borrow_mut().take() {
            t.remove();
        }
        if let Some(args) = self.pending_note.borrow_mut().take() {
            log::debug!("note is saved before leaving the page (chars {})", text_of(&args, "text").chars().count());
            match self.call("save_note", args.clone()) {
                Ok(_) => {
                    crate::drafts::Draft::new(self, &text_of(&args, "space"), "note", &text_of(&args, "name")).update(None);
                    if self.space() == args["space"] {
                        if let Some(note) =
                            self.data.borrow_mut()["notes"].as_array_mut().and_then(|notes| notes.iter_mut().find(|n| n["name"] == args["name"]))
                        {
                            note["text"] = args["text"].clone();
                        }
                    }
                    self.refresh_git()
                }
                Err(e) => self.fail(&e),
            }
        }
    }

    /// Открыть заметку на чтение.
    pub fn open_note(self: &Rc<Self>, name: &str) {
        log::debug!("desk:app::open_note({})", [chernila_core::journal::arg("name", &name)].join(", "));
        *self.note_name.borrow_mut() = Some(name.to_string());
        self.editing.set(false);
        self.show("notes");
    }

    /// Открыть заметку по названию; если такой нет, создать.
    pub fn open_by_title(self: &Rc<Self>, title: &str) {
        log::debug!("desk:app::open_by_title({})", [chernila_core::journal::arg("title", &title)].join(", "));
        let found = self.data.borrow()["notes"]
            .as_array()
            .and_then(|l| l.iter().find(|n| text_of(n, "title").to_lowercase() == title.to_lowercase()).map(|n| text_of(n, "name")));
        match found {
            Some(name) => self.open_note(&name),
            None => {
                self.act_then("add_note", self.in_space(json!({"title": title})), |app, name| app.open_note(name.as_str().unwrap_or("")));
            }
        }
    }

    /// Перерисовать только страницу: боковая панель и шапка остаются.
    pub fn redraw_page(self: &Rc<Self>) {
        log::debug!("redraw page {}", self.page_name());
        // позиция прокрутки переживает перерисовку: иначе после каждого нажатия страница прыгает наверх
        let at = scroll_state(self.content.upcast_ref());
        clear(&self.content);
        self.content.append(&self.build_page());
        restore_scroll(self.content.upcast_ref(), &at);
    }

    /// Мелкое состояние страницы по ключу (пусто, если не задано).
    pub fn flag(&self, key: &str) -> String {
        log::trace!("desk:app::flag({})", [chernila_core::journal::arg("key", &key)].join(", "));
        self.flags.borrow().get(key).cloned().unwrap_or_default()
    }

    /// Записать мелкое состояние страницы; пустое значение стирает.
    pub fn set_flag(&self, key: &str, value: &str) {
        log::debug!("desk:app::set_flag({})", [chernila_core::journal::arg("key", &key), chernila_core::journal::arg("value", &value)].join(", "));
        if value.is_empty() {
            self.flags.borrow_mut().remove(key);
        } else {
            self.flags.borrow_mut().insert(key.into(), value.into());
        }
    }

    /// Набранное в поле, которое переживает перерисовку.
    pub fn draft(&self, key: &str) -> String {
        log::trace!("desk:app::draft({})", [chernila_core::journal::arg("key", &key)].join(", "));
        self.drafts.borrow().get(key).cloned().unwrap_or_default()
    }

    /// Забыть набранное по перечисленным ключам.
    pub fn clear_drafts(&self, keys: &[&str]) {
        log::debug!("desk:app::clear_drafts({})", [chernila_core::journal::arg("keys", &keys)].join(", "));
        let mut d = self.drafts.borrow_mut();
        for k in keys {
            d.remove(*k);
        }
    }

    /// Имя текущей страницы.
    pub fn page_name(&self) -> String {
        self.page.borrow().clone()
    }

    /// Построить содержимое текущей страницы.
    pub fn build_page(self: &Rc<Self>) -> Widget {
        pages::build(self)
    }
}

/// Ключи напоминаний, уведомление о которых ушло, а подтверждение доставки ещё не записано.
static UNCONFIRMED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Записывает подтверждения доставки; не записалось — ключи остаются и уходят при следующей проверке.
fn confirm_reminders(backend: &Client) {
    let mut pending = UNCONFIRMED.lock().unwrap_or_else(|e| e.into_inner());
    if pending.is_empty() {
        return;
    }
    match backend.call("reminders_ack", &json!(*pending)) {
        Ok(_) => pending.clear(),
        Err(e) => log::warn!("reminder delivery was not recorded, will retry: {e}"),
    }
}

/// `notify-send` с ограничением по времени: зависший демон уведомлений не должен останавливать проверку.
fn notify_with_timeout(urgency: &str, title: &str, body: &str) -> bool {
    let Ok(mut child) = Command::new("notify-send").args(["-u", urgency, "--", title, body]).spawn() else { return false };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                log::warn!("notify-send did not finish in 5 s");
                return false;
            }
        }
    }
}

/// Срочное для значка и уведомлений; поверх окон — только то, что нельзя пропустить.
fn signals(backend: &Client, notified: &Mutex<HashSet<String>>) -> Vec<Value> {
    let Ok(board) = backend.call("board", &Value::Null) else { return Vec::new() };
    let Ok(Value::Array(found)) = backend.call("signals", &board) else { return Vec::new() };
    let loud = config::settings().get("notify") != Some(&Value::Bool(false));
    let mut seen = notified.lock().unwrap_or_else(|e| e.into_inner());
    for item in &found {
        let key = item["key"].as_str().unwrap_or("").to_string();
        let kind = item["kind"].as_str().unwrap_or("");
        // уведомления о сроках задач идут через напоминания: у них своя отметка доставки, она переживает перезапуск
        if loud && kind != "task" && item["level"] == 2 && !seen.contains(&key) && chernila_core::proc::which("notify-send").is_some() {
            seen.insert(key);
            // залипающее окно только у того, что нельзя пропустить; остальное тихо ложится в список уведомлений
            let urgency = if ["battery", "disk", "task"].contains(&kind) { "critical" } else { "normal" };
            let (title, body) = crate::mask::notice(item["title"].as_str().unwrap_or(""), item["why"].as_str().unwrap_or(""));
            let _ = chernila_core::proc::detached(Command::new("notify-send").args(["-u", urgency, "--", &title, &body]));
        }
    }
    // напоминания: доставленными они помечаются только после того, как уведомление ушло; не ушло — вернутся при следующей проверке
    confirm_reminders(backend);
    if let Ok(Value::Array(due)) = backend.call("reminders", &board) {
        let can_notify = chernila_core::proc::which("notify-send").is_some();
        for item in &due {
            let keys: Vec<String> = item["keys"].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(String::from)).collect();
            // уведомление могло уйти в предыдущем, ещё не закончившемся проходе
            let marker = format!("reminder:{}", keys.join(","));
            if !seen.insert(marker.clone()) {
                continue;
            }
            let sent = if !loud {
                true // уведомления выключены в настройках: напоминание считается обработанным
            } else if can_notify {
                let urgency = if item["urgent"] == true { "critical" } else { "normal" };
                let (title, body) = crate::mask::notice(item["title"].as_str().unwrap_or(""), item["body"].as_str().unwrap_or(""));
                notify_with_timeout(urgency, &title, &body)
            } else {
                false
            };
            if sent {
                // уведомление ушло: если подтверждение не записалось, повторно его не показываем, а подтверждение повторим
                UNCONFIRMED.lock().unwrap_or_else(|e| e.into_inner()).extend(keys);
                confirm_reminders(backend);
            } else {
                log::warn!("reminder notification was not delivered, will retry");
            }
            seen.remove(&marker);
        }
    }
    let keys: HashSet<String> = found.iter().filter_map(|i| i["key"].as_str().map(String::from)).collect();
    seen.retain(|k| keys.contains(k));
    found
}
