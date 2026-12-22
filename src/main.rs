#![windows_subsystem = "windows"]

mod app;
mod autostart;
mod config;
mod devices;
mod gfx;
mod icons;
mod panel;
mod pawnio;
mod popup;
mod sensors;
mod settings;
mod setup;
mod theme;
mod tray;
mod util;

use app::*;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use util::wide;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

const MENU_DETAILS: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_REFRESH: usize = 3;
const MENU_ADMIN: usize = 4;
const MENU_EXIT: usize = 5;
const MENU_SETUP: usize = 6;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--uninstall") {
        setup::uninstall();
        return;
    }
    let named_setup = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .is_some_and(|s| s.contains("setup"));
    if args.iter().any(|a| a == "--setup") || named_setup {
        setup::run();
        return;
    }
    let arg_after = |flag: &str| args.iter().position(|a| a == flag).map(|i| args.get(i + 1).cloned());
    if let Some(out) = arg_after("--diag") {
        diag(out.unwrap_or_else(|| "litemon-diag.txt".into()));
        return;
    }
    if let Some(Some(out)) = arg_after("--preview-status") {
        preview_status(&out);
        return;
    }
    if let Some(Some(out)) = arg_after("--preview") {
        let face = args.iter().position(|a| a == "--preview").and_then(|i| args.get(i + 2)).map(|s| s.as_str());
        preview(&out, face);
        return;
    }

    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = wide(r"Local\LiteMon.SingleInstance");
        let mutex = CreateMutexW(null(), 0, name.as_ptr());
        let wait = if args.iter().any(|a| a == "--restarted") { 5000 } else { 0 };
        if !matches!(WaitForSingleObject(mutex, wait), WAIT_OBJECT_0 | WAIT_ABANDONED) {
            return;
        }
        enable_dark_menus();
        register(app::instance());

        let class = wide("LiteMonMain");
        let main = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, null_mut(), null_mut(), instance(), null());
        set_main_hwnd(main);
        ChangeWindowMessageFilterEx(main, WM_APP_QUIT, MSGFLT_ALLOW, null_mut());
        let tc = wide("TaskbarCreated");
        TASKBAR_CREATED.store(RegisterWindowMessageW(tc.as_ptr()), Ordering::Relaxed);

        let shared = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = mpsc::channel();
        let cfg = config::Config::load();
        let interval = cfg.interval_ms;
        let app = App {
            main,
            cfg,
            sensors: sensors::Sensors::new(),
            snap: Default::default(),
            devices: Vec::new(),
            shared: shared.clone(),
            wake: tx,
            theme: theme::Theme::read(),
            panel: panel::Panel::new(),
            tray: tray::Tray::new(),
            popup: popup::Popup::new(),
            settings: settings::Settings::new(),
            elevated: util::is_elevated(),
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        devices::spawn_monitor(main as isize, WM_APP_DEVICES, shared, rx);
        with_app(|a| a.tick());
        SetTimer(main, 1, interval, None);
        if args.iter().any(|a| a == "--settings") {
            with_app(|a| a.open_settings());
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        APP.with(|a| a.borrow_mut().take());
        ReleaseMutex(mutex);
    }
}

unsafe fn register(inst: HINSTANCE) {
    let entries: [(&str, WNDPROC, u32); 5] = [
        ("LiteMonMain", Some(main_proc), 0),
        (panel::CLASS, Some(panel::wndproc), 0),
        (popup::CLASS, Some(popup::wndproc), CS_DROPSHADOW),
        (settings::CLASS, Some(settings::wndproc), CS_HREDRAW | CS_VREDRAW),
        (settings::PICKER_CLASS, Some(settings::picker_proc), CS_DROPSHADOW),
    ];
    for (name, proc_, style) in entries {
        let n = wide(name);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style,
            lpfnWndProc: proc_,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: n.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);
    }
}

unsafe fn enable_dark_menus() {
    let n = wide("uxtheme.dll");
    let lib = LoadLibraryExW(n.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
    if lib.is_null() {
        return;
    }
    if let Some(f) = GetProcAddress(lib, 135usize as *const u8) {
        let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
        set(1);
    }
    if let Some(f) = GetProcAddress(lib, 136usize as *const u8) {
        let flush: unsafe extern "system" fn() = std::mem::transmute(f);
        flush();
    }
}

unsafe fn show_menu(main: HWND) {
    let elevated = with_app_ref(|a| a.elevated).unwrap_or(true);
    let m = CreatePopupMenu();
    let item = |id: usize, text: &str| {
        let t = wide(text);
        AppendMenuW(m, MF_STRING, id, t.as_ptr());
    };
    item(MENU_DETAILS, "Details");
    item(MENU_SETTINGS, "Settings…");
    item(MENU_REFRESH, "Refresh devices");
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    if !pawnio::installed() {
        item(MENU_SETUP, "Set up CPU temperature…");
    }
    if !elevated {
        item(MENU_ADMIN, "Restart as administrator");
    }
    item(MENU_EXIT, "Exit");
    SetMenuDefaultItem(m, MENU_DETAILS as u32, 0);
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(main);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, 0, main, null()) as usize;
    PostMessageW(main, WM_NULL, 0, 0);
    DestroyMenu(m);
    match cmd {
        MENU_DETAILS => post(CMD_DETAILS, 0),
        MENU_SETTINGS => post(CMD_SETTINGS, 0),
        MENU_REFRESH => post(CMD_REFRESH, 0),
        MENU_ADMIN => post(CMD_ADMIN, 0),
        MENU_EXIT => post(CMD_EXIT, 0),
        MENU_SETUP => {
            setup::relaunch_elevated("--setup");
        }
        _ => {}
    }
}

unsafe fn restart_elevated() {
    let exe = wide(&util::exe_path());
    let verb = wide("runas");
    let params = wide("--restarted");
    let r = ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), params.as_ptr(), null(), SW_SHOWNORMAL);
    if r as isize > 32 {
        exit();
    }
}

unsafe fn exit() {
    with_app(|a| a.shutdown());
    PostQuitMessage(0);
}

unsafe extern "system" fn main_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            with_app(|a| a.tick());
            0
        }
        WM_APP_QUIT => {
            exit();
            0
        }
        WM_APP_DEVICES => {
            with_app(|a| a.devices_updated());
            0
        }
        WM_APP_TRAY => {
            match (l & 0xFFFF) as u32 {
                NIN_SELECT | 0x401 => post(CMD_DETAILS, 1),
                WM_CONTEXTMENU => post(CMD_MENU, 1),
                _ => {}
            }
            0
        }
        WM_APP_CMD => {
            match w {
                CMD_DETAILS => {
                    with_app(|a| a.toggle_details());
                }
                CMD_MENU => show_menu(h),
                CMD_SETTINGS => {
                    with_app(|a| a.open_settings());
                }
                CMD_REFRESH => {
                    with_app(|a| a.wake.send(()));
                }
                CMD_ADMIN => restart_elevated(),
                CMD_EXIT => exit(),
                CMD_CUSTOM_COLOR => settings::choose_custom_color(l as usize),
                _ => {}
            }
            0
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            with_app(|a| a.theme_changed());
            DefWindowProcW(h, msg, w, l)
        }
        WM_DISPLAYCHANGE => {
            with_app(|a| a.refresh());
            0
        }
        WM_ENDSESSION => {
            if w != 0 {
                with_app(|a| a.shutdown());
            }
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            with_app(|a| a.taskbar_recreated());
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

fn diag(out: String) {
    let mut log = Vec::new();
    log.push(format!("LiteMon {} diag", env!("CARGO_PKG_VERSION")));
    log.push(format!("elevated: {}  pawnio installed: {}", util::is_elevated(), pawnio::installed()));
    let devices = devices::read_all(&mut log);
    for d in &devices {
        log.push(format!(
            "device: {} [{}] {:?}% online={} approx={} key={}",
            d.name,
            match d.kind {
                devices::Kind::Mouse => "mouse",
                devices::Kind::Keyboard => "keyboard",
                devices::Kind::Headset => "headset",
                devices::Kind::Other => "other",
            },
            d.percent,
            d.online,
            d.approx,
            d.key
        ));
    }
    let mut s = sensors::Sensors::new();
    std::thread::sleep(std::time::Duration::from_millis(600));
    let snap = s.read();
    log.push(format!("cpu: {}  temp status: {:?}", s.cpu_name, s.cpu_temp_status()));
    log.push(format!(
        "cpu temp {:?} load {:?} clock {:?} power {:?}",
        snap.cpu_temp, snap.cpu_load, snap.cpu_clock, snap.cpu_power
    ));
    log.push(format!("gpu {:?} temp {:?} load {:?}", s.gpu_name(), snap.gpu_temp, snap.gpu_load));
    log.push(format!("ram {} / {} ({}%)", snap.mem_used, snap.mem_total, snap.mem_load));
    let _ = std::fs::write(out, log.join("\r\n"));
}

fn preview(out: &str, face: Option<&str>) {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if let Some(f) = face {
        gfx::set_face(f);
    }
    let sizes = [16, 20, 24, 32, 64];
    let cell = 72;
    let n = icons::ICONS.len() as i32;
    let mut c = gfx::Canvas::new(cell * n, cell * sizes.len() as i32 + 140);
    c.clear(0x1C1C1C, 255);
    for (row, &size) in sizes.iter().enumerate() {
        for (i, def) in icons::ICONS.iter().enumerate() {
            let m = icons::mask(def.id, size);
            c.mask(&m, i as i32 * cell + (cell - size) / 2, row as i32 * cell + (cell - size) / 2, 0xF0F0F0, 255);
        }
    }
    let views = [("thermo", 0xFF7A1E, "54°"), ("gpu", 0x76B900, "52°"), ("ram", 0x3C8CFF, "41%"), ("mouse", 0xAA64FF, "56%"), ("headset", 0x00BED2, "--"), ("bolt", 0xFFC83C, "45W")];
    let y0 = cell * sizes.len() as i32 + 20;
    for (scale_i, scale) in [1.0f32, 1.5].iter().enumerate() {
        let icon = (16.0 * scale) as i32;
        let font = (12.0 * scale) as i32;
        let mut x = 10;
        let y = y0 + scale_i as i32 * 50;
        for (id, color, text) in views {
            c.mask(&icons::mask(id, icon), x, y, color, 255);
            let t = gfx::text_mask(text, font, 600);
            c.mask(&t, x + icon + (4.0 * scale) as i32, y + (icon - t.h) / 2, 0xFFFFFF, 255);
            x += icon + t.w + (16.0 * scale) as i32;
        }
    }
    let theme = theme::Theme { light_taskbar: false, light_apps: false };
    let mut x = 520;
    for (online, charging) in [(true, false), (false, false), (true, true)] {
        for (p, icon, color) in [(80u8, "mouse", 0xAA64FF), (35, "headset", 0x00BED2), (10, "keyboard", 0xF06EAA)] {
            let status = if !online { theme::Status::Dim } else if charging { theme::Status::Good } else { theme::Status::Normal };
            let v = ItemView {
                icon: icon.into(),
                color,
                text: format!("{p}%"),
                template: "100%",
                status,
                tip: String::new(),
                level: Some(p),
                picture: true,
                battery: Some(app::battery_color(p, false)),
                online,
            };
            for (k, pic) in [tray::render_picture(&v, &theme, 16), tray::render_value(&v, theme.taskbar(status), 16, 700, true, 100, 0xFFFFFF)].iter().enumerate() {
                let mut big = gfx::Canvas::new(48, 48);
                for yy in 0..48 {
                    for xx in 0..48 {
                        big.px[(yy * 48 + xx) as usize] = pic.px[((yy / 3) * 16 + xx / 3) as usize];
                    }
                }
                let yy = y0 + k as i32 * 56;
                for py in 0..48 {
                    for px in 0..48 {
                        let src = big.px[(py * 48 + px) as usize];
                        if src >> 24 != 0 {
                            let idx = ((yy + py) * c.w + x + px) as usize;
                            let a = src >> 24;
                            let d = c.px[idx];
                            let mix = |sh: u32| ((((src >> sh) & 255) + ((d >> sh) & 255) * (255 - a) / 255).min(255)) << sh;
                            c.px[idx] = 0xFF00_0000 | mix(16) | mix(8) | mix(0);
                        }
                    }
                }
            }
            x += 56;
        }
        x += 24;
    }
    let samples = [("53°", 0x76B900), ("46°", 0xFF7A1E), ("49%", 0x3C8CFF), ("6%", 0xFFAA32), ("--", 0xFF7A1E), ("100%", 0x3C8CFF), ("3.88", 0xF0D246)];
    for (i, (text, color)) in samples.iter().chain(samples.iter()).copied().enumerate() {
        let units = i < samples.len();
        let x = 10 + i as i32 * 56 + if units { 0 } else { 30 };
        let v = ItemView {
            icon: "dot".into(),
            color,
            text: text.into(),
            template: "100%",
            status: theme::Status::Normal,
            tip: String::new(),
            level: None,
            picture: false,
            battery: None,
            online: true,
        };
        let pic = tray::render_value(&v, 0xFFFFFF, 16, 700, units, 100, 0xFFFFFF);
        let yy = c.h - 52;
        for py in 0..48 {
            for px in 0..48 {
                let src = pic.px[((py / 3) * 16 + px / 3) as usize];
                let a = src >> 24;
                if a != 0 {
                    let idx = ((yy + py) * c.w + x + px) as usize;
                    let d = c.px[idx];
                    let mix = |sh: u32| ((((src >> sh) & 255) + ((d >> sh) & 255) * (255 - a) / 255).min(255)) << sh;
                    c.px[idx] = 0xFF00_0000 | mix(16) | mix(8) | mix(0);
                }
            }
        }
    }
    gfx::save_bmp(&c, out);
}

fn zoom_into(dst: &mut gfx::Canvas, src: &gfx::Canvas, x: i32, y: i32, z: i32) {
    for py in 0..src.h * z {
        for px in 0..src.w * z {
            let s = src.px[((py / z) * src.w + px / z) as usize];
            let a = s >> 24;
            if a == 0 {
                continue;
            }
            let idx = ((y + py) * dst.w + x + px) as usize;
            let d = dst.px[idx];
            let mix = |sh: u32| ((((s >> sh) & 255) + ((d >> sh) & 255) * (255 - a) / 255).min(255)) << sh;
            dst.px[idx] = 0xFF00_0000 | mix(16) | mix(8) | mix(0);
        }
    }
}

fn preview_status(out: &str) {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    gfx::set_face("Segoe UI");
    let w = 760;
    let mut c = gfx::Canvas::new(w, 720);
    c.clear(0x101010, 255);
    let cases: [(&str, u32, u8, bool, bool); 6] = [
        ("mouse", 0xAA64FF, 80, true, true),
        ("mouse", 0xAA64FF, 80, false, true),
        ("headset", 0x00BED2, 35, true, true),
        ("headset", 0x00BED2, 35, false, true),
        ("dot", 0xAA64FF, 56, true, false),
        ("dot", 0xAA64FF, 56, false, false),
    ];
    for (band, light) in [(0, false), (1, true)] {
        let theme = theme::Theme { light_taskbar: light, light_apps: light };
        let top = band * 200;
        c.rect(0, top, w, 190, if light { 0xEEEEEE } else { 0x1F1F1F }, 255);
        c.text(if light { "Light taskbar" } else { "Dark taskbar" }, 14, top + 8, 14, 600, theme.taskbar(theme::Status::Normal));
        for (i, (icon, color, p, online, picture)) in cases.iter().enumerate() {
            let status = if *online { theme::Status::Normal } else { theme::Status::Dim };
            let v = ItemView {
                icon: icon.to_string(),
                color: *color,
                text: format!("{p}%"),
                template: "100%",
                status,
                tip: String::new(),
                level: Some(*p),
                picture: *picture,
                battery: Some(app::battery_color(*p, light)),
                online: *online,
            };
            let pic = if *picture {
                tray::render_picture(&v, &theme, 16)
            } else {
                tray::render_value(&v, theme.taskbar(status), 16, 700, true, 100, theme.taskbar(theme::Status::Normal))
            };
            let x = 20 + i as i32 * 122;
            zoom_into(&mut c, &pic, x + 37, top + 38, 1);
            zoom_into(&mut c, &pic, x + 18, top + 64, 4);
            let cap = if *online { "connected" } else { "disconnected" };
            let cw = gfx::text_width(cap, 12, 400);
            c.text(cap, x + 45 - cw / 2, top + 134, 12, 400, theme.taskbar(theme::Status::Dim));
        }
    }
    let theme = theme::Theme { light_taskbar: false, light_apps: false };
    let dev = |icon: &str, color: u32, name: &str, value: &str, vcolor: Option<u32>, online: bool| {
        let mut r = popup::Row::value(Some((icon.into(), if online { color } else { theme.muted() })), name, value.into(), vcolor);
        r.dot = Some(online);
        r
    };
    let p = popup::Popup {
        hwnd: null_mut(),
        rows: vec![
            popup::Row::header("Devices", ""),
            dev("mouse", 0xAA64FF, "PRO X 2", "56%", Some(app::battery_color(56, false)), true),
            dev("headset", 0x00BED2, "WH-1000XM5", "50% · 12 min ago", Some(theme.muted()), false),
            dev("headset", 0x00BED2, "HyperX Cloud III Wireless", "off", Some(theme.muted()), false),
        ],
        scale: 100,
        weight: 700,
    };
    let pc = popup::render(&p, &theme, 96);
    c.text("Details popup", 14, 408, 14, 600, 0xF0F0F0);
    zoom_into(&mut c, &pc, 14, 434, 1);
    gfx::save_bmp(&c, out);
}
