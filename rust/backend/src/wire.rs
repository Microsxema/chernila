//! Один запрос в работе на канал. Размер ограничен до выделения буфера.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;

const MAX: usize = 64 * 1024 * 1024;
pub const VERSION: u8 = 1;
#[derive(Serialize, Deserialize)]
pub struct Request<'a, T = Value> {
    pub version: u8,
    #[serde(borrow)]
    pub method: &'a str,
    pub args: T,
}
pub type Reply = Result<Value, String>;

pub fn send(stream: &mut UnixStream, value: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX {
        return Err(io::Error::other("Ответ или запрос больше 64 МиБ"));
    }
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(&bytes)
}
pub fn receive(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    stream.read_exact(&mut header)?;
    let n = u32::from_be_bytes(header) as usize;
    if n > MAX {
        return Err(io::Error::other("Сообщение больше 64 МиБ"));
    }
    let mut bytes = vec![0; n];
    stream.read_exact(&mut bytes)?;
    Ok(bytes)
}
pub fn read<T: DeserializeOwned>(stream: &mut UnixStream) -> io::Result<T> {
    Ok(serde_json::from_slice(&receive(stream)?)?)
}
