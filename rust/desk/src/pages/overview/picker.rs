//! Выбор закрепляемой карточки.

use super::*;

/// Окно «закрепить»: показывает серверы, туннели, проекты, клиентов и панели, которые ещё можно положить на холст.
pub(super) fn pin_picker(app: &Rc<App>) {
    let (api, system) = (app.api.clone(), app.system.clone());
    let app = app.clone();
    glib::spawn_future_local(async move {
        let got = gio::spawn_blocking(move || {
            let call = |m: &str| dispatch(&api, &system, m, &json!({})).unwrap_or(Value::Null);
            (call("servers"), call("projects"), call("work"))
        })
        .await;
        let Ok((ssh, proj, work)) = got else { return };
        let arr = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
        let item = |kind: &str, r: String, title: String, note: String| json!({"kind": kind, "ref": r, "title": title, "note": note});
        // основные карточки предлагаются, только если их убрали с этого холста
        let removed: Vec<Value> = [("tasks", "задачи", "доска дел"), ("wish", "вишлист", "общий список желаний")]
            .iter()
            .filter(|(id, _, _)| app.data.borrow()["canvas"][id].is_null() && app.data.borrow()["canvas"].get(id).is_some())
            .map(|(id, t, n)| json!({"kind": "builtin", "ref": id, "title": t, "note": n}))
            .collect();
        let mut groups: Vec<(&str, Vec<Value>)> = vec![("основные", removed)];
        groups.push((
            "панели",
            [
                ("servers", "все сервера", "список со входом"),
                ("tunnels", "все туннели", "переключатели"),
                ("projects", "все проекты", "открыть в программе"),
                ("system", "система", "процессор и память"),
                ("controls", "переключатели", "яркость, звук, плеер"),
            ]
            .iter()
            .map(|(k, t, n)| item(k, String::new(), t.to_string(), n.to_string()))
            .collect(),
        ));
        groups.push((
            "сервера",
            arr(&ssh, "servers")
                .iter()
                .map(|s| {
                    let note = if text_of(s, "server") != text_of(s, "name") { text_of(s, "server") } else { text_of(s, "note") };
                    item("server", text_of(s, "server"), text_of(s, "name"), note)
                })
                .collect(),
        ));
        groups.push((
            "туннели",
            arr(&ssh, "tunnels")
                .iter()
                .map(|t| {
                    let note = if text_of(t, "note").is_empty() { text_of(t, "describe") } else { text_of(t, "note") };
                    item("tunnel", text_of(t, "id"), text_of(t, "name"), note)
                })
                .collect(),
        ));
        groups.push(("проекты", arr(&proj, "items").iter().map(|p| item("project", text_of(p, "path"), text_of(p, "name"), text_of(p, "short"))).collect()));
        groups.push(("клиенты", arr(&work, "clients").iter().map(|c| item("client", text_of(c, "id"), text_of(c, "name"), "часы и таймер".into())).collect()));
        let have: HashSet<String> =
            app.data.borrow()["pins"].as_array().into_iter().flatten().map(|p| format!("{}\n{}", text_of(p, "kind"), text_of(p, "ref"))).collect();
        let a = app.clone();
        app.modal(move |b| {
            let top = row(8);
            let h = label("Добавить на холст");
            h.set_hexpand(true);
            top.append(&h);
            let close = button("×");
            close.add_css_class("soft");
            let a1 = a.clone();
            close.connect_clicked(move |_| a1.close_modal());
            top.append(&close);
            b.append(&top);
            let find = Entry::builder().placeholder_text("найти: сервер, туннель, проект…").build();
            b.append(&find);
            let list = column(10);
            let mut tiles: Vec<(gtk4::Button, String)> = Vec::new();
            let mut sections: Vec<(GBox, Vec<usize>)> = Vec::new();
            for (name, items) in groups.iter().filter(|g| !g.1.is_empty()) {
                let sec = column(4);
                let t = label(&name.to_uppercase());
                t.add_css_class("head4");
                t.set_margin_start(0);
                t.set_margin_top(6);
                sec.append(&t);
                let mut ids = Vec::new();
                for it in items {
                    let kind = text_of(it, "kind");
                    let taken = have.contains(&format!("{kind}\n{}", text_of(it, "ref")));
                    let tile = button(&format!(
                        "{}  {}   {}",
                        lookup(&PIN_ICON, &kind).unwrap_or("▣"),
                        text_of(it, "title"),
                        if taken { "уже на холсте".to_string() } else { text_of(it, "note") }
                    ));
                    tile.add_css_class("soft");
                    tile.set_sensitive(!taken);
                    let (a2, it2) = (a.clone(), it.clone());
                    tile.connect_clicked(move |_| {
                        a2.close_modal();
                        if it2["kind"] == "builtin" {
                            // убранная основная карточка возвращается на холст
                            a2.act("place", a2.in_space(json!({"card": it2["ref"], "box": [16, 16, 300, 220]})));
                        } else {
                            a2.act("add_pin", a2.in_space(json!({"kind": it2["kind"], "ref": it2["ref"], "title": it2["title"]})));
                        }
                    });
                    sec.append(&tile);
                    ids.push(tiles.len());
                    tiles.push((tile, format!("{} {} {name}", text_of(it, "title"), text_of(it, "note")).to_lowercase()));
                }
                list.append(&sec);
                sections.push((sec, ids));
            }
            if sections.is_empty() {
                list.append(&label("Нет данных."));
            }
            let scroll = ScrolledWindow::builder().child(&list).min_content_height(360).max_content_height(520).propagate_natural_height(true).build();
            b.append(&scroll);
            find.connect_changed(move |e| {
                let words = e.text().trim().to_lowercase();
                for (tile, text) in &tiles {
                    tile.set_visible(words.is_empty() || text.contains(&words));
                }
                for (sec, ids) in &sections {
                    sec.set_visible(ids.iter().any(|&i| tiles[i].0.is_visible()));
                }
            });
            find.grab_focus();
        });
    });
}

// --- страница
