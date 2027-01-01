//! Отправка в git на локальный репозиторий. Те же проверки, что в конце tests/test_desk.py.

use chernila_core::store::Store;
use chernila_core::sync::*;
use serde_json::json;
use std::process::Command;

fn run(args: &[&str]) -> String {
    let out = Command::new("git").args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn author_and_push() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path();
    std::env::set_var("GIT_CONFIG_GLOBAL", "/dev/null");
    let data = base.join("data");
    let desk = Store::new(&data).unwrap();
    let space = desk.spaces().unwrap()[0]["id"].as_str().unwrap().to_string();
    desk.add_task(&space, "дело", None).unwrap();
    std::fs::write(data.join("spaces").join(&space).join("tasks.json.abc.broken"), "x").unwrap();

    let sync = Sync::new(&data);
    sync.set_author("Имя", "a@example.invalid").unwrap();
    assert_eq!(sync.status().unwrap()["author"], json!({"name": "Имя", "email": "a@example.invalid"}));
    sync.set_author("", "").unwrap();
    assert_eq!(sync.status().unwrap()["author"], json!({"name": "", "email": ""}));

    run(&["init", "-q", "--bare", "-b", "main", base.join("remote.git").to_str().unwrap()]);
    assert!(sync.push().unwrap().contains("на этом компьютере"));
    assert_eq!(sync.status().unwrap()["ahead"], 1);
    sync.set_remote(base.join("remote.git").to_str().unwrap()).unwrap();
    assert_eq!(sync.push().unwrap(), "Отправлено");
    let status = sync.status().unwrap();
    assert_eq!((status["changes"].clone(), status["ahead"].clone()), (json!([]), json!(0)));
    assert_eq!(sync.push().unwrap(), "Отправлять нечего");
    let listed = run(&["-C", base.join("remote.git").to_str().unwrap(), "ls-tree", "-r", "--name-only", "main"]);
    assert!(listed.contains("wishlist/items.json") || listed.contains("spaces.json"), "{listed}");
    assert!(!listed.contains(".broken"));

    let other = base.join("other");
    run(&["clone", "-q", base.join("remote.git").to_str().unwrap(), other.to_str().unwrap()]);
    Store::new(&other).unwrap().add_wish("с другого компьютера", "thing", &json!(0), None, &json!("₽"), &json!(null)).unwrap();
    Sync::new(&other).push().unwrap();
    desk.add_task(&space, "местное дело", None).unwrap();
    assert_eq!(sync.pull().unwrap(), "Забрано");
    assert!(desk.wishes().unwrap().iter().any(|w| w["title"] == "с другого компьютера"));
    assert!(desk.tasks(&space).unwrap().iter().any(|t| t["title"] == "местное дело"));

    assert_eq!(web_address("git@github.com:me/data.git").unwrap().as_deref(), Some("https://github.com/me/data.git"));
    assert_eq!(web_address("ssh://git@host.example:2222/me/data").unwrap().as_deref(), Some("https://host.example/me/data"));
    assert_eq!(web_address("https://token@github.com/me/data").unwrap().as_deref(), Some("https://github.com/me/data"));
    assert_eq!(web_address("/srv/data.git").unwrap(), None);
    assert!(web_address("ext::sh -c id").is_err());
    assert!(sync.set_remote("--upload-pack=x").is_err());

    // открытость проверяется без сети: подставляем ответ git
    for (code, error, private) in [(0, "", false), (128, "fatal: could not read Username", true), (128, "fatal: Could not resolve host", false)] {
        let probe = Out { code, stdout: String::new(), stderr: error.into() };
        assert_eq!(judge_probe(&probe).is_ok(), private, "{error}");
    }
}
