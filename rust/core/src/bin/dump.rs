//! Сверка с Python: `dump state <папка>` печатает состояние каждого пространства,
//! `dump roundtrip <папка>` проверяет, что чтение и запись json-файлов не меняют ни байта.

use chernila_core::store::{to_text, Store};
use serde_json::Value;
use std::path::Path;

/// Собрать все файлы папки, кроме .git.
fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    log::trace!("core:bin/dump::walk({})", [chernila_core::journal::arg("dir", &dir)].join(", "));
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            walk(&path, out);
        } else if path.extension().is_some_and(|e| e == "json") {
            out.push(path);
        }
    }
}

/// Служебная утилита для разработчика: печатает состояние или проверяет, что чтение и запись файлов не меняют ни байта.
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (mode, root) = (args.get(1).map(String::as_str).unwrap_or(""), args.get(2).cloned().unwrap_or_default());
    match mode {
        "state" => {
            let store = Store::new(&root).expect("папка данных");
            let mut all = serde_json::Map::new();
            for space in store.spaces().expect("пространства") {
                let id = space["id"].as_str().unwrap().to_string();
                all.insert(id.clone(), store.state(&id).expect("состояние"));
            }
            all.insert("board".into(), Value::Array(store.board().expect("доска")));
            println!("{}", serde_json::to_string(&all).unwrap());
        }
        "roundtrip" => {
            let mut files = Vec::new();
            walk(Path::new(&root), &mut files);
            files.sort();
            let (mut same, mut different) = (0, 0);
            for path in files {
                let original = std::fs::read_to_string(&path).unwrap_or_default();
                let Ok(value) = serde_json::from_str::<Value>(&original) else { continue };
                if to_text(&value).unwrap() == original {
                    same += 1;
                } else {
                    different += 1;
                    println!("отличается: {}", path.strip_prefix(&root).unwrap().display());
                }
            }
            println!("файлов совпало: {same}, отличается: {different}");
        }
        "config" => {
            // серверы, туннели, проекты и работа из папки настроек (как ~/.config/chernila)
            use chernila_core::{projects, servers, tunnels, work};
            let dir = Path::new(&root);
            let out = serde_json::json!({
                "servers": servers::load(&servers::store_path(dir)),
                "tunnels": tunnels::load(&tunnels::store_path(dir)),
                "projects": projects::load(&dir.join("projects.json")),
                "work": work::load(&dir.join("work.json")),
            });
            println!("{}", serde_json::to_string(&out).unwrap());
        }
        _ => eprintln!("dump state|roundtrip|config <папка>"),
    }
}
