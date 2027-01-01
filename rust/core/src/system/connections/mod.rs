pub mod servers;
pub mod tunnels;
use super::*;

impl System {
    /// Вызовы: сервера и туннели.
    pub(super) fn call_servers(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        log::trace!("core:system/connections::call_servers({})", [crate::journal::arg("method", &method)].join(", "));
        let s = |key: &str| text(a, key);
        let workspace = a.get("workspace").and_then(Value::as_str).unwrap_or_default();
        let done = Ok(Value::Null);
        let value = match method {
            "servers" => {
                // записи пространства (`space`): свои и старые, привязанные к папкам его проектов; иначе `workspace` как есть
                let space = a.get("space").and_then(Value::as_str).unwrap_or_default();
                let paths: Vec<String> = self.load_projects()?.into_iter().filter(|p| p.space.as_deref() == Some(space)).map(|p| p.path).collect();
                let mut many: Vec<&str> = Vec::new();
                if !space.is_empty() {
                    many.push(space);
                    many.extend(paths.iter().map(String::as_str));
                }
                if many.is_empty() {
                    many.push(workspace);
                }
                self.servers(&many)
            }
            "ssh_index" => {
                let servers: Vec<_> = self.load_servers()?.into_iter().filter(|s| !s.hidden).collect();
                Ok(json!({"servers": servers, "tunnels": self.load_tunnels()?}))
            }
            "server_save" => self.server_save(a, workspace),
            "server_hide" => self.server_hide(&s("server")?),
            "server_unhide" => {
                let server = s("server")?;
                let items: Vec<_> = self.load_servers()?.into_iter().filter(|x| !(x.workspace.is_empty() && x.server == server && x.hidden)).collect();
                self.save_servers(&items)?;
                done
            }
            "server_remove" => {
                let (server, name) = (s("server")?, s("name")?);
                let items: Vec<_> = self.load_servers()?.into_iter().filter(|x| x.workspace != workspace || (&x.server, &x.name) != (&server, &name)).collect();
                self.save_servers(&items)?;
                done
            }
            "server_check" => {
                let server = s("server")?;
                self.known(&server, workspace)?;
                let (state, text) = servers::check(&server);
                Ok(json!({"state": state, "text": text}))
            }
            "server_connect" => {
                let server = s("server")?;
                self.known(&server, workspace)?;
                servers::connect(&server);
                done
            }
            "tunnel_parse" => Ok(tunnels::parse(&s("text")?)
                .map(|p| json!({"kind": p.kind, "server": p.server, "port": p.port, "target": p.target, "skipped": p.skipped}))
                .unwrap_or(Value::Null)),
            "tunnel_save" => self.tunnel_save(a, workspace),
            "tunnel_remove" => {
                let id = s("id")?;
                tunnels::stop(&self.tunnel(&id, workspace)?);
                let items: Vec<_> = self.load_tunnels()?.into_iter().filter(|t| t.id != id || t.workspace != workspace).collect();
                self.save_tunnels(&items)?;
                done
            }
            "tunnel_toggle" => self.tunnel_toggle(&s("id")?, workspace),
            "tunnel_terminal" => self.tunnel_terminal(&s("id")?, workspace),
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    // --- серверы и туннели ---

    /// Серверы и туннели одной папки проекта. Пустая папка означает старые непривязанные записи.
    fn servers(&self, workspaces: &[&str]) -> Result<Value> {
        log::trace!("core:system/connections::servers({})", [crate::journal::arg("workspaces", &workspaces)].join(", "));
        let mine = self.load_servers()?;
        let own: Vec<Value> = mine
            .iter()
            .filter(|s| !s.hidden && workspaces.contains(&s.workspace.as_str()))
            .map(|s| {
                let mut o = to_obj(s);
                o.insert("own".into(), true.into());
                o.insert("command".into(), format!("ssh {}", servers::destination(&s.server)).into());
                Value::Object(o)
            })
            .collect();
        let hidden: Vec<Value> =
            mine.iter().filter(|s| s.hidden && workspaces.contains(&s.workspace.as_str())).map(|s| json!({"name": s.name, "server": s.server})).collect();
        let errors = self.errors.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let lines: Vec<Value> = self
            .load_tunnels()?
            .into_iter()
            .filter(|t| workspaces.contains(&t.workspace.as_str()))
            .map(|t| {
                let (mut state, mut text) = tunnels::status(&t);
                if state == "off" {
                    if let Some(error) = errors.get(&t.id) {
                        (state, text) = ("error".into(), error.clone());
                    }
                }
                let mut o = to_obj(&t);
                o.insert("state".into(), state.into());
                o.insert("text".into(), text.into());
                o.insert("describe".into(), tunnels::describe(&t).into());
                o.insert("command".into(), tunnels::command(&t, &["-N".to_string()]).join(" ").into());
                Value::Object(o)
            })
            .collect();
        Ok(json!({"servers": own, "tunnels": lines, "hidden": hidden, "workspace": workspaces.first().copied().unwrap_or_default()}))
    }

    /// Сохранить сервер (адрес user@host, имя, заметка, теги); `old` — прежний адрес при переименовании.
    fn server_save(&self, args: &Obj, workspace: &str) -> Result<Value> {
        log::trace!("core:system/connections::server_save({})", [crate::journal::arg("workspace", &workspace)].join(", "));
        self.known_workspace(workspace)?;
        let name = text(args, "name")?;
        let address = servers::address(&text(args, "server")?);
        if address.is_empty() {
            return Err(Problem::new("Адрес: user@host, user@host:2222 или команда ssh"));
        }

        let mut items = self.load_servers()?;
        let old = text_or(args, "old", "");
        let at = items.iter().position(|s| s.workspace == workspace && s.server == old);
        if !workspace.is_empty() && !old.is_empty() && at.is_none() {
            return Err(Problem::new("Сервер не найден в этом пространстве"));
        }
        if items.iter().enumerate().any(|(i, s)| Some(i) != at && !s.hidden && s.workspace == workspace && s.server == address) {
            return Err(Problem::new("Этот адрес уже добавлен"));
        }
        // теги не заданы — остаются прежние
        let kept = at.map(|i| items[i].tags.clone()).unwrap_or_default();
        let item = servers::Server {
            name: if name.trim().is_empty() { address.clone() } else { name.trim().to_string() },
            server: address.clone(),
            note: text_or(args, "note", "").trim().to_string(),
            tags: opt(args, "tags").map(norm_tags).unwrap_or(kept),
            workspace: workspace.into(),
            hidden: false,
        };
        match at {
            None => {
                items.push(item);
                // правка имени из ~/.ssh/config: прежняя строка убирается из списка, сам файл не трогаем
                if workspace.is_empty() && !old.is_empty() && old != address && servers::from_config(&self.home).contains(&old) {
                    items.push(servers::Server { name: old.clone(), note: String::new(), server: old, tags: vec![], workspace: String::new(), hidden: true });
                }
            }
            Some(i) => items[i] = item,
        }
        self.save_servers(&items)?;
        Ok(Value::Null)
    }

    /// Убирает из списка хост из ~/.ssh/config; сам файл остаётся как был.
    fn server_hide(&self, server: &str) -> Result<Value> {
        log::trace!("core:system/connections::server_hide({})", [crate::journal::arg("server", &server)].join(", "));
        if !servers::from_config(&self.home).iter().any(|n| n == server) {
            return Err(Problem::new("Такого хоста нет в ~/.ssh/config"));
        }

        let mut items: Vec<_> = self.load_servers()?.into_iter().filter(|s| !s.workspace.is_empty() || s.server != server).collect();
        items.push(servers::Server { name: server.into(), note: String::new(), server: server.into(), tags: vec![], workspace: String::new(), hidden: true });
        self.save_servers(&items)?;
        Ok(Value::Null)
    }

    /// Проверка, что сервер есть среди своих или в ssh-конфиге.
    fn known(&self, server: &str, workspace: &str) -> Result<()> {
        log::trace!("core:system/connections::known({})", [crate::journal::arg("server", &server), crate::journal::arg("workspace", &workspace)].join(", "));
        let mine = self.load_servers()?;
        if !mine.iter().any(|s| !s.hidden && s.workspace == workspace && s.server == server)
            && !(workspace.is_empty() && servers::from_config(&self.home).iter().any(|n| n == server))
        {
            return Err(Problem::new("Сервер не найден в списке"));
        }
        Ok(())
    }

    /// Туннель по ключу или ошибка «Туннель не найден».
    fn tunnel(&self, key: &str, workspace: &str) -> Result<tunnels::Tunnel> {
        log::trace!("core:system/connections::tunnel({})", [crate::journal::arg("key", &key), crate::journal::arg("workspace", &workspace)].join(", "));
        self.load_tunnels()?.into_iter().find(|t| t.id == key && t.workspace == workspace).ok_or_else(|| Problem::new("Туннель не найден"))
    }

    fn known_workspace(&self, workspace: &str) -> Result<()> {
        log::trace!("core:system/connections::known_workspace({})", [crate::journal::arg("workspace", &workspace)].join(", "));
        // воркспейс записи: пространство (новые записи) или папка проекта (старые)
        let in_space = || -> Result<bool> {
            let Some(bytes) = self.repository.get(&Key::Spaces)? else { return Ok(false) };
            Ok(serde_json::from_slice::<Vec<Value>>(&bytes)?.iter().any(|x| x["id"] == workspace))
        };
        if workspace.is_empty() || self.load_projects()?.iter().any(|p| p.path == workspace) || in_space()? {
            Ok(())
        } else {
            Err(Problem::new("Пространство не найдено"))
        }
    }

    /// Создать или изменить SSH-туннель (имя, заметка, вид, порт, сервер, цель, теги); при изменении работающий туннель останавливается, настройки проверяются до записи.
    fn tunnel_save(&self, a: &Obj, workspace: &str) -> Result<Value> {
        log::trace!("core:system/connections::tunnel_save({})", [crate::journal::arg("workspace", &workspace)].join(", "));
        self.known_workspace(workspace)?;

        let old = text_or(a, "old", "");
        let kind = text_or(a, "kind", "L");
        let mut items = self.load_tunnels()?;
        let before = items.iter().find(|t| t.id == old && t.workspace == workspace);
        if !old.is_empty() && before.is_none() {
            return Err(Problem::new("Туннель не найден"));
        }
        let item = tunnels::Tunnel {
            id: if old.is_empty() { crate::store::new_id()[..8].to_string() } else { old.clone() },
            name: text(a, "name")?.trim().to_string(),
            note: text_or(a, "note", "").trim().to_string(),
            kind: kind.clone(),
            server: text(a, "server")?.trim().to_string(),
            port: pystr(need(a, "port")?).trim().to_string(),
            target: if kind == "D" { String::new() } else { text_or(a, "target", "").trim().to_string() },
            tags: opt(a, "tags").map(norm_tags).unwrap_or_else(|| before.map(|b| b.tags.clone()).unwrap_or_default()),
            workspace: workspace.into(),
        };
        if !tunnels::KINDS.iter().any(|(k, _)| *k == kind) {
            return Err(Problem::new("Неизвестный вид туннеля"));
        }
        let error = tunnels::problem(&item);
        if !error.is_empty() {
            return Err(Problem::new(error));
        }
        match items.iter().position(|t| t.id == item.id && t.workspace == workspace) {
            None => items.push(item),
            Some(i) => {
                tunnels::stop(&items[i]); // настройки изменились
                items[i] = item;
            }
        }
        self.save_tunnels(&items)?;
        Ok(Value::Null)
    }

    /// Включить туннель или выключить, если он уже работает или ждёт; причина неудачного запуска запоминается.
    fn tunnel_toggle(&self, id: &str, workspace: &str) -> Result<Value> {
        log::trace!("core:system/connections::tunnel_toggle({})", [crate::journal::arg("id", &id), crate::journal::arg("workspace", &workspace)].join(", "));
        let t = self.tunnel(id, workspace)?;
        let mut errors = self.errors.lock().unwrap_or_else(|e| e.into_inner());
        errors.remove(id);
        if matches!(tunnels::status(&t).0.as_str(), "on" | "wait") {
            tunnels::stop(&t);
        } else {
            let error = tunnels::start(&t);
            if !error.is_empty() {
                errors.insert(id.to_string(), error);
            }
        }
        Ok(Value::Null)
    }

    /// Остановить туннель и открыть то же подключение в терминале, чтобы ввести пароль или подтвердить ключ вручную.
    fn tunnel_terminal(&self, id: &str, workspace: &str) -> Result<Value> {
        log::trace!("core:system/connections::tunnel_terminal({})", [crate::journal::arg("id", &id), crate::journal::arg("workspace", &workspace)].join(", "));
        let t = self.tunnel(id, workspace)?;
        tunnels::stop(&t);
        let mut options = tunnels::ssh_options();
        if let Some(at) = options.iter().position(|o| o == "BatchMode=yes") {
            options.drain(at - 1..=at);
        }
        if proc::which("terminator").is_some() {
            let command = tunnels::command(&t, &options);
            let mut args = vec!["--no-dbus", "-x"];
            args.extend(command.iter().map(String::as_str));
            spawn("terminator", &args);
        }
        Ok(Value::Null)
    }
}

pub(crate) const REPLAYABLE: &[&str] = &["server_save"];
pub(super) const WRITES: &[&str] = &["server_hide", "server_unhide", "server_remove", "tunnel_remove", "tunnel_save"];
