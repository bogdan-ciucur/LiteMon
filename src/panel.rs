use crate::app::{post, ItemView, CMD_DETAILS, CMD_MENU};
use crate::config::{Config, Position};
use crate::gfx::{text_mask, text_width, update_layered, Canvas};
use crate::icons;
use crate::theme::Theme;
use crate::util::wide;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "LiteMonPanel";

pub struct Panel {
    pub hwnd: HWND,
    shown: bool,
    last: u64,
    pub rect: RECT,
}

pub unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP => {
            post(CMD_DETAILS, 0);
            0
        }
        WM_RBUTTONUP => {
            post(CMD_MENU, 0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

fn taskbar_hidden(tb: HWND, tbr: &RECT) -> bool {
    unsafe {
        let mut st = 0;
        if SHQueryUserNotificationState(&mut st) == 0
            && matches!(st, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
        {
            return true;
        }
        let mon = MonitorFromWindow(tb, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        tbr.top >= mi.rcMonitor.bottom - 4 || tbr.bottom <= mi.rcMonitor.top + 4 || IsWindowVisible(tb) == 0
    }
}

impl Panel {
    pub fn new() -> Panel {
        Panel { hwnd: null_mut(), shown: false, last: 0, rect: RECT { left: 0, top: 0, right: 0, bottom: 0 } }
    }

    fn ensure(&mut self, tb: HWND) {
        unsafe {
            if !self.hwnd.is_null() && IsWindow(self.hwnd) != 0 && GetWindow(self.hwnd, GW_OWNER) == tb {
                return;
            }
            if !self.hwnd.is_null() && IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
            }
            let class = wide(CLASS);
            self.hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                tb,
                null_mut(),
                crate::app::instance(),
                null(),
            );
            self.shown = false;
            self.last = 0;
        }
    }

    pub fn hide(&mut self) {
        if self.shown && !self.hwnd.is_null() {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
        }
        self.shown = false;
    }

    pub fn destroy(&mut self) {
        unsafe {
            if !self.hwnd.is_null() && IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
            }
        }
        self.hwnd = null_mut();
        self.shown = false;
    }

    pub fn update(&mut self, views: &[ItemView], cfg: &Config, theme: &Theme) {
        if !cfg.panel_enabled || views.is_empty() {
            self.hide();
            return;
        }
        unsafe {
            let cls = wide("Shell_TrayWnd");
            let tb = FindWindowW(cls.as_ptr(), null());
            if tb.is_null() {
                self.hide();
                return;
            }
            let mut tbr: RECT = std::mem::zeroed();
            GetWindowRect(tb, &mut tbr);
            if taskbar_hidden(tb, &tbr) {
                self.hide();
                return;
            }
            self.ensure(tb);
            if self.hwnd.is_null() {
                return;
            }

            let dpi = GetDpiForWindow(tb).max(96);
            let s = dpi as f32 / 96.0;
            let sc = |v: f32| (v * s).round() as i32;
            let tray_cls = wide("TrayNotifyWnd");
            let tray = FindWindowExW(tb, null_mut(), tray_cls.as_ptr(), null());
            let mut trr = tbr;
            if !tray.is_null() {
                GetWindowRect(tray, &mut trr);
            } else {
                trr.left = tbr.right;
            }

            let h = tbr.bottom - tbr.top;
            let icon = sc(16.0);
            let font = sc(12.0 * cfg.text_scale as f32 / 100.0);
            let weight = cfg.weight;
            let line = (font as f32 * 1.34).round() as i32;
            let row_gap = sc(1.0);
            let rows = if cfg.rows >= 2 && h >= 2 * line + row_gap + sc(4.0) { 2 } else { 1 } as usize;
            let gap = sc(4.0);
            let col_gap = sc(11.0);
            let pad = sc(4.0);

            let cols: Vec<&[ItemView]> = views.chunks(rows).collect();
            let widths: Vec<i32> = cols
                .iter()
                .map(|c| {
                    icon + gap
                        + c.iter().map(|v| text_width(v.template, font, weight).max(text_width(&v.text, font, weight))).max().unwrap_or(0)
                })
                .collect();
            let w = pad * 2 + widths.iter().sum::<i32>() + col_gap * (widths.len() as i32 - 1).max(0);

            let x = match cfg.position {
                Position::NearTray => trr.left - w - sc(6.0),
                Position::Left => tbr.left + sc(10.0),
            };
            let y = tbr.top;

            let mut hasher = DefaultHasher::new();
            (x, y, w, h, rows, theme.light_taskbar, cfg.weight, cfg.text_scale, &cfg.font).hash(&mut hasher);
            for v in views {
                (&v.text, &v.icon, v.color, v.status as u8).hash(&mut hasher);
            }
            let key = hasher.finish();
            if key == self.last && self.shown {
                return;
            }
            self.last = key;

            let mut c = Canvas::new(w, h);
            c.clear(0, 1);
            let block = rows as i32 * line + (rows as i32 - 1) * row_gap;
            let top = (h - block) / 2;
            let mut cx = pad;
            for (ci, col) in cols.iter().enumerate() {
                for (ri, v) in col.iter().enumerate() {
                    let ry = top + ri as i32 * (line + row_gap);
                    let m = icons::mask(&v.icon, icon);
                    c.mask(&m, cx, ry + (line - icon) / 2, v.color, 255);
                    let t = text_mask(&v.text, font, weight);
                    c.mask(&t, cx + icon + gap - 1, ry + (line - t.h) / 2, match v.battery { Some(b) if v.online && v.status != crate::theme::Status::Good => b, _ => theme.taskbar(v.status) }, 255);
                }
                cx += widths[ci] + col_gap;
            }

            update_layered(self.hwnd, &c, x, y);
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if !self.shown {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
            self.rect = RECT { left: x, top: y, right: x + w, bottom: y + h };
        }
    }
}
