use crate::util::wide;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy)]
pub enum Prim {
    Rect(f32, f32, f32, f32),
    RRect(f32, f32, f32, f32, f32),
    Circle(f32, f32, f32),
    Line(f32, f32, f32, f32, f32),
    Poly(&'static [(f32, f32)]),
}

#[derive(Clone, Copy)]
pub struct Op(pub bool, pub Prim);

pub const fn add(p: Prim) -> Op {
    Op(true, p)
}

pub const fn sub(p: Prim) -> Op {
    Op(false, p)
}

impl Prim {
    fn inside(&self, x: f32, y: f32) -> bool {
        match *self {
            Prim::Rect(x0, y0, x1, y1) => x >= x0 && x < x1 && y >= y0 && y < y1,
            Prim::RRect(x0, y0, x1, y1, r) => {
                if x < x0 || x >= x1 || y < y0 || y >= y1 {
                    return false;
                }
                let dx = (x0 + r - x).max(x - (x1 - r)).max(0.0);
                let dy = (y0 + r - y).max(y - (y1 - r)).max(0.0);
                dx * dx + dy * dy <= r * r
            }
            Prim::Circle(cx, cy, r) => (x - cx) * (x - cx) + (y - cy) * (y - cy) <= r * r,
            Prim::Line(x0, y0, x1, y1, w) => {
                let (vx, vy) = (x1 - x0, y1 - y0);
                let len2 = vx * vx + vy * vy;
                let t = if len2 > 0.0 { (((x - x0) * vx + (y - y0) * vy) / len2).clamp(0.0, 1.0) } else { 0.0 };
                let (px, py) = (x0 + vx * t - x, y0 + vy * t - y);
                px * px + py * py <= w * w * 0.25
            }
            Prim::Poly(pts) => {
                let mut inside = false;
                let mut j = pts.len() - 1;
                for i in 0..pts.len() {
                    let (xi, yi) = pts[i];
                    let (xj, yj) = pts[j];
                    if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                        inside = !inside;
                    }
                    j = i;
                }
                inside
            }
        }
    }
}

#[derive(Clone)]
pub struct Mask {
    pub w: i32,
    pub h: i32,
    pub a: Vec<u8>,
}

impl Mask {
    pub fn bbox(&self) -> Option<(i32, i32, i32, i32)> {
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, -1, -1);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.a[(y * self.w + x) as usize] > 24 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        (x1 >= 0).then_some((x0, y0, x1 + 1, y1 + 1))
    }

    pub fn crop(&self, x0: i32, y0: i32, x1: i32, y1: i32) -> Mask {
        let (w, h) = (x1 - x0, y1 - y0);
        let mut a = vec![0u8; (w * h).max(0) as usize];
        for y in 0..h {
            for x in 0..w {
                a[(y * w + x) as usize] = self.a[((y + y0) * self.w + x + x0) as usize];
            }
        }
        Mask { w, h, a }
    }
}

pub fn raster(ops: &[Op], w: i32, h: i32, scale: f32) -> Mask {
    const SS: i32 = 4;
    let mut a = vec![0u8; (w * h) as usize];
    for py in 0..h {
        for px in 0..w {
            let mut hits = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / scale;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / scale;
                    let mut on = false;
                    for op in ops {
                        if op.1.inside(x, y) {
                            on = op.0;
                        }
                    }
                    hits += on as u32;
                }
            }
            a[(py * w + px) as usize] = (hits * 255 / (SS * SS) as u32) as u8;
        }
    }
    Mask { w, h, a }
}

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas {
        let (w, h) = (w.max(1), h.max(1));
        Canvas { w, h, px: vec![0; (w * h) as usize] }
    }

    pub fn clear(&mut self, rgb: u32, alpha: u8) {
        let v = premul(rgb, alpha as u32);
        self.px.iter_mut().for_each(|p| *p = v);
    }

    fn blend(&mut self, idx: usize, rgb: u32, cov: u32) {
        if cov == 0 {
            return;
        }
        let src = premul(rgb, cov);
        if cov == 255 {
            self.px[idx] = src;
            return;
        }
        let d = self.px[idx];
        let ia = 255 - cov;
        let ch = |s: u32, d: u32, sh: u32| (((s >> sh) & 255) + ((d >> sh) & 255) * ia / 255).min(255) << sh;
        self.px[idx] = ch(src, d, 24) | ch(src, d, 16) | ch(src, d, 8) | ch(src, d, 0);
    }

    pub fn mask(&mut self, m: &Mask, x: i32, y: i32, rgb: u32, alpha: u8) {
        for my in 0..m.h {
            let ty = y + my;
            if ty < 0 || ty >= self.h {
                continue;
            }
            for mx in 0..m.w {
                let tx = x + mx;
                if tx < 0 || tx >= self.w {
                    continue;
                }
                let cov = m.a[(my * m.w + mx) as usize] as u32 * alpha as u32 / 255;
                self.blend((ty * self.w + tx) as usize, rgb, cov);
            }
        }
    }

    pub fn erase(&mut self, m: &Mask, x: i32, y: i32) {
        for my in 0..m.h {
            let ty = y + my;
            if ty < 0 || ty >= self.h {
                continue;
            }
            for mx in 0..m.w {
                let tx = x + mx;
                if tx < 0 || tx >= self.w {
                    continue;
                }
                let keep = 255 - m.a[(my * m.w + mx) as usize] as u32;
                let idx = (ty * self.w + tx) as usize;
                let p = self.px[idx];
                let ch = |sh: u32| (((p >> sh) & 255) * keep / 255) << sh;
                self.px[idx] = ch(24) | ch(16) | ch(8) | ch(0);
            }
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32, alpha: u8) {
        for ty in y.max(0)..(y + h).min(self.h) {
            for tx in x.max(0)..(x + w).min(self.w) {
                self.blend((ty * self.w + tx) as usize, rgb, alpha as u32);
            }
        }
    }

    pub fn rrect(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, rgb: u32, alpha: u8) {
        let m = raster(&[add(Prim::RRect(0.0, 0.0, w as f32, h as f32, r))], w, h, 1.0);
        self.mask(&m, x, y, rgb, alpha);
    }

    pub fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, t: f32, rgb: u32) {
        let (fw, fh) = (w as f32, h as f32);
        let m = raster(
            &[add(Prim::RRect(0.0, 0.0, fw, fh, r)), sub(Prim::RRect(t, t, fw - t, fh - t, (r - t).max(0.0)))],
            w,
            h,
            1.0,
        );
        self.mask(&m, x, y, rgb, 255);
    }

    pub fn text(&mut self, s: &str, x: i32, y: i32, px: i32, weight: i32, rgb: u32) -> i32 {
        let t = text_lcd(s, px, weight);
        self.lcd(&t, x, y, rgb);
        t.w
    }
}

fn premul(rgb: u32, a: u32) -> u32 {
    let r = ((rgb >> 16) & 255) * a / 255;
    let g = ((rgb >> 8) & 255) * a / 255;
    let b = (rgb & 255) * a / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

thread_local! {
    static FONTS: RefCell<HashMap<(i32, i32, u32), HFONT>> = RefCell::new(HashMap::new());
    static FACE: RefCell<String> = RefCell::new("Segoe UI".into());
}

const CLEARTYPE: u32 = 5;

pub fn face() -> String {
    FACE.with(|f| f.borrow().clone())
}

pub fn set_face(name: &str) {
    let changed = FACE.with(|f| {
        let mut f = f.borrow_mut();
        if *f == name {
            return false;
        }
        *f = name.to_string();
        true
    });
    if changed {
        FONTS.with(|fonts| {
            for (_, h) in fonts.borrow_mut().drain() {
                unsafe { DeleteObject(h) };
            }
        });
    }
}

fn create_font(face: &str, px: i32, weight: i32, quality: u32) -> HFONT {
    let face = wide(face);
    unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            quality,
            DEFAULT_PITCH as u32,
            face.as_ptr(),
        )
    }
}

fn font_q(px: i32, weight: i32, quality: u32) -> HFONT {
    let face = FACE.with(|f| f.borrow().clone());
    FONTS.with(|f| *f.borrow_mut().entry((px, weight, quality)).or_insert_with(|| create_font(&face, px, weight, quality)))
}

pub fn font(px: i32, weight: i32) -> HFONT {
    font_q(px, weight, ANTIALIASED_QUALITY as u32)
}

pub fn font_installed(name: &str) -> bool {
    unsafe {
        let f = create_font(name, 16, 400, ANTIALIASED_QUALITY as u32);
        let dc = CreateCompatibleDC(null_mut());
        let old = SelectObject(dc, f);
        let mut buf = [0u16; 64];
        let n = GetTextFaceW(dc, buf.len() as i32, buf.as_mut_ptr());
        SelectObject(dc, old);
        DeleteDC(dc);
        DeleteObject(f);
        n > 0 && String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1).min(buf.len())]).trim_end_matches('\0').eq_ignore_ascii_case(name)
    }
}

pub struct Lcd {
    pub w: i32,
    pub h: i32,
    pub rgb: Vec<u32>,
}

pub fn text_lcd_face(s: &str, face: &str, px: i32, weight: i32) -> Lcd {
    let f = create_font(face, px, weight, CLEARTYPE);
    let t = render_lcd(s, f);
    unsafe { DeleteObject(f) };
    t
}

pub fn text_lcd(s: &str, px: i32, weight: i32) -> Lcd {
    render_lcd(s, font_q(px, weight, CLEARTYPE))
}

fn render_lcd(s: &str, font: HFONT) -> Lcd {
    let text: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let old_font = SelectObject(dc, font);
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut sz);
        let (w, h) = (sz.cx.max(1) + 2, sz.cy.max(1));
        let info = bmi(w, h);
        let mut bits: *mut c_void = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old_bmp = SelectObject(dc, bmp);
        SetTextColor(dc, 0x00FFFFFF);
        SetBkColor(dc, 0);
        SetBkMode(dc, OPAQUE as i32);
        TextOutW(dc, 1, 0, text.as_ptr(), text.len() as i32);
        GdiFlush();
        let rgb = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
        SelectObject(dc, old_bmp);
        SelectObject(dc, old_font);
        DeleteObject(bmp);
        DeleteDC(dc);
        Lcd { w, h, rgb }
    }
}

impl Canvas {
    pub fn lcd(&mut self, t: &Lcd, x: i32, y: i32, rgb: u32) {
        for ty in 0..t.h {
            let dy = y + ty;
            if dy < 0 || dy >= self.h {
                continue;
            }
            for tx in 0..t.w {
                let dx = x + tx;
                if dx < 0 || dx >= self.w {
                    continue;
                }
                let cov = t.rgb[(ty * t.w + tx) as usize];
                if cov & 0xFFFFFF == 0 {
                    continue;
                }
                let idx = (dy * self.w + dx) as usize;
                let d = self.px[idx];
                let mix = |sh: u32| {
                    let c = (cov >> sh) & 255;
                    let s = (rgb >> sh) & 255;
                    let dv = (d >> sh) & 255;
                    ((s * c + dv * (255 - c)) / 255) << sh
                };
                self.px[idx] = (d & 0xFF00_0000) | mix(16) | mix(8) | mix(0);
            }
        }
    }
}

fn bmi(w: i32, h: i32) -> BITMAPINFO {
    let mut bi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    bi
}

pub fn text_width(s: &str, px: i32, weight: i32) -> i32 {
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let old = SelectObject(dc, font(px, weight));
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
        SelectObject(dc, old);
        DeleteDC(dc);
        sz.cx
    }
}

pub fn text_mask(s: &str, px: i32, weight: i32) -> Mask {
    let text: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let old_font = SelectObject(dc, font(px, weight));
        let mut sz = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut sz);
        let (w, h) = (sz.cx.max(1) + 2, sz.cy.max(1));
        let info = bmi(w, h);
        let mut bits: *mut c_void = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let old_bmp = SelectObject(dc, bmp);
        SetTextColor(dc, 0x00FFFFFF);
        SetBkColor(dc, 0);
        SetBkMode(dc, OPAQUE as i32);
        TextOutW(dc, 1, 0, text.as_ptr(), text.len() as i32);
        GdiFlush();
        let src = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
        let a = src.iter().map(|p| ((p >> 8) & 255) as u8).collect();
        SelectObject(dc, old_bmp);
        SelectObject(dc, old_font);
        DeleteObject(bmp);
        DeleteDC(dc);
        Mask { w, h, a }
    }
}

pub fn blit(dc: HDC, c: &Canvas, x: i32, y: i32) {
    let info = bmi(c.w, c.h);
    unsafe {
        SetDIBitsToDevice(dc, x, y, c.w as u32, c.h as u32, 0, 0, 0, c.h as u32, c.px.as_ptr() as _, &info, DIB_RGB_COLORS);
    }
}

pub fn update_layered(hwnd: HWND, c: &Canvas, x: i32, y: i32) {
    unsafe {
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let info = bmi(c.w, c.h);
        let mut bits: *mut c_void = null_mut();
        let bmp = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(c.px.as_ptr(), bits as *mut u32, c.px.len());
        }
        let old = SelectObject(mem, bmp);
        let dst = POINT { x, y };
        let size = SIZE { cx: c.w, cy: c.h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(hwnd, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
    }
}

pub fn make_icon(c: &Canvas) -> HICON {
    unsafe {
        let dc = GetDC(null_mut());
        let info = bmi(c.w, c.h);
        let mut bits: *mut c_void = null_mut();
        let color = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bits.is_null() {
            let dst = std::slice::from_raw_parts_mut(bits as *mut u32, c.px.len());
            for (d, &p) in dst.iter_mut().zip(c.px.iter()) {
                let a = p >> 24;
                *d = if a == 0 {
                    0
                } else {
                    let un = |sh: u32| (((p >> sh) & 255) * 255 / a).min(255) << sh;
                    (a << 24) | un(16) | un(8) | un(0)
                };
            }
        }
        let mask_bits = vec![0u8; (((c.w + 15) / 16) * 2 * c.h) as usize];
        let mask = CreateBitmap(c.w, c.h, 1, 1, mask_bits.as_ptr() as _);
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(mask);
        DeleteObject(color);
        ReleaseDC(null_mut(), dc);
        icon
    }
}

pub fn save_bmp(c: &Canvas, path: &str) {
    let mut out = Vec::with_capacity(54 + c.px.len() * 4);
    let size = 54 + c.px.len() as u32 * 4;
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&c.w.to_le_bytes());
    out.extend_from_slice(&(-c.h).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 24]);
    for p in &c.px {
        out.extend_from_slice(&p.to_le_bytes());
    }
    let _ = std::fs::write(path, out);
}
