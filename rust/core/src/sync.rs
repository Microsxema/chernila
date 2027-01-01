//! Отправка данных в git: коммит, push, pull. Репозиторий — сама папка данных.

pub(crate) mod commands;
use crate::store::Obj;
use crate::{Problem, Result};
use fancy_regex::Regex;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

/// Сколько ждать ответа git, 90 секунд.
const TIMEOUT: Duration = Duration::from_secs(90);

pub use crate::proc::Out;

/// Последние `n` символов.
fn tail(text: &str, n: usize) -> String {
    log::trace!("core:sync::tail({})", [crate::journal::arg("text", &text), crate::journal::arg("n", &n)].join(", "));
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(n)).collect()
}

/// Запуск git без вопросов к человеку. `env` — полное окружение; None — окружение процесса.
pub fn git(root: &Path, args: &[&str], check: bool, env: Option<Vec<(OsString, OsString)>>) -> Result<Out> {
    log::trace!(
        "core:sync::git({})",
        [crate::journal::arg("root", &root), crate::journal::arg("args", &args), crate::journal::arg("check", &check)].join(", ")
    );
    let mut command = Command::new("git");
    command.arg("-C").arg(root).args(args);
    if let Some(env) = &env {
        command.env_clear().envs(env.iter().map(|(k, v)| (k, v)));
    }
    command.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    let has_ssh = match &env {
        Some(env) => env.iter().any(|(k, _)| k == "GIT_SSH_COMMAND"),
        None => std::env::var_os("GIT_SSH_COMMAND").is_some(),
    };
    if !has_ssh {
        command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes -o ConnectTimeout=10");
    }
    let started = Instant::now();
    let done = match crate::proc::run(&mut command, TIMEOUT) {
        Ok(Some(done)) => done,
        Ok(None) => {
            log::error!("git {}: no reply within 90 s", args.iter().take(2).copied().collect::<Vec<_>>().join(" "));
            return Err(Problem::new("git не ответил за 90 секунд"));
        }
        Err(e) => {
            log::error!("git failed to start: {e}");
            return Err(Problem::new("Не найден git"));
        }
    };
    let name = args.iter().take(3).copied().collect::<Vec<_>>().join(" ");
    log::debug!("git {name} -> code {}, {} ms", done.code, started.elapsed().as_millis());
    if done.code != 0 {
        let reason = if done.stderr.is_empty() { &done.stdout } else { &done.stderr };
        if check {
            log::warn!("git {name} -> code {}: {}", done.code, tail(reason.trim(), 300));
            let text = tail(reason.trim(), 400);
            return Err(Problem::new(if text.is_empty() { "git вернул ошибку".to_string() } else { text }));
        }
        log::debug!("git {name} -> code {}: {}", done.code, tail(reason.trim(), 300));
    }
    Ok(done)
}

/// Адрес репозитория по SSH (git@хост:путь, ssh://…): из него берутся хост и путь.
static SSH_ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A(?:ssh://)?[\w.-]+@([\w.-]+)(?::\d+/|:|/)(.+)\z").unwrap());
/// Адрес репозитория по http(s) с необязательным именем пользователя.
static HTTP_ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\Ahttps?://(?:[^@/]+@)?([\w.:-]+)/(.+)\z").unwrap());

/// Адрес, по которому репозиторий виден без входа; None для папки на этом компьютере.
pub fn web_address(url: &str) -> Result<Option<String>> {
    log::trace!("core:sync::web_address({})", [crate::journal::arg("url", &url)].join(", "));
    for pattern in [&*SSH_ADDRESS, &*HTTP_ADDRESS] {
        if let Some(c) = pattern.captures(url).ok().flatten() {
            return Ok(Some(format!("https://{}/{}", &c[1], &c[2])));
        }
    }
    if url.starts_with('/') || url.starts_with("file://") {
        return Ok(None);
    }
    Err(Problem::new("Адрес вида git@github.com:логин/репозиторий.git"))
}

/// Что ответил git на запрос без входа: открытый репозиторий — отказ, закрытый — можно.
pub fn judge_probe(probe: &Out) -> Result<()> {
    if probe.code == 0 {
        return Err(Problem::new("Репозиторий открытый. Личные данные в него не отправляются."));
    }
    let closed = [
        "Authentication failed",
        "could not read Username",
        "terminal prompts disabled",
        "not found",
        "returned error: 401",
        "returned error: 403",
        "returned error: 404",
    ];
    if !closed.iter().any(|sign| probe.stderr.contains(sign)) {
        return Err(Problem::new("Не удалось проверить, что репозиторий закрыт. Проверьте сеть."));
    }
    Ok(())
}

/// Отправляем только туда, куда посторонний без входа не заглянет.
pub fn ensure_private(root: &Path, url: &str) -> Result<()> {
    log::trace!("core:sync::ensure_private({})", [crate::journal::arg("root", &root), crate::journal::arg("url", &url)].join(", "));
    let Some(address) = web_address(url)? else { return Ok(()) };
    // без настроек и паролей пользователя: смотрим глазами постороннего
    let mut env: Vec<(OsString, OsString)> =
        std::env::vars_os().filter(|(k, _)| !["HOME", "XDG_CONFIG_HOME", "GIT_CONFIG_NOSYSTEM", "GIT_ASKPASS", "SSH_ASKPASS"].iter().any(|n| k == n)).collect();
    for (k, v) in
        [("HOME", "/dev/null"), ("XDG_CONFIG_HOME", "/dev/null"), ("GIT_CONFIG_NOSYSTEM", "1"), ("GIT_ASKPASS", "/bin/false"), ("SSH_ASKPASS", "/bin/false")]
    {
        env.push((k.into(), v.into()));
    }
    let probe = git(root, &["-c", "credential.helper=", "ls-remote", &address], false, Some(env))?;
    judge_probe(&probe)
}

/// Установлен ли git (есть ли исполняемый файл в PATH).
fn git_exists() -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|p| p.join("git").is_file()))
}

/// Копия данных в git: папка данных `root` ведётся как репозиторий, его можно отправить в закрытый репозиторий на GitHub.
pub struct Sync {
    pub root: PathBuf,
}

impl Sync {
    /// Привязать к папке данных; сам репозиторий создаётся при первом обращении.
    pub fn new(root: impl AsRef<Path>) -> Sync {
        Sync { root: root.as_ref().to_path_buf() }
    }

    /// Выполнить команду git в папке данных; ошибка при ненулевом коде выхода.
    fn run(&self, args: &[&str]) -> Result<Out> {
        log::debug!("core:sync::run({})", [crate::journal::arg("args", &args)].join(", "));
        git(&self.root, args, true, None)
    }

    /// То же, но ненулевой код выхода не считается ошибкой: его разбирает вызывающий.
    fn try_run(&self, args: &[&str]) -> Result<Out> {
        log::trace!("core:sync::try_run({})", [crate::journal::arg("args", &args)].join(", "));
        git(&self.root, args, false, None)
    }

    /// Создать репозиторий (ветка main), если его ещё нет.
    fn init(&self) -> Result<()> {
        if !self.root.join(".git").exists() {
            self.run(&["init", "-q", "-b", "main"])?;
        }
        Ok(())
    }

    /// Адрес origin или пустая строка, если репозитория или адреса нет.
    pub fn remote(&self) -> Result<String> {
        if !self.root.join(".git").exists() {
            return Ok(String::new());
        }
        Ok(self.try_run(&["remote", "get-url", "origin"])?.stdout.trim().to_string())
    }

    /// Задать адрес origin (пустой адрес убирает его); адрес проверяется.
    pub fn set_remote(&self, url: &str) -> Result<()> {
        log::debug!("core:sync::set_remote({})", [crate::journal::arg("url", &url)].join(", "));
        let url = url.trim();
        self.init()?;
        if !url.is_empty() {
            web_address(url)?;
        }
        self.try_run(&["remote", "remove", "origin"])?;
        if !url.is_empty() {
            self.run(&["remote", "add", "origin", url])?;
        }
        Ok(())
    }

    /// Имя и почта, которыми подписываются коммиты.
    pub fn author(&self) -> Result<Value> {
        let mut found = Obj::new();
        for key in ["name", "email"] {
            found.insert(key.into(), self.try_run(&["config", &format!("user.{key}")])?.stdout.trim().into());
        }
        Ok(Value::Object(found))
    }

    /// Задать имя и почту для коммитов; пустое значение сбрасывает настройку.
    pub fn set_author(&self, name: &str, email: &str) -> Result<()> {
        log::debug!("core:sync::set_author({})", [crate::journal::arg("name", &name), crate::journal::arg("email", &email)].join(", "));
        self.init()?;
        for (key, value) in [("name", name.trim()), ("email", email.trim())] {
            if value.is_empty() {
                self.try_run(&["config", "--unset", &format!("user.{key}")])?;
            } else {
                self.run(&["config", &format!("user.{key}"), value])?;
            }
        }
        Ok(())
    }

    /// Состояние для настроек: адрес, список изменений и число коммитов, ещё не отправленных; без git ничего не делает.
    pub fn status(&self) -> Result<Value> {
        if !git_exists() {
            return Ok(json!({"remote": "", "changes": [], "ahead": 0}));
        }
        self.init()?;
        let changes = self.run(&["-c", "core.quotepath=off", "status", "--porcelain", "-uall"])?;
        let count = self.try_run(&["rev-list", "--count", "HEAD", "--not", "--remotes"])?;
        let home = std::env::var("HOME").unwrap_or_default();
        let folder = self.root.to_string_lossy().replacen(&home, "~", 1);
        let ahead: i64 = if count.code == 0 { count.stdout.trim().parse().unwrap_or(0) } else { 0 };
        let changes: Vec<String> = changes.stdout.lines().map(|l| l.chars().skip(3).collect()).collect();
        Ok(json!({"folder": folder, "author": self.author()?, "remote": self.remote()?, "changes": changes, "ahead": ahead}))
    }

    /// Имя и почта по умолчанию, если в git ничего не настроено.
    fn identity(&self) -> Result<Vec<&'static str>> {
        let email = self.try_run(&["config", "user.email"])?.stdout;
        Ok(if email.trim().is_empty() { vec!["-c", "user.name=desk", "-c", "user.email=desk@localhost"] } else { vec![] })
    }

    /// Закоммитить все изменения; false, если коммитить нечего.
    pub fn commit(&self) -> Result<bool> {
        log::debug!("core:sync::commit");
        self.init()?;
        // В индекс не должна попасть половина переименования тега или журнал восстановления.
        {
            let _guard = crate::storage::Writer::acquire(&self.root)?;
            self.run(&["add", "-A", "--", ".", ":(exclude)*.tmp", ":(exclude)*.broken"])?;
        }
        if self.try_run(&["diff", "--cached", "--quiet"])?.code == 0 {
            return Ok(false);
        }
        let message = format!("стол: {}", chrono::Local::now().format("%d.%m.%Y %H:%M"));
        let mut args = self.identity()?;
        args.extend(["commit", "-q", "-m", &message]);
        self.run(&args)?;
        Ok(true)
    }

    /// Закоммитить и отправить; без адреса только сохраняет локально; перед отправкой убеждается, что репозиторий закрытый.
    pub fn push(&self) -> Result<String> {
        log::debug!("core:sync::push");
        let made = self.commit()?;
        let url = self.remote()?;
        if url.is_empty() {
            return Ok("Сохранено в git на этом компьютере. Адрес репозитория задаётся в настройках.".into());
        }
        ensure_private(&self.root, &url)?;
        let done = self.try_run(&["push", "-u", "origin", "HEAD"])?;
        if done.code != 0 {
            if done.stderr.contains("rejected") {
                return Err(Problem::new("В репозитории есть изменения новее. Сначала «забрать»."));
            }
            return Err(Problem::new(tail(done.stderr.trim(), 400)));
        }
        Ok(if made || !done.stderr.contains("up-to-date") { "Отправлено" } else { "Отправлять нечего" }.into())
    }

    /// Забрать изменения (pull --rebase); при конфликте отменяет всё и оставляет данные как были.
    pub fn pull(&self) -> Result<String> {
        log::debug!("core:sync::pull");
        if self.remote()?.is_empty() {
            return Err(Problem::new("Сначала укажите адрес репозитория"));
        }
        self.commit()?;
        let branch = self.run(&["symbolic-ref", "--short", "HEAD"])?.stdout.trim().to_string();
        if self.run(&["ls-remote", "--heads", "origin", &branch])?.stdout.trim().is_empty() {
            return Ok("В репозитории пока пусто".into());
        }
        let mut args = self.identity()?;
        args.extend(["pull", "--rebase", "origin", &branch]);
        let done = self.try_run(&args)?;
        if done.code != 0 {
            self.try_run(&["rebase", "--abort"])?;
            return Err(Problem::new(format!("Изменения пересеклись, всё оставлено как было. {}", tail(done.stderr.trim(), 200))));
        }
        Ok("Забрано".into())
    }
}
