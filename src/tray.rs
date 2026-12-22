use crate::app::{ItemView, WM_APP_TRAY};
use crate::gfx::{add, make_icon, raster, text_mask, Canvas, Prim};
use crate::icons;
use crate::theme::{Status, Theme};
use std::cell::RefCell;
use std::collections::HashMap;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Entry {
    uid: u32,
    icon: HICON,
    key: String,
}

pub struct Tray {
    entries: HashMap<String, Entry>,
}

const APP_ID: &str = "#app";

fn uid(id: &str) -> u32 {
    let mut h: u32 = 0x811C9DC5;
    for b in id.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    (h & 0x7FFF_FFFF) | 0x100
}

pub fn render_value(v: &ItemView, fore: u32, size: i32, weight: i32, units: bool, scale: u32, slash_color: u32) -> Canvas {
    let mut c = Canvas::new(size, size);
    let bar = (size / 8).max(2);
    match v.level {
        Some(p) => level_bar(&mut c, v, p, bar),
        None => c.rect(0, size - bar, size, bar, v.color, 255),
    }
    let fore = match v.battery {
        Some(b) if v.online && v.status != Status::Good => b,
        _ => fore,
    };
    let (aw, ah) = (size, size - bar - 1);
    let (text, template) = if units { (v.text.as_str(), "88%") } else { (v.text.trim_end_matches(['%', '°']), "88") };
    let mut px = (digit_px(aw, ah, weight, template) * scale.clamp(50, 100) as i32 / 100).max(6);
    loop {
        let m = text_mask(text, px, weight);
        let Some((x0, _, x1, _)) = m.bbox() else { break };
        let bw = x1 - x0;
        if bw <= aw || px <= 6 {
            let (y0, y1) = digit_rows(px, weight, template);
            let crop = m.crop(x0, y0.min(m.h), x1, y1.min(m.h));
            c.mask(&crop, (aw - bw) / 2, (ah - crop.h) / 2, fore, 255);
            break;
        }
        px -= 1;
    }
    if v.level.is_some() && !v.online {
        slash(&mut c, ah, slash_color);
    }
    c
}

fn slash(c: &mut Canvas, h: i32, color: u32) {
    let w = c.w as f32;
    let hh = h as f32;
    let s = w / 16.0;
    let (x0, y0, x1, y1) = (w * 0.12, hh * 0.92, w * 0.88, hh * 0.08);
    let halo = raster(&[add(Prim::Line(x0, y0, x1, y1, 3.8 * s))], c.w, h, 1.0);
    c.erase(&halo, 0, 0);
    let line = raster(&[add(Prim::Line(x0, y0, x1, y1, 1.6 * s))], c.w, h, 1.0);
    c.mask(&line, 0, 0, color, 235);
}

thread_local! {
    static DIGIT_PX: RefCell<HashMap<(i32, i32, i32, String, &'static str), i32>> = RefCell::new(HashMap::new());
}

fn digit_rows(px: i32, weight: i32, template: &str) -> (i32, i32) {
    text_mask(template, px, weight).bbox().map_or((0, px), |(_, y0, _, y1)| (y0, y1))
}

fn digit_px(aw: i32, ah: i32, weight: i32, template: &'static str) -> i32 {
    let key = (aw, ah, weight, crate::gfx::face(), template);
    if let Some(px) = DIGIT_PX.with(|d| d.borrow().get(&key).copied()) {
        return px;
    }
    let mut px = aw + aw / 2;
    while px > 6 {
        if let Some((x0, y0, x1, y1)) = text_mask(template, px, weight).bbox() {
            if x1 - x0 <= aw && y1 - y0 <= ah {
                break;
            }
        }
        px -= 1;
    }
    DIGIT_PX.with(|d| d.borrow_mut().insert(key, px));
    px
}

fn level_bar(c: &mut Canvas, v: &ItemView, p: u8, bar: i32) {
    let size = c.w;
    let color = v.battery.unwrap_or(v.color);
    let (bg, fg) = if v.online { (80, 255) } else { (45, 150) };
    c.rect(0, size - bar, size, bar, color, bg);
    let fill = (size * p.min(100) as i32 / 100).max(if p > 0 { 1 } else { 0 });
    c.rect(0, size - bar, fill, bar, color, fg);
}

pub fn render_picture(v: &ItemView, theme: &Theme, size: i32) -> Canvas {
    let mut c = Canvas::new(size, size);
    let color = match v.status {
        Status::Dim => theme.taskbar(Status::Dim),
        Status::Good => theme.taskbar(Status::Good),
        Status::Warn | Status::Hot if v.level.is_none() => theme.taskbar(v.status),
        _ => v.color,
    };
    match v.level {
        Some(p) => {
            let bar = (size / 5).max(3);
            let g = size - bar - 1;
            c.mask(&icons::mask(&v.icon, g), (size - g) / 2, 0, color, 255);
            if !v.online {
                slash(&mut c, g, theme.taskbar(Status::Normal));
            }
            level_bar(&mut c, v, p, bar);
        }
        None => c.mask(&icons::mask(&v.icon, size), 0, 0, color, 255),
    }
    c
}

fn render_app(size: i32) -> Canvas {
    let mut c = Canvas::new(size, size);
    c.mask(&icons::mask("chip", size), 0, 0, 0x4CC2FF, 255);
    c
}

impl Tray {
    pub fn new() -> Tray {
        Tray { entries: HashMap::new() }
    }

    fn notify(main: HWND, msg: u32, uid: u32, icon: HICON, tip: &str) -> bool {
        unsafe {
            let mut d: NOTIFYICONDATAW = std::mem::zeroed();
            d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            d.hWnd = main;
            d.uID = uid;
            d.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_SHOWTIP;
            d.uCallbackMessage = WM_APP_TRAY;
            d.hIcon = icon;
            for (i, ch) in tip.encode_utf16().take(127).enumerate() {
                d.szTip[i] = ch;
            }
            if msg == NIM_DELETE {
                return Shell_NotifyIconW(NIM_DELETE, &d) != 0;
            }
            if msg == NIM_MODIFY && Shell_NotifyIconW(NIM_MODIFY, &d) != 0 {
                return true;
            }
            let ok = Shell_NotifyIconW(NIM_ADD, &d) != 0;
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &d);
            ok
        }
    }

    fn set(&mut self, main: HWND, id: &str, key: String, tip: &str, draw: impl FnOnce() -> Canvas) {
        if let Some(e) = self.entries.get(id) {
            if e.key == key {
                return;
            }
        }
        let icon = make_icon(&draw());
        let id_uid = uid(id);
        let existed = self.entries.contains_key(id);
        Self::notify(main, if existed { NIM_MODIFY } else { NIM_ADD }, id_uid, icon, tip);
        if let Some(old) = self.entries.insert(id.to_string(), Entry { uid: id_uid, icon, key }) {
            unsafe { DestroyIcon(old.icon) };
        }
    }

    pub fn update(&mut self, main: HWND, items: &[(String, ItemView)], theme: &Theme, app_icon: bool, weight: i32, units: bool, scale: u32) {
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
        let mut keep: Vec<String> = Vec::new();
        for (id, v) in items {
            let fore = theme.taskbar(v.status);
            let key = format!("{}|{}|{}|{}|{:?}|{}|{}|{}|{}", v.text, fore, v.color, size, v.level, v.picture, v.icon, weight, crate::gfx::face()) + &format!("|{units}|{scale}") + &format!("|{:?}|{}", v.battery, v.online);
            if v.picture {
                self.set(main, id, key, &v.tip, || render_picture(v, theme, size));
            } else {
                self.set(main, id, key, &v.tip, || render_value(v, fore, size, weight, units, scale, theme.taskbar(Status::Normal)));
            }
            keep.push(id.clone());
        }
        if app_icon {
            self.set(main, APP_ID, format!("app{size}"), "LiteMon", || render_app(size));
            keep.push(APP_ID.to_string());
        }
        let stale: Vec<String> = self.entries.keys().filter(|k| !keep.contains(k)).cloned().collect();
        for k in stale {
            if let Some(e) = self.entries.remove(&k) {
                Self::notify(main, NIM_DELETE, e.uid, e.icon, "");
                unsafe { DestroyIcon(e.icon) };
            }
        }
    }

    pub fn forget(&mut self) {
        for (_, e) in self.entries.drain() {
            unsafe { DestroyIcon(e.icon) };
        }
    }

    pub fn remove_all(&mut self, main: HWND) {
        for (_, e) in self.entries.drain() {
            Self::notify(main, NIM_DELETE, e.uid, e.icon, "");
            unsafe { DestroyIcon(e.icon) };
        }
    }
}
