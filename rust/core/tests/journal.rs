//! Журнал не растёт бесконечно: старые файлы сдвигаются, лишние удаляются.
use chernila_core::journal;
use std::fs;

#[test]
fn rotation_keeps_five_files_of_at_most_five_megabytes() {
    let dir = tempfile::tempdir().unwrap();
    // Переменная нужна до первой записи; тест один в этом процессе.
    std::env::set_var("XDG_STATE_HOME", dir.path());
    journal::setup(true);
    let line = "x".repeat(900);
    for i in 0..40_000 {
        log::info!("{i} {line}");
    }
    let folder = dir.path().join("chernila");
    let mut names: Vec<_> = fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["desk.log", "desk.log.1", "desk.log.2", "desk.log.3", "desk.log.4"]);
    for name in &names {
        assert!(fs::metadata(folder.join(name)).unwrap().len() <= 5_000_000, "{name}");
    }
    let shown = journal::read(10, "debug", "");
    assert_eq!(shown["shown"], 10);
    assert!(shown["text"].as_str().unwrap().contains("39999"));
}
