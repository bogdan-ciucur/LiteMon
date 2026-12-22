use crate::app::{instance, main_hwnd, with_app, with_app_ref, App, CMD_CUSTOM_COLOR, WM_APP_CMD};
use crate::config::Position;
use crate::gfx::{add, blit, make_icon, raster, text_mask, text_width, Canvas, Mask, Prim};
use crate::icons::{self, ICONS};
use crate::popup::wrap;
use crate::theme::{Status, Theme};
use crate::util::wide;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: &str = "LiteMonSettings";
pub const PICKER_CLASS: &str = "LiteMonPicker";

pub const PALETTE: [u32; 24] = [
    0xFF5A5A, 0xFF7A1E, 0xFFAA32, 0xFFC83C, 0xF0D246, 0xC8E650, 0x76B900, 0x46C878, 0x2EC4A0, 0x00BED2, 0x3CB4FF, 0x3C8CFF,
    0x5A6EFF, 0x8C64FF, 0xAA64FF, 0xD264FF, 0xF06EAA, 0xFF6E8C, 0xFFFFFF, 0xD2D2D2, 0xA0A0A0, 0x787878, 0xB4825A, 0xE6B48C,
];

#[derive(Clone, Copy, PartialEq)]
pub enum Hit {
    Panel(usize),
    Style(usize),
    Tray(usize),
    Icon(usize),
    Color(usize),
    Up(usize),
    Down(usize),
    PanelOn,
    Rows(u32),
    Pos(Position),
    Interval(u32),
    Units(bool),
    Autostart,
    Font,
    Weight(i32),
    TrayUnits(bool),
    Slider,
}

#[derive(Clone, Copy, PartialEq)]
pub enum PickMode {
    Icon,
    Color,
    Font,
}

pub struct Settings {
    pub hwnd: HWND,
    hits: RefCell<Vec<(RECT, Hit)>>,
    hover: Option<Hit>,
    autostart: bool,
    picker: HWND,
    picker_item: usize,
    picker_mode: PickMode,
    picker_hover: Option<usize>,
    picker_hits: RefCell<Vec<(RECT, usize)>>,
    slider: std::cell::Cell<RECT>,
    dragging: bool,
    icons: Vec<HICON>,
}

static UP: [(f32, f32); 3] = [(3.5, 10.5), (8.0, 5.0), (12.5, 10.5)];
static DOWN: [(f32, f32); 3] = [(3.5, 5.5), (8.0, 11.0), (12.5, 5.5)];

pub(crate) fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub(crate) fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

pub(crate) fn ellipsize(s: &str, px: i32, max: i32) -> String {
    if text_width(s, px, 400) <= max {
        return s.to_string();
    }
    let mut chars: Vec<char> = s.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let t: String = chars.iter().collect::<String>() + "…";
        if text_width(&t, px, 400) <= max {
            return t;
        }
    }
    String::new()
}

pub(crate) struct P {
    pub(crate) c: Option<Canvas>,
}

impl P {
    pub(crate) fn rrect(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, rgb: u32) {
        if let Some(c) = &mut self.c {
            c.rrect(x, y, w, h, r, rgb, 255);
        }
    }
    pub(crate) fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, t: f32, rgb: u32) {
        if let Some(c) = &mut self.c {
            c.frame(x, y, w, h, r, t, rgb);
        }
    }
    pub(crate) fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32) {
        if let Some(c) = &mut self.c {
            c.rect(x, y, w, h, rgb, 255);
        }
    }
    pub(crate) fn mask(&mut self, m: &Mask, x: i32, y: i32, rgb: u32) {
        if let Some(c) = &mut self.c {
            c.mask(m, x, y, rgb, 255);
        }
    }
    pub(crate) fn text(&mut self, s: &str, x: i32, y: i32, px: i32, weight: i32, rgb: u32) {
        if let Some(c) = &mut self.c {
            c.text(s, x, y, px, weight, rgb);
        }
    }
    pub(crate) fn text_mid(&mut self, s: &str, x: i32, y: i32, h: i32, px: i32, weight: i32, rgb: u32) {
        if let Some(c) = &mut self.c {
            let t = crate::gfx::text_lcd(s, px, weight);
            c.lcd(&t, x, y + (h - t.h) / 2, rgb);
        }
    }
}

pub(crate) fn on_accent(t: &Theme) -> u32 {
    if t.light_apps { 0xFFFFFF } else { 0x000000 }
}

pub(crate) fn checkbox(p: &mut P, x: i32, y: i32, size: i32, checked: bool, hover: bool, t: &Theme, s: f32) {
    let r = 4.0 * s;
    if checked {
        p.rrect(x, y, size, size, r, t.accent());
        if p.c.is_some() {
            let sc = size as f32 / 16.0;
            let m = raster(
                &[add(Prim::Line(3.8, 8.3, 6.8, 11.2, 1.9)), add(Prim::Line(6.8, 11.2, 12.3, 5.0, 1.9))],
                size,
                size,
                sc,
            );
            p.mask(&m, x, y, on_accent(t));
        }
    } else {
        p.rrect(x, y, size, size, r, if hover { t.hover() } else { t.control() });
        p.frame(x, y, size, size, r, 1.2 * s, if hover { t.text() } else { t.border() });
    }
}

fn segmented(p: &mut P, hits: &mut Vec<(RECT, Hit)>, right: i32, y: i32, h: i32, opts: &[(&str, Hit, bool)], hover: Option<Hit>, t: &Theme, s: f32, px: i32) {
    let pad = (12.0 * s) as i32;
    let widths: Vec<i32> = opts.iter().map(|o| text_width(o.0, px, 400) + pad * 2).collect();
    let total: i32 = widths.iter().sum();
    let mut x = right - total;
    let r = 5.0 * s;
    p.rrect(x, y, total, h, r, t.control());
    for (i, (label, hit, selected)) in opts.iter().enumerate() {
        let w = widths[i];
        let inset = (2.0 * s) as i32;
        if *selected {
            p.rrect(x + inset, y + inset, w - inset * 2, h - inset * 2, 4.0 * s, t.accent());
        } else if hover == Some(*hit) {
            p.rrect(x + inset, y + inset, w - inset * 2, h - inset * 2, 4.0 * s, t.hover());
        }
        let tw = text_width(label, px, 400);
        p.text_mid(label, x + (w - tw) / 2, y, h, px, 400, if *selected { on_accent(t) } else { t.text() });
        hits.push((rect(x, y, w, h), *hit));
        x += w;
    }
    p.frame(right - total, y, total, h, r, 1.0 * s, t.border());
}

fn render(app: &App, dpi: u32, height: Option<i32>) -> (Option<Canvas>, i32, Vec<(RECT, Hit)>) {
    let s = dpi as f32 / 96.0;
    let sc = |v: f32| (v * s).round() as i32;
    let t = &app.theme;
    let w = sc(610.0);
    let mut p = P {
        c: height.map(|h| {
            let mut c = Canvas::new(w, h);
            c.clear(t.back(), 255);
            c
        }),
    };
    let mut hits: Vec<(RECT, Hit)> = Vec::new();
    let hover = app.settings.hover;
    let pad = sc(20.0);
    let row_h = sc(36.0);
    let ts = 1.0f32;
    let font = sc(13.0 * ts);
    let small = sc(12.0 * ts);
    let title = sc(15.0 * ts);
    let cell = sc(44.0);
    let order_w = sc(52.0);
    let order_x = w - pad - order_w;
    let color_x = order_x - sc(8.0) - cell;
    let icon_x = color_x - sc(4.0) - cell;
    let style_x = icon_x - sc(4.0) - cell;
    let tray_x = style_x - sc(4.0) - cell;
    let panel_x = tray_x - sc(4.0) - cell;
    let boxs = sc(18.0);

    let mut y = pad;
    p.text_mid("Items", pad, y, sc(24.0), title, 600, t.text());
    let show_panel = app.cfg.panel_enabled;
    let name_end = if show_panel { panel_x } else { tray_x };
    for (label, x, cw) in [("Panel", panel_x, cell), ("Tray", tray_x, cell), ("Shows", style_x, cell), ("Icon", icon_x, cell), ("Color", color_x, cell), ("Order", order_x, order_w)] {
        if label == "Panel" && !show_panel {
            continue;
        }
        let tw = text_width(label, small, 400);
        p.text_mid(label, x + (cw - tw) / 2, y, sc(24.0), small, 400, t.muted());
    }
    y += sc(30.0);

    let n = app.cfg.items.len();
    for (i, it) in app.cfg.items.iter().enumerate() {
        let ry = y;
        let row_hit = |h: Hit| matches!(h, Hit::Panel(j) | Hit::Tray(j) | Hit::Style(j) | Hit::Icon(j) | Hit::Color(j) | Hit::Up(j) | Hit::Down(j) if j == i);
        if hover.is_some_and(row_hit) {
            p.rrect(pad - sc(8.0), ry + sc(2.0), w - pad * 2 + sc(16.0), row_h - sc(4.0), 6.0 * s, t.hover());
        }
        let present = !it.is_device() || app.device_for(&it.id).is_some_and(|d| d.online);
        let name = ellipsize(&it.name, font, name_end - pad - sc(8.0));
        p.text_mid(&name, pad, ry, row_h, font, 400, if present { t.text() } else { t.muted() });

        for (x, checked, hit) in [(panel_x, it.panel, Hit::Panel(i)), (tray_x, it.tray, Hit::Tray(i))] {
            if !show_panel && matches!(hit, Hit::Panel(_)) {
                continue;
            }
            checkbox(&mut p, x + (cell - boxs) / 2, ry + (row_h - boxs) / 2, boxs, checked, hover == Some(hit), t, s);
            hits.push((rect(x, ry, cell, row_h), hit));
        }

        let (bw, bh) = (sc(36.0), sc(26.0));
        let (bx, by) = (style_x + (cell - bw) / 2, ry + (row_h - bh) / 2);
        let hov = hover == Some(Hit::Style(i));
        let fg = if it.tray { t.text() } else { t.muted() };
        p.rrect(bx, by, bw, bh, 5.0 * s, if hov { t.hover() } else { t.control() });
        p.frame(bx, by, bw, bh, 5.0 * s, 1.0 * s, if hov { t.text() } else { t.border() });
        if p.c.is_some() {
            if it.tray_picture {
                let isz = sc(14.0);
                p.mask(&icons::mask(&it.icon, isz), bx + (bw - isz) / 2, by + (bh - isz) / 2, fg);
            } else {
                let px = sc(12.0);
                let tw = text_width("42", px, 700);
                p.text_mid("42", bx + (bw - tw) / 2, by, bh, px, 700, fg);
            }
        }
        hits.push((rect(style_x, ry, cell, row_h), Hit::Style(i)));

        let (bx, by) = (icon_x + (cell - bw) / 2, ry + (row_h - bh) / 2);
        let hov = hover == Some(Hit::Icon(i));
        p.rrect(bx, by, bw, bh, 5.0 * s, if hov { t.hover() } else { t.control() });
        p.frame(bx, by, bw, bh, 5.0 * s, 1.0 * s, if hov { t.text() } else { t.border() });
        if p.c.is_some() {
            let isz = sc(16.0);
            p.mask(&icons::mask(&it.icon, isz), bx + (bw - isz) / 2, by + (bh - isz) / 2, it.color);
        }
        hits.push((rect(icon_x, ry, cell, row_h), Hit::Icon(i)));

        let (sw, sh) = (sc(30.0), sc(20.0));
        let (sx, sy) = (color_x + (cell - sw) / 2, ry + (row_h - sh) / 2);
        let hov = hover == Some(Hit::Color(i));
        p.rrect(sx, sy, sw, sh, 4.0 * s, it.color);
        p.frame(sx, sy, sw, sh, 4.0 * s, if hov { 2.0 * s } else { 1.0 * s }, if hov { t.text() } else { t.border() });
        hits.push((rect(color_x, ry, cell, row_h), Hit::Color(i)));

        let asz = sc(16.0);
        let half = order_w / 2;
        for (k, pts, hit, enabled) in [(0, &UP, Hit::Up(i), i > 0), (1, &DOWN, Hit::Down(i), i + 1 < n)] {
            let ax = order_x + k * half + (half - asz) / 2;
            let color = if !enabled { t.line() } else if hover == Some(hit) { t.text() } else { t.muted() };
            if p.c.is_some() {
                let m = raster(&[add(Prim::Poly(pts))], asz, asz, asz as f32 / 16.0);
                p.mask(&m, ax, ry + (row_h - asz) / 2, color);
            }
            if enabled {
                hits.push((rect(order_x + k * half, ry, half, row_h), hit));
            }
        }
        if i + 1 < n {
            p.rect(pad, ry + row_h, w - pad * 2, 1, t.line());
        }
        y += row_h;
    }

    let ctl_h = sc(28.0);
    let right = w - pad;
    y += sc(18.0);
    p.text_mid("Taskbar panel", pad, y, sc(24.0), title, 600, t.text());
    y += sc(32.0);
    p.text_mid("Show the panel on the taskbar", pad, y, ctl_h, font, 400, t.text());
    checkbox(&mut p, right - boxs, y + (ctl_h - boxs) / 2, boxs, app.cfg.panel_enabled, hover == Some(Hit::PanelOn), t, s);
    hits.push((rect(right - sc(40.0), y, sc(40.0), ctl_h), Hit::PanelOn));
    y += ctl_h + sc(10.0);
    p.text_mid("Rows", pad, y, ctl_h, font, 400, t.text());
    segmented(&mut p, &mut hits, right, y, ctl_h, &[("1", Hit::Rows(1), app.cfg.rows == 1), ("2", Hit::Rows(2), app.cfg.rows == 2)], hover, t, s, font);
    y += ctl_h + sc(10.0);
    p.text_mid("Position", pad, y, ctl_h, font, 400, t.text());
    let pos = app.cfg.position;
    segmented(
        &mut p,
        &mut hits,
        right,
        y,
        ctl_h,
        &[("Next to tray", Hit::Pos(Position::NearTray), pos == Position::NearTray), ("Left side", Hit::Pos(Position::Left), pos == Position::Left)],
        hover,
        t,
        s,
        font,
    );
    y += ctl_h + sc(22.0);

    p.text_mid("Appearance", pad, y, sc(24.0), title, 600, t.text());
    y += sc(32.0);
    p.text_mid("Font", pad, y, ctl_h, font, 400, t.text());
    let fw = (text_width(&app.cfg.font, font, 400) + sc(44.0)).max(sc(170.0));
    let fx = right - fw;
    let hov = hover == Some(Hit::Font);
    p.rrect(fx, y, fw, ctl_h, 5.0 * s, if hov { t.hover() } else { t.control() });
    p.frame(fx, y, fw, ctl_h, 5.0 * s, 1.0 * s, if hov { t.text() } else { t.border() });
    if let Some(c) = &mut p.c {
        let tx = crate::gfx::text_lcd_face(&app.cfg.font, &app.cfg.font, font, 400);
        c.lcd(&tx, fx + sc(10.0), y + (ctl_h - tx.h) / 2, t.text());
        let asz = sc(12.0);
        let m = raster(&[add(Prim::Poly(&DOWN))], asz, asz, asz as f32 / 16.0);
        c.mask(&m, right - sc(12.0) - asz, y + (ctl_h - asz) / 2, t.muted(), 255);
    }
    hits.push((rect(fx, y, fw, ctl_h), Hit::Font));
    y += ctl_h + sc(10.0);
    p.text_mid("Weight", pad, y, ctl_h, font, 400, t.text());
    let wt = app.cfg.weight;
    segmented(
        &mut p,
        &mut hits,
        right,
        y,
        ctl_h,
        &[("Regular", Hit::Weight(400), wt == 400), ("Semibold", Hit::Weight(600), wt == 600), ("Bold", Hit::Weight(700), wt == 700)],
        hover,
        t,
        s,
        font,
    );
    y += ctl_h + sc(10.0);
    p.text_mid("Tray number size", pad, y, ctl_h, font, 400, t.text());
    let ts = app.cfg.text_scale.clamp(50, 100);
    let label = format!("{ts}%");
    let lw = text_width("100%", font, 400);
    p.text_mid(&label, right - lw, y, ctl_h, font, 400, t.muted());
    let track_w = sc(220.0);
    let tx0 = right - lw - sc(14.0) - track_w;
    let ty = y + ctl_h / 2;
    let frac = (ts - 50) as f32 / 50.0;
    let knob_x = tx0 + (frac * track_w as f32).round() as i32;
    p.rrect(tx0, ty - sc(2.0), track_w, sc(4.0), 2.0 * s, t.border());
    p.rrect(tx0, ty - sc(2.0), knob_x - tx0, sc(4.0), 2.0 * s, t.accent());
    let kr = sc(if hover == Some(Hit::Slider) || app.settings.dragging { 9.0 } else { 8.0 });
    p.rrect(knob_x - kr, ty - kr, kr * 2, kr * 2, kr as f32, t.accent());
    p.rrect(knob_x - kr / 2, ty - kr / 2, kr, kr, (kr / 2) as f32, t.back());
    let track = rect(tx0, y, track_w, ctl_h);
    app.settings.slider.set(track);
    hits.push((rect(tx0 - sc(10.0), y, track_w + sc(20.0), ctl_h), Hit::Slider));
    y += ctl_h + sc(10.0);
    p.text_mid("Units on tray icons", pad, y, ctl_h, font, 400, t.text());
    let un = app.cfg.tray_units;
    segmented(&mut p, &mut hits, right, y, ctl_h, &[("Show", Hit::TrayUnits(true), un), ("Hide (bigger digits)", Hit::TrayUnits(false), !un)], hover, t, s, font);
    y += ctl_h + sc(22.0);

    p.text_mid("General", pad, y, sc(24.0), title, 600, t.text());
    y += sc(32.0);
    p.text_mid("Refresh every", pad, y, ctl_h, font, 400, t.text());
    let iv = app.cfg.interval_ms;
    let opts: Vec<(&str, Hit, bool)> =
        [("1 s", 1000), ("2 s", 2000), ("3 s", 3000), ("5 s", 5000)].iter().map(|&(l, ms)| (l, Hit::Interval(ms), iv == ms)).collect();
    segmented(&mut p, &mut hits, right, y, ctl_h, &opts, hover, t, s, font);
    y += ctl_h + sc(10.0);
    p.text_mid("Temperature unit", pad, y, ctl_h, font, 400, t.text());
    let f = app.cfg.fahrenheit;
    segmented(&mut p, &mut hits, right, y, ctl_h, &[("°C", Hit::Units(false), !f), ("°F", Hit::Units(true), f)], hover, t, s, font);
    y += ctl_h + sc(10.0);
    p.text_mid("Start with Windows", pad, y, ctl_h, font, 400, t.text());
    checkbox(&mut p, right - boxs, y + (ctl_h - boxs) / 2, boxs, app.settings.autostart, hover == Some(Hit::Autostart), t, s);
    hits.push((rect(right - sc(40.0), y, sc(40.0), ctl_h), Hit::Autostart));
    y += ctl_h + sc(16.0);

    let (note, color) = match app.cpu_note() {
        Some(n) => (n.to_string(), t.app(Status::Warn)),
        None => ("CPU temperature and power are read through PawnIO.".to_string(), t.muted()),
    };
    for line in wrap(&note, small, w - pad * 2) {
        p.text(&line, pad, y, small, 400, color);
        y += sc(17.0);
    }
    y += pad;
    (p.c, y, hits)
}

pub const FONT_CHOICES: [&str; 14] = [
    "Segoe UI",
    "Segoe UI Variable Text",
    "Bahnschrift",
    "Arial",
    "Calibri",
    "Candara",
    "Corbel",
    "Tahoma",
    "Verdana",
    "Trebuchet MS",
    "Consolas",
    "Cascadia Mono",
    "Lucida Console",
    "Georgia",
];

thread_local! {
    static INSTALLED_FONTS: RefCell<Option<Vec<&'static str>>> = const { RefCell::new(None) };
}

fn font_list() -> Vec<&'static str> {
    INSTALLED_FONTS.with(|f| {
        f.borrow_mut()
            .get_or_insert_with(|| FONT_CHOICES.iter().copied().filter(|n| crate::gfx::font_installed(n)).collect())
            .clone()
    })
}

fn picker_layout(mode: PickMode, s: f32) -> (usize, i32, i32, usize) {
    let sc = |v: f32| (v * s).round() as i32;
    match mode {
        PickMode::Icon => (6, sc(40.0), sc(10.0), ICONS.len()),
        PickMode::Color => (6, sc(34.0), sc(10.0), PALETTE.len() + 1),
        PickMode::Font => (1, sc(32.0), sc(8.0), font_list().len()),
    }
}

fn picker_size(mode: PickMode, s: f32) -> (i32, i32) {
    let (cols, cell, pad, n) = picker_layout(mode, s);
    if mode == PickMode::Font {
        return ((280.0 * s) as i32, pad * 2 + cell * n as i32);
    }
    let rows = n.div_ceil(cols) as i32;
    let label = if mode == PickMode::Icon { (26.0 * s) as i32 } else { 0 };
    (pad * 2 + cell * cols as i32, pad * 2 + cell * rows + label)
}

fn render_picker(app: &App, dpi: u32) -> (Canvas, Vec<(RECT, usize)>) {
    let st = &app.settings;
    let s = dpi as f32 / 96.0;
    let t = &app.theme;
    let (w, h) = picker_size(st.picker_mode, s);
    let (cols, cell, pad, n) = picker_layout(st.picker_mode, s);
    let mut c = Canvas::new(w, h);
    c.clear(t.back(), 255);
    let mut hits = Vec::new();
    if st.picker_mode == PickMode::Font {
        let px = (14.0 * s).round() as i32;
        for (i, name) in font_list().iter().enumerate() {
            let y = pad + i as i32 * cell;
            let inset = (3.0 * s) as i32;
            let selected = name.eq_ignore_ascii_case(&app.cfg.font);
            if selected || st.picker_hover == Some(i) {
                c.rrect(inset, y + inset / 2, w - inset * 2, cell - inset, 5.0 * s, t.hover(), 255);
            }
            if selected {
                c.rect(inset, y + cell / 4, (3.0 * s) as i32, cell / 2, t.accent(), 255);
            }
            let tx = crate::gfx::text_lcd_face(name, name, px, 400);
            c.lcd(&tx, (14.0 * s) as i32, y + (cell - tx.h) / 2, t.text());
            hits.push((rect(0, y, w, cell), i));
        }
        let _ = cols;
        return (c, hits);
    }
    let item = &app.cfg.items[st.picker_item.min(app.cfg.items.len() - 1)];
    for i in 0..n {
        let (cx, cy) = (pad + (i % cols) as i32 * cell, pad + (i / cols) as i32 * cell);
        let inset = (3.0 * s) as i32;
        let (x, y, cw) = (cx + inset, cy + inset, cell - inset * 2);
        let hov = st.picker_hover == Some(i);
        match st.picker_mode {
            PickMode::Icon => {
                let selected = ICONS[i].id == item.icon;
                if selected {
                    c.rrect(x, y, cw, cw, 6.0 * s, t.hover(), 255);
                    c.frame(x, y, cw, cw, 6.0 * s, 1.5 * s, t.accent());
                } else if hov {
                    c.rrect(x, y, cw, cw, 6.0 * s, t.hover(), 255);
                }
                let isz = (20.0 * s).round() as i32;
                c.mask(&icons::mask(ICONS[i].id, isz), x + (cw - isz) / 2, y + (cw - isz) / 2, item.color, 255);
            }
            PickMode::Color => {
                if i < PALETTE.len() {
                    let sw = cw - (4.0 * s) as i32;
                    let o = (2.0 * s) as i32;
                    c.rrect(x + o, y + o, sw, sw, 5.0 * s, PALETTE[i], 255);
                    let sel = PALETTE[i] == item.color;
                    if sel || hov {
                        c.frame(x, y, cw, cw, 6.0 * s, 1.5 * s, if sel { t.accent() } else { t.text() });
                    }
                } else {
                    if hov {
                        c.rrect(x, y, cw, cw, 6.0 * s, t.hover(), 255);
                    }
                    c.frame(x, y, cw, cw, 6.0 * s, 1.0 * s, t.border());
                    let px = (14.0 * s) as i32;
                    let tw = text_width("…", px, 600);
                    let m = text_mask("…", px, 600);
                    c.mask(&m, x + (cw - tw) / 2, y + (cw - m.h) / 2, t.text(), 255);
                }
            }
            PickMode::Font => {}
        }
        hits.push((rect(cx, cy, cell, cell), i));
    }
    if st.picker_mode == PickMode::Icon {
        let idx = st.picker_hover.unwrap_or_else(|| ICONS.iter().position(|d| d.id == item.icon).unwrap_or(0));
        let px = (12.0 * s) as i32;
        let m = text_mask(ICONS[idx].name, px, 400);
        c.mask(&m, (w - m.w) / 2, h - pad - (20.0 * s) as i32 + ((20.0 * s) as i32 - m.h) / 2, t.muted(), 255);
    }
    (c, hits)
}

pub(crate) fn lparam_xy(l: LPARAM) -> (i32, i32) {
    ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32)
}

pub(crate) fn track_leave(h: HWND) {
    unsafe {
        let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
        TrackMouseEvent(&mut t);
    }
}

pub unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let dpi = GetDpiForWindow(h).max(96);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            with_app_ref(|a| {
                let (c, _, hits) = render(a, dpi, Some(rc.bottom.max(1)));
                if let Some(c) = c {
                    blit(dc, &c, 0, 0);
                }
                *a.settings.hits.borrow_mut() = hits;
            });
            EndPaint(h, &ps);
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = lparam_xy(l);
            let on_slider = with_app_ref(|a| a.settings.hits.borrow().iter().any(|(r, hit)| *hit == Hit::Slider && inside(r, x, y))) == Some(true);
            if on_slider {
                SetCapture(h);
                with_app(|a| {
                    a.settings.dragging = true;
                    a.slide_to(x);
                });
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(l);
            track_leave(h);
            with_app(|a| {
                if a.settings.dragging {
                    a.slide_to(x);
                    return;
                }
                let hit = a.settings.hits.borrow().iter().find(|(r, _)| inside(r, x, y)).map(|(_, hit)| *hit);
                if hit != a.settings.hover {
                    a.settings.hover = hit;
                    InvalidateRect(h, null(), 0);
                }
            });
            0
        }
        0x02A3 => {
            with_app(|a| {
                if a.settings.hover.take().is_some() {
                    InvalidateRect(h, null(), 0);
                }
            });
            0
        }
        WM_SETCURSOR => {
            if (l & 0xFFFF) as u32 == HTCLIENT && with_app_ref(|a| a.settings.hover.is_some()) == Some(true) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            DefWindowProcW(h, msg, w, l)
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(l);
            if with_app_ref(|a| a.settings.dragging) == Some(true) {
                ReleaseCapture();
                with_app(|a| {
                    a.settings.dragging = false;
                    a.slide_to(x);
                    a.cfg.save();
                    a.settings.invalidate();
                });
                return 0;
            }
            let hit = with_app_ref(|a| a.settings.hits.borrow().iter().find(|(r, _)| inside(r, x, y)).map(|(_, hit)| *hit)).flatten();
            if let Some(hit) = hit {
                with_app(|a| a.settings_click(hit));
            }
            0
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            with_app_ref(|a| a.settings.relayout(a));
            0
        }
        WM_DESTROY => {
            with_app(|a| {
                a.settings.hwnd = null_mut();
                a.settings.picker = null_mut();
                a.settings.hover = None;
                for i in a.settings.icons.drain(..) {
                    DestroyIcon(i);
                }
            });
            crate::util::trim_memory();
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

pub unsafe extern "system" fn picker_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            if (w & 0xFFFF) as u32 == WA_INACTIVE {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            0
        }
        WM_KEYDOWN if w as u16 == VK_ESCAPE => {
            PostMessageW(h, WM_CLOSE, 0, 0);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let dpi = GetDpiForWindow(h).max(96);
            with_app_ref(|a| {
                let (c, hits) = render_picker(a, dpi);
                blit(dc, &c, 0, 0);
                *a.settings.picker_hits.borrow_mut() = hits;
            });
            EndPaint(h, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(l);
            track_leave(h);
            with_app(|a| {
                let hit = a.settings.picker_hits.borrow().iter().find(|(r, _)| inside(r, x, y)).map(|(_, i)| *i);
                if hit != a.settings.picker_hover {
                    a.settings.picker_hover = hit;
                    InvalidateRect(h, null(), 0);
                }
            });
            0
        }
        0x02A3 => {
            with_app(|a| {
                if a.settings.picker_hover.take().is_some() {
                    InvalidateRect(h, null(), 0);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(l);
            let hit = with_app_ref(|a| a.settings.picker_hits.borrow().iter().find(|(r, _)| inside(r, x, y)).map(|(_, i)| *i)).flatten();
            if let Some(i) = hit {
                with_app(|a| a.picker_choose(i));
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            0
        }
        WM_DESTROY => {
            with_app(|a| {
                if a.settings.picker == h {
                    a.settings.picker = null_mut();
                    a.settings.picker_hover = None;
                }
            });
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

fn set_dark(h: HWND, t: &Theme) {
    let dark: i32 = (!t.light_apps) as i32;
    unsafe { DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const _ as _, 4) };
}

impl Settings {
    pub fn new() -> Settings {
        Settings {
            hwnd: null_mut(),
            hits: RefCell::new(Vec::new()),
            hover: None,
            autostart: false,
            picker: null_mut(),
            picker_item: 0,
            picker_mode: PickMode::Icon,
            picker_hover: None,
            picker_hits: RefCell::new(Vec::new()),
            slider: std::cell::Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }),
            dragging: false,
            icons: Vec::new(),
        }
    }

    pub fn invalidate(&self) {
        unsafe {
            if !self.hwnd.is_null() {
                InvalidateRect(self.hwnd, null(), 0);
            }
            if !self.picker.is_null() {
                InvalidateRect(self.picker, null(), 0);
            }
        }
    }

    pub fn apply_theme(&self, t: &Theme) {
        if !self.hwnd.is_null() {
            set_dark(self.hwnd, t);
        }
        self.invalidate();
    }

    fn style() -> u32 {
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX
    }

    pub fn relayout(&self, app: &App) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd).max(96);
            let (_, h, _) = render(app, dpi, None);
            let w = (610.0 * dpi as f32 / 96.0).round() as i32;
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(self.hwnd, &mut rc);
            if rc.bottom != h || rc.right != w {
                let mut r = rect(0, 0, w, h);
                AdjustWindowRectExForDpi(&mut r, Self::style(), 0, 0, dpi);
                SetWindowPos(self.hwnd, null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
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
        self.picker = null_mut();
    }
}

impl App {
    pub fn open_settings(&mut self) {
        unsafe {
            if !self.settings.hwnd.is_null() {
                ShowWindow(self.settings.hwnd, SW_RESTORE);
                SetForegroundWindow(self.settings.hwnd);
                return;
            }
            self.settings.autostart = crate::autostart::is_enabled();
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let (mut dx, mut dy) = (96u32, 96u32);
            GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            let (_, h, _) = render(self, dx, None);
            let w = (610.0 * dx as f32 / 96.0).round() as i32;
            let mut r = rect(0, 0, w, h);
            AdjustWindowRectExForDpi(&mut r, Settings::style(), 0, 0, dx);
            let (ww, wh) = (r.right - r.left, r.bottom - r.top);
            let wa = mi.rcWork;
            let x = wa.left + (wa.right - wa.left - ww) / 2;
            let y = (wa.top + (wa.bottom - wa.top - wh) / 2).max(wa.top);
            let class = wide(CLASS);
            let title = wide("LiteMon settings");
            let hwnd = CreateWindowExW(0, class.as_ptr(), title.as_ptr(), Settings::style(), x, y, ww, wh, null_mut(), null_mut(), instance(), null());
            if hwnd.is_null() {
                return;
            }
            self.settings.hwnd = hwnd;
            set_dark(hwnd, &self.theme);
            for (size, kind) in [(GetSystemMetrics(SM_CXSMICON), ICON_SMALL), (GetSystemMetrics(SM_CXICON), ICON_BIG)] {
                let mut c = Canvas::new(size, size);
                c.mask(&icons::mask("chip", size), 0, 0, 0x4CC2FF, 255);
                let icon = make_icon(&c);
                SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
                self.settings.icons.push(icon);
            }
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
    }

    pub fn settings_click(&mut self, hit: Hit) {
        let n = self.cfg.items.len();
        match hit {
            Hit::Panel(i) => self.cfg.items[i].panel = !self.cfg.items[i].panel,
            Hit::Tray(i) => self.cfg.items[i].tray = !self.cfg.items[i].tray,
            Hit::Style(i) => self.cfg.items[i].tray_picture = !self.cfg.items[i].tray_picture,
            Hit::Up(i) if i > 0 => self.cfg.items.swap(i, i - 1),
            Hit::Down(i) if i + 1 < n => self.cfg.items.swap(i, i + 1),
            Hit::PanelOn => self.cfg.panel_enabled = !self.cfg.panel_enabled,
            Hit::Rows(r) => self.cfg.rows = r,
            Hit::Pos(p) => self.cfg.position = p,
            Hit::Interval(ms) => {
                self.cfg.interval_ms = ms;
                unsafe { SetTimer(self.main, 1, ms, None) };
            }
            Hit::Units(f) => self.cfg.fahrenheit = f,
            Hit::Autostart => {
                let _ = crate::autostart::set(!self.settings.autostart);
                self.settings.autostart = crate::autostart::is_enabled();
            }
            Hit::Icon(i) => return self.open_picker(i, PickMode::Icon),
            Hit::Color(i) => return self.open_picker(i, PickMode::Color),
            Hit::Font => return self.open_picker(0, PickMode::Font),
            Hit::Weight(w) => self.cfg.weight = w,
            Hit::TrayUnits(u) => self.cfg.tray_units = u,
            _ => return,
        }
        self.changed();
    }

    fn open_picker(&mut self, item: usize, mode: PickMode) {
        unsafe {
            let st = &mut self.settings;
            if !st.picker.is_null() {
                DestroyWindow(st.picker);
                st.picker = null_mut();
            }
            st.picker_item = item;
            st.picker_mode = mode;
            st.picker_hover = None;
            let target = match mode {
                PickMode::Icon => Hit::Icon(item),
                PickMode::Color => Hit::Color(item),
                PickMode::Font => Hit::Font,
            };
            let Some(r) = st.hits.borrow().iter().find(|(_, h)| *h == target).map(|(r, _)| *r) else { return };
            let mut pt = POINT { x: r.left, y: r.bottom };
            ClientToScreen(st.hwnd, &mut pt);
            let dpi = GetDpiForWindow(st.hwnd).max(96);
            let s = dpi as f32 / 96.0;
            let (w, h) = picker_size(mode, s);
            let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            let wa = mi.rcWork;
            let x = (pt.x + (44.0 * s) as i32 - w).clamp(wa.left, wa.right - w);
            let mut y = pt.y;
            if y + h > wa.bottom {
                y = pt.y - h - (36.0 * s) as i32;
            }
            let class = wide(PICKER_CLASS);
            let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), null(), WS_POPUP | WS_BORDER, x, y, w, h, st.hwnd, null_mut(), instance(), null());
            if hwnd.is_null() {
                return;
            }
            st.picker = hwnd;
            let round = DWMWCP_ROUND;
            DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const _ as _, 4);
            set_dark(hwnd, &self.theme);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
    }

    fn slide_to(&mut self, x: i32) {
        let r = self.settings.slider.get();
        let w = (r.right - r.left).max(1);
        let frac = ((x - r.left) as f32 / w as f32).clamp(0.0, 1.0);
        let value = (50.0 + frac * 50.0).round() as u32;
        if value != self.cfg.text_scale {
            self.cfg.text_scale = value;
            self.refresh();
        }
        self.settings.invalidate();
    }

    fn picker_choose(&mut self, idx: usize) {
        let item = self.settings.picker_item;
        if self.settings.picker_mode == PickMode::Font {
            if let Some(name) = font_list().get(idx) {
                self.cfg.font = name.to_string();
                self.changed();
                self.settings.relayout(self);
            }
            return;
        }
        if item >= self.cfg.items.len() {
            return;
        }
        match self.settings.picker_mode {
            PickMode::Font => {}
            PickMode::Icon => {
                if let Some(d) = ICONS.get(idx) {
                    self.cfg.items[item].icon = d.id.to_string();
                }
            }
            PickMode::Color => {
                if let Some(&c) = PALETTE.get(idx) {
                    self.cfg.items[item].color = c;
                } else {
                    unsafe { PostMessageW(main_hwnd(), WM_APP_CMD, CMD_CUSTOM_COLOR, item as isize) };
                    return;
                }
            }
        }
        self.changed();
    }
}

pub fn choose_custom_color(item: usize) {
    let Some((owner, current)) = with_app_ref(|a| (a.settings.hwnd, a.cfg.items.get(item).map(|i| i.color))) else { return };
    let Some(current) = current else { return };
    static mut CUSTOM: [u32; 16] = [0xFFFFFF; 16];
    let bgr = |c: u32| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
    unsafe {
        let mut cc: CHOOSECOLORW = std::mem::zeroed();
        cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
        cc.hwndOwner = owner;
        cc.rgbResult = bgr(current);
        cc.lpCustColors = std::ptr::addr_of_mut!(CUSTOM) as *mut u32;
        cc.Flags = CC_RGBINIT | CC_FULLOPEN;
        if ChooseColorW(&mut cc) != 0 {
            let rgb = bgr(cc.rgbResult);
            with_app(|a| {
                if let Some(it) = a.cfg.items.get_mut(item) {
                    it.color = rgb;
                }
                a.changed();
            });
        }
    }
}
