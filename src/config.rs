use crate::devices::Kind;
use std::fmt::Write as _;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Position {
    NearTray,
    Left,
}

#[derive(Clone)]
pub struct ItemCfg {
    pub id: String,
    pub name: String,
    pub panel: bool,
    pub tray: bool,
    pub icon: String,
    pub color: u32,
    pub last: Option<u8>,
    pub tray_picture: bool,
}

impl ItemCfg {
    pub fn is_device(&self) -> bool {
        self.id.starts_with("dev:")
    }
}

pub struct Config {
    pub items: Vec<ItemCfg>,
    pub interval_ms: u32,
    pub fahrenheit: bool,
    pub rows: u32,
    pub position: Position,
    pub panel_enabled: bool,
    pub font: String,
    pub weight: i32,
    pub text_scale: u32,
    pub tray_units: bool,
}

pub const SENSORS: &[(&str, &str, bool, &str, u32)] = &[
    ("cpu_temp", "CPU temperature", true, "thermo", 0xFF7A1E),
    ("cpu_load", "CPU load", false, "chip", 0xFFAA32),
    ("cpu_clock", "CPU clock", false, "gauge", 0xF0D246),
    ("cpu_power", "CPU power", false, "bolt", 0xFFC83C),
    ("gpu_temp", "GPU temperature", true, "gpu", 0x76B900),
    ("gpu_load", "GPU load", false, "gpu", 0x46C878),
    ("ram_load", "RAM usage", true, "ram", 0x3C8CFF),
    ("ram_used", "RAM used", false, "ram", 0x5AA0FF),
];

fn sensor_default(id: &str) -> Option<ItemCfg> {
    SENSORS.iter().find(|s| s.0 == id).map(|s| ItemCfg {
        id: s.0.into(),
        name: s.1.into(),
        panel: s.2,
        tray: s.2,
        icon: s.3.into(),
        color: s.4,
        last: None,
        tray_picture: false,
    })
}

pub fn device_default(id: &str, name: &str, kind: Kind) -> ItemCfg {
    let (panel, icon, color) = match kind {
        Kind::Mouse => (true, "mouse", 0xAA64FF),
        Kind::Headset => (true, "headset", 0x00BED2),
        Kind::Keyboard => (false, "keyboard", 0xF06EAA),
        Kind::Other => (false, "battery", 0xC8C8C8),
    };
    ItemCfg { id: id.into(), name: name.into(), panel, tray: panel, icon: icon.into(), color, last: None, tray_picture: true }
}

impl Config {
    fn defaults() -> Config {
        Config {
            items: SENSORS.iter().filter_map(|s| sensor_default(s.0)).collect(),
            interval_ms: 2000,
            fahrenheit: false,
            rows: 2,
            position: Position::NearTray,
            panel_enabled: false,
            font: "Segoe UI".into(),
            weight: 700,
            text_scale: 100,
            tray_units: true,
        }
    }

    fn path() -> std::path::PathBuf {
        crate::util::data_dir().join("settings.ini")
    }

    pub fn load() -> Config {
        let mut c = Config::defaults();
        if let Ok(text) = std::fs::read_to_string(Self::path()) {
            c.parse(&text);
        }
        c
    }

    fn parse(&mut self, text: &str) {
        let mut items: Vec<ItemCfg> = Vec::new();
        let mut section = String::new();
        for line in text.lines() {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].to_string();
                if let Some(id) = section.strip_prefix("item ") {
                    if !items.iter().any(|i| i.id == id) {
                        if let Some(it) = sensor_default(id) {
                            items.push(it);
                        } else if id.starts_with("dev:") {
                            items.push(device_default(id, id, Kind::Other));
                        }
                    }
                }
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            if section == "general" {
                match k {
                    "interval" => self.interval_ms = v.parse().unwrap_or(2000u32).clamp(500, 60000),
                    "fahrenheit" => self.fahrenheit = v == "1",
                    "rows" => self.rows = v.parse().unwrap_or(2u32).clamp(1, 2),
                    "position" => self.position = if v == "left" { Position::Left } else { Position::NearTray },
                    "panel" => self.panel_enabled = v != "0",
                    "font" if !v.is_empty() => self.font = v.to_string(),
                    "weight" => self.weight = match v.parse().unwrap_or(700) { w if w < 500 => 400, w if w < 650 => 600, _ => 700 },
                    "text_scale" => self.text_scale = v.parse().unwrap_or(100u32).clamp(50, 100),
                    "tray_units" => self.tray_units = v != "0",
                    _ => {}
                }
            } else if let Some(id) = section.strip_prefix("item ") {
                if let Some(it) = items.iter_mut().find(|i| i.id == id) {
                    match k {
                        "panel" => it.panel = v == "1",
                        "tray" => it.tray = v == "1",
                        "style" => it.tray_picture = v == "picture",
                        "icon" => it.icon = v.to_string(),
                        "color" => it.color = u32::from_str_radix(v, 16).unwrap_or(it.color) & 0xFFFFFF,
                        "name" if it.is_device() => it.name = v.to_string(),
                        "last" if it.is_device() => it.last = v.parse().ok().filter(|p: &u8| *p <= 100),
                        _ => {}
                    }
                }
            }
        }
        for s in SENSORS {
            if !items.iter().any(|i| i.id == s.0) {
                items.extend(sensor_default(s.0));
            }
        }
        self.items = items;
    }

    pub fn save(&self) {
        let mut s = String::new();
        let _ = writeln!(s, "[general]");
        let _ = writeln!(s, "interval={}", self.interval_ms);
        let _ = writeln!(s, "fahrenheit={}", self.fahrenheit as u8);
        let _ = writeln!(s, "rows={}", self.rows);
        let _ = writeln!(s, "position={}", if self.position == Position::Left { "left" } else { "tray" });
        let _ = writeln!(s, "panel={}", self.panel_enabled as u8);
        let _ = writeln!(s, "font={}", self.font);
        let _ = writeln!(s, "weight={}", self.weight);
        let _ = writeln!(s, "text_scale={}", self.text_scale);
        let _ = writeln!(s, "tray_units={}", self.tray_units as u8);
        for it in &self.items {
            let _ = writeln!(s, "\n[item {}]", it.id);
            if it.is_device() {
                let _ = writeln!(s, "name={}", it.name);
            }
            let _ = writeln!(s, "panel={}", it.panel as u8);
            let _ = writeln!(s, "tray={}", it.tray as u8);
            let _ = writeln!(s, "style={}", if it.tray_picture { "picture" } else { "value" });
            let _ = writeln!(s, "icon={}", it.icon);
            let _ = writeln!(s, "color={:06X}", it.color);
            if let Some(p) = it.last {
                let _ = writeln!(s, "last={p}");
            }
        }
        let _ = std::fs::create_dir_all(crate::util::data_dir());
        let _ = std::fs::write(Self::path(), s);
    }

    pub fn ensure_device(&mut self, id: &str, name: &str, kind: Kind) -> bool {
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            if it.name != name {
                it.name = name.to_string();
                return true;
            }
            return false;
        }
        self.items.push(device_default(id, name, kind));
        true
    }
}
