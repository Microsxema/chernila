//! «Рабочий стол»: слой под окнами с веб-интерфейсом. --window — обычным окном, на пробу.
//!
//! SIGUSR2 поднимает стол поверх окон и опускает обратно, SIGHUP поднимает с поиском.
//! --shot: выделить область экрана и положить снимок стикером на холст открытого пространства.
//! Данные в ~/Desk, в папке из настроек или в $DESK_DATA.

mod desk;
mod thumbs;

use chernila_core::{config, journal};
use std::path::PathBuf;

pub fn runtime(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|p| !p.is_empty()).unwrap_or_else(|| "/tmp".into())).join(format!("chernila-{name}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let test = args.iter().position(|a| a == "--test").and_then(|i| args.get(i + 1)).cloned();
    if flag("--help") || flag("-h") {
        println!("chernila-desk [--window] [--shot]\n  --window  обычное окно вместо слоя под окнами\n  --shot    снимок области экрана стикером на холст");
        return;
    }
    // на настоящем экране WebKit с этим выводом показывает пустой стол (замечено на Intel Iris Xe)
    // CHERNILA_GPU=1 — проба с видеокартой: вывод без этого ограничения
    if std::env::var("CHERNILA_GPU").as_deref() != Ok("1") && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
    let root = config::data_root();
    journal::setup(config::settings().get("debug") == Some(&serde_json::Value::Bool(true)));
    log::info!("запуск (Rust): pid {}, данные {}, окно={}, GPU-проба={}", std::process::id(), root.display(), flag("--window"),
               std::env::var("CHERNILA_GPU").as_deref() == Ok("1"));
    if flag("--shot") {
        desk::shot(&root);
        return;
    }
    // слой под окнами нужен один
    let lock = if !flag("--window") && test.is_none() {
        let file = std::fs::OpenOptions::new().create(true).append(true).read(true).open(runtime("app.lock"));
        match file {
            Ok(f) if f.try_lock().is_ok() => Some(f),
            _ => return,
        }
    } else {
        None
    };
    desk::run(root, flag("--window"), test, lock);
    log::info!("остановка");
}
