use crate::app::{instance, with_app_ref};
use crate::gfx::{blit, text_lcd, text_width, Canvas};
use crate::icons;
use crate::theme::Theme;
use crate::util::{ticks, wide};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "LiteMonPopup";
static LAST_HIDDEN: AtomicU64 = AtomicU64::new(0);
static WAS_ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Header,
    Value,
    Note,
}

#[derive(Clone)]
pub struct Row {
    pub kind: RowKind,
    pub icon: Option<(String, u32)>,
    pub label: String,
    pub value: String,
    pub color: Option<u32>,
    pub dot: Option<bool>,
}

impl Row {
    pub fn header(label: &str, value: &str) -> Row {
        Row { kind: RowKind::Header, icon: None, label: label.into(), value: value.into(), color: None, dot: None }
    }
    pub fn value(icon: Option<(String, u32)>, label: &str, value: String, color: Option<u32>) -> Row {
        Row { kind: RowKind::Value, icon, label: label.into(), value, color, dot: None }
    }
    pub fn note(text: &str) -> Row {
        Row { kind: RowKind::Note, icon: None, label: text.into(), value: String::new(), color: None, dot: None }
    }
}

pub struct Popup {
    pub hwnd: HWND,
    pub rows: Vec<Row>,
    pub scale: u32,
    pub weight: i32,
}

pub fn recently_hidden() -> bool {
    ticks().saturating_sub(LAST_HIDDEN.load(Ordering::Relaxed)) < 300
}

fn hide(h: HWND) {
    unsafe {
        if IsWindowVisible(h) != 0 {
            ShowWindow(h, SW_HIDE);
            LAST_HIDDEN.store(ticks(), Ordering::Relaxed);
            WAS_ACTIVE.store(false, Ordering::Relaxed);
            crate::util::trim_memory();
        }
    }
}

pub unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            if (w & 0xFFFF) as u32 == WA_INACTIVE {
                if WAS_ACTIVE.load(Ordering::Relaxed) {
                    hide(h);
                }
            } else {
                WAS_ACTIVE.store(true, Ordering::Relaxed);
            }
            0
        }
        WM_KEYDOWN if w as u16 == VK_ESCAPE => {
            hide(h);
            0
        }
        WM_RBUTTONUP => {
            hide(h);
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let dpi = GetDpiForWindow(h).max(96);
            if let Some(c) = with_app_ref(|a| render(&a.popup, &a.theme, dpi)) {
                blit(dc, &c, 0, 0);
            }
            EndPaint(h, &ps);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

struct Metrics {
    s: f32,
    width: i32,
    pad: i32,
    header: i32,
    row: i32,
    note_line: i32,
    font: i32,
    small: i32,
    icon: i32,
}

fn metrics(dpi: u32, scale: u32) -> Metrics {
    let s = dpi as f32 / 96.0 * scale as f32 / 100.0;
    let sc = |v: f32| (v * s).round() as i32;
    Metrics {
        s,
        width: sc(300.0),
        pad: sc(14.0),
        header: sc(30.0),
        row: sc(23.0),
        note_line: sc(16.0),
        font: sc(13.0),
        small: sc(12.0),
        icon: sc(16.0),
    }
}

pub fn wrap(text: &str, px: i32, max: i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        let probe = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if text_width(&probe, px, 400) > max && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = probe;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn height(rows: &[Row], m: &Metrics) -> i32 {
    let mut h = m.pad * 2 - (6.0 * m.s) as i32;
    for r in rows {
        h += match r.kind {
            RowKind::Header => m.header,
            RowKind::Value => m.row,
            RowKind::Note => wrap(&r.label, m.small, m.width - m.pad * 2).len() as i32 * m.note_line + (8.0 * m.s) as i32,
        };
    }
    h
}

pub fn render(p: &Popup, theme: &Theme, dpi: u32) -> Canvas {
    let rows = &p.rows;
    let m = metrics(dpi, p.scale);
    let vw = p.weight.min(600);
    let h = height(rows, &m);
    let mut c = Canvas::new(m.width, h);
    c.clear(theme.back(), 255);
    let mut y = m.pad - (6.0 * m.s) as i32;
    let (left, right) = (m.pad, m.width - m.pad);
    for (i, r) in rows.iter().enumerate() {
        match r.kind {
            RowKind::Header => {
                if i > 0 {
                    c.rect(left, y + (5.0 * m.s) as i32, right - left, 1.max(m.s as i32), theme.line(), 255);
                }
                let t = text_lcd(&r.label, m.font, 600);
                let ty = y + (8.0 * m.s) as i32 + (m.header - (8.0 * m.s) as i32 - t.h) / 2;
                c.lcd(&t, left, ty, theme.text());
                if !r.value.is_empty() {
                    let v = text_lcd(&r.value, m.small, 400);
                    c.lcd(&v, right - v.w, ty + (t.h - v.h) / 2, theme.muted());
                }
                y += m.header;
            }
            RowKind::Value => {
                let mut lx = left;
                if let Some(online) = r.dot {
                    let d = (8.0 * m.s).round() as i32;
                    let dy = y + (m.row - d) / 2;
                    if online {
                        c.rrect(lx, dy, d, d, d as f32 / 2.0, theme.app(crate::theme::Status::Good), 255);
                    } else {
                        c.frame(lx, dy, d, d, d as f32 / 2.0, 1.5 * m.s, theme.muted());
                    }
                    lx += d + (7.0 * m.s) as i32;
                }
                if let Some((id, color)) = &r.icon {
                    let im = icons::mask(id, m.icon);
                    c.mask(&im, lx, y + (m.row - m.icon) / 2, *color, 255);
                    lx += m.icon + (8.0 * m.s) as i32;
                }
                let v = text_lcd(&r.value, m.font, vw);
                let room = right - v.w - (10.0 * m.s) as i32 - lx;
                let label = crate::settings::ellipsize(&r.label, m.font, room);
                let l = text_lcd(&label, m.font, 400);
                c.lcd(&l, lx, y + (m.row - l.h) / 2, theme.muted());
                c.lcd(&v, right - v.w, y + (m.row - v.h) / 2, r.color.unwrap_or(theme.text()));
                y += m.row;
            }
            RowKind::Note => {
                y += (6.0 * m.s) as i32;
                for line in wrap(&r.label, m.small, right - left) {
                    let t = text_lcd(&line, m.small, 400);
                    c.lcd(&t, left, y, theme.app(crate::theme::Status::Warn));
                    y += m.note_line;
                }
                y += (2.0 * m.s) as i32;
            }
        }
    }
    c
}

impl Popup {
    pub fn new() -> Popup {
        Popup { hwnd: null_mut(), rows: Vec::new(), scale: 100, weight: 700 }
    }

    pub fn visible(&self) -> bool {
        !self.hwnd.is_null() && unsafe { IsWindowVisible(self.hwnd) } != 0
    }

    fn create(&mut self, theme: &Theme) {
        unsafe {
            let class = wide(CLASS);
            self.hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                null_mut(),
                null_mut(),
                instance(),
                null(),
            );
            let round = DWMWCP_ROUND;
            DwmSetWindowAttribute(self.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as _, 4);
            let dark: i32 = (!theme.light_apps) as i32;
            DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const _ as _, 4);
        }
    }

    pub fn show(&mut self, rows: Vec<Row>, theme: &Theme) {
        if self.hwnd.is_null() {
            self.create(theme);
        }
        self.rows = rows;
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            let mut dpi_x = 96u32;
            let mut dpi_y = 96u32;
            windows_sys::Win32::UI::HiDpi::GetDpiForMonitor(mon, windows_sys::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            let m = metrics(dpi_x, self.scale);
            let (w, h) = (m.width, height(&self.rows, &m));
            let wa = mi.rcWork;
            let gap = (10.0 * m.s) as i32;
            let x = (pt.x - w / 2).clamp(wa.left + gap, wa.right - w - gap);
            let y = if pt.y > (wa.top + wa.bottom) / 2 { wa.bottom - h - gap } else { wa.top + gap };
            SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
            SetForegroundWindow(self.hwnd);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn hide(&self) {
        if !self.hwnd.is_null() {
            hide(self.hwnd);
        }
    }

    pub fn set_rows(&mut self, rows: Vec<Row>) {
        if !self.visible() {
            return;
        }
        self.rows = rows;
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd).max(96);
            let m = metrics(dpi, self.scale);
            let h = height(&self.rows, &m);
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd, &mut r);
            if r.bottom - r.top != h {
                SetWindowPos(self.hwnd, null_mut(), r.left, r.bottom - h, m.width, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn destroy(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
        self.hwnd = null_mut();
    }
}
