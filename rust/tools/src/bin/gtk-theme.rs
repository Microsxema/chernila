//! Делает GTK-тему chernila-ink из Matcha-dark-sea: бирюзовый -> оранжевый, серо-зелёные -> чернильные.
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use regex::{Captures, Regex};

// нейтральные цвета Flexoki от тёмного к светлому
const GREYS: [u32; 11] = [0x100f0f, 0x1c1b1a, 0x282726, 0x343331, 0x403e3c, 0x575653, 0x6f6e69, 0x878580, 0xb7b5ac, 0xcecdc3, 0xfffcf0];

/// Цвет как три байта (красный, зелёный, синий).
type Rgb = [u8; 3];

/// Цвет из RGB в оттенок, светлоту и насыщенность (HLS).
fn to_hls([r, g, b]: Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let l = (hi + lo) / 2.0;
    if hi == lo {
        return (0.0, l, 0.0);
    }
    let d = hi - lo;
    let s = if l <= 0.5 { d / (hi + lo) } else { d / (2.0 - hi - lo) };
    let (rc, gc, bc) = ((hi - r) / d, (hi - g) / d, (hi - b) / d);
    let h = if r == hi {
        bc - gc
    } else if g == hi {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    ((h / 6.0).rem_euclid(1.0), l, s)
}

/// Обратно: из HLS в RGB.
fn from_hls(h: f64, l: f64, s: f64) -> Rgb {
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let m2 = if l <= 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let m1 = 2.0 * l - m2;
    let v = |mut hue: f64| {
        hue = hue.rem_euclid(1.0);
        let x = if hue < 1.0 / 6.0 {
            m1 + (m2 - m1) * hue * 6.0
        } else if hue < 0.5 {
            m2
        } else if hue < 2.0 / 3.0 {
            m1 + (m2 - m1) * (2.0 / 3.0 - hue) * 6.0
        } else {
            m1
        };
        (x * 255.0).round() as u8
    };
    [v(h + 1.0 / 3.0), v(h), v(h - 1.0 / 3.0)]
}

/// Перекрашиватель: целевой акцент и кэш уже посчитанных цветов.
struct Painter {
    accent: (f64, f64, f64),
    cache: HashMap<Rgb, Rgb>,
}

impl Painter {
    /// Перекрасить один цвет: бирюзовые оттенки Matcha становятся оранжевыми с той же светлотой, серо-зелёные нейтрали заменяются ближайшими чернильными серыми; чёрный, белый и остальные цвета остаются.
    fn paint(&mut self, c: Rgb) -> Rgb {
        if let Some(p) = self.cache.get(&c) {
            return *p;
        }
        let accent = self.accent;
        let (hue, light, saturation) = to_hls(c);
        let out = if c.iter().all(|v| *v == 0) || c.iter().all(|v| *v == 255) || *c.iter().min().unwrap() == 255 || *c.iter().max().unwrap() == 0 {
            c // тени и белые блики
        } else if (0.38..0.56).contains(&hue) && saturation > 0.3 && light > 0.22 {
            // та же разница по яркости, что была у оттенков бирюзового (#2eb398 — основной)
            from_hls(accent.0, (accent.1 + light - 0.44).clamp(0.08, 0.92), accent.2)
        } else if (0.38..0.62).contains(&hue) && saturation < 0.4 {
            let nearest = GREYS
                .iter()
                .min_by(|a, b| {
                    let d = |x: &&u32| (to_hls([(**x >> 16) as u8, (**x >> 8) as u8, **x as u8]).1 - light).abs();
                    d(a).total_cmp(&d(b))
                })
                .unwrap();
            [(nearest >> 16) as u8, (nearest >> 8) as u8, *nearest as u8]
        } else {
            c
        };
        self.cache.insert(c, out);
        out
    }

    /// Перекрасить все цвета в тексте (#rrggbb и rgb()/rgba()).
    fn text(&mut self, text: &str) -> String {
        let hex = Regex::new(r"#([0-9a-fA-F]{6})\b").unwrap();
        let text = hex
            .replace_all(text, |m: &Captures| {
                let n = u32::from_str_radix(&m[1], 16).unwrap();
                let p = self.paint([(n >> 16) as u8, (n >> 8) as u8, n as u8]);
                format!("#{:02x}{:02x}{:02x}", p[0], p[1], p[2])
            })
            .into_owned();
        let rgb = Regex::new(r"(rgba?)\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)").unwrap();
        rgb.replace_all(&text, |m: &Captures| {
            let v = |i: usize| m[i].parse::<u16>().unwrap_or(0).min(255) as u8;
            let p = self.paint([v(2), v(3), v(4)]);
            format!("{}({}, {}, {}", &m[1], p[0], p[1], p[2])
        })
        .into_owned()
    }

    /// Перекрасить картинку PNG пиксель за пикселем, сохраняя прозрачность.
    fn png(&mut self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let mut decoder = png::Decoder::new(fs::File::open(path)?);
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info()?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf)?;
        let channels = info.color_type.samples();
        let mut pixels = buf[..info.buffer_size()].to_vec();
        if channels >= 3 {
            for px in pixels.chunks_mut(channels) {
                let p = self.paint([px[0], px[1], px[2]]);
                px[..3].copy_from_slice(&p);
            }
        }
        let mut encoder = png::Encoder::new(fs::File::create(path)?, info.width, info.height);
        encoder.set_color(info.color_type);
        encoder.set_depth(info.bit_depth);
        encoder.write_header()?.write_image_data(&pixels)?;
        Ok(())
    }
}

/// Скопировать папку темы рекурсивно и собрать список скопированных файлов; битые ссылки пропускаются.
fn copy_tree(from: &Path, to: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false) {
            copy_tree(&e.path(), &target, files)?;
        } else {
            if fs::copy(e.path(), &target).is_ok() {
                files.push(target); // битые ссылки пропускаем
            }
        }
    }
    Ok(())
}

/// Сделать тему ~/.themes/chernila-ink из /usr/share/themes/Matcha-dark-sea: перекрасить css, svg, rc и png в gtk-2.0, 3.0 и 4.0. Нет исходной темы — тихо пропускает.
fn main() {
    let source = Path::new("/usr/share/themes/Matcha-dark-sea");
    let home = std::env::var("HOME").expect("нет HOME");
    let target = PathBuf::from(home).join(".themes/chernila-ink");
    if !source.is_dir() {
        println!("Нет {} — тему GTK пропускаю", source.display());
        return;
    }
    let mut painter = Painter { accent: to_hls([0xda, 0x70, 0x2c]), cache: HashMap::new() };
    for part in ["gtk-2.0", "gtk-3.0", "gtk-4.0"] {
        if !source.join(part).is_dir() {
            continue;
        }
        let mut files = Vec::new();
        copy_tree(&source.join(part), &target.join(part), &mut files).expect("копирование темы");
        for path in files {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if ["css", "svg", "rc"].contains(&ext) || name == "gtkrc" {
                if let Ok(text) = fs::read_to_string(&path) {
                    fs::write(&path, painter.text(&text)).expect("запись темы");
                }
            } else if ext == "png" && name != "thumbnail.png" {
                if let Err(e) = painter.png(&path) {
                    eprintln!("png {}: {e}", path.display());
                }
            }
        }
    }
}
