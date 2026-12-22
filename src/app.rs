use crate::config::{Config, ItemCfg};
use crate::devices::{Charge, Device};
use crate::panel::Panel;
use crate::popup::{recently_hidden, Popup, Row};
use crate::sensors::{Sensors, Snapshot};
use crate::settings::Settings;
use crate::theme::{Status, Theme};
use crate::tray::Tray;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_DEVICES: u32 = WM_APP + 1;
pub const WM_APP_TRAY: u32 = WM_APP + 2;
pub const WM_APP_CMD: u32 = WM_APP + 3;
pub const WM_APP_QUIT: u32 = WM_APP + 9;

pub const CMD_DETAILS: usize = 1;
pub const CMD_MENU: usize = 2;
pub const CMD_SETTINGS: usize = 3;
pub const CMD_REFRESH: usize = 4;
pub const CMD_ADMIN: usize = 5;
pub const CMD_EXIT: usize = 6;
pub const CMD_CUSTOM_COLOR: usize = 7;

static MAIN: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    pub static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn with_app_ref<R>(f: impl FnOnce(&App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
}

pub fn main_hwnd() -> HWND {
    MAIN.load(Ordering::Relaxed) as HWND
}

pub fn set_main_hwnd(h: HWND) {
    MAIN.store(h as isize, Ordering::Relaxed);
}

pub fn post(cmd: usize, param: isize) {
    unsafe { PostMessageW(main_hwnd(), WM_APP_CMD, cmd, param) };
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

pub struct ItemView {
    pub icon: String,
    pub color: u32,
    pub text: String,
    pub template: &'static str,
    pub status: Status,
    pub tip: String,
    pub level: Option<u8>,
    pub picture: bool,
    pub battery: Option<u32>,
    pub online: bool,
}

pub fn battery_color(p: u8, light: bool) -> u32 {
    match (p, light) {
        (0..=20, false) => 0xFF4B4B,
        (0..=20, true) => 0xC81E1E,
        (21..=49, false) => 0xFF9A1E,
        (21..=49, true) => 0xC86400,
        (_, false) => 0x46D264,
        (_, true) => 0x1E9E46,
    }
}

pub struct App {
    pub main: HWND,
    pub cfg: Config,
    pub sensors: Sensors,
    pub snap: Snapshot,
    pub devices: Vec<Device>,
    pub shared: Arc<Mutex<Vec<Device>>>,
    pub wake: Sender<()>,
    pub theme: Theme,
    pub panel: Panel,
    pub tray: Tray,
    pub popup: Popup,
    pub settings: Settings,
    pub elevated: bool,
}

fn level(v: f32, warn: f32, hot: f32) -> Status {
    if v >= hot {
        Status::Hot
    } else if v >= warn {
        Status::Warn
    } else {
        Status::Normal
    }
}

fn battery_status(d: &Device) -> Status {
    match d.percent {
        _ if !d.online => Status::Dim,
        None => Status::Dim,
        _ if d.charge == Charge::Charging => Status::Good,
        Some(p) if p <= 20 => Status::Hot,
        Some(p) if p < 50 => Status::Warn,
        _ => Status::Normal,
    }
}

pub fn battery_text(d: &Device) -> String {
    let pct = d.percent.map_or("?".to_string(), |p| format!("{}{}%", if d.approx { "~" } else { "" }, p));
    let ago = || {
        let mins = crate::util::ticks().saturating_sub(d.last_seen) / 60000;
        if d.last_seen == 0 {
            "last known".to_string()
        } else if mins < 1 {
            "just now".to_string()
        } else if mins < 60 {
            format!("{mins} min ago")
        } else {
            format!("{} h ago", mins / 60)
        }
    };
    match (d.online, d.percent.is_some(), d.charge) {
        (false, true, _) => format!("{pct} · {}", ago()),
        (false, false, _) => "off".into(),
        (true, _, Charge::Charging) => format!("{pct} charging"),
        (true, _, Charge::Full) => format!("{pct} full"),
        _ => pct,
    }
}

impl App {
    pub fn temp(&self, c: f32) -> f32 {
        if self.cfg.fahrenheit {
            c * 9.0 / 5.0 + 32.0
        } else {
            c
        }
    }

    fn temp_text(&self, v: Option<f32>) -> String {
        v.map_or("n/a".into(), |c| format!("{:.0} °{}", self.temp(c), if self.cfg.fahrenheit { 'F' } else { 'C' }))
    }

    pub fn device_for(&self, id: &str) -> Option<&Device> {
        let key = id.strip_prefix("dev:")?;
        self.devices.iter().find(|d| d.key == key)
    }

    pub fn view(&self, it: &ItemCfg) -> ItemView {
        let s = &self.snap;
        let dim = || ("--".to_string(), Status::Dim);
        let temp = |v: Option<f32>, w: f32, h: f32| v.map_or_else(dim, |c| (format!("{:.0}°", self.temp(c)), level(c, w, h)));
        let pct = |v: Option<f32>, w: f32, h: f32| v.map_or_else(dim, |p| (format!("{:.0}%", p), level(p, w, h)));
        let watts = |v: Option<f32>| v.map_or_else(dim, |p| (format!("{:.0}W", p), Status::Normal));
        let gb = |b: u64| b as f64 / 1073741824.0;
        let ((text, status), template, detail) = match it.id.as_str() {
            "cpu_temp" => (temp(s.cpu_temp, 70.0, 85.0), "100°", self.temp_text(s.cpu_temp)),
            "gpu_temp" => (temp(s.gpu_temp, 70.0, 83.0), "100°", self.temp_text(s.gpu_temp)),
            "cpu_load" => (pct(s.cpu_load, 80.0, 95.0), "100%", format!("{:.0}%", s.cpu_load.unwrap_or(0.0))),
            "gpu_load" => (pct(s.gpu_load, 80.0, 95.0), "100%", format!("{:.0}%", s.gpu_load.unwrap_or(0.0))),
            "ram_load" => {
                let v = (s.mem_total > 0).then_some(s.mem_load as f32);
                (pct(v, 80.0, 90.0), "100%", format!("{:.1} / {:.1} GB ({}%)", gb(s.mem_used), gb(s.mem_total), s.mem_load))
            }
            "ram_used" => {
                let v = (s.mem_total > 0).then(|| (format!("{:.1}G", gb(s.mem_used)), Status::Normal));
                (v.unwrap_or_else(dim), "88.8G", format!("{:.1} / {:.1} GB", gb(s.mem_used), gb(s.mem_total)))
            }
            "cpu_clock" => {
                let v = s.cpu_clock.map(|m| (format!("{:.2}", m / 1000.0), Status::Normal));
                (v.unwrap_or_else(dim), "8.88", s.cpu_clock.map_or("n/a".into(), |m| format!("{:.2} GHz", m / 1000.0)))
            }
            "cpu_power" => (watts(s.cpu_power), "888W", s.cpu_power.map_or("n/a".into(), |w| format!("{w:.1} W"))),
            _ => {
                let d = self.device_for(&it.id);
                match (d, d.and_then(|d| d.percent)) {
                    (Some(d), Some(p)) => ((format!("{p}%"), battery_status(d)), "100%", battery_text(d)),
                    (d, _) => match it.last {
                        Some(p) => ((format!("{p}%"), Status::Dim), "100%", format!("{p}% (last known, device asleep or off)")),
                        None => (dim(), "100%", d.map_or("not found".into(), battery_text)),
                    },
                }
            }
        };
        let dev = self.device_for(&it.id);
        let known = it.is_device().then(|| dev.and_then(|d| d.percent).or(it.last)).flatten();
        let level = it.is_device().then(|| known.unwrap_or(0));
        let online = !it.is_device() || dev.is_some_and(|d| d.online && d.percent.is_some());
        let battery = known.map(|p| battery_color(p, self.theme.light_taskbar));
        ItemView {
            icon: it.icon.clone(),
            color: it.color,
            text,
            template,
            status,
            tip: format!("{}: {}", it.name, detail),
            level,
            picture: it.tray_picture,
            battery,
            online,
        }
    }

    fn icon_of(&self, id: &str) -> Option<(String, u32)> {
        self.cfg.items.iter().find(|i| i.id == id).map(|i| (i.icon.clone(), i.color))
    }

    pub fn popup_rows(&self) -> Vec<Row> {
        let s = &self.snap;
        let t = &self.theme;
        let lvl = |v: Option<f32>, w: f32, h: f32| match v.map(|c| level(c, w, h)) {
            Some(Status::Hot) => Some(t.app(Status::Hot)),
            Some(Status::Warn) => Some(t.app(Status::Warn)),
            None => Some(t.muted()),
            _ => None,
        };
        let mut rows = vec![
            Row::header("CPU", &self.sensors.cpu_name),
            Row::value(self.icon_of("cpu_temp"), "Temperature", self.temp_text(s.cpu_temp), lvl(s.cpu_temp, 70.0, 85.0)),
            Row::value(self.icon_of("cpu_load"), "Load", s.cpu_load.map_or("n/a".into(), |v| format!("{v:.0} %")), None),
            Row::value(self.icon_of("cpu_clock"), "Clock", s.cpu_clock.map_or("n/a".into(), |m| format!("{:.2} GHz", m / 1000.0)), None),
        ];
        if let Some(p) = s.cpu_power {
            rows.push(Row::value(self.icon_of("cpu_power"), "Power", format!("{p:.1} W"), None));
        }
        if let Some(name) = self.sensors.gpu_name() {
            rows.push(Row::header("GPU", &name.replace("NVIDIA ", "").replace("GeForce ", "")));
            rows.push(Row::value(self.icon_of("gpu_temp"), "Temperature", self.temp_text(s.gpu_temp), lvl(s.gpu_temp, 70.0, 83.0)));
            rows.push(Row::value(self.icon_of("gpu_load"), "Load", s.gpu_load.map_or("n/a".into(), |v| format!("{v:.0} %")), None));
        }
        let gb = |b: u64| b as f64 / 1073741824.0;
        rows.push(Row::header("Memory", ""));
        rows.push(Row::value(self.icon_of("ram_used"), "Used", format!("{:.1} / {:.1} GB", gb(s.mem_used), gb(s.mem_total)), None));
        rows.push(Row::value(self.icon_of("ram_load"), "Load", format!("{} %", s.mem_load), lvl(Some(s.mem_load as f32), 80.0, 90.0)));
        rows.push(Row::header("Devices", ""));
        if self.devices.is_empty() {
            rows.push(Row::value(None, "Searching…", String::new(), None));
        }
        for d in &self.devices {
            let icon = self.icon_of(&format!("dev:{}", d.key));
            let color = match (battery_status(d), d.percent) {
                (Status::Dim, _) | (_, None) => Some(t.muted()),
                (_, Some(p)) => Some(battery_color(p, t.light_apps)),
            };
            let icon = icon.map(|(id, c)| (id, if d.online { c } else { t.muted() }));
            let mut row = Row::value(icon, &d.name, battery_text(d), color);
            row.dot = Some(d.online);
            rows.push(row);
        }
        if let Some(note) = self.cpu_note() {
            rows.push(Row::note(note));
        }
        rows
    }

    pub fn cpu_note(&self) -> Option<&'static str> {
        match self.sensors.cpu_temp_status()? {
            "PawnIO driver not installed" => Some("CPU temperature needs the free signed PawnIO driver (pawnio.eu), then run LiteMon as administrator."),
            "cannot open PawnIO (run as administrator)" => Some("CPU temperature needs administrator rights: right-click → Restart as administrator."),
            other => Some(other),
        }
    }

    pub fn tick(&mut self) {
        self.snap = self.sensors.read();
        self.refresh();
    }

    pub fn refresh(&mut self) {
        crate::gfx::set_face(&self.cfg.font);
        self.popup.weight = self.cfg.weight;
        let panel_views: Vec<ItemView> = self.cfg.items.iter().filter(|i| i.panel).map(|i| self.view(i)).collect();
        self.panel.update(&panel_views, &self.cfg, &self.theme);
        let tray_items: Vec<(String, ItemView)> = self.cfg.items.iter().filter(|i| i.tray).map(|i| (i.id.clone(), self.view(i))).collect();
        let app_icon = tray_items.is_empty() && (!self.cfg.panel_enabled || panel_views.is_empty());
        self.tray.update(self.main, &tray_items, &self.theme, app_icon, self.cfg.weight, self.cfg.tray_units, self.cfg.text_scale);
        if self.popup.visible() {
            let rows = self.popup_rows();
            self.popup.set_rows(rows);
        }
    }

    pub fn devices_updated(&mut self) {
        self.devices = self.shared.lock().map(|d| d.clone()).unwrap_or_default();
        let mut changed = false;
        let list: Vec<(String, String, crate::devices::Kind)> =
            self.devices.iter().map(|d| (format!("dev:{}", d.key), d.name.clone(), d.kind)).collect();
        for (id, name, kind) in list {
            changed |= self.cfg.ensure_device(&id, &name, kind);
        }
        for d in self.devices.iter().filter(|d| d.online) {
            let id = format!("dev:{}", d.key);
            if let (Some(p), Some(it)) = (d.percent, self.cfg.items.iter_mut().find(|i| i.id == id)) {
                if it.last != Some(p) {
                    it.last = Some(p);
                    changed = true;
                }
            }
        }
        if changed {
            self.cfg.save();
        }
        self.refresh();
        self.settings.relayout(self);
        if self.settings.hwnd.is_null() && !self.popup.visible() {
            crate::util::trim_memory();
        }
    }

    pub fn toggle_details(&mut self) {
        if self.popup.visible() {
            self.popup.hide();
            return;
        }
        if recently_hidden() {
            return;
        }
        let rows = self.popup_rows();
        self.popup.show(rows, &self.theme);
        let _ = self.wake.send(());
    }

    pub fn changed(&mut self) {
        self.cfg.save();
        self.refresh();
        self.settings.invalidate();
    }

    pub fn theme_changed(&mut self) {
        self.theme = Theme::read();
        self.popup.destroy();
        self.settings.apply_theme(&self.theme);
        self.refresh();
    }

    pub fn taskbar_recreated(&mut self) {
        self.tray.forget();
        self.panel.destroy();
        self.refresh();
    }

    pub fn shutdown(&mut self) {
        self.tray.remove_all(self.main);
        self.panel.destroy();
        self.popup.destroy();
        self.settings.destroy();
    }
}
