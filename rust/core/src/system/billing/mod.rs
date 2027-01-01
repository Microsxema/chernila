pub mod work;
use super::*;

impl System {
    /// Вызовы: клиенты, часы и счета.
    pub(super) fn call_work(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        log::trace!("core:system/billing::call_work({})", [crate::journal::arg("method", &method)].join(", "));
        let s = |key: &str| text(a, key);
        let done = Ok(Value::Null);
        let value = match method {
            "work" => self.work(),
            "client_add" => {
                let text = s("text")?;
                let client = self.change(|d| Ok(work::add_client(d, &text)))?;
                match client {
                    Some(c) => Ok(c["id"].clone()),
                    None => Err(Problem::new("Укажите название клиента и ставку в час, например «ООО Пример 2000 ₽»")),
                }
            }
            "client_remove" => {
                let client = s("client")?;
                self.change(|d| {
                    if d.entries.iter().any(|e| e["client"] == client.as_str()) {
                        return Err(Problem::new("У клиента есть часы: удаление отменено"));
                    }
                    d.clients.retain(|c| c["id"] != client.as_str());
                    Ok(())
                })?;
                done
            }
            "timer_start" => {
                let (client, note) = (s("client")?, text_or(a, "note", ""));
                self.change(|d| {
                    let c = client_of(d, &client)?;
                    work::start(d, &c, &note, now(), &[]);
                    Ok(())
                })?;
                done
            }
            "timer_stop" => {
                self.change(|d| {
                    work::stop(d, now());
                    Ok(())
                })?;
                done
            }
            "hours_log" => {
                let (client, text) = (s("client")?, s("text")?);
                self.change(|d| {
                    let c = client_of(d, &client)?;
                    if !work::log(d, &c, &text, now()) {
                        return Err(Problem::new("Начните с часов: «1.5 что сделано», «1:30» или «45м»"));
                    }
                    Ok(())
                })?;
                done
            }
            "entry_remove" => {
                let id = s("id")?;
                self.change(|d| {
                    d.entries.retain(|e| e["id"] != id.as_str() || truthy(&e["invoice"]));
                    Ok(())
                })?;
                done
            }
            "invoice" => {
                let (client, folder) = (s("client")?, self.file("invoices"));
                let made = self.change(|d| {
                    let c = client_of(d, &client)?;
                    work::invoice_with(d, &c, now(), &folder, |name, text| self.repository.writer()?.put(&Key::Invoice(name.into()), text.as_bytes()))
                })?;
                made.map(|m| m["file"].clone()).ok_or_else(|| Problem::new("Нет завершённых часов без счёта"))
            }
            "invoice_paid" => {
                let id = s("id")?;
                self.change(|d| {
                    for item in d.invoices.iter_mut().filter(|i| i["id"] == id.as_str() && !truthy(&i["paid"])) {
                        item["paid"] = Local::now().format("%Y-%m-%d").to_string().into();
                    }
                    Ok(())
                })?;
                done
            }
            "invoice_cancel" => {
                let id = s("id")?;
                self.change(|d| {
                    work::cancel_invoice(d, &id);
                    Ok(())
                })?;
                done
            }
            "invoice_open" => self.invoice_open(&s("id")?),
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    // --- часы и счета ---

    /// Учёт работы: клиенты с итогами, записи часов, счета.
    fn work(&self) -> Result<Value> {
        let data = self.load_work()?;
        let at = now();
        let spent = |e: &Value| work::clock(work::hours(e, at));
        let clients: Vec<Value> = data
            .clients
            .iter()
            .map(|c| {
                let mut o = c.as_object().cloned().unwrap_or_default();
                o.extend(work::totals(&data, c, at));
                o.insert("used".into(), data.entries.iter().any(|e| e["client"] == c["id"]).into());
                Value::Object(o)
            })
            .collect();
        let mut sorted: Vec<&Value> = data.entries.iter().collect();
        sorted.sort_by(|a, b| b["start"].as_str().cmp(&a["start"].as_str()));
        let entries: Vec<Value> = sorted
            .into_iter()
            .take(200)
            .map(|e| {
                let mut o = e.as_object().cloned().unwrap_or_default();
                o.insert("spent".into(), spent(e).into());
                Value::Object(o)
            })
            .collect();
        let running = work::running(&data).map(|e| {
            let mut o = e.as_object().cloned().unwrap_or_default();
            o.insert("spent".into(), spent(e).into());
            Value::Object(o)
        });
        Ok(json!({"clients": clients, "entries": entries, "invoices": data.invoices.iter().rev().collect::<Vec<_>>(), "running": running}))
    }

    /// Прочитать work.json, применить действие и записать обратно.
    pub(super) fn change<T>(&self, action: impl FnOnce(&mut work::Work) -> Result<T>) -> Result<T> {
        let mut data = self.load_work()?;
        let result = action(&mut data)?;
        self.save_work(&data)?;
        Ok(result)
    }

    /// Открыть счёт; только свои .md-файлы из папок счетов, чужие пути отклоняются.
    fn invoice_open(&self, id: &str) -> Result<Value> {
        log::debug!("core:system/billing::invoice_open({})", [crate::journal::arg("id", &id)].join(", "));
        let data = self.load_work()?;
        let path = data.invoices.iter().find(|i| i["id"] == id).and_then(|b| b["file"].as_str()).map(PathBuf::from);
        // открываем только свои .md: список мог прийти из репозитория
        let allowed: Vec<PathBuf> = [self.file("invoices"), self.home.join("Documents/chernila-счета")].iter().filter_map(|p| p.canonicalize().ok()).collect();
        let ok = path.as_ref().is_some_and(|p| {
            p.extension().is_some_and(|e| e == "md")
                && p.is_file()
                && p.canonicalize().ok().and_then(|r| r.parent().map(Path::to_path_buf)).is_some_and(|d| allowed.contains(&d))
        });
        if !ok {
            return Err(Problem::new("Файл счёта не найден"));
        }
        spawn("xdg-open", &[&path.unwrap().to_string_lossy()]);
        Ok(Value::Null)
    }
}

pub(crate) const REPLAYABLE: &[&str] = &["client_add", "timer_start", "timer_stop", "hours_log", "invoice", "invoice_paid"];
pub(super) const WRITES: &[&str] = &["entry_remove", "client_remove", "invoice_cancel"];
