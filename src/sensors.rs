use crate::pawnio::CpuTemp;
use crate::util::{from_wide, reg_dword, reg_string, wide};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::LibraryLoader::*;
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows_sys::Win32::System::SystemInformation::*;

#[derive(Clone, Default)]
pub struct Snapshot {
    pub cpu_temp: Option<f32>,
    pub cpu_load: Option<f32>,
    pub cpu_clock: Option<f32>,
    pub cpu_power: Option<f32>,
    pub gpu_temp: Option<f32>,
    pub gpu_load: Option<f32>,
    pub mem_total: u64,
    pub mem_used: u64,
    pub mem_load: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AdapterInfo {
    handle: u32,
    luid_low: u32,
    luid_high: i32,
    sources: u32,
    precise: i32,
}

#[repr(C)]
struct EnumAdapters2 {
    count: u32,
    adapters: *mut AdapterInfo,
}

#[repr(C)]
struct QueryAdapterInfo {
    handle: u32,
    kind: i32,
    data: *mut c_void,
    size: u32,
}

#[repr(C)]
#[derive(Default)]
struct PerfData {
    index: u32,
    mem_freq: u64,
    max_mem_freq: u64,
    max_mem_freq_oc: u64,
    mem_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    power: u32,
    temperature: u32,
    power_override: u8,
}

const KMTQAITYPE_ADAPTERREGISTRYINFO: i32 = 8;
const KMTQAITYPE_ADAPTERPERFDATA: i32 = 62;

type FnEnum = unsafe extern "system" fn(*mut EnumAdapters2) -> i32;
type FnQuery = unsafe extern "system" fn(*const QueryAdapterInfo) -> i32;
type FnClose = unsafe extern "system" fn(*const u32) -> i32;

struct Gpu {
    query: FnQuery,
    handle: u32,
    name: String,
}

impl Gpu {
    fn open() -> Option<Gpu> {
        unsafe {
            let n = wide("gdi32.dll");
            let lib = GetModuleHandleW(n.as_ptr());
            let lib = if lib.is_null() { LoadLibraryExW(n.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) } else { lib };
            if lib.is_null() {
                return None;
            }
            let enum2: FnEnum = std::mem::transmute(GetProcAddress(lib, c"D3DKMTEnumAdapters2".as_ptr() as _)?);
            let query: FnQuery = std::mem::transmute(GetProcAddress(lib, c"D3DKMTQueryAdapterInfo".as_ptr() as _)?);
            let close: FnClose = std::mem::transmute(GetProcAddress(lib, c"D3DKMTCloseAdapter".as_ptr() as _)?);

            let mut args = EnumAdapters2 { count: 0, adapters: null_mut() };
            if enum2(&mut args) != 0 || args.count == 0 {
                return None;
            }
            let mut list = vec![AdapterInfo::default(); args.count as usize];
            args.adapters = list.as_mut_ptr();
            if enum2(&mut args) != 0 {
                return None;
            }
            list.truncate(args.count as usize);

            let mut chosen: Option<Gpu> = None;
            for a in &list {
                let keep = chosen.is_none() && Self::read_temp(query, a.handle).is_some_and(|t| t > 0.0);
                if keep {
                    chosen = Some(Gpu { query, handle: a.handle, name: Self::read_name(query, a.handle) });
                } else {
                    close(&a.handle);
                }
            }
            chosen
        }
    }

    unsafe fn read_temp(query: FnQuery, handle: u32) -> Option<f32> {
        let mut pd = PerfData::default();
        let q = QueryAdapterInfo {
            handle,
            kind: KMTQAITYPE_ADAPTERPERFDATA,
            data: &mut pd as *mut _ as _,
            size: std::mem::size_of::<PerfData>() as u32,
        };
        (query(&q) == 0 && pd.temperature > 0).then(|| pd.temperature as f32 / 10.0)
    }

    unsafe fn read_name(query: FnQuery, handle: u32) -> String {
        let mut buf = vec![0u16; 260 * 4];
        let q = QueryAdapterInfo { handle, kind: KMTQAITYPE_ADAPTERREGISTRYINFO, data: buf.as_mut_ptr() as _, size: (buf.len() * 2) as u32 };
        if query(&q) == 0 {
            from_wide(&buf[..260])
        } else {
            "GPU".into()
        }
    }

    fn temp(&self) -> Option<f32> {
        unsafe { Self::read_temp(self.query, self.handle) }
    }
}

pub struct Sensors {
    query: isize,
    util: isize,
    perf: isize,
    gpu_util: isize,
    base_mhz: f64,
    gpu: Option<Gpu>,
    cpu: Result<CpuTemp, &'static str>,
    pub cpu_name: String,
}

impl Sensors {
    pub fn new() -> Sensors {
        let mut s = Sensors {
            query: 0,
            util: 0,
            perf: 0,
            gpu_util: 0,
            base_mhz: 0.0,
            gpu: Gpu::open(),
            cpu: CpuTemp::open(),
            cpu_name: String::new(),
        };
        unsafe {
            if PdhOpenQueryW(null(), 0, &mut s.query) == 0 {
                let u = wide(r"\Processor Information(_Total)\% Processor Utility");
                let p = wide(r"\Processor Information(_Total)\% Processor Performance");
                PdhAddEnglishCounterW(s.query, u.as_ptr(), 0, &mut s.util);
                PdhAddEnglishCounterW(s.query, p.as_ptr(), 0, &mut s.perf);
                if s.gpu.is_some() {
                    let g = wide(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
                    PdhAddEnglishCounterW(s.query, g.as_ptr(), 0, &mut s.gpu_util);
                }
                PdhCollectQueryData(s.query);
            }
        }
        let key = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        s.base_mhz = reg_dword(HKEY_LOCAL_MACHINE, key, "~MHz").unwrap_or(0) as f64;
        s.cpu_name = reg_string(HKEY_LOCAL_MACHINE, key, "ProcessorNameString")
            .unwrap_or_default()
            .replace("AMD ", "")
            .replace("Intel(R) Core(TM) ", "")
            .replace(" Processor", "")
            .trim()
            .to_string();
        s
    }

    pub fn gpu_name(&self) -> Option<&str> {
        self.gpu.as_ref().map(|g| g.name.as_str())
    }

    pub fn cpu_temp_status(&self) -> Option<&'static str> {
        self.cpu.as_ref().err().copied()
    }

    fn counter(&self, c: isize) -> Option<f64> {
        if c == 0 {
            return None;
        }
        unsafe {
            let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
            let ok = PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE | 0x8000, null_mut(), &mut v) == 0;
            (ok && v.CStatus <= 1).then(|| v.Anonymous.doubleValue)
        }
    }

    fn counter_sum(&self, c: isize) -> Option<f64> {
        if c == 0 {
            return None;
        }
        unsafe {
            let mut size = 0u32;
            let mut count = 0u32;
            PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE | 0x8000, &mut size, &mut count, null_mut());
            if size == 0 {
                return Some(0.0);
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE | 0x8000, &mut size, &mut count, items) != 0 {
                return None;
            }
            let slice = std::slice::from_raw_parts(items, count as usize);
            Some(slice.iter().filter(|i| i.FmtValue.CStatus <= 1).map(|i| i.FmtValue.Anonymous.doubleValue).sum())
        }
    }

    pub fn read(&mut self) -> Snapshot {
        let mut s = Snapshot::default();
        if self.query != 0 && unsafe { PdhCollectQueryData(self.query) } == 0 {
            s.cpu_load = self.counter(self.util).map(|v| v.clamp(0.0, 100.0) as f32);
            if self.base_mhz > 0.0 {
                s.cpu_clock = self.counter(self.perf).map(|p| (self.base_mhz * p / 100.0) as f32);
            }
            s.gpu_load = self.counter_sum(self.gpu_util).map(|v| v.clamp(0.0, 100.0) as f32);
        }
        unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) != 0 {
                s.mem_total = m.ullTotalPhys;
                s.mem_used = m.ullTotalPhys - m.ullAvailPhys;
                s.mem_load = m.dwMemoryLoad;
            }
        }
        if let Ok(cpu) = &mut self.cpu {
            s.cpu_temp = cpu.read();
            s.cpu_power = cpu.power();
        }
        if let Some(g) = &self.gpu {
            s.gpu_temp = g.temp();
        }
        s
    }
}
