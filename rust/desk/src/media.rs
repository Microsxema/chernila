//! Картинки: уменьшенные копии, текстуры и снимок из буфера обмена.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use base64::Engine;
use chernila_core::store::Store;
use gtk4::gdk_pixbuf::{InterpType, Pixbuf};
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib, ContentFit, Picture};

use crate::app::App;

/// Ширины миниатюр вишлиста.
pub const SIZES: [i32; 2] = [32, 480];

/// Папка кэша уменьшенных картинок: $XDG_CACHE_HOME/chernila/thumbs (по умолчанию ~/.cache).
fn cache_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".cache"))
        .join("chernila/thumbs")
}

/// Уменьшенная копия лежит в кэше и пересоздаётся, если оригинал новее.
pub fn thumb(root: &Path, size: i32, relative: &str) -> Option<PathBuf> {
    log::trace!(
        "desk:media::thumb({})",
        [chernila_core::journal::arg("root", &root), chernila_core::journal::arg("size", &size), chernila_core::journal::arg("relative", &relative)].join(", ")
    );
    let source = Store::local_file(root, relative).ok()?;
    let cache = cache_dir();
    let target = cache.join(format!("{size}-{}.png", relative.replace('/', "_")));
    let modified = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    if target.exists() && modified(&target) >= modified(&source) {
        return Some(target);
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
        std::fs::rename(&part, &target).map_err(|e| glib::Error::new(glib::FileError::Failed, &e.to_string()))?;
        Ok(())
    })();
    match made {
        Ok(()) => Some(target),
        Err(e) => {
            log::warn!("thumbnail {relative} failed: {e}");
            Some(source)
        }
    }
}

/// Заранее готовит миниатюры вишлиста, чтобы первый показ не тормозил.
pub fn warm(root: &Path, wishes: &serde_json::Value) {
    log::trace!("desk:media::warm({})", [chernila_core::journal::arg("root", &root)].join(", "));
    for wish in wishes.as_array().into_iter().flatten() {
        if let Some(image) = wish["image"].as_str().filter(|i| !i.is_empty()) {
            for size in SIZES {
                let _ = thumb(root, size, &format!("wishlist/img/{image}"));
            }
        }
    }
}

/// Картинка не шире `max` пикселей: полноразмерный снимок в памяти не держим.
pub fn picture(path: &Path, max: i32) -> Option<Picture> {
    log::trace!("desk:media::picture({})", [chernila_core::journal::arg("path", &path), chernila_core::journal::arg("max", &max)].join(", "));
    let (_, width, _) = Pixbuf::file_info(path)?;
    let pixbuf = if width > max { Pixbuf::from_file_at_scale(path, max, -1, true).ok()? } else { Pixbuf::from_file(path).ok()? };
    let picture = Picture::for_paintable(&gdk::Texture::for_pixbuf(&pixbuf));
    picture.set_can_shrink(true);
    picture.set_content_fit(ContentFit::Contain);
    picture.set_halign(gtk4::Align::Start);
    Some(picture)
}

impl App {
    /// Картинка из буфера обмена (PNG в base64), если она там есть.
    pub fn clipboard_image(self: &Rc<Self>, then: impl FnOnce(&Rc<App>, Option<String>) + 'static) {
        let clipboard = WidgetExt::display(&self.window).clipboard();
        if !clipboard.formats().contain_mime_type("image/png") && !clipboard.formats().contain_mime_type("image/jpeg") {
            return then(self, None);
        }
        let app = self.clone();
        clipboard.read_texture_async(None::<&gio::Cancellable>, move |done| {
            let image = done.ok().flatten().map(|t| base64::engine::general_purpose::STANDARD.encode(t.save_to_png_bytes()));
            then(&app, image);
        });
    }

    /// Скопировать текст в буфер обмена.
    pub fn copy_text(&self, text: &str) {
        log::trace!("desk:media::copy_text({})", [chernila_core::journal::arg("text", &text)].join(", "));
        WidgetExt::display(&self.window).clipboard().set_text(text);
    }
}
