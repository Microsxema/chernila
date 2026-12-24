//! Вызовы, которые берут общую очередь `System`, не должны зависать на ней второй раз. Отдельный файл: тест меняет HOME.

use std::sync::mpsc;
use std::time::Duration;

use chernila_core::system::System;
use serde_json::json;

#[test]
fn notification_remove_does_not_deadlock() {
    let tmp = tempfile::tempdir().unwrap();
    std::env::set_var("HOME", tmp.path());
    let root = tmp.path().join("Desk");
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let system = System::new(root);
        // пустой список уведомлений: важно, что вызов вернулся, ответ может быть и ошибкой
        let _ = system.call("notification_remove", &json!({"n": 0}));
        let _ = tx.send(());
    });
    assert!(rx.recv_timeout(Duration::from_secs(20)).is_ok(), "notification_remove завис на общей очереди");
}
