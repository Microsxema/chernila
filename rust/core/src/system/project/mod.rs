pub mod launchers;
pub mod projects;
use super::*;

impl System {
    /// Вызовы: проекты и задачи для агентов.
    pub(super) fn call_projects(&self, method: &str, a: &Obj) -> Result<Option<Value>> {
        log::trace!("core:system/project::call_projects({})", [crate::journal::arg("method", &method)].join(", "));
        let s = |key: &str| text(a, key);
        let done = Ok(Value::Null);
        let value = match method {
            "projects" => self.projects(),
            "project_add" => self.project_add(&s("path")?, &text_or(a, "name", ""), &text_or(a, "space", ""), a.get("tags"), a.get("launchers")),
            "project_remove" => {
                let path = s("path")?;
                let items: Vec<_> = self.load_projects()?.into_iter().filter(|p| p.path != path).collect();
                self.save_projects(&items)?; // сама папка остаётся
                done
            }
            "project_space" => {
                let (path, space) = (s("path")?, s("space")?);
                let mut items = self.load_projects()?;
                items.iter_mut().filter(|p| p.path == path).for_each(|p| p.space = Some(space.clone()));
                self.save_projects(&items)?;
                done
            }
            "project_move" => {
                let (path, down) = (s("path")?, s("dir")? == "down");
                let mut items = self.load_projects()?;
                if projects::shift(&mut items, &path, down) {
                    self.save_projects(&items)?;
                }
                done
            }
            "project_edit" => self.project_edit(a),
            "project_tags" => {
                let (path, tags) = (s("path")?, norm_tags(need(a, "tags")?));
                let mut items = self.load_projects()?;
                items.iter_mut().filter(|p| p.path == path).for_each(|p| p.tags = tags.clone());
                self.save_projects(&items)?;
                done
            }
            "tag_rename_system" => Ok(self.tag_rename_system(&s("old")?, &s("new")?)?.into()),
            "project_open" => self.project_open(&s("path")?, &s("what")?),
            "project_launchers_save" => {
                self.set_launchers(&s("path")?, Some(project_launchers(need(a, "items")?)?))?;
                done
            }
            "project_launchers_reset" => {
                self.set_launchers(&s("path")?, None)?;
                done
            }
            "ask" => self.ask(&s("who")?, &s("space")?, &s("task")?),
            _ => return Ok(None),
        }?;
        Ok(Some(value))
    }

    // --- проекты ---

    /// Список проектов с приложениями, которыми их можно открыть (зависит от установленных программ).
    fn projects(&self) -> Result<Value> {
        let home = self.home.to_string_lossy().into_owned();
        let defaults = launchers::effective(None, &self.home);
        let items: Vec<Value> = self
            .load_projects()?
            .into_iter()
            .map(|p| {
                let list = p.launchers.as_deref().unwrap_or(&defaults);
                let mut o = to_obj(&p);
                o.insert("short".into(), p.path.replacen(&home, "~", 1).into());
                o.insert("exists".into(), Path::new(&p.path).is_dir().into());
                // ветка git, если папка проекта — репозиторий
                o.insert("branch".into(), projects::branch(Path::new(&p.path)).into());
                // свои кнопки проекта (или стандартные), их названия и признак «заданы вручную»
                o.insert("apps".into(), list.iter().map(|l| l.title.as_str()).collect::<Vec<_>>().into());
                o.insert("custom".into(), p.launchers.is_some().into());
                o.insert("launchers".into(), json!(list));
                Value::Object(o)
            })
            .collect();
        Ok(json!({ "items": items, "launcher_options": defaults, "launcher_extra_options": launchers::extra_options(&defaults) }))
    }

    /// Записать свои кнопки проекта (None — вернуть стандартные).
    fn set_launchers(&self, path: &str, list: Option<Vec<launchers::Launcher>>) -> Result<()> {
        log::debug!("core:system/project::set_launchers({})", [crate::journal::arg("path", &path)].join(", "));
        let mut items = self.load_projects()?;
        let project = items.iter_mut().find(|p| p.path == path).ok_or_else(|| Problem::new("Проекта нет в списке"))?;
        project.launchers = list;
        self.save_projects(&items)
    }

    /// Правка проекта: папка, название, теги; кнопки запуска меняются, только если ключ `launchers` передан (null возвращает стандартный набор).
    fn project_edit(&self, a: &Obj) -> Result<Value> {
        let path = text(a, "path")?;

        let mut items = self.load_projects()?;
        let index = items.iter().position(|p| p.path == path).ok_or_else(|| Problem::new("Проекта нет в списке"))?;
        let wanted = text_or(a, "new_path", "");
        let full = if wanted.trim().is_empty() { path.clone() } else { projects::abspath(wanted.trim(), &self.home).to_string_lossy().into_owned() };
        if full != path && items.iter().any(|p| p.path == full) {
            return Err(Problem::new("Такая папка уже есть в проектах"));
        }
        let launchers = match a.get("launchers") {
            Some(v) if !v.is_null() => Some(Some(project_launchers(v)?)),
            Some(_) => Some(None),
            None => None,
        };
        let project = &mut items[index];
        project.path = full;
        if let Some(name) = a.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) {
            project.name = name.to_string();
        }
        if let Some(tags) = a.get("tags") {
            project.tags = norm_tags(tags);
        }
        if let Some(list) = launchers {
            project.launchers = list;
        }
        self.save_projects(&items)?;
        Ok(Value::Null)
    }

    /// Добавить папку в проекты; при заданном пространстве сразу привязывает к нему.
    /// Папка, которая уже есть в общем списке без пространства, привязывается к этому; чужую не трогает.
    fn project_add(&self, path: &str, name: &str, space: &str, tags: Option<&Value>, launcher_choice: Option<&Value>) -> Result<Value> {
        log::trace!(
            "core:system/project::project_add({})",
            [crate::journal::arg("path", &path), crate::journal::arg("name", &name), crate::journal::arg("space", &space)].join(", ")
        );
        let launchers = launcher_choice.filter(|choice| !choice.is_null()).map(project_launchers).transpose()?;
        let add_tags = |project: &mut projects::Project| {
            if let Some(tags) = tags {
                let mut all = project.tags.clone();
                all.extend(norm_tags(tags));
                project.tags = norm_tags(&json!(all));
            }
        };

        let mut items = self.load_projects()?;
        let full = projects::abspath(path.trim(), &self.home).to_string_lossy().into_owned();
        if let (false, Some(known)) = (space.is_empty() || path.trim().is_empty(), items.iter_mut().find(|p| p.path == full)) {
            return match known.space.as_deref() {
                None | Some("") => {
                    known.space = Some(space.to_string());
                    add_tags(known);
                    if launcher_choice.is_some() {
                        known.launchers = launchers;
                    }
                    self.save_projects(&items)?;
                    Ok(Value::Null)
                }
                Some(s) if s == space => Err(Problem::new("эта папка уже есть в этом пространстве")),
                Some(_) => Err(Problem::new("эта папка уже есть в другом пространстве")),
            };
        }
        let mut project = projects::new_project(&self.home, &items, path, name)?;
        add_tags(&mut project);
        project.space = (!space.is_empty()).then(|| space.to_string());
        project.launchers = launchers;
        items.push(project);
        self.save_projects(&items)?;
        Ok(Value::Null)
    }

    /// Тег в проектах, серверах, туннелях, клиентах и часах (стол с задачами и заметками переименовывает хранилище).
    fn tag_rename_system(&self, old: &str, new: &str) -> Result<usize> {
        log::debug!("core:system/project::tag_rename_system({})", [crate::journal::arg("old", &old), crate::journal::arg("new", &new)].join(", "));
        let (old, new) = tag_pair(old, new)?;
        let mut changed = 0;
        let mut items = self.load_projects()?;
        let n = items.iter_mut().map(|p| swap_in(&mut p.tags, &old, &new)).filter(|hit| *hit).count();
        if n > 0 {
            self.save_projects(&items)?;
            changed += n;
        }
        let mut items = self.load_servers()?;
        let n = items.iter_mut().map(|p| swap_in(&mut p.tags, &old, &new)).filter(|hit| *hit).count();
        if n > 0 {
            self.save_servers(&items)?;
            changed += n;
        }
        let mut items = self.load_tunnels()?;
        let n = items.iter_mut().map(|p| swap_in(&mut p.tags, &old, &new)).filter(|hit| *hit).count();
        if n > 0 {
            self.save_tunnels(&items)?;
            changed += n;
        }
        let counted = self.change(|d| {
            let mut n = 0;
            for client in d.clients.iter_mut().filter(|c| c["tag"] == old.as_str()) {
                client["tag"] = new.clone().into();
                n += 1;
            }
            Ok(n + crate::text::swap_tag(&mut d.entries, &old, &new))
        })?;
        Ok(changed + counted)
    }

    /// Открыть проект в терминале, файловом менеджере или IDE; папка должна быть в списке проектов.
    fn project_open(&self, path: &str, what: &str) -> Result<Value> {
        log::trace!("core:system/project::project_open({})", [crate::journal::arg("path", &path), crate::journal::arg("what", &what)].join(", "));
        let found = self.load_projects()?.into_iter().find(|p| p.path == path);
        let Some(project) = found.filter(|_| Path::new(path).is_dir()) else {
            return Err(Problem::new("Папка не найдена в проектах"));
        };
        let launcher = launchers::effective(project.launchers.as_deref(), &self.home)
            .into_iter()
            .find(|l| l.title == what)
            .ok_or_else(|| Problem::new("Такой кнопки нет"))?;
        launchers::run(&self.home, path, &launcher)?;
        Ok(Value::Null)
    }

    /// Терминал с claude или codex и текстом дела — в папке проекта этого пространства.
    fn ask(&self, who: &str, space: &str, task: &str) -> Result<Value> {
        log::trace!(
            "core:system/project::ask({})",
            [crate::journal::arg("who", &who), crate::journal::arg("space", &space), crate::journal::arg("task", &task)].join(", ")
        );
        let store = Store::with_repository(&self.root, self.repository.clone())?;
        let found = store.tasks(space)?.into_iter().find(|t| t["id"] == task);
        let program = if who == "claude" || who == "codex" { projects::find(&self.home, who) } else { None };
        let (Some(found), Some(program), Some(_)) = (found, program, proc::which("terminator")) else {
            return Err(Problem::new("Не удалось: нет задачи, программы или terminator"));
        };
        let folder = self
            .load_projects()?
            .into_iter()
            .find(|p| p.space.as_deref() == Some(space) && Path::new(&p.path).is_dir())
            .map(|p| p.path)
            .unwrap_or_else(|| self.root.join("spaces").join(space).to_string_lossy().into_owned());
        projects::in_terminal(&folder, Some(&program), &["--".to_string(), found["title"].as_str().unwrap_or("").to_string()]);
        Ok(Value::Null)
    }
}

pub(crate) const REPLAYABLE: &[&str] = &["project_add"];
pub(super) const WRITES: &[&str] = &[
    "project_remove",
    "project_space",
    "project_move",
    "project_edit",
    "project_tags",
    "tag_rename_system",
    "project_launchers_save",
    "project_launchers_reset",
];
