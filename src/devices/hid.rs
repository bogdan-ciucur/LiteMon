use crate::util::from_wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::{CreateEventW, ResetEvent};
use windows_sys::Win32::System::IO::*;

pub struct HidInfo {
    pub path: Vec<u16>,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub in_len: usize,
    pub out_len: usize,
    pub product: String,
}

impl std::fmt::Display for HidInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "{:04X}:{:04X} page {:04X} usage {:04X} in/out {}/{} \"{}\"",
            self.vid, self.pid, self.usage_page, self.usage, self.in_len, self.out_len, self.product
        )
    }
}

fn path_vid(path: &str) -> Option<u16> {
    let lower = path.to_ascii_lowercase();
    let i = lower.find("vid_")?;
    u16::from_str_radix(lower.get(i + 4..i + 8)?, 16).ok()
}

pub fn enumerate(vendors: &[u16]) -> Vec<HidInfo> {
    let mut out = Vec::new();
    unsafe {
        let mut guid = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let set = SetupDiGetClassDevsW(&guid, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == INVALID_HANDLE_VALUE as isize {
            return out;
        }
        let mut i = 0;
        loop {
            let mut d: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            d.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &guid, i, &mut d) == 0 {
                break;
            }
            i += 1;
            let mut need = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &d, null_mut(), 0, &mut need, null_mut());
            if need < 8 {
                continue;
            }
            let mut buf = vec![0u64; (need as usize + 7) / 8];
            let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*det).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &d, det, need, null_mut(), null_mut()) == 0 {
                continue;
            }
            let p = (det as *const u8).add(4) as *const u16;
            let len = (0..).take_while(|&k| *p.add(k) != 0).count();
            let mut path: Vec<u16> = std::slice::from_raw_parts(p, len).to_vec();
            path.push(0);
            let s = from_wide(&path);
            match path_vid(&s) {
                Some(v) if vendors.contains(&v) => {}
                _ => continue,
            }
            if let Some(info) = describe(path) {
                out.push(info);
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

unsafe fn describe(path: Vec<u16>) -> Option<HidInfo> {
    let h = CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut());
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut attr: HIDD_ATTRIBUTES = std::mem::zeroed();
    attr.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
    if HidD_GetAttributes(h, &mut attr) == 0 {
        CloseHandle(h);
        return None;
    }
    let mut caps: HIDP_CAPS = std::mem::zeroed();
    let mut pp: PHIDP_PREPARSED_DATA = 0;
    if HidD_GetPreparsedData(h, &mut pp) != 0 {
        HidP_GetCaps(pp, &mut caps);
        HidD_FreePreparsedData(pp);
    }
    let mut name = [0u16; 128];
    let product = if HidD_GetProductString(h, name.as_mut_ptr() as _, 256) != 0 { from_wide(&name) } else { String::new() };
    CloseHandle(h);
    Some(HidInfo {
        path,
        vid: attr.VendorID,
        pid: attr.ProductID,
        usage_page: caps.UsagePage,
        usage: caps.Usage,
        in_len: caps.InputReportByteLength as usize,
        out_len: caps.OutputReportByteLength as usize,
        product: product.trim().to_string(),
    })
}

pub struct HidConn {
    h: HANDLE,
    ev: HANDLE,
    in_len: usize,
    out_len: usize,
}

impl HidConn {
    pub fn open(info: &HidInfo) -> Option<HidConn> {
        unsafe {
            let h = CreateFileW(
                info.path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                null_mut(),
            );
            if h == INVALID_HANDLE_VALUE {
                return None;
            }
            let ev = CreateEventW(null(), 1, 0, null());
            Some(HidConn { h, ev, in_len: info.in_len, out_len: info.out_len })
        }
    }

    unsafe fn wait(&self, ov: &mut OVERLAPPED, started: BOOL, timeout: u32) -> Option<u32> {
        let mut n = 0u32;
        if started == 0 && GetLastError() != ERROR_IO_PENDING {
            return None;
        }
        if GetOverlappedResultEx(self.h, ov, &mut n, timeout, 0) != 0 {
            return Some(n);
        }
        CancelIoEx(self.h, ov);
        GetOverlappedResult(self.h, ov, &mut n, 1);
        None
    }

    pub fn write(&self, data: &[u8]) -> bool {
        let mut buf = vec![0u8; self.out_len];
        let n = data.len().min(buf.len());
        buf[..n].copy_from_slice(&data[..n]);
        unsafe {
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = self.ev;
            ResetEvent(self.ev);
            let ok = WriteFile(self.h, buf.as_ptr(), buf.len() as u32, null_mut(), &mut ov);
            self.wait(&mut ov, ok, 1000).is_some()
        }
    }

    pub fn read(&self, timeout: u32) -> Option<Vec<u8>> {
        if timeout == 0 {
            return None;
        }
        let mut buf = vec![0u8; self.in_len];
        unsafe {
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = self.ev;
            ResetEvent(self.ev);
            let ok = ReadFile(self.h, buf.as_mut_ptr(), buf.len() as u32, null_mut(), &mut ov);
            let n = self.wait(&mut ov, ok, timeout)?;
            (n > 0).then_some(buf)
        }
    }

    pub fn query(&self, req: &[u8], timeout: u32, matches: impl Fn(&[u8]) -> bool) -> Option<Vec<u8>> {
        if !self.write(req) {
            return None;
        }
        let deadline = crate::util::ticks() + timeout as u64;
        loop {
            let left = deadline.saturating_sub(crate::util::ticks()) as u32;
            let r = self.read(left)?;
            if matches(&r) {
                return Some(r);
            }
        }
    }
}

impl Drop for HidConn {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.h);
            CloseHandle(self.ev);
        }
    }
}
