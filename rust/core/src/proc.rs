//! Запуск внешних программ: с ограничением по времени и без вопросов к человеку.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Ответ программы.
#[derive(Debug, Clone, Default)]
pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Запускает и ждёт не дольше `timeout`. Ok(None) — не уложилась, процесс убит.
pub fn run(command: &mut Command, timeout: Duration) -> std::io::Result<Option<Out>> {
    log::debug!("core:proc::run");
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command.spawn()?;
    let read = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = read(Box::new(child.stdout.take().unwrap()));
    let err = read(Box::new(child.stderr.take().unwrap()));
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    Ok(Some(Out { code: status.code().unwrap_or(-1), stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() }))
}

/// Вывод команды без пробелов по краям; пусто, если не запустилась или не успела за 5 секунд.
pub fn output(program: &str, args: &[&str]) -> String {
    log::trace!("core:proc::output({})", [crate::journal::arg("program", &program), crate::journal::arg("args", &args)].join(", "));
    match run(Command::new(program).args(args), Duration::from_secs(5)) {
        Ok(Some(out)) => out.stdout.trim().to_string(),
        _ => String::new(),
    }
}

/// Где лежит программа из PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    log::trace!("core:proc::which({})", [crate::journal::arg("name", &name)].join(", "));
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).map(|p| p.join(name)).find(|p| is_executable(p))
}

/// Обычный файл с правом на запуск.
pub fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Запускает программу отдельно от нас: она переживёт стол и не получает его сигналов.
pub fn detached(command: &mut Command) -> std::io::Result<()> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait(); // не оставляем «зомби»
    });
    Ok(())
}
