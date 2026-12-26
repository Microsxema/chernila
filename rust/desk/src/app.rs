//! Состояние стола, вызовы ядра, окна поверх страницы, подсказки.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chernila_core::api::Api;
use chernila_core::config;
use chernila_core::system::{self, System};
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
    pub api: Arc<Api>,
    pub system: Arc<System>,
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
    pub toast_label: Label,
    pub modal_widget: RefCell<Option<Widget>>,
    /// Номер последней подсказки: старая подсказка не скрывает новую.
    pub toast_id: Rc<Cell<u32>>,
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
    match &v[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Подпись с переносом по словам, прижатая влево.
pub fn label(text: &str) -> Label {
    let l = Label::new(Some(text));
    l.set_xalign(0.0);
    l.set_wrap(true);
    l.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
    l
}

/// Плоская кнопка с текстом, прижатым влево.
pub fn button(text: &str) -> Button {
    let b = Button::with_label(text);
    b.add_css_class("flat");
    if let Some(l) = b.child().and_then(|c| c.downcast::<Label>().ok()) {
        l.set_xalign(0.0);
    }
    b
}

/// Горизонтальный ящик с заданным промежутком.
pub fn row(spacing: i32) -> GBox {
    GBox::new(Orientation::Horizontal, spacing)
}

/// Вертикальный ящик с заданным промежутком.
pub fn column(spacing: i32) -> GBox {
    GBox::new(Orientation::Vertical, spacing)
}

/// Убрать из ящика всё содержимое.
pub fn clear(container: &GBox) {
    while let Some(c) = container.first_child() {
        container.remove(&c);
    }
}

/// Запись раскладки читает файл, меняет и пишет обратно через общий временный файл: параллельные вызовы теряли правки.
static LAYOUT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Выполнить вызов ядра: ссылки открывает сам (только http и https), системные команды отдаёт `System`, остальные `Api`; запись раскладки идёт под замком.
pub fn dispatch(api: &Api, system: &System, method: &str, args: &Value) -> Result<Value, String> {
    let _guard = matches!(method, "place" | "update_zone" | "update_sticker" | "arrange").then(|| LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner()));
    if method == "open" {
        // только http(s): остальное из текста заметки открывать нельзя
        let url = args.get("url").and_then(Value::as_str).unwrap_or("");
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("Допустимы только ссылки http и https".into());
        }
        let _ = chernila_core::proc::detached(Command::new("xdg-open").arg(url));
        return Ok(Value::Null);
    }
    let done = if system::knows(method) { system.call(method, args) } else { api.call(method, args) };
    done.map_err(|e| e.0)
}

impl App {
    /// Ответ ядра; ошибка — текст для показа.
    pub fn call(&self, method: &str, args: Value) -> Result<Value, String> {
        let started = Instant::now();
        let done = dispatch(&self.api, &self.system, method, &args);
        if started.elapsed() > Duration::from_millis(500) {
            log::warn!("медленный запрос {method}: {} мс", started.elapsed().as_millis());
        }
        if let Err(e) = &done {
            log::warn!("запрос {method} → отказ: {e}");
        }
        done
    }

    /// Вызов в фоне: git и проверки системы могут думать долго.
    pub fn call_bg(self: &Rc<Self>, method: &str, args: Value, then: impl FnOnce(&Rc<App>, Result<Value, String>) + 'static) {
        let (api, system, method) = (self.api.clone(), self.system.clone(), method.to_string());
        let app = self.clone();
        glib::spawn_future_local(async move {
            let done = gtk4::gio::spawn_blocking(move || dispatch(&api, &system, &method, &args)).await.unwrap_or_else(|_| Err("поток запроса упал".into()));
            then(&app, done);
        });
    }

    /// Вызов с показом ошибки и перечитыванием состояния.
    pub fn act(self: &Rc<Self>, method: &str, args: Value) -> Option<Value> {
        match self.call(method, args) {
            Ok(v) => {
                self.load(None);
                Some(v)
            }
            Err(e) => {
                self.fail(&e);
                None
            }
        }
    }

    /// Добавить к аргументам текущее пространство.
    pub fn in_space(&self, mut args: Value) -> Value {
        args["space"] = self.data.borrow()["space"].clone();
        args
    }

    /// Номер текущего пространства.
    pub fn space(&self) -> String {
        text_of(&self.data.borrow(), "space")
    }

    /// Перечитать данные пространства (или другого, если указано) и перерисовать окно.
    pub fn load(self: &Rc<Self>, space: Option<&str>) {
        let wanted = space.map(String::from).unwrap_or_else(|| self.space());
        match self.call("state", json!({"space": wanted})) {
            Ok(v) => *self.data.borrow_mut() = v,
            Err(e) => return self.fail(&e),
        }
        self.render();
        self.refresh_git();
    }

    /// Перейти на страницу.
    pub fn show(self: &Rc<Self>, page: &str) {
        self.flush();
        log::debug!("переход: {page}");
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
        self.toast(message, true);
    }

    /// Показать подсказку: 3 секунды, ошибку — 7.
    pub fn toast(&self, text: &str, bad: bool) {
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
        boxed.set_margin_top(110);
        build(&boxed);
        scrim.append(&boxed);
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
        if let Some(w) = self.modal_widget.borrow_mut().take() {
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
        let (api, system, notified) = (self.api.clone(), self.system.clone(), self.notified.clone());
        let app = self.clone();
        glib::spawn_future_local(async move {
            let found = gtk4::gio::spawn_blocking(move || signals(&api, &system, &notified)).await.unwrap_or_default();
            *app.alerts.borrow_mut() = found;
            shell::render_urgent(&app);
        });
    }

    /// Записать заметку, которую человек ещё печатает.
    pub fn flush(self: &Rc<Self>) {
        if let Some(t) = self.save_timer.borrow_mut().take() {
            t.remove();
        }
        if let Some(args) = self.pending_note.borrow_mut().take() {
            match self.call("save_note", args) {
                Ok(_) => self.refresh_git(),
                Err(e) => self.fail(&e),
            }
        }
    }

    /// Открыть заметку на чтение.
    pub fn open_note(self: &Rc<Self>, name: &str) {
        *self.note_name.borrow_mut() = Some(name.to_string());
        self.editing.set(false);
        self.show("notes");
    }

    /// Открыть заметку по названию; если такой нет, создать.
    pub fn open_by_title(self: &Rc<Self>, title: &str) {
        let found = self.data.borrow()["notes"]
            .as_array()
            .and_then(|l| l.iter().find(|n| text_of(n, "title").to_lowercase() == title.to_lowercase()).map(|n| text_of(n, "name")));
        match found {
            Some(name) => self.open_note(&name),
            None => {
                if let Some(name) = self.act("add_note", self.in_space(json!({"title": title}))) {
                    self.open_note(name.as_str().unwrap_or(""));
                }
            }
        }
    }

    /// Перерисовать только страницу: боковая панель и шапка остаются.
    pub fn redraw_page(self: &Rc<Self>) {
        clear(&self.content);
        self.content.append(&self.build_page());
    }

    /// Мелкое состояние страницы по ключу (пусто, если не задано).
    pub fn flag(&self, key: &str) -> String {
        self.flags.borrow().get(key).cloned().unwrap_or_default()
    }

    /// Записать мелкое состояние страницы; пустое значение стирает.
    pub fn set_flag(&self, key: &str, value: &str) {
        if value.is_empty() {
            self.flags.borrow_mut().remove(key);
        } else {
            self.flags.borrow_mut().insert(key.into(), value.into());
        }
    }

    /// Набранное в поле, которое переживает перерисовку.
    pub fn draft(&self, key: &str) -> String {
        self.drafts.borrow().get(key).cloned().unwrap_or_default()
    }

    /// Забыть набранное по перечисленным ключам.
    pub fn clear_drafts(&self, keys: &[&str]) {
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

/// Срочное для значка и уведомлений; поверх окон — только то, что нельзя пропустить.
fn signals(api: &Api, system: &System, notified: &Mutex<HashSet<String>>) -> Vec<Value> {
    let Ok(board) = api.store.board() else { return Vec::new() };
    let found = system.signals(&board);
    let loud = config::settings().get("notify") != Some(&Value::Bool(false));
    let mut seen = notified.lock().unwrap_or_else(|e| e.into_inner());
    for item in &found {
        let key = item["key"].as_str().unwrap_or("").to_string();
        let kind = item["kind"].as_str().unwrap_or("");
        if loud
            && item["level"] == 2
            && ["battery", "disk", "task"].contains(&kind)
            && !seen.contains(&key)
            && chernila_core::proc::which("notify-send").is_some()
        {
            seen.insert(key);
            let _ = chernila_core::proc::detached(Command::new("notify-send").args([
                "-u",
                "critical",
                "--",
                item["title"].as_str().unwrap_or(""),
                item["why"].as_str().unwrap_or(""),
            ]));
        }
    }
    let keys: HashSet<String> = found.iter().filter_map(|i| i["key"].as_str().map(String::from)).collect();
    seen.retain(|k| keys.contains(k));
    found
}
