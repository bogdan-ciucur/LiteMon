use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn ticks() -> u64 {
    unsafe { GetTickCount64() }
}

pub fn reg_dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    let (p, n) = (wide(path), wide(name));
    let mut v: u32 = 0;
    let mut sz = 4u32;
    let r = unsafe {
        RegGetValueW(root, p.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as _, &mut sz)
    };
    (r == ERROR_SUCCESS).then_some(v)
}

pub fn reg_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    let (p, n) = (wide(path), wide(name));
    let mut buf = [0u16; 512];
    let mut sz = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(root, p.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut sz)
    };
    (r == ERROR_SUCCESS).then(|| from_wide(&buf))
}

pub fn reg_key_exists(root: HKEY, path: &str) -> bool {
    let p = wide(path);
    let mut h: HKEY = null_mut();
    let ok = unsafe { RegOpenKeyExW(root, p.as_ptr(), 0, KEY_READ, &mut h) } == ERROR_SUCCESS;
    if ok {
        unsafe { RegCloseKey(h) };
    }
    ok
}

pub fn reg_set_string(root: HKEY, path: &str, name: &str, value: &str) -> bool {
    let (p, n, v) = (wide(path), wide(name), wide(value));
    unsafe { RegSetKeyValueW(root, p.as_ptr(), n.as_ptr(), REG_SZ, v.as_ptr() as _, (v.len() * 2) as u32) == ERROR_SUCCESS }
}

pub fn reg_set_dword(root: HKEY, path: &str, name: &str, value: u32) -> bool {
    let (p, n) = (wide(path), wide(name));
    unsafe { RegSetKeyValueW(root, p.as_ptr(), n.as_ptr(), REG_DWORD, &value as *const u32 as _, 4) == ERROR_SUCCESS }
}

pub fn reg_delete_tree(root: HKEY, path: &str) {
    let p = wide(path);
    unsafe { RegDeleteTreeW(root, p.as_ptr()) };
}

pub fn message_box(text: &str, flags: u32) -> i32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
    let (t, c) = (wide(text), wide("LiteMon"));
    unsafe { MessageBoxW(null_mut(), t.as_ptr(), c.as_ptr(), flags) }
}

pub fn reg_delete_value(root: HKEY, path: &str, name: &str) {
    let (p, n) = (wide(path), wide(name));
    unsafe { RegDeleteKeyValueW(root, p.as_ptr(), n.as_ptr()) };
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut tok: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return false;
        }
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret = 0u32;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            &mut e as *mut _ as _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        ) != 0;
        CloseHandle(tok);
        ok && e.TokenIsElevated != 0
    }
}

pub fn trim_memory() {
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

pub fn data_dir() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into());
    base.join("LiteMon")
}

pub fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
