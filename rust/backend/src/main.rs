use std::io;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let role = args.next().and_then(|s| s.into_string().ok()).ok_or_else(|| io::Error::other("Не задана служба"))?;
    let root = PathBuf::from(args.next().ok_or_else(|| io::Error::other("Не задана папка"))?);
    let stream = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    stream.peer_addr()?;
    // Запущенные из проектов программы не должны наследовать канал управления.
    let null = std::fs::File::open("/dev/null")?;
    // SAFETY: до запуска потоков заменяем только собственный stdin открытым файлом.
    if unsafe { libc::dup2(null.as_raw_fd(), 0) } < 0 {
        return Err(io::Error::last_os_error());
    }
    chernila_core::journal::setup(chernila_core::config::settings().get("debug") == Some(&serde_json::Value::Bool(true)));
    chernila_backend::serve(stream, &role, &root)
}
