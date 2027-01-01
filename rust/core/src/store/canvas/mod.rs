pub(crate) mod commands;
use super::*;

impl Store {
    // --- стикеры и зоны на холсте

    /// Стикеры пространства (stickers.json).
    pub fn stickers(&self, space: &str) -> Result<Vec<Value>> {
        log::trace!("core:store/canvas::stickers({})", [crate::journal::arg("space", &space)].join(", "));
        self.list(&Key::Stickers(self.space_id(space)?))
    }

    /// Добавить стикер с текстом и, если есть, картинкой; цвет (0–3) выбирается по кругу.
    pub fn add_sticker(&self, space: &str, text: &str, image: Option<&str>) -> Result<String> {
        log::debug!(
            "core:store/canvas::add_sticker({})",
            [crate::journal::arg("space", &space), crate::journal::arg("text", &text), crate::journal::arg("image", &image)].join(", ")
        );
        let writer = self.writer()?;
        let mut items = self.stickers(space)?;
        let mut item = json!({"id": new_id(), "text": text, "color": items.len() % 4, "image": ""});
        if let Some(image) = image.filter(|i| !i.is_empty()) {
            let name = self.save_image(writer.as_ref(), Some(self.space_id(space)?), &decode_image(image)?)?;
            set(&mut item, "image", name.into());
        }
        let id = id_of(&item).to_string();
        items.push(item);
        self.write(writer.as_ref(), &Key::Stickers(self.space_id(space)?), &items)?;
        Ok(id)
    }

    /// Изменить текст или цвет стикера.
    pub fn update_sticker(&self, space: &str, sticker: &str, text: Option<&str>, color: Option<i64>) -> Result<()> {
        log::debug!(
            "core:store/canvas::update_sticker({})",
            [
                crate::journal::arg("space", &space),
                crate::journal::arg("sticker", &sticker),
                crate::journal::arg("text", &text),
                crate::journal::arg("color", &color)
            ]
            .join(", ")
        );
        let writer = self.writer()?;
        let mut items = self.stickers(space)?;
        for item in items.iter_mut().filter(|i| id_of(i) == sticker) {
            if let Some(text) = text {
                set(item, "text", text.into());
            }
            if let Some(color) = color {
                set(item, "color", color.rem_euclid(4).into());
            }
        }
        self.write(writer.as_ref(), &Key::Stickers(self.space_id(space)?), &items)
    }

    /// Удалить стикер.
    pub fn delete_sticker(&self, space: &str, sticker: &str) -> Result<()> {
        log::debug!("core:store/canvas::delete_sticker({})", [crate::journal::arg("space", &space), crate::journal::arg("sticker", &sticker)].join(", "));
        let writer = self.writer()?;
        let items: Vec<Value> = self.stickers(space)?.into_iter().filter(|s| id_of(s) != sticker).collect();
        self.write(writer.as_ref(), &Key::Stickers(self.space_id(space)?), &items)
    }

    /// Зоны обзора (рамки с названием на холсте); теги всегда присутствуют.
    pub fn zones(&self, space: &str) -> Result<Vec<Value>> {
        log::trace!("core:store/canvas::zones({})", [crate::journal::arg("space", &space)].join(", "));
        let mut items = self.list(&Key::Zones(self.space_id(space)?))?;
        for z in items.iter_mut() {
            let tags = z.get("tags").cloned().unwrap_or_else(|| json!([]));
            set(z, "tags", tags);
        }
        Ok(items)
    }

    /// Сохранить зоны пространства.
    fn save_zones(&self, writer: &dyn WriteSession, space: &str, items: &[Value]) -> Result<()> {
        log::debug!("core:store/canvas::save_zones({})", [crate::journal::arg("space", &space), crate::journal::arg("items", &items)].join(", "));
        self.write(writer, &Key::Zones(self.space_id(space)?), items)
    }

    /// Добавить зону; без указанной области ставится 520×360 в точке (20, 20).
    pub fn add_zone(&self, space: &str, title: &str, area: Option<&[Value]>) -> Result<()> {
        log::debug!("core:store/canvas::add_zone({})", [crate::journal::arg("space", &space), crate::journal::arg("title", &title)].join(", "));
        let writer = self.writer()?;
        let mut items = self.zones(space)?;
        let area = match area.filter(|a| !a.is_empty()) {
            Some(a) => box_of(a)?,
            None => vec![20.into(), 20.into(), 520.into(), 360.into()],
        };
        let (name, tags) = split_tags(title);
        items.push(json!({"id": new_id(), "title": if name.is_empty() { "зона".to_string() } else { name },
            "tags": tags_value(tags), "box": area}));
        self.save_zones(writer.as_ref(), space, &items)
    }

    /// Изменить зону: название («сайт #тег» делится на название и тег), теги, область (box), свёрнутость, состав (members).
    pub fn update_zone(&self, space: &str, zone: &str, fields: &Obj) -> Result<()> {
        log::debug!("core:store/canvas::update_zone({})", [crate::journal::arg("space", &space), crate::journal::arg("zone", &zone)].join(", "));
        let writer = self.writer()?;
        let mut items = self.zones(space)?;
        for item in items.iter_mut().filter(|i| id_of(i) == zone) {
            if let Some(title) = given(fields, "title").map(pystr).filter(|t| !t.trim().is_empty()) {
                // «сайт #ромашка» в названии зоны: слово остаётся названием, #тег уходит в теги
                // (в поле названия теги видны и правятся вместе с ним, поэтому набор тегов заменяется)
                let (name, found) = split_tags(&title);
                if !name.is_empty() {
                    set(item, "title", name.into());
                }
                set(item, "tags", tags_value(found));
            }
            if let Some(tags) = given(fields, "tags") {
                set(item, "tags", tags_value(norm_tags(tags)));
            }
            if let Some(area) = given(fields, "box").and_then(Value::as_array) {
                set(item, "box", Value::Array(box_of(area)?));
            }
            if let Some(folded) = given(fields, "folded") {
                set(item, "folded", truthy(folded).into());
            }
            if let Some(members) = given(fields, "members").and_then(Value::as_array) {
                set(item, "members", Value::Array(members.iter().map(|m| Value::from(pystr(m))).collect()));
            }
        }
        self.save_zones(writer.as_ref(), space, &items)
    }

    /// Удалить зону.
    pub fn delete_zone(&self, space: &str, zone: &str) -> Result<()> {
        log::debug!("core:store/canvas::delete_zone({})", [crate::journal::arg("space", &space), crate::journal::arg("zone", &zone)].join(", "));
        let writer = self.writer()?;
        let items: Vec<Value> = self.zones(space)?.into_iter().filter(|z| id_of(z) != zone).collect();
        self.save_zones(writer.as_ref(), space, &items)
    }

    // --- закреплённое: что угодно со стола можно положить на холст отдельной карточкой

    /// Закреплённые на обзоре карточки пространства (pins.json).
    pub fn pins(&self, space: &str) -> Result<Vec<Value>> {
        log::trace!("core:store/canvas::pins({})", [crate::journal::arg("space", &space)].join(", "));
        self.list(&Key::Pins(self.space_id(space)?))
    }

    /// Закрепить на обзоре вещь или целую панель (виды — PIN_KINDS); повторное закрепление того же — ошибка.
    pub fn add_pin(&self, space: &str, kind: &str, reference: &str, title: &str) -> Result<()> {
        log::debug!(
            "core:store/canvas::add_pin({})",
            [
                crate::journal::arg("space", &space),
                crate::journal::arg("kind", &kind),
                crate::journal::arg("reference", &reference),
                crate::journal::arg("title", &title)
            ]
            .join(", ")
        );
        let writer = self.writer()?;
        if !PIN_KINDS.contains(&kind) {
            return Err(Problem::new("Такую карточку добавить нельзя"));
        }
        let mut items = self.pins(space)?;
        if items.iter().any(|p| text_of(p, "kind") == kind && text_of(p, "ref") == reference) {
            return Err(Problem::new("Она уже на холсте"));
        }
        let title: String = squash(title).chars().take(80).collect();
        items.push(json!({"id": new_id(), "kind": kind, "ref": reference, "title": if title.is_empty() { kind } else { title.as_str() }}));
        self.write(writer.as_ref(), &Key::Pins(self.space_id(space)?), &items)
    }

    /// Снять закрепление и убрать положение карточки с холста.
    pub fn remove_pin(&self, space: &str, pin: &str) -> Result<()> {
        log::debug!("core:store/canvas::remove_pin({})", [crate::journal::arg("space", &space), crate::journal::arg("pin", &pin)].join(", "));
        let writer = self.writer()?;
        let items: Vec<Value> = self.pins(space)?.into_iter().filter(|p| id_of(p) != pin).collect();
        let mut changes = vec![(Key::Pins(self.space_id(space)?), to_text(&items)?)];
        let mut layout = self.canvas(space)?;
        if layout.shift_remove(&format!("pin:{pin}")).is_some_and(|v| !v.is_null()) {
            changes.push((Key::Canvas(self.space_id(space)?), to_text(&layout)?));
        }
        writer.commit(changes)
    }

    // --- холст

    /// Положения карточек на холсте обзора: ключ — карточка, значение — [x, y, ширина, высота].
    pub fn canvas(&self, space: &str) -> Result<Obj> {
        log::trace!("core:store/canvas::canvas({})", [crate::journal::arg("space", &space)].join(", "));
        self.map(&Key::Canvas(self.space_id(space)?))
    }

    /// area = [x, y, ширина, высота] или None, чтобы убрать карточку с холста.
    pub fn place(&self, space: &str, card: &str, area: Option<&[Value]>) -> Result<()> {
        log::debug!("core:store/canvas::place({})", [crate::journal::arg("space", &space), crate::journal::arg("card", &card)].join(", "));
        let writer = self.writer()?;
        let mut layout = self.canvas(space)?;
        let value = match area {
            None => Value::Null,
            Some(a) => Value::Array(box_of(a)?),
        };
        layout.insert(card.to_string(), value);
        self.write(writer.as_ref(), &Key::Canvas(self.space_id(space)?), &layout)
    }

    /// Сбросить расстановку карточек на холсте; стол расставит их заново.
    pub fn arrange(&self, space: &str) -> Result<()> {
        log::debug!("core:store/canvas::arrange({})", [crate::journal::arg("space", &space)].join(", "));
        let writer = self.writer()?;
        self.canvas(space)?;
        self.write(writer.as_ref(), &Key::Canvas(self.space_id(space)?), &Obj::new())
    }
}
