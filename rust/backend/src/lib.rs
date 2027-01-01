//! Клиент локальных служб. Каждая служба получает свой приватный Unix-сокет.
mod events;
mod server;
mod wire;
use chernila_core::{api, system};
use serde_json::Value;
pub use server::serve;
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;
use wire::Reply;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Data,
    System,
    Git,
    Events,
}
impl Role {
    fn for_method(method: &str) -> Self {
        log::trace!("backend:lib::for_method({})", [chernila_core::journal::arg("method", &method)].join(", "));
        if api::SLOW.contains(&method) {
            Self::Git
        } else if system::knows(method) {
            Self::System
        } else {
            Self::Data
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::System => "system",
            Self::Git => "git",
            Self::Events => "events",
        }
    }
}

struct Worker {
    child: Child,
    stream: UnixStream,
}
impl Worker {
    fn start(bin: &Path, root: &Path, role: Role) -> io::Result<Self> {
        log::debug!("backend:lib::start({})", [chernila_core::journal::arg("bin", &bin), chernila_core::journal::arg("root", &root)].join(", "));
        Self::start_with(bin, root, role, true)
    }
    fn start_with(bin: &Path, root: &Path, role: Role, limited: bool) -> io::Result<Self> {
        log::debug!(
            "backend:lib::start_with({})",
            [chernila_core::journal::arg("bin", &bin), chernila_core::journal::arg("root", &root), chernila_core::journal::arg("limited", &limited)].join(", ")
        );
        let (stream, child_socket) = UnixStream::pair()?;
        // для проверки отказов срок можно сократить переменной среды (секунды)
        let limit = std::env::var("CHERNILA_SERVICE_TIMEOUT").ok().and_then(|v| v.parse().ok()).unwrap_or(match role {
            Role::Git => 200,
            Role::Data => 10,
            Role::System => 35,
            Role::Events => 0,
        });
        let timeout = limited.then_some(Duration::from_secs(limit));
        stream.set_read_timeout(timeout)?;
        stream.set_write_timeout(timeout)?;
        let child = Command::new(bin).arg(role.name()).arg(root).stdin(Stdio::from(OwnedFd::from(child_socket))).spawn()?;
        log::debug!(
            "служба {}: процесс запущен, pid {}, ожидание ответа {}",
            role.name(),
            child.id(),
            if limited { format!("{limit} с") } else { "без ограничения".into() }
        );
        Ok(Self { child, stream })
    }
    fn exchange(&mut self, method: &str, args: &Value) -> io::Result<Reply> {
        log::trace!("backend:lib::exchange({})", [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", args)].join(", "));
        wire::send(&mut self.stream, &wire::Request { version: wire::VERSION, method, args })?;
        wire::read(&mut self.stream)
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        log::debug!("service channel closed, stopping process pid {}", self.child.id());
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
        // Только собственный дочерний процесс. Во время обычного закрытия он ждёт следующий запрос.
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// Поток событий: пачки названий разделов (`space:<id>`, `spaces`, `debts`, `wishes`, `views`, `system`).
pub struct Events(Worker);
impl Events {
    pub fn wait(&mut self) -> io::Result<Vec<String>> {
        let v: Value = wire::read(&mut self.0.stream)?;
        Ok(v["topics"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect())
    }
}

#[derive(Default)]
struct Channel(Mutex<Option<Worker>>);

pub struct Client {
    root: PathBuf,
    bin: PathBuf,
    data: Channel,
    system: Channel,
    git: Channel,
}

impl Client {
    pub fn new(bin: impl AsRef<Path>, root: impl AsRef<Path>) -> Self {
        Self { bin: bin.as_ref().to_owned(), root: root.as_ref().to_owned(), data: Channel::default(), system: Channel::default(), git: Channel::default() }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    fn channel(&self, role: Role) -> &Channel {
        match role {
            Role::Data => &self.data,
            Role::System => &self.system,
            Role::Git => &self.git,
            Role::Events => unreachable!("события идут отдельным потоком"),
        }
    }
    /// Поток событий об изменениях папки данных. Читать его нужно отдельным потоком: `next` ждёт без ограничения.
    pub fn events(&self) -> io::Result<Events> {
        log::debug!("events: opening stream");
        Ok(Events(Worker::start_with(&self.bin, &self.root, Role::Events, false)?))
    }
    pub fn call(&self, method: &str, args: &Value) -> Reply {
        log::trace!("backend:lib::call({})", [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", args)].join(", "));
        if chernila_core::api::replayable(method) && args.is_object() {
            let mut request = args.clone();
            if request.get("operation_id").is_none() {
                request["operation_id"] = chernila_core::repository::operation_id().into()
            }
            // Один повтор при разрыве канала, с тем же идентификатором. Ошибки команд не повторяем.
            return self.exchange(method, &request, true);
        }
        self.exchange(method, args, false)
    }
    fn exchange(&self, method: &str, args: &Value, retry: bool) -> Reply {
        log::trace!(
            "backend:lib::exchange({})",
            [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", args), chernila_core::journal::arg("retry", &retry)]
                .join(", ")
        );
        let role = Role::for_method(method);
        let mut state = self.channel(role).0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(worker) = state.as_mut() {
            if let Some(status) = worker.child.try_wait().ok().flatten() {
                log::warn!("service {}: process exited on its own ({status}), restarting", role.name());
                *state = None;
            }
        }
        let worker = match state.as_mut() {
            Some(worker) => worker,
            None => state.insert(Worker::start(&self.bin, &self.root, role).map_err(|e| format!("Не удалось запустить службу {} — {e}", role.name()))?),
        };
        match worker.exchange(method, args) {
            Ok(reply) => reply,
            Err(e) => {
                log::warn!("service {}: exchange '{method}' interrupted: {e}", role.name());
                *state = None;
                if retry {
                    log::info!("service {}: retrying '{method}' with the same operation id", role.name());
                    drop(state);
                    return self.exchange(method, args, false);
                }
                Err(format!("Нет ответа службы {}. Проверьте данные перед повтором ({e})", role.name()))
            }
        }
    }
}
