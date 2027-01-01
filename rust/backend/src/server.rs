use super::{wire, Role};
use chernila_core::{api::Api, system::System};
use serde_json::{json, Value};
use std::{io, os::unix::net::UnixStream, path::Path};

enum Service {
    Data(Api),
    System(System),
    Git(chernila_core::sync::Sync),
}
impl Service {
    fn call(&self, method: &str, args: &Value) -> wire::Reply {
        log::trace!("backend:server::call({})", [chernila_core::journal::arg("method", &method), chernila_core::journal::arg_json("args", args)].join(", "));
        match (self, method) {
            (Self::Data(api), "board") => api.store.board().map(Value::Array),
            (Self::Data(_), "ready") => Ok(Value::Null),
            (Self::Data(api), _) => api.call(method, args),
            (Self::Git(sync), _) => chernila_core::api::call_git(sync, method, args),
            (Self::System(system), "signals") => Ok(json!(system.signals(args.as_array().map(Vec::as_slice).unwrap_or_default()))),
            (Self::System(system), "reminders") => system.reminders(args.as_array().map(Vec::as_slice).unwrap_or_default()).map(Value::Array),
            (Self::System(system), "reminders_ack") => system.reminders_ack(args.as_array().map(Vec::as_slice).unwrap_or_default()).map(|()| Value::Null),
            (Self::System(system), _) => system.call(method, args),
        }
        .map_err(|e| e.0)
    }
}

pub fn serve(mut stream: UnixStream, role: &str, root: &Path) -> io::Result<()> {
    log::trace!("backend:server::serve({})", [chernila_core::journal::arg("role", &role), chernila_core::journal::arg("root", &root)].join(", "));
    log::info!("service {role} started, pid {}", std::process::id());
    if role == "events" {
        return crate::events::watch(root, |topics| wire::send(&mut stream, &json!({"topics": topics})));
    }
    let service = match role {
        "data" => Api::new(root).map(Service::Data),
        "system" => Ok(Service::System(System::new(root))),
        "git" => Ok(Service::Git(chernila_core::sync::Sync::new(root))),
        _ => return Err(io::Error::other("Неизвестная служба")),
    };
    loop {
        let bytes = match wire::receive(&mut stream) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                log::info!("service {role}: client disconnected, shutting down");
                return Ok(());
            }
            result => result?,
        };
        let request: wire::Request = serde_json::from_slice(&bytes)?;
        let started = std::time::Instant::now();
        // чтение журнала само пишется в журнал: на уровне debug оно бы вечно «обновляло» открытую страницу
        let level = if request.method == "log_read" { log::Level::Trace } else { log::Level::Debug };
        log::log!(level, "{role}: request '{}' args {}", request.method, chernila_core::journal::brief(&request.args, 120));
        let reply = if request.version != wire::VERSION || Role::for_method(request.method).name() != role {
            Err("Несовместимый запрос службы".to_owned())
        } else {
            match &service {
                Ok(service) => service.call(request.method, &request.args),
                Err(e) => Err(e.0.clone()),
            }
        };
        match &reply {
            Ok(_) => log::log!(level, "{role}: '{}' done in {} ms, request {} bytes", request.method, started.elapsed().as_millis(), bytes.len()),
            Err(e) => log::warn!("{role}: '{}' refused after {} ms: {e}", request.method, started.elapsed().as_millis()),
        }
        wire::send(&mut stream, &reply)?;
        if service.is_err() {
            return Ok(());
        }
    }
}
