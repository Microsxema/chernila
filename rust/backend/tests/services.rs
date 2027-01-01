use chernila_backend::Client;
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};
// Тесты запускают скрипты-обёртки: параллельная запись и запуск файлов даёт «Text file busy», поэтому идут по очереди.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn service_failure_is_local_and_no_write_is_replayed() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("desk");
    fs::create_dir(&root).unwrap();
    // Отдельное окружение всех дочерних служб и запись PID только запускаемых тестом процессов.
    let script = tmp.path().join("service");
    fs::write(
        &script,
        format!(
            r#"#!/bin/sh
export HOME="$2/.." XDG_CONFIG_HOME="$2/../config" XDG_STATE_HOME="$2/../state" XDG_RUNTIME_DIR="$2/.."
echo $$ > "$2/../$1.pid"
exec "{}" "$@"
"#,
            env!("CARGO_BIN_EXE_chernila-backend")
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let client = Client::new(script, &root);
    let read_pid = |role: &str| fs::read_to_string(tmp.path().join(format!("{role}.pid"))).unwrap().trim().parse::<u32>().unwrap();
    let state = client.call("state", &json!({})).unwrap();
    let space = &state["space"];
    client.call("add_task", &json!({"space":space,"text":"Проверка"})).unwrap();
    client.call("projects", &json!({})).unwrap();
    client.call("status", &json!({})).unwrap();
    let (data, system, git) = (read_pid("data"), read_pid("system"), read_pid("git"));
    assert!(data != system && system != git && data != git);
    assert!(Command::new("kill").args(["-KILL", &data.to_string()]).status().unwrap().success());
    client.call("projects", &json!({})).unwrap();
    client.call("status", &json!({})).unwrap();
    assert_eq!((read_pid("system"), read_pid("git")), (system, git));
    let state = client.call("state", &json!({})).or_else(|_| client.call("state", &json!({}))).unwrap();
    assert_ne!(read_pid("data"), data);
    assert_eq!(state["tasks"].as_array().unwrap().len(), 1);
    assert!(client.call("unknown", &json!({})).is_err());
}

#[test]
fn hung_service_gives_an_error_in_time_and_is_replaced() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("desk");
    fs::create_dir(&root).unwrap();
    let script = tmp.path().join("service");
    fs::write(
        &script,
        format!(
            r#"#!/bin/sh
export HOME="$2/.." XDG_CONFIG_HOME="$2/../config" XDG_STATE_HOME="$2/../state" XDG_RUNTIME_DIR="$2/.." CHERNILA_SERVICE_TIMEOUT=1
echo $$ > "$2/../$1.pid"
exec "{}" "$@"
"#,
            env!("CARGO_BIN_EXE_chernila-backend")
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    // клиент читает срок из своей среды, поэтому задаём его и для процесса теста
    std::env::set_var("CHERNILA_SERVICE_TIMEOUT", "1");
    let client = Client::new(script, &root);
    let pid = || fs::read_to_string(tmp.path().join("data.pid")).unwrap().trim().parse::<u32>().unwrap();
    client.call("state", &json!({})).unwrap();
    let hung = pid();
    // служба остановлена, но не завершена: ответа не будет
    assert!(Command::new("kill").args(["-STOP", &hung.to_string()]).status().unwrap().success());
    let started = std::time::Instant::now();
    let failed = client.call("state", &json!({}));
    assert!(failed.is_err(), "зависшая служба должна дать ошибку");
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "ожидание не дольше срока: {:?}", started.elapsed());
    // следующий вызов запускает новую службу, данные на месте
    let state = client.call("state", &json!({})).unwrap();
    assert_ne!(pid(), hung);
    assert!(state["tasks"].is_array());
}

#[test]
fn writes_by_any_process_arrive_as_events() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("desk");
    fs::create_dir(&root).unwrap();
    let client = Client::new(env!("CARGO_BIN_EXE_chernila-backend"), &root);
    let space = client.call("state", &json!({})).unwrap()["space"].as_str().unwrap().to_string();
    let mut events = client.events().unwrap();
    // служба слежения стартует в своём процессе: подождём, пока она начнёт слушать
    std::thread::sleep(std::time::Duration::from_millis(300));
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(topics) = events.wait() {
            if tx.send(topics).is_err() {
                break;
            }
        }
    });
    // запись через службу данных
    client.call("add_task", &json!({"space": space, "text": "Событие"})).unwrap();
    let got = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("событие о записи");
    assert!(got.contains(&format!("space:{space}")), "{got:?}");
    // запись посторонней программой, например git pull или другой клиент
    fs::write(root.join("debts.json.new"), "[]").unwrap();
    fs::rename(root.join("debts.json.new"), root.join("debts.json")).unwrap();
    let mut seen = Vec::new();
    while let Ok(t) = rx.recv_timeout(std::time::Duration::from_secs(3)) {
        seen.extend(t);
        if seen.contains(&"debts".to_string()) {
            break;
        }
    }
    assert!(seen.contains(&"debts".to_string()), "{seen:?}");
}
