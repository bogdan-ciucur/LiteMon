use super::{Charge, Device, Kind};
use crate::util::from_wide;
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::Bluetooth::*;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::Properties::DEVPROPKEY;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;

const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};
const FRIENDLY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const DESC: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 2,
};

const SUFFIXES: [&str; 4] = [" Hands-Free AG", " Hands-Free", " Avrcp Transport", " Stereo"];

pub fn read() -> Vec<Device> {
    let mut out: Vec<Device> = Vec::new();
    let states = connection_states();
    unsafe {
        let set = SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
        if set == INVALID_HANDLE_VALUE as isize {
            return out;
        }
        let mut buf = [0u8; 512];
        let mut i = 0;
        loop {
            let mut d: SP_DEVINFO_DATA = std::mem::zeroed();
            d.cbSize = std::mem::size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(set, i, &mut d) == 0 {
                break;
            }
            i += 1;
            let mut ty = 0u32;
            let mut n = 0u32;
            if SetupDiGetDevicePropertyW(set, &d, &BATTERY, &mut ty, buf.as_mut_ptr(), buf.len() as u32, &mut n, 0) == 0 || n < 1 {
                continue;
            }
            let pct = buf[0];
            if pct > 100 {
                continue;
            }
            let raw = prop_string(set, &d, &FRIENDLY).or_else(|| prop_string(set, &d, &DESC)).unwrap_or_else(|| "Bluetooth device".into());
            let mut name = raw.clone();
            let mut audio = false;
            for s in SUFFIXES {
                if let Some(stripped) = name.strip_suffix(s) {
                    name = stripped.to_string();
                    audio = true;
                }
            }
            if out.iter().any(|o| o.name.eq_ignore_ascii_case(&name)) {
                continue;
            }
            let lower = name.to_lowercase();
            let kind = if lower.contains("mouse") {
                Kind::Mouse
            } else if lower.contains("keyboard") {
                Kind::Keyboard
            } else if audio || lower.contains("head") || lower.contains("buds") || lower.contains("ear") {
                Kind::Headset
            } else {
                Kind::Other
            };
            let online = states.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name)).map_or(true, |(_, c)| *c);
            out.push(Device {
                key: format!("bt:{name}"),
                name,
                kind,
                percent: Some(pct),
                charge: Charge::Unknown,
                approx: false,
                online,
                last_seen: 0,
            });
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

unsafe fn prop_string(set: isize, d: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut ty = 0u32;
    let mut n = 0u32;
    if SetupDiGetDevicePropertyW(set, d, key, &mut ty, buf.as_mut_ptr() as *mut u8, 512, &mut n, 0) == 0 {
        return None;
    }
    let s = from_wide(&buf);
    (!s.is_empty()).then_some(s)
}

pub fn connection_states() -> Vec<(String, bool)> {
    let mut out = Vec::new();
    unsafe {
        let mut params: BLUETOOTH_DEVICE_SEARCH_PARAMS = std::mem::zeroed();
        params.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32;
        params.fReturnAuthenticated = 1;
        params.fReturnRemembered = 1;
        params.fReturnConnected = 1;
        let mut info: BLUETOOTH_DEVICE_INFO = std::mem::zeroed();
        info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        let find = BluetoothFindFirstDevice(&params, &mut info);
        if find.is_null() {
            return out;
        }
        loop {
            out.push((from_wide(&info.szName), info.fConnected != 0));
            info = std::mem::zeroed();
            info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
            if BluetoothFindNextDevice(find, &mut info) == 0 {
                break;
            }
        }
        BluetoothFindDeviceClose(find);
    }
    out
}
