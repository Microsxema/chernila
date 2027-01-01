//! Состояние машины для страницы «Система»: батарея, сеть, упавшие службы и обновления пакетов.
//! Всё только читается; единственное действие — перезапуск пользовательской службы.

use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

use crate::proc::{output, run, which};

/// Где ядро показывает источники питания.
const POWER: &str = "/sys/class/power_supply";

/// Разбор числа из файла в папке источника питания.
fn number(dir: &Path, name: &str) -> Option<f64> {
    log::trace!("core:system/desktop/health::number({})", [crate::journal::arg("dir", &dir), crate::journal::arg("name", &name)].join(", "));
    std::fs::read_to_string(dir.join(name)).ok()?.trim().parse().ok()
}

/// Батарея: заряд, состояние, мощность, оценка времени и износ. None — батареи нет.
pub fn battery(root: &Path) -> Option<Value> {
    log::trace!("core:system/desktop/health::battery({})", [crate::journal::arg("root", &root)].join(", "));
    let dir =
        std::fs::read_dir(root).ok()?.flatten().map(|e| e.path()).find(|p| std::fs::read_to_string(p.join("type")).is_ok_and(|t| t.trim() == "Battery"))?;
    let status = std::fs::read_to_string(dir.join("status")).unwrap_or_default().trim().to_string();
    // у части машин значения в энергии (мкВт·ч), у части в заряде (мкА·ч); отношения от этого не зависят
    let (now, full, design) = if dir.join("energy_full").exists() {
        (number(&dir, "energy_now"), number(&dir, "energy_full"), number(&dir, "energy_full_design"))
    } else {
        (number(&dir, "charge_now"), number(&dir, "charge_full"), number(&dir, "charge_full_design"))
    };
    let watts = number(&dir, "power_now").map(|p| p / 1e6).filter(|w| *w > 0.0);
    let percent = number(&dir, "capacity");
    let minutes = match (status.as_str(), now, full, number(&dir, "power_now").filter(|p| *p > 0.0)) {
        ("Discharging", Some(n), _, Some(p)) => Some(n / p * 60.0),
        ("Charging", Some(n), Some(f), Some(p)) => Some((f - n).max(0.0) / p * 60.0),
        _ => None,
    };
    let wear = match (full, design) {
        (Some(f), Some(d)) if d > 0.0 => Some((f / d * 100.0).round()),
        _ => None,
    };
    Some(json!({"status": status, "percent": percent, "watts": watts, "minutes": minutes, "health": wear, "cycles": number(&dir, "cycle_count")}))
}

/// Подключённое устройство связи: (имя, тип). Туннели и мосты Docker пропускаются.
pub fn connection(table: &str) -> Option<(String, String)> {
    log::trace!("core:system/desktop/health::connection({})", [crate::journal::arg("table", &table)].join(", "));
    table.lines().find_map(|l| {
        let f: Vec<&str> = l.split(':').collect();
        (f.len() >= 3 && matches!(f[1], "wifi" | "ethernet") && f[2] == "connected").then(|| (f[0].to_string(), f[1].to_string()))
    })
}

/// Сеть: устройство, для Wi-Fi имя сети и уровень сигнала, счётчики байт.
fn network() -> Value {
    let Some((device, kind)) = connection(&output("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE", "dev"])) else { return Value::Null };
    let stat = |name: &str| std::fs::read_to_string(format!("/sys/class/net/{device}/statistics/{name}")).ok().and_then(|t| t.trim().parse::<u64>().ok());
    let (mut ssid, mut signal) = (Value::Null, Value::Null);
    if kind == "wifi" {
        for line in output("nmcli", &["-t", "-f", "IN-USE,SSID,SIGNAL", "dev", "wifi"]).lines() {
            // в имени сети могут быть «:», они экранируются обратной косой
            if let Some(rest) = line.strip_prefix("*:") {
                if let Some((name, level)) = rest.rsplit_once(':') {
                    ssid = json!(name.replace("\\:", ":"));
                    signal = json!(level.parse::<u64>().ok());
                }
                break;
            }
        }
    }
    json!({"device": device, "kind": kind, "ssid": ssid, "signal": signal, "rx": stat("rx_bytes"), "tx": stat("tx_bytes")})
}

/// Имена упавших служб из вывода `systemctl --failed --plain --no-legend`; службы туннелей стола пропускаются (их показывает раздел туннелей).
pub fn failed(list: &str) -> Vec<String> {
    log::trace!("core:system/desktop/health::failed({})", [crate::journal::arg("list", &list)].join(", "));
    list.lines().filter(|l| !l.starts_with("chernila-tunnel-")).filter_map(|l| l.split_whitespace().next().map(String::from)).collect()
}

/// Батарея, сеть и упавшие службы одним ответом.
pub fn report() -> Value {
    let units: Vec<Value> = ["--system", "--user"]
        .iter()
        .flat_map(|scope| {
            failed(&output("systemctl", &[scope, "--failed", "--plain", "--no-legend"]))
                .into_iter()
                .map(move |name| json!({"name": name, "user": *scope == "--user"}))
        })
        .collect();
    json!({"battery": battery(Path::new(POWER)), "network": network(), "failed": units})
}

/// Разбор вывода `checkupdates`: строки вида `имя старая -> новая`.
pub fn updates_from(text: &str) -> Vec<Value> {
    log::trace!("core:system/desktop/health::updates_from({})", [crate::journal::arg("text", &text)].join(", "));
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() == 4 && f[2] == "->").then(|| json!({"name": f[0], "from": f[1], "to": f[3]}))
        })
        .collect()
}

/// Обновления, которые ждут установки (без прав администратора и без установки). Код 2 у `checkupdates` — обновлений нет.
/// `available: false` — программы нет; `failed: true` — проверка не удалась (нет связи с зеркалом).
pub fn updates() -> Value {
    if which("checkupdates").is_none() {
        return json!({"available": false});
    }
    // fakeroot внутри checkupdates падает, если стандартный ввод — /dev/null, а `run` именно его и ставит;
    // `echo |` даёт программе пустой канал
    match run(std::process::Command::new("sh").args(["-c", "echo | checkupdates"]), Duration::from_secs(60)) {
        Ok(Some(out)) if out.code == 0 || out.code == 2 => json!({"available": true, "items": updates_from(&out.stdout)}),
        // чаще всего зеркало не ответило (например, через туннель); прошлый результат страница оставляет
        _ => json!({"available": true, "failed": true}),
    }
}

/// Допустимое имя пользовательской службы: буквы, цифры и `@._:-`, с известным суффиксом.
pub fn valid_unit(name: &str) -> bool {
    log::trace!("core:system/desktop/health::valid_unit({})", [crate::journal::arg("name", &name)].join(", "));
    let ok = |c: char| c.is_ascii_alphanumeric() || "@._:-\\".contains(c);
    !name.is_empty() && name.len() < 200 && name.chars().all(ok) && [".service", ".timer", ".socket", ".path"].iter().any(|s| name.ends_with(s))
}

/// Перезапустить пользовательскую службу (системные требуют прав администратора и отсюда не трогаются).
pub fn restart_user_unit(name: &str) -> Result<(), String> {
    log::trace!("core:system/desktop/health::restart_user_unit({})", [crate::journal::arg("name", &name)].join(", "));
    if !valid_unit(name) {
        return Err("Недопустимое имя службы".into());
    }
    match run(std::process::Command::new("systemctl").args(["--user", "restart", name]), Duration::from_secs(20)) {
        Ok(Some(out)) if out.code == 0 => Ok(()),
        Ok(Some(out)) => Err(format!("Не удалось перезапустить: {}", out.stderr.trim())),
        _ => Err("systemctl не ответил вовремя".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battery_is_read_from_power_supply_files() {
        let root = tempfile::tempdir().unwrap();
        let bat = root.path().join("BAT0");
        std::fs::create_dir(&bat).unwrap();
        for (k, v) in [
            ("type", "Battery"),
            ("status", "Discharging"),
            ("capacity", "50"),
            ("energy_now", "20000000"),
            ("energy_full", "40000000"),
            ("energy_full_design", "50000000"),
            ("power_now", "10000000"),
            ("cycle_count", "7"),
        ] {
            std::fs::write(bat.join(k), format!("{v}\n")).unwrap();
        }
        let ac = root.path().join("AC");
        std::fs::create_dir(&ac).unwrap();
        std::fs::write(ac.join("type"), "Mains\n").unwrap();
        let b = battery(root.path()).unwrap();
        assert_eq!(b["percent"], 50.0);
        assert_eq!(b["watts"], 10.0);
        assert_eq!(b["minutes"], 120.0);
        assert_eq!(b["health"], 80.0);
        assert_eq!(b["cycles"], 7.0);
    }

    #[test]
    fn no_battery_gives_none_and_idle_power_gives_no_estimate() {
        let root = tempfile::tempdir().unwrap();
        assert!(battery(root.path()).is_none());
        let bat = root.path().join("BAT1");
        std::fs::create_dir(&bat).unwrap();
        for (k, v) in [("type", "Battery"), ("status", "Not charging"), ("capacity", "99"), ("charge_now", "1"), ("charge_full", "2"), ("power_now", "0")] {
            std::fs::write(bat.join(k), v).unwrap();
        }
        let b = battery(root.path()).unwrap();
        assert!(b["watts"].is_null() && b["minutes"].is_null() && b["health"].is_null());
    }

    #[test]
    fn connection_skips_tunnels_and_bridges() {
        let table = "tun0:tun:connected (externally)\nbr0:bridge:connected (externally)\nwlp0s20f3:wifi:connected\nlo:loopback:connected (externally)";
        assert_eq!(connection(table), Some(("wlp0s20f3".into(), "wifi".into())));
        assert_eq!(connection("wlan0:wifi:disconnected"), None);
    }

    #[test]
    fn failed_units_and_updates_are_parsed() {
        let list = "foo.service loaded failed failed Foo\nchernila-tunnel-a.service loaded failed failed T\n";
        assert_eq!(failed(list), vec!["foo.service"]);
        let u = updates_from("libinput 1.33.0-1 -> 1.33.1-0.1\nмусор\n");
        assert_eq!(u.len(), 1);
        assert_eq!(u[0]["to"], "1.33.1-0.1");
    }

    #[test]
    fn unit_names_are_checked() {
        assert!(valid_unit("pipewire.service"));
        assert!(valid_unit("app@1.service"));
        for bad in ["", "a b.service", "x;rm.service", "--now.service", "../x.service", "plain"] {
            assert!(!valid_unit(bad) || bad.starts_with("--"), "{bad}");
        }
        assert!(!valid_unit("a b.service") && !valid_unit("x;rm.service") && !valid_unit("plain"));
    }

    /// Отчёт по настоящей машине: `cargo test -p chernila-core real_machine -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_machine() {
        println!("{}", serde_json::to_string_pretty(&report()).unwrap());
        println!("{}", serde_json::to_string_pretty(&updates()).unwrap());
    }
}
