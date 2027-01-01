//! Перенос данных стола на актуальную версию формата.
//! `chernila-migrate [папка]` — только отчёт: что изменится, ничего не записывается.
//! `chernila-migrate --apply [папка]` — снимок прежних файлов в .chernila-backup и запись группой с откатом при сбое.
//! Без папки берётся папка данных стола. Повторный запуск ничего не меняет.

use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("chernila-migrate [--apply] [папка данных]\n  без --apply показывает отчёт и ничего не меняет");
        return;
    }
    let apply = args.iter().any(|a| a == "--apply");
    let root = args.iter().find(|a| !a.starts_with("--")).map(PathBuf::from).unwrap_or_else(chernila_core::config::data_root);
    match chernila_core::migrate::migrate(&root, apply) {
        Ok(report) => {
            print!("{}", report.text());
            if !apply && !report.is_empty() {
                println!("\nЧтобы выполнить: chernila-migrate --apply {}", root.display());
            }
        }
        Err(e) => {
            eprintln!("Ошибка: {e}");
            std::process::exit(1);
        }
    }
}
