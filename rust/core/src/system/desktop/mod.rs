pub mod controls;
pub mod disk;
pub mod health;
pub mod processes;
pub mod signals;
use super::*;

impl System {
    /// Вызовы: процессы, переключатели, значки и уведомления.
    pub(super) fn call_system(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        log::trace!("core:system/desktop::call_system({})", [crate::journal::arg("method", &method)].join(", "));
        let s = |key: &str| text(a, key);
        let done = Ok(Value::Null);
        let value = match method {
            "processes" => self.processes(),
            "disk" => Ok(crate::disk::report(&self.home)),
            "health" => Ok(crate::health::report()),
            "updates" => Ok(crate::health::updates()),
            "unit_restart" => crate::health::restart_user_unit(&s("name")?).map(|_| Value::Null).map_err(Problem),
            "end_process" => self.end_process(&s("name")?),
            "monitor" => {
                let program = if proc::which("btop").is_some() { "btop" } else { "htop" };
                if proc::which("terminator").is_some() && proc::which(program).is_some() {
                    spawn("terminator", &["-x", program]);
                }
                done
            }
            "controls" => Ok(self.controls()),
            "control_toggle" => {
                let (name, on) = (s("name")?, truthy(need(a, "on")?));
                if let Some(t) = controls::TOGGLES.iter().find(|t| t.name == name) {
                    let command = if on { t.on } else { t.off };
                    controls::run(command[0], &command[1..]);
                }
                done
            }
            "control_slide" => {
                let (name, value) = (s("name")?, to_int(need(a, "value")?)?);
                if let Some(sl) = controls::SLIDERS.iter().find(|x| x.name == name) {
                    (sl.write)(value.min(100).max(sl.low));
                }
                done
            }
            "media" => {
                let action = s("action")?;
                if ["previous", "play-pause", "next"].contains(&action.as_str()) {
                    controls::run("playerctl", &[&action]);
                }
                done
            }
            "launch" => {
                let name = s("name")?;
                if let Some((_, start)) = controls::launchers(&self.home).iter().find(|(label, _)| *label == name) {
                    controls::start(start);
                }
                done
            }
            "tray_icons" => Ok(self.tray_icons()),
            "tray_icon_set" => self.tray_icon_set(&text_or(a, "id", ""), &s("icon")?),
            "tray_icon_reset" => self.tray_icon_reset(&s("id")?),
            "notifications" => self.notifications(),
            // общая очередь уже занята в `call`: второй раз её брать нельзя, иначе вызов зависнет
            "notification_remove" => {
                let n = to_int(need(a, "n")?)?;
                let mut tray = self.tray_read();
                tray["items"] = Value::Array(tray["items"].as_array().cloned().unwrap_or_default().into_iter().filter(|i| i["n"] != n).collect());
                self.tray_write(&tray)?;
                done
            }
            "notifications_clear" => {
                let mut tray = self.tray_read();
                tray["items"] = json!([]);
                self.tray_write(&tray)?;
                let _ = proc::run(Command::new("makoctl").args(["dismiss", "-a"]), Duration::from_secs(3));
                done
            }
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    // --- процессы и переключатели ---

    /// Процессы, которые нельзя завершать из стола: сам стол и список processes::KEEP.
    fn keep(name: &str) -> bool {
        log::trace!("core:system/desktop::keep({})", [crate::journal::arg("name", &name)].join(", "));
        processes::KEEP.contains(&name) || matches!(name, "chernila-desk" | "chernila-backen" | "chernila-backend")
    }

    /// Процессы, сгруппированные по имени, с загрузкой процессора с прошлого замера; замер обновляется не чаще раза в секунду.
    fn processes(&self) -> Result<Value> {
        let current = processes::processes();
        let moment = Instant::now();
        let mut sample = self.sample.lock().unwrap_or_else(|e| e.into_inner());
        let seconds = moment.duration_since(sample.1).as_secs_f64();
        let mut groups = processes::summarize(&sample.0, &current, seconds);
        if seconds > 1.0 {
            *sample = (current, moment);
        }
        drop(sample);
        let meminfo = std::fs::read_to_string("/proc/meminfo")?;
        let info: HashMap<&str, u64> = meminfo
            .lines()
            .filter_map(|l| {
                let (k, v) = l.split_once(':')?;
                Some((k, v.split_whitespace().next()?.parse::<u64>().ok()? * 1024))
            })
            .collect();
        let total = info.get("MemTotal").copied().unwrap_or(0);
        let used = total.saturating_sub(info.get("MemAvailable").copied().unwrap_or(0));
        let cpu = groups.iter().map(|g| g.cpu).sum::<f64>().min(100.0);
        groups.sort_by(|a, b| (b.cpu, b.memory).partial_cmp(&(a.cpu, a.memory)).unwrap_or(std::cmp::Ordering::Equal));
        let mut top = groups.clone();
        top.sort_by_key(|a| std::cmp::Reverse(a.memory));
        let mut chosen: Vec<&processes::Group> = Vec::new();
        for g in groups.iter().take(40).chain(top.iter().take(40)) {
            if !chosen.iter().any(|c| c.name == g.name) {
                chosen.push(g);
            }
        }
        let list: Vec<Value> =
            chosen.iter().map(|g| json!({"name": g.name, "cpu": g.cpu, "memory": g.memory, "count": g.pids.len(), "keep": Self::keep(&g.name)})).collect();
        Ok(json!({"cpu": cpu, "used": used, "total": total, "groups": list}))
    }

    /// Завершить все процессы с таким именем; защищённые (keep) завершать нельзя.
    fn end_process(&self, name: &str) -> Result<Value> {
        log::trace!("core:system/desktop::end_process({})", [crate::journal::arg("name", &name)].join(", "));
        if Self::keep(name) {
            return Err(Problem::new("Эту программу удалить нельзя: без неё стол не работает"));
        }
        let pids: Vec<u32> = processes::processes().into_iter().filter(|(_, (n, _, _))| n == name).map(|(pid, _)| pid).collect();
        if pids.is_empty() {
            return Err(Problem::new("Уже завершено"));
        }
        processes::finish(name, &pids);
        Ok(Value::Null)
    }

    /// Состояния переключателей и ползунков и текущий трек плеера.
    fn controls(&self) -> Value {
        let playing = controls::output("playerctl", &["metadata", "--format", "{{title}}\n{{artist}}"]);
        let mut music: Vec<String> = playing.split('\n').map(String::from).collect();
        music.push(String::new());
        music.truncate(2);
        json!({
            "toggles": controls::TOGGLES.iter().map(|t| json!({"name": t.name, "on": (t.state)()})).collect::<Vec<_>>(),
            "sliders": controls::SLIDERS.iter().map(|s| json!({"name": s.name, "low": s.low, "value": (s.value)()})).collect::<Vec<_>>(),
            "music": music,
            "launchers": controls::launchers(&self.home).iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        })
    }

    // --- значки в панели (трее waybar): замены иконок лежат в отдельном файле, который подключён к конфигу waybar

    /// Файл замен значков трея для waybar: ~/.config/waybar/chernila-tray.jsonc.
    fn bar_file(&self) -> PathBuf {
        self.home.join(".config/waybar/chernila-tray.jsonc")
    }

    /// Прочитать замены значков из файла waybar (строки-комментарии отбрасываются).
    fn bar_read(&self) -> Vec<(String, String)> {
        let Ok(text) = std::fs::read_to_string(self.bar_file()) else { return vec![] };
        let body: String = text.split_inclusive('\n').filter(|l| !l.trim_start().starts_with("//")).collect();
        match serde_json::from_str::<Value>(&body).ok().and_then(|v| v["tray"]["icons"].as_object().cloned()) {
            Some(icons) => icons.iter().map(|(k, v)| (k.clone(), pystr(v))).collect(),
            None => vec![],
        }
    }

    /// Подключён ли этот файл в конфиге waybar.
    fn bar_included(&self) -> bool {
        std::fs::read_to_string(self.home.join(".config/waybar/config.jsonc")).is_ok_and(|t| t.contains("chernila-tray.jsonc"))
    }

    /// Записать замены значков в файл waybar; файл целиком принадлежит столу.
    fn bar_write(&self, icons: &[(String, String)]) -> Result<()> {
        let path = self.bar_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let map: Obj = icons.iter().map(|(k, v)| (k.clone(), Value::from(v.clone()))).collect();
        let body = to_text_indent(&json!({"tray": {"icons": map}}), b"    ")?;
        std::fs::write(
            &path,
            format!(
                "// chernila: замены значков в трее, файл переписывает «Рабочий стол» (Настройки → Значки в панели)\n{}",
                body.trim_end_matches('\n').to_string() + "\n"
            ),
        )?;
        log::info!("tray icons written: {} replacements", icons.len());
        if self.bar_included() {
            let _ = proc::run(Command::new("pkill").args(["-SIGUSR2", "-x", "waybar"]), Duration::from_secs(3)); // waybar перечитывает конфиг
            log::debug!("waybar asked to reload its config");
        }
        Ok(())
    }

    /// Вызвать `busctl --user` с ограничением в 3 секунды; пустая строка, если ответа нет.
    fn bus(args: &[&str]) -> String {
        log::trace!("core:system/desktop::bus({})", [crate::journal::arg("args", &args)].join(", "));
        let mut all = vec!["--user"];
        all.extend(args);
        match proc::run(Command::new("busctl").args(&all), Duration::from_secs(3)) {
            Ok(Some(out)) => out.stdout,
            Ok(None) | Err(_) => {
                log::warn!("busctl {}: no reply", args.iter().take(2).copied().collect::<Vec<_>>().join(" "));
                String::new()
            }
        }
    }

    /// Что сейчас лежит в трее: [{id, title, native}] (по данным StatusNotifier).
    fn bar_live(&self) -> Vec<Obj> {
        let listed = Self::bus(&[
            "get-property",
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
            "RegisteredStatusNotifierItems",
        ]);
        let mut found = Vec::new();
        for entry in QUOTED.captures_iter(&listed).flatten().map(|c| c[1].to_string()) {
            let (dest, rest) = entry.split_once('/').map(|(d, r)| (d.to_string(), r.to_string())).unwrap_or((entry.clone(), String::new()));
            let path = if rest.is_empty() { "/StatusNotifierItem".to_string() } else { format!("/{rest}") };
            let prop = |name: &str| {
                let out = Self::bus(&["get-property", &dest, &path, "org.kde.StatusNotifierItem", name]);
                LAST_QUOTED.captures(&out).ok().flatten().map(|c| c[1].to_string()).unwrap_or_default()
            };
            let (id, title, native) = (prop("Id"), prop("Title"), prop("IconName"));
            if !id.is_empty() {
                let mut o = Obj::new();
                o.insert("title".into(), if title.is_empty() { id.clone() } else { title }.into());
                o.insert("id".into(), id.into());
                o.insert("native".into(), native.into());
                found.push(o);
            }
        }
        // порядок полей как в Python: id, title, native
        found
            .into_iter()
            .map(|o| {
                let mut r = Obj::new();
                for k in ["id", "title", "native"] {
                    r.insert(k.into(), o[k].clone());
                }
                r
            })
            .collect()
    }

    /// Приложения в трее: запущенные сейчас и те, у кого есть замена значка; с заменой, признаком «запущено», библиотекой своих значков и сведениями о файле waybar.
    fn tray_icons(&self) -> Value {
        let own = self.bar_read();
        let live = self.bar_live();
        let seen: HashSet<String> = live.iter().map(|i| i["id"].as_str().unwrap_or("").to_string()).collect();
        let mut items: Vec<Value> = live
            .into_iter()
            .map(|mut item| {
                let id = item["id"].as_str().unwrap_or("").to_string();
                item.insert("icon".into(), own.iter().find(|(k, _)| *k == id).map(|(_, v)| v.clone()).unwrap_or_default().into());
                item.insert("running".into(), true.into());
                Value::Object(item)
            })
            .collect();
        items.extend(own.iter().filter(|(k, _)| !seen.contains(k)).map(|(k, v)| json!({"id": k, "title": k, "native": "", "icon": v, "running": false})));
        let folder = self.home.join(".config/sway/chernila/icons");
        let mut library: Vec<String> = std::fs::read_dir(&folder)
            .map(|r| {
                r.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| ICON_EXT.contains(&format!(".{}", x.to_string_lossy()).as_str())))
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        library.sort();
        json!({"items": items, "library": library, "included": self.bar_included(), "file": self.bar_file().to_string_lossy()})
    }

    /// Проверить значок: путь к файлу (png, svg, xpm) или имя из темы.
    fn icon_value(&self, icon: &str) -> Result<String> {
        log::trace!("core:system/desktop::icon_value({})", [crate::journal::arg("icon", &icon)].join(", "));
        let icon = icon.trim();
        if icon.is_empty() {
            return Err(Problem::new("Укажите файл с картинкой или имя иконки из темы"));
        }
        if icon.contains('/') || icon.starts_with('~') {
            let path = projects::abspath(icon, &self.home);
            let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
            if !path.is_file() || !ICON_EXT.contains(&ext.as_str()) {
                return Err(Problem::new("Нужен существующий файл .png, .svg или .xpm"));
            }
            return Ok(path.to_string_lossy().into_owned());
        }
        if !ICON_NAME.is_match(icon).unwrap_or(false) {
            return Err(Problem::new("Имя иконки: буквы, цифры, точка и дефис"));
        }
        Ok(icon.to_string())
    }

    /// Задать замену значка приложения в трее.
    fn tray_icon_set(&self, id: &str, icon: &str) -> Result<Value> {
        log::trace!("core:system/desktop::tray_icon_set({})", [crate::journal::arg("id", &id), crate::journal::arg("icon", &icon)].join(", "));
        if !APP_ID.is_match(id).unwrap_or(false) {
            return Err(Problem::new("Неизвестное приложение"));
        }
        let value = self.icon_value(icon)?;
        let mut icons = self.bar_read();
        match icons.iter_mut().find(|(k, _)| k == id) {
            Some(entry) => entry.1 = value,
            None => icons.push((id.to_string(), value)),
        }
        self.bar_write(&icons)?;
        Ok(Value::Null)
    }

    /// Убрать замену значка приложения.
    fn tray_icon_reset(&self, id: &str) -> Result<Value> {
        log::trace!("core:system/desktop::tray_icon_reset({})", [crate::journal::arg("id", &id)].join(", "));
        let mut icons = self.bar_read();
        let before = icons.len();
        icons.retain(|(k, _)| k != id);
        if icons.len() != before {
            self.bar_write(&icons)?;
        }
        Ok(Value::Null)
    }

    // --- трей уведомлений: журнал того, что показал mako (у него самого история короткая и без времени)

    /// Файл журнала уведомлений рядом с конфигом стола.
    fn tray_file(&self) -> PathBuf {
        crate::config::config_file().with_file_name("notifications.json")
    }

    /// Список уведомлений от mako (`makoctl list` или `history`); пустой, если mako не отвечает.
    fn mako(command: &str) -> Vec<Value> {
        log::trace!("core:system/desktop::mako({})", [crate::journal::arg("command", &command)].join(", "));
        match proc::run(Command::new("makoctl").args([command, "-j"]), Duration::from_secs(3)) {
            Ok(Some(out)) => serde_json::from_str::<Value>(&out.stdout).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default(),
            _ => {
                log::warn!("makoctl {command}: no reply");
                vec![]
            }
        }
    }

    /// Прочитать журнал уведомлений; нет файла — пустой журнал.
    fn tray_read(&self) -> Value {
        match std::fs::read_to_string(self.tray_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            Some(v) if v.is_object() => v,
            _ => json!({"last": 0, "next": 1, "items": []}),
        }
    }

    /// Записать журнал уведомлений.
    fn tray_write(&self, tray: &Value) -> Result<()> {
        log::trace!("core:system/desktop::tray_write({})", [crate::journal::arg_json("tray", tray)].join(", "));
        let path = self.tray_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, crate::config::to_text_spaced(tray)? + "\n")?;
        Ok(())
    }

    /// Дописать в свой журнал новые уведомления из mako (хранится TRAY_LIMIT последних) и вернуть журнал, новые сверху. Номер последнего учтённого запоминается; если mako перезапускали и нумерация пошла заново, счёт сбрасывается.
    fn notifications(&self) -> Result<Value> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut tray = self.tray_read();
        let first = !self.tray_file().exists();
        let mut seen: Vec<(i64, Value)> = Vec::new();
        for item in Self::mako("list").into_iter().chain(Self::mako("history")) {
            if let Some(id) = item["id"].as_i64() {
                seen.retain(|(i, _)| *i != id);
                seen.push((id, item));
            }
        }
        seen.sort_by_key(|(i, _)| *i);
        let newest = seen.last().map(|(i, _)| *i);
        if newest.is_some_and(|n| n < tray["last"].as_i64().unwrap_or(0)) {
            tray["last"] = 0.into(); // mako перезапускали: номера пошли заново
        }
        let last = tray["last"].as_i64().unwrap_or(0);
        let fresh: Vec<&Value> = seen.iter().filter(|(i, _)| *i > last).map(|(_, v)| v).collect();
        let when = if first { Value::Null } else { Local::now().format("%Y-%m-%dT%H:%M:%S").to_string().into() };
        let mut next = tray["next"].as_i64().unwrap_or(1);
        let mut items = tray["items"].as_array().cloned().unwrap_or_default();
        let field = |item: &Value, key: &str| item.get(key).filter(|v| truthy(v)).map(pystr).unwrap_or_default();
        for item in &fresh {
            items.push(json!({"n": next, "app": field(item, "app_name"), "summary": field(item, "summary"), "body": field(item, "body").trim(),
                              "urgency": field(item, "urgency"), "time": when}));
            next += 1;
        }
        if !fresh.is_empty() {
            tray["last"] = newest.unwrap_or(0).into();
            tray["next"] = next.into();
            let keep_from = items.len().saturating_sub(TRAY_LIMIT);
            tray["items"] = Value::Array(items.split_off(keep_from));
            self.tray_write(&tray)?;
        }
        Ok(json!({"items": tray["items"].as_array().cloned().unwrap_or_default().into_iter().rev().collect::<Vec<_>>()}))
    }

    // --- срочное ---

    /// board — дела всех пространств; возвращает напоминания, которые пора показать сейчас, и помечает их доставленными.
    pub fn reminders(&self, board: &[Value]) -> Result<Vec<Value>> {
        log::trace!("core:system/desktop::reminders({})", [crate::journal::arg("board", &board)].join(", "));
        let found = crate::reminders::due(board, &crate::reminders::ledger_path(), chrono::Local::now().naive_local(), chrono::Utc::now().timestamp())?;
        Ok(found.iter().map(crate::reminders::Reminder::to_value).collect())
    }

    /// Уведомления показаны: напоминания с этими ключами больше не возвращаются.
    pub fn reminders_ack(&self, keys: &[Value]) -> Result<()> {
        log::trace!("core:system/desktop::reminders_ack({})", [crate::journal::arg("keys", &keys)].join(", "));
        let keys: Vec<String> = keys.iter().filter_map(|k| k.as_str().map(str::to_owned)).collect();
        crate::reminders::acknowledge(&crate::reminders::ledger_path(), &keys, chrono::Utc::now().timestamp())
    }

    /// board — дела всех пространств; возвращает [{level, key, title, why, kind, data}].
    pub fn signals(&self, board: &[Value]) -> Vec<Value> {
        log::trace!("core:system/desktop::signals({})", [crate::journal::arg("board", &board)].join(", "));
        let at = now();
        let mut state = signals::read_system(&self.home, self.load_tunnels().unwrap_or_default());
        let temp_hot = state.temp.unwrap_or(0) >= 85;
        let count = if temp_hot {
            self.hot.fetch_add(1, Ordering::SeqCst) + 1
        } else {
            self.hot.store(0, Ordering::SeqCst);
            0
        };
        state.hot = count >= 6;
        state.work = self.load_work().unwrap_or_default();
        // у дела без часа срок — конец дня
        let dated: Vec<Value> = board
            .iter()
            .filter(|t| truthy(&t["due"]))
            .map(|t| {
                let mut t = t.clone();
                let due = t["due"].as_str().unwrap_or("").to_string();
                t["due"] = if due.contains('T') { due } else { format!("{due}T23:59") }.into();
                t
            })
            .collect();
        signals::signals(&dated, &state, at)
            .into_iter()
            .map(|s| {
                let mut item = json!({"level": s.level, "key": s.key, "title": s.title, "why": s.why, "kind": s.kind.name()});
                match &s.kind {
                    signals::Kind::Task(t) => item["data"] = json!({"space": t["space"], "id": t["id"]}),
                    signals::Kind::Tunnel(workspace) => item["data"] = json!({"workspace": workspace}),
                    _ => {}
                }
                item
            })
            .collect()
    }
}
