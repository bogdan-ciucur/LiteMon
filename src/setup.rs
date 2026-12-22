use crate::gfx::{blit, text_width, Canvas};
use crate::settings::{checkbox, ellipsize, inside, lparam_xy, on_accent, rect, track_leave, P};
use crate::theme::{Status, Theme};
use crate::util::{exe_path, is_elevated, message_box, reg_delete_tree, reg_set_dword, reg_set_string, wide};
use std::cell::RefCell;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_ALG_HANDLE};
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "LiteMonSetup";
const WM_LOG: u32 = WM_APP + 20;
const WM_DONE: u32 = WM_APP + 21;
const NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LiteMon";
const PAWNIO_URL: &str = "https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe";
const PAWNIO_SHA256: &str = "1F519A22E47187F70A1379A48CA604981C4FCF694F4E65B734AAA74A9FBA3032";

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Opt(usize),
    Install,
    Cancel,
    Close,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Ready,
    Working,
    Done(bool),
}

struct State {
    hwnd: HWND,
    theme: Theme,
    opts: [bool; 3],
    pawnio_present: bool,
    log: Vec<(String, Status)>,
    phase: Phase,
    hits: Vec<(RECT, Hit)>,
    hover: Option<Hit>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
    base.join("Programs").join("LiteMon")
}

fn start_menu_link() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
    base.join(r"Microsoft\Windows\Start Menu\Programs\LiteMon.lnk")
}

pub fn relaunch_elevated(arg: &str) -> bool {
    let (verb, exe, params) = (wide("runas"), wide(&exe_path()), wide(arg));
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), exe.as_ptr(), params.as_ptr(), null(), SW_SHOWNORMAL) as isize > 32 }
}

fn close_running() {
    unsafe {
        let class = wide("LiteMonMain");
        let h = FindWindowW(class.as_ptr(), null());
        if h.is_null() {
            return;
        }
        PostMessageW(h, crate::app::WM_APP_CMD, crate::app::CMD_EXIT, 0);
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if FindWindowW(class.as_ptr(), null()).is_null() {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

fn sha256_hex(data: &[u8]) -> String {
    let mut out = [0u8; 32];
    unsafe {
        BCryptHash(0x41usize as BCRYPT_ALG_HANDLE, null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32);
    }
    out.iter().map(|b| format!("{b:02X}")).collect()
}

fn run_quiet(cmd: &str, args: &[&str]) -> Option<i32> {
    Command::new(cmd).args(args).creation_flags(NO_WINDOW).output().ok().map(|o| o.status.code().unwrap_or(-1))
}

fn install_pawnio(log: &dyn Fn(&str, Status)) -> bool {
    log("Installing PawnIO with winget…", Status::Normal);
    let winget = run_quiet(
        "winget",
        &[
            "install",
            "--id",
            "namazso.PawnIO",
            "-e",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
            "--disable-interactivity",
        ],
    );
    if crate::pawnio::installed() {
        log("PawnIO installed.", Status::Good);
        return true;
    }
    match winget {
        None => log("winget is not available, downloading the official installer…", Status::Normal),
        Some(code) => log(&format!("winget did not finish (code {code}), downloading the official installer…"), Status::Normal),
    }
    let file = std::env::temp_dir().join("PawnIO_setup.exe");
    let _ = std::fs::remove_file(&file);
    let path = file.to_string_lossy().to_string();
    if run_quiet("curl.exe", &["-fsSL", "--retry", "2", "-o", &path, PAWNIO_URL]) != Some(0) {
        log("Download failed. Check the internet connection.", Status::Hot);
        return false;
    }
    let Ok(bytes) = std::fs::read(&file) else {
        log("Download failed.", Status::Hot);
        return false;
    };
    if sha256_hex(&bytes) != PAWNIO_SHA256 {
        let _ = std::fs::remove_file(&file);
        log("The downloaded installer failed its checksum check, so it was not run.", Status::Hot);
        return false;
    }
    log("Checksum verified, running the PawnIO installer…", Status::Normal);
    let code = run_quiet(&path, &["-install", "-silent"]);
    let _ = std::fs::remove_file(&file);
    if matches!(code, Some(0) | Some(3010)) && crate::pawnio::installed() {
        log(if code == Some(3010) { "PawnIO installed (a restart may be needed)." } else { "PawnIO installed." }, Status::Good);
        true
    } else {
        log(&format!("PawnIO installer failed (code {}).", code.unwrap_or(-1)), Status::Hot);
        false
    }
}

fn create_shortcut(target: &Path) -> bool {
    let link = start_menu_link();
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.Description='LiteMon';$s.Save()",
        link.to_string_lossy().replace('\'', "''"),
        target.to_string_lossy().replace('\'', "''"),
        target.parent().map(|p| p.to_string_lossy().replace('\'', "''")).unwrap_or_default()
    );
    run_quiet("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", &script]) == Some(0)
}

fn register_uninstall(exe: &Path, dir: &Path) {
    let e = exe.to_string_lossy();
    let root = HKEY_CURRENT_USER;
    reg_set_string(root, UNINSTALL_KEY, "DisplayName", "LiteMon");
    reg_set_string(root, UNINSTALL_KEY, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    reg_set_string(root, UNINSTALL_KEY, "Publisher", "LiteMon");
    reg_set_string(root, UNINSTALL_KEY, "DisplayIcon", &e);
    reg_set_string(root, UNINSTALL_KEY, "InstallLocation", &dir.to_string_lossy());
    reg_set_string(root, UNINSTALL_KEY, "UninstallString", &format!("\"{e}\" --uninstall"));
    reg_set_dword(root, UNINSTALL_KEY, "NoModify", 1);
    reg_set_dword(root, UNINSTALL_KEY, "NoRepair", 1);
    let size = std::fs::metadata(exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    reg_set_dword(root, UNINSTALL_KEY, "EstimatedSize", size);
}

fn do_install(opts: [bool; 3], pawnio_present: bool, log: &dyn Fn(&str, Status)) -> bool {
    let mut ok = true;
    log("Closing LiteMon if it is running…", Status::Normal);
    close_running();

    let dir = install_dir();
    let target = dir.join("LiteMon.exe");
    let source = PathBuf::from(exe_path());
    if std::fs::create_dir_all(&dir).is_err() {
        log("Cannot create the install folder.", Status::Hot);
        return false;
    }
    if source != target {
        let mut copied = false;
        for _ in 0..10 {
            if std::fs::copy(&source, &target).is_ok() {
                copied = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        if !copied {
            log("Cannot copy LiteMon.exe (is it still running?).", Status::Hot);
            return false;
        }
    }
    log(&format!("Installed to {}", dir.to_string_lossy()), Status::Good);

    if opts[0] && !pawnio_present {
        ok &= install_pawnio(log);
    }
    if opts[2] {
        if create_shortcut(&target) {
            log("Added to the Start menu.", Status::Good);
        } else {
            log("Could not create the Start menu shortcut.", Status::Warn);
        }
    } else {
        let _ = std::fs::remove_file(start_menu_link());
    }
    register_uninstall(&target, &dir);
    if crate::autostart::set_for(opts[1], &target.to_string_lossy()) {
        if opts[1] {
            log("LiteMon will start with Windows (as administrator).", Status::Good);
        }
    } else {
        log("Could not set up Start with Windows.", Status::Warn);
        ok = false;
    }
    if Command::new(&target).spawn().is_ok() {
        log("LiteMon is running. Look for its icons in the tray (^).", Status::Good);
    }
    ok
}

pub fn uninstall() {
    if !is_elevated() {
        if !relaunch_elevated("--uninstall") {
            message_box("Uninstalling LiteMon needs administrator rights.", MB_ICONWARNING);
        }
        return;
    }
    let answer = message_box(
        "Remove LiteMon and its settings?\n\nThe PawnIO driver stays installed (other apps may use it). You can remove it from Settings > Apps.",
        MB_YESNO | MB_ICONQUESTION,
    );
    if answer != IDYES {
        return;
    }
    close_running();
    crate::autostart::set_for(false, "");
    let _ = std::fs::remove_file(start_menu_link());
    reg_delete_tree(HKEY_CURRENT_USER, UNINSTALL_KEY);
    let _ = std::fs::remove_dir_all(crate::util::data_dir());
    let dir = install_dir();
    let cmd = format!("ping 127.0.0.1 -n 3 >nul & rmdir /s /q \"{}\"", dir.to_string_lossy());
    let _ = Command::new("cmd.exe").raw_arg("/c").raw_arg(&cmd).creation_flags(NO_WINDOW).spawn();
    message_box("LiteMon was removed.", MB_ICONINFORMATION);
}

fn layout(st: &State, dpi: u32, height: Option<i32>) -> (Option<Canvas>, i32, Vec<(RECT, Hit)>) {
    let s = dpi as f32 / 96.0;
    let sc = |v: f32| (v * s).round() as i32;
    let t = &st.theme;
    let w = sc(500.0);
    let mut p = P {
        c: height.map(|h| {
            let mut c = Canvas::new(w, h);
            c.clear(t.back(), 255);
            c
        }),
    };
    let mut hits = Vec::new();
    let pad = sc(24.0);
    let font = sc(13.0);
    let small = sc(12.0);
    let mut y = pad;
    p.text_mid("Install LiteMon", pad, y, sc(26.0), sc(18.0), 600, t.text());
    y += sc(32.0);
    let where_ = format!("Installs to {}", install_dir().to_string_lossy());
    p.text_mid(&ellipsize(&where_, small, w - pad * 2), pad, y, sc(20.0), small, 400, t.muted());
    y += sc(34.0);

    let labels = [
        "Install the PawnIO driver (for CPU temperature)",
        "Start with Windows (as administrator, no prompt)",
        "Add to the Start menu",
    ];
    let boxs = sc(18.0);
    let row = sc(34.0);
    let ready = st.phase == Phase::Ready;
    for (i, label) in labels.iter().enumerate() {
        let locked = i == 0 && st.pawnio_present;
        let checked = st.opts[i] || locked;
        checkbox(&mut p, pad, y + (row - boxs) / 2, boxs, checked, ready && !locked && st.hover == Some(Hit::Opt(i)), t, s);
        let color = if locked || !ready { t.muted() } else { t.text() };
        p.text_mid(label, pad + boxs + sc(10.0), y, row, font, 400, color);
        if locked {
            let note = "already installed";
            let nw = text_width(note, small, 400);
            p.text_mid(note, w - pad - nw, y, row, small, 400, t.app(Status::Good));
        }
        if ready && !locked {
            hits.push((rect(pad - sc(4.0), y, w - pad * 2 + sc(8.0), row), Hit::Opt(i)));
        }
        y += row;
    }

    y += sc(12.0);
    let line = sc(19.0);
    let box_h = line * 6 + sc(16.0);
    p.rrect(pad, y, w - pad * 2, box_h, 6.0 * s, t.control());
    p.frame(pad, y, w - pad * 2, box_h, 6.0 * s, 1.0 * s, t.border());
    let mut ly = y + sc(8.0);
    let start = st.log.len().saturating_sub(6);
    if st.log.is_empty() {
        p.text_mid("Ready.", pad + sc(10.0), ly, line, small, 400, t.muted());
    }
    for (text, status) in &st.log[start..] {
        let color = if *status == Status::Normal { t.text() } else { t.app(*status) };
        p.text_mid(&ellipsize(text, small, w - pad * 2 - sc(20.0)), pad + sc(10.0), ly, line, small, 400, color);
        ly += line;
    }
    y += box_h + sc(18.0);

    let bh = sc(32.0);
    let buttons: Vec<(&str, Option<Hit>, bool)> = match st.phase {
        Phase::Ready => vec![("Cancel", Some(Hit::Cancel), false), ("Install", Some(Hit::Install), true)],
        Phase::Working => vec![("Installing…", None, true)],
        Phase::Done(_) => vec![("Close", Some(Hit::Close), true)],
    };
    let mut bx = w - pad;
    for (label, hit, primary) in buttons.iter().rev() {
        let bw = text_width(label, font, 400) + sc(36.0);
        bx -= bw;
        let hov = hit.is_some() && st.hover == *hit;
        if *primary {
            p.rrect(bx, y, bw, bh, 5.0 * s, if hit.is_none() { t.border() } else { t.accent() });
            let tw = text_width(label, font, 600);
            p.text_mid(label, bx + (bw - tw) / 2, y, bh, font, 600, on_accent(t));
        } else {
            p.rrect(bx, y, bw, bh, 5.0 * s, if hov { t.hover() } else { t.control() });
            p.frame(bx, y, bw, bh, 5.0 * s, 1.0 * s, t.border());
            let tw = text_width(label, font, 400);
            p.text_mid(label, bx + (bw - tw) / 2, y, bh, font, 400, t.text());
        }
        if let Some(h) = hit {
            hits.push((rect(bx, y, bw, bh), *h));
        }
        bx -= sc(10.0);
    }
    y += bh + pad;
    (p.c, y, hits)
}

fn post_log(h: isize, text: &str, status: Status) {
    let msg = Box::new((text.to_string(), status));
    unsafe { PostMessageW(h as HWND, WM_LOG, 0, Box::into_raw(msg) as isize) };
}

fn start_install() {
    let Some((h, opts, present)) = with(|st| {
        st.phase = Phase::Working;
        st.log.clear();
        (st.hwnd as isize, st.opts, st.pawnio_present)
    }) else {
        return;
    };
    unsafe { InvalidateRect(h as HWND, null(), 0) };
    std::thread::spawn(move || {
        let ok = do_install(opts, present, &|text, status| post_log(h, text, status));
        unsafe { PostMessageW(h as HWND, WM_DONE, ok as usize, 0) };
    });
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(h, &mut rc);
            let dpi = GetDpiForWindow(h).max(96);
            with(|st| {
                let (c, _, hits) = layout(st, dpi, Some(rc.bottom.max(1)));
                if let Some(c) = c {
                    blit(dc, &c, 0, 0);
                }
                st.hits = hits;
            });
            EndPaint(h, &ps);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = lparam_xy(l);
            track_leave(h);
            with(|st| {
                let hit = st.hits.iter().find(|(r, _)| inside(r, x, y)).map(|(_, h)| *h);
                if hit != st.hover {
                    st.hover = hit;
                    InvalidateRect(h, null(), 0);
                }
            });
            0
        }
        0x02A3 => {
            with(|st| st.hover = None);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_SETCURSOR => {
            if (l & 0xFFFF) as u32 == HTCLIENT && with(|st| st.hover.is_some()) == Some(true) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            DefWindowProcW(h, msg, w, l)
        }
        WM_LBUTTONUP => {
            let (x, y) = lparam_xy(l);
            let hit = with(|st| st.hits.iter().find(|(r, _)| inside(r, x, y)).map(|(_, h)| *h)).flatten();
            match hit {
                Some(Hit::Opt(i)) => {
                    with(|st| st.opts[i] = !st.opts[i]);
                    InvalidateRect(h, null(), 0);
                }
                Some(Hit::Install) => start_install(),
                Some(Hit::Cancel) | Some(Hit::Close) => {
                    DestroyWindow(h);
                }
                None => {}
            }
            0
        }
        WM_LOG => {
            let msg = Box::from_raw(l as *mut (String, Status));
            with(|st| st.log.push(*msg));
            InvalidateRect(h, null(), 0);
            0
        }
        WM_DONE => {
            let ok = w != 0;
            with(|st| {
                st.phase = Phase::Done(ok);
                st.log.push(if ok { ("Done.".into(), Status::Good) } else { ("Finished with problems (see above).".into(), Status::Warn) });
            });
            InvalidateRect(h, null(), 0);
            0
        }
        WM_CLOSE => {
            if with(|st| st.phase == Phase::Working) == Some(true) {
                return 0;
            }
            DestroyWindow(h);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

pub fn run() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if !is_elevated() {
        if !relaunch_elevated("--setup") {
            message_box("LiteMon setup needs administrator rights to install the PawnIO driver and the startup task.", MB_ICONWARNING);
        }
        return;
    }
    let present = crate::pawnio::installed();
    let state = State {
        hwnd: null_mut(),
        theme: Theme::read(),
        opts: [!present, true, true],
        pawnio_present: present,
        log: Vec::new(),
        phase: Phase::Ready,
        hits: Vec::new(),
        hover: None,
    };
    STATE.with(|s| *s.borrow_mut() = Some(state));
    unsafe {
        let inst = crate::app::instance();
        let class = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (_, h, _) = with(|st| layout(st, dx, None)).unwrap();
        let w = (500.0 * dx as f32 / 96.0).round() as i32;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = rect(0, 0, w, h);
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dx);
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let wa = mi.rcWork;
        let title = wide("LiteMon setup");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            wa.left + (wa.right - wa.left - ww) / 2,
            wa.top + (wa.bottom - wa.top - wh) / 2,
            ww,
            wh,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        with(|st| st.hwnd = hwnd);
        let dark: i32 = (!Theme::read().light_apps) as i32;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &dark as *const _ as _, 4);
        let size = GetSystemMetrics(SM_CXSMICON);
        let mut c = Canvas::new(size, size);
        c.mask(&crate::icons::mask("chip", size), 0, 0, 0x4CC2FF, 255);
        let icon = crate::gfx::make_icon(&c);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyIcon(icon);
    }
}

