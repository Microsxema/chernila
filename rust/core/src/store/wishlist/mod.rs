pub(crate) mod commands;
use super::*;

impl Store {
    // --- вишлист, общий для всех пространств

    /// Вишлист: записи из wishlist/items.json; у старых записей без валюты подставляется «₽».
    pub fn wishes(&self) -> Result<Vec<Value>> {
        // у записей, сделанных до появления валюты, цена в рублях
        let mut items = self.list(&Key::Wishes)?;
        for w in items.iter_mut() {
            let cur = w.get("currency").filter(|c| truthy(c)).cloned().unwrap_or_else(|| "₽".into());
            set(w, "currency", cur);
            let tags = w.get("tags").cloned().unwrap_or_else(|| json!([]));
            set(w, "tags", tags);
        }
        Ok(items)
    }

    /// Сохранить вишлист.
    fn save_wishes(&self, writer: &dyn WriteSession, items: &[Value]) -> Result<()> {
        log::debug!("core:store/wishlist::save_wishes({})", [crate::journal::arg("items", &items)].join(", "));
        self.write(writer, &Key::Wishes, items)
    }

    /// Добавить запись в вишлист: название, вид, цена, картинка, валюта, теги.
    pub fn add_wish(&self, title: &str, kind: &str, price_in: &Value, image: Option<&str>, currency_in: &Value, tags: &Value) -> Result<Value> {
        log::debug!(
            "core:store/wishlist::add_wish({})",
            [
                crate::journal::arg("title", &title),
                crate::journal::arg("kind", &kind),
                crate::journal::arg_json("price_in", price_in),
                crate::journal::arg("image", &image),
                crate::journal::arg_json("currency_in", currency_in),
                crate::journal::arg_json("tags", tags)
            ]
            .join(", ")
        );
        let writer = self.writer()?;
        let title = match squash(title) {
            t if t.is_empty() => "Без названия".to_string(),
            t => t,
        };
        let mut item = json!({"id": new_id(), "title": title, "kind": if KINDS.contains(&kind) { kind } else { "thing" },
            "price": price(price_in)?, "currency": currency(currency_in)?, "tags": tags_value(norm_tags(tags)),
            "state": "want", "link": "", "note": "", "image": ""});
        if let Some(image) = image.filter(|i| !i.is_empty()) {
            let name = self.save_image(writer.as_ref(), None, &decode_image(image)?)?;
            set(&mut item, "image", name.into());
        }
        let mut items = self.wishes()?;
        items.push(item.clone());
        self.save_wishes(writer.as_ref(), &items)?;
        Ok(item)
    }

    /// Изменить запись вишлиста: название, ссылка, заметка, вид, состояние, цена, валюта, теги, картинка (из base64).
    pub fn update_wish(&self, wish: &str, image: Option<&str>, fields: &Obj) -> Result<()> {
        log::debug!("core:store/wishlist::update_wish({})", [crate::journal::arg("wish", &wish), crate::journal::arg("image", &image)].join(", "));
        let writer = self.writer()?;
        let mut items = self.wishes()?;
        for item in items.iter_mut().filter(|i| id_of(i) == wish) {
            for key in ["title", "link", "note"] {
                if let Some(v) = fields.get(key) {
                    set(item, key, pystr(v).trim().into());
                }
            }
            if let Some(kind) = fields.get("kind").and_then(Value::as_str).filter(|k| KINDS.contains(k)) {
                set(item, "kind", kind.into());
            }
            if let Some(state) = fields.get("state").and_then(Value::as_str).filter(|s| STATES.contains(s)) {
                set(item, "state", state.into());
            }
            if let Some(v) = fields.get("price") {
                set(item, "price", price(v)?);
            }
            if let Some(v) = fields.get("currency") {
                set(item, "currency", currency(v)?.into());
            }
            if let Some(v) = fields.get("tags") {
                set(item, "tags", tags_value(norm_tags(v)));
            }
            if let Some(image) = image.filter(|i| !i.is_empty()) {
                let name = self.save_image(writer.as_ref(), None, &decode_image(image)?)?;
                set(item, "image", name.into());
            }
        }
        self.save_wishes(writer.as_ref(), &items)
    }

    /// Удалить запись вишлиста.
    pub fn delete_wish(&self, wish: &str) -> Result<()> {
        log::debug!("core:store/wishlist::delete_wish({})", [crate::journal::arg("wish", &wish)].join(", "));
        let writer = self.writer()?;
        let items: Vec<Value> = self.wishes()?.into_iter().filter(|w| id_of(w) != wish).collect();
        self.save_wishes(writer.as_ref(), &items)
    }
}
