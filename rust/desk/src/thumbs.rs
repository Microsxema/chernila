//! Уменьшенные копии картинок: полноразмерные скриншоты тормозят прокрутку.
//! Копии лежат в кэше и пересоздаются, если оригинал новее.

use chernila_core::store::Store;
use chernila_core::Problem;
use gdk_pixbuf::{InterpType, Pixbuf};
use std::path::PathBuf;

/// Ширины миниатюр: подложка-«размытие» и обложка.
pub const SIZES: [i32; 2] = [32, 480];

pub fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"))
        .join("chernila/thumbs")
}

pub fn thumb(store: &Store, size: i32, relative: &str) -> Result<PathBuf, Problem> {
    let source = store.file(relative)?;
    if !SIZES.contains(&size) {
        return Err(Problem::new("нет"));
    }
    let cache = cache_dir();
    let target = cache.join(format!("{size}-{}.png", relative.replace('/', "_")));
    let newer = |a: &PathBuf, b: &PathBuf| a.metadata().and_then(|m| m.modified()).ok() >= b.metadata().and_then(|m| m.modified()).ok();
    if target.exists() && newer(&target, &source) {
        return Ok(target);
    }
    let made = (|| -> Result<(), glib::Error> {
        let mut pixbuf = Pixbuf::from_file(&source)?;
        if pixbuf.width() > size {
            let height = ((pixbuf.height() as f64 * size as f64 / pixbuf.width() as f64).round() as i32).max(1);
            pixbuf = pixbuf.scale_simple(size, height, InterpType::Bilinear).ok_or_else(|| glib::Error::new(glib::FileError::Nomem, "scale"))?;
        }
        std::fs::create_dir_all(&cache).map_err(|e| glib::Error::new(glib::FileError::Failed, &e.to_string()))?;
        let part = target.with_extension(format!("{}.{:?}.part", std::process::id(), std::thread::current().id()));
        pixbuf.savev(&part, "png", &[])?;
        std::fs::rename(&part, &target).map_err(|e| glib::Error::new(glib::FileError::Failed, &e.to_string()))?; // целиком или никак
        log::debug!("миниатюра {size} px: {relative}");
        Ok(())
    })();
    match made {
        Ok(()) => Ok(target),
        Err(e) => {
            log::warn!("миниатюра {relative} не получилась: {e}");
            Ok(source) // не читается как картинка: отдаём как есть
        }
    }
}

/// Заранее готовит миниатюры вишлиста, чтобы первый показ не тормозил.
pub fn warm(store: &Store) {
    for wish in store.wishes().unwrap_or_default() {
        if let Some(image) = wish["image"].as_str().filter(|i| !i.is_empty()) {
            for size in SIZES {
                let _ = thumb(store, size, &format!("wishlist/img/{image}"));
            }
        }
    }
}
