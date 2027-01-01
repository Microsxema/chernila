//! Нагрузочный замер хранилища: сколько данных выдерживает стол и как растут время и память.
//! `loadtest [размер…]` — для каждого размера создаёт временную папку данных с N задачами,
//! N/5 заметками (около 1 КБ каждая) и печатает время основных операций, объём файлов и память процесса.
//! Папка для данных — LOADTEST_DIR (по умолчанию временная; на tmpfs запись быстрее, чем на диске). Бюджет на заполнение — переменная LOADTEST_FILL_SECS (по умолчанию 120 с на размер).

use chernila_core::api::Api;
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

fn call(api: &Api, method: &str, args: Value) -> Value {
    api.call(method, &args).unwrap_or_else(|e| panic!("{method}: {}", e.0))
}

/// Резидентная память процесса, МБ (из /proc/self/status).
fn rss_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let kb = s.lines().find(|l| l.starts_with("VmRSS")).and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<f64>().ok());
    kb.unwrap_or(0.0) / 1024.0
}

/// Размер всех файлов папки, МБ.
fn disk_mb(dir: &Path) -> f64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => stack.push(p),
                Ok(m) => total += m.len(),
                _ => {}
            }
        }
    }
    total as f64 / 1048576.0
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Медиана и худшее значение из серии замеров, мс.
fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.total_cmp(b));
    (v[v.len() / 2], *v.last().unwrap())
}

fn timed(n: usize, mut f: impl FnMut(usize)) -> (f64, f64) {
    stats(
        (0..n)
            .map(|i| {
                let t = Instant::now();
                f(i);
                ms(t.elapsed())
            })
            .collect(),
    )
}

/// Одна функция стола в заполнении: сколько нужно создать и как менялось время добавления.
struct Feature {
    name: &'static str,
    every: usize,
    done: usize,
    first: Vec<f64>,
    last: std::collections::VecDeque<f64>,
}

impl Feature {
    fn new(name: &'static str, every: usize) -> Feature {
        Feature { name, every, done: 0, first: vec![], last: Default::default() }
    }
    fn record(&mut self, took: f64) {
        self.done += 1;
        if self.first.len() < 20 {
            self.first.push(took);
        }
        self.last.push_back(took);
        if self.last.len() > 20 {
            self.last.pop_front();
        }
    }
    fn avg(v: impl Iterator<Item = f64>) -> f64 {
        let v: Vec<f64> = v.collect();
        v.iter().sum::<f64>() / v.len().max(1) as f64
    }
}

fn run(size: usize, budget: Duration) {
    let base = std::env::var_os("LOADTEST_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("chernila-loadtest-{}-{size}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("папка данных");
    std::env::set_var("XDG_RUNTIME_DIR", &dir);
    let root = dir.join("desk");
    let rss0 = rss_mb();
    let api = Api::new(&root).expect("открыть хранилище");
    let first_space = call(&api, "state", json!({}))["space"].as_str().unwrap_or_default().to_string();
    let mut spaces = vec![first_space];
    for i in 1..5 {
        let s = call(&api, "add_space", json!({"name": format!("Пространство {i}")}));
        spaces.push(s["id"].as_str().unwrap_or_default().to_string());
    }
    let space = spaces[0].clone();
    let body = "Строка заметки для нагрузочного замера, около шестидесяти знаков.\n".repeat(16);

    // «каждые N задач создавать одну запись этой функции»
    let mut features = [
        Feature::new("задачи", 1),
        Feature::new("заметки", 5),
        Feature::new("вишлист", 10),
        Feature::new("стикеры", 10),
        Feature::new("долги", 20),
        Feature::new("закрепы", 50),
        Feature::new("выборки", (size / 20).max(1)),
    ];
    let (mut ids, mut notes, mut debts) = (vec![], vec![], vec![]);
    let started = Instant::now();
    let mut i = 0;
    while i < size && started.elapsed() < budget {
        for f in features.iter_mut() {
            if i % f.every != 0 || (f.name == "выборки" && f.done >= 20) {
                continue;
            }
            let sp = &spaces[i % spaces.len()];
            let t = Instant::now();
            let made = match f.name {
                "задачи" => call(&api, "add_task", json!({"space": sp, "text": format!("Задача {i} #тег{} завтра", i % 20)})),
                "заметки" => call(&api, "add_note", json!({"space": sp, "title": format!("Заметка {i}"), "body": body})),
                "вишлист" => call(&api, "add_wish", json!({"title": format!("Желание {i}"), "kind": "thing", "price": 1000 + i, "tags": "дом"})),
                "стикеры" => call(&api, "add_sticker", json!({"space": sp, "text": format!("Стикер {i}")})),
                "долги" => call(
                    &api,
                    "add_debt",
                    json!({"who": format!("Человек {}", i % 40), "amount": format!("{} ₽", 500 + i), "direction": "out", "note": "замер"}),
                ),
                "закрепы" => call(&api, "add_pin", json!({"space": sp, "kind": "project", "ref": format!("proj{i}"), "title": format!("Закреп {i}")})),
                _ => call(&api, "save_view", json!({"name": format!("Выборка {i}"), "q": "#тег3 открытые"})),
            };
            f.record(ms(t.elapsed()));
            let id = made["id"].as_str().map(str::to_string).or_else(|| made.as_str().map(str::to_string)).unwrap_or_default();
            match f.name {
                "задачи" if i % spaces.len() == 0 => ids.push(id),
                "заметки" => notes.push((sp.clone(), id)),
                "долги" => debts.push(id),
                _ => {}
            }
        }
        i += 1;
    }
    let fill = started.elapsed();
    let complete = i >= size;
    println!("\n=== размер {size}{} ===", if complete { "" } else { "  (заполнение прервано по бюджету времени)" });
    println!("заполнение: {:.1} с, папка на диске {:.1} МБ", fill.as_secs_f64(), disk_mb(&root));
    println!("добавление, мс (среднее первых 20 → последних 20; рост показывает квадратичную работу):");
    for f in &features {
        println!("  {:<9} {:>6} шт  {:>8.1} → {:>8.1}", f.name, f.done, Feature::avg(f.first.iter().copied()), Feature::avg(f.last.iter().copied()));
    }

    drop(api);
    let t = Instant::now();
    let api = Api::new(&root).expect("повторное открытие");
    println!("открытие папки: {:.1} мс", ms(t.elapsed()));

    println!("чтение и действия, мс (медиана / худшее):");
    let report = |name: &str, n: usize, f: &mut dyn FnMut(usize)| {
        let (m, w) = timed(n, f);
        println!("  {name:<28} {m:>8.1} / {w:.1}");
    };
    let mut bytes = 0;
    report("состояние пространства", 10, &mut |_| bytes = call(&api, "state", json!({"space": space})).to_string().len());
    println!("    (ответ состояния {:.1} МБ)", bytes as f64 / 1048576.0);
    report("календарь (все пространства)", 5, &mut |_| {
        call(&api, "calendar", json!({}));
    });
    report("список долгов", 10, &mut |_| {
        call(&api, "debts", json!({}));
    });
    report("список выборок", 10, &mut |_| {
        call(&api, "views", json!({}));
    });
    for (name, q) in [("выборка #тег", "#тег3"), ("выборка открытые сегодня", "открытые сегодня"), ("выборка свободный текст", "задача 77")]
    {
        report(name, 5, &mut |_| {
            call(&api, "query", json!({"q": q}));
        });
    }
    report("добавить задачу", 20, &mut |i| {
        call(&api, "add_task", json!({"space": space, "text": format!("Новая {i}")}));
    });
    report("править задачу", 20, &mut |i| {
        let id = &ids[(i * 997) % ids.len().max(1)];
        call(&api, "update_task", json!({"space": space, "task": id, "title": format!("Правка {i}")}));
    });
    report("сохранить заметку", 10, &mut |i| {
        let (sp, id) = &notes[(i * 31) % notes.len().max(1)];
        call(&api, "save_note", json!({"space": sp, "name": id, "text": format!("{body}правка {i}")}));
    });
    report("погасить часть долга", 10, &mut |i| {
        call(&api, "pay_debt", json!({"debt": debts[i % debts.len().max(1)], "amount": "1 ₽", "note": ""}));
    });
    let before = rss_mb();
    for _ in 0..200 {
        call(&api, "state", json!({"space": space}));
    }
    let after = rss_mb();
    println!("память процесса: {rss0:.1} МБ до данных, {before:.1} МБ с данными; после 200 чтений состояния {after:.1} МБ ({:+.1})", after - before);
    let _ = std::fs::remove_dir_all(&dir);
}

fn main() {
    let sizes: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let sizes = if sizes.is_empty() { vec![500, 2000, 8000] } else { sizes };
    let secs = std::env::var("LOADTEST_FILL_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(120);
    println!("Нагрузочный замер хранилища: размеры {sizes:?}, бюджет заполнения {secs} с на размер");
    for size in sizes {
        run(size, Duration::from_secs(secs));
    }
}
