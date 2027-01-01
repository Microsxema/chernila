//! Правила смены состояния. Нет зависимостей от GTK, формата документов и хранилища.
pub(super) struct Task<'a> {
    pub column: &'a str,
    pub done: bool,
    pub return_to: Option<&'a str>,
}

pub(super) struct Column<'a> {
    pub id: &'a str,
    pub target: Option<&'a str>,
    pub reopen: bool,
}

pub(super) enum Transition {
    Stay,
    Repeat(String),
    Finish { target: Option<String>, return_to: Option<String> },
    Reopen(Option<String>),
}

impl<'a> Task<'a> {
    /// Выполнено только по флагу: колонка на выполнение не влияет.
    pub fn completed(&self) -> bool {
        self.done
    }

    pub fn transition(&self, columns: &[Column<'a>], requested: Option<&'a str>, checked: Option<bool>, next: impl FnOnce() -> Option<String>) -> Transition {
        log::trace!("core:store/board/model::transition({})", [crate::journal::arg("requested", &requested)].join(", "));
        let exists = |id: &str| columns.iter().any(|c| c.id == id);
        match checked {
            Some(true) if !self.completed() => {
                if let Some(due) = next() {
                    return Transition::Repeat(due);
                }
                // Флажок оставляет задачу на месте, если у колонки не задан переход при завершении.
                let here = requested.unwrap_or(self.column);
                let source = columns.iter().find(|c| c.id == here);
                let target = source.and_then(|c| c.target).filter(|id| exists(id) && *id != here);
                let return_to = source.filter(|c| target.is_some() && c.reopen).map(|c| c.id);
                Transition::Finish { target: target.map(str::to_owned), return_to: return_to.map(str::to_owned) }
            }
            // Явный перенос приоритетнее автоматического возврата.
            Some(false) if self.completed() => {
                let destination = if requested.is_some() { None } else { self.return_to.filter(|id| exists(id)) };
                Transition::Reopen(destination.map(str::to_owned))
            }
            // Перенос между колонками не меняет выполнение.
            _ => Transition::Stay,
        }
    }
}

/// Хранимые поля задачи. Служебные поля и расширения остальных модулей сохраняются.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Record {
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub due: String,
    pub id: crate::entity::EntityId,
    pub column: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<crate::entity::EntityRef>,
    #[serde(flatten)]
    pub extra: crate::store::Obj,
}
