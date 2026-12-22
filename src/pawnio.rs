use crate::util::{reg_key_exists, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows_sys::Win32::System::IO::DeviceIoControl;

const IOCTL_LOAD: u32 = 0xA1B2_2084;
const IOCTL_EXECUTE: u32 = 0xA1B2_2104;
const THM_TCON_CUR_TMP: u32 = 0x0005_9800;
static AMD17: &[u8] = include_bytes!("../assets/AMDFamily17.bin");

pub fn installed() -> bool {
    reg_key_exists(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Services\PawnIO")
        || reg_key_exists(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO")
}

pub struct CpuTemp {
    dev: HANDLE,
    pci_mutex: HANDLE,
    offset: f32,
    energy_unit: f64,
    last_energy: Option<(u32, u64)>,
}

const MSR_RAPL_PWR_UNIT: u32 = 0xC001_0299;
const MSR_PKG_ENERGY_STAT: u32 = 0xC001_029B;

fn cpu_brand() -> String {
    use std::arch::x86_64::__cpuid;
    let mut bytes = Vec::with_capacity(48);
    for leaf in 0x8000_0002u32..=0x8000_0004 {
        let r = __cpuid(leaf);
        for v in [r.eax, r.ebx, r.ecx, r.edx] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    String::from_utf8_lossy(&bytes).trim_end_matches('\0').trim().to_string()
}

fn amd_zen() -> bool {
    use std::arch::x86_64::__cpuid;
    let v = __cpuid(0);
    let vendor = [v.ebx.to_le_bytes(), v.edx.to_le_bytes(), v.ecx.to_le_bytes()].concat();
    if vendor != b"AuthenticAMD" {
        return false;
    }
    let f = __cpuid(1).eax;
    let family = ((f >> 8) & 0xF) + ((f >> 20) & 0xFF);
    (0x17..=0x1A).contains(&family)
}

impl CpuTemp {
    pub fn open() -> Result<CpuTemp, &'static str> {
        if !amd_zen() {
            return Err("only AMD Ryzen CPUs are supported");
        }
        if !installed() {
            return Err("PawnIO driver not installed");
        }
        unsafe {
            let path = wide(r"\\?\GLOBALROOT\Device\PawnIO");
            let dev = CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            );
            if dev == INVALID_HANDLE_VALUE {
                return Err("cannot open PawnIO (run as administrator)");
            }
            let mut ret = 0u32;
            if DeviceIoControl(dev, IOCTL_LOAD, AMD17.as_ptr() as _, AMD17.len() as u32, null_mut(), 0, &mut ret, null_mut()) == 0 {
                CloseHandle(dev);
                return Err("PawnIO refused the AMD module");
            }
            let name = wide(r"Global\Access_PCI");
            let pci_mutex = CreateMutexW(null(), 0, name.as_ptr());
            let brand = cpu_brand();
            let offset = if ["1600X", "1700X", "1800X"].iter().any(|m| brand.contains(m)) {
                -20.0
            } else if brand.contains("Threadripper 19") || brand.contains("Threadripper 29") {
                -27.0
            } else if brand.contains("2700X") {
                -10.0
            } else {
                0.0
            };
            let mut cpu = CpuTemp { dev, pci_mutex, offset, energy_unit: 0.0, last_energy: None };
            if let Some(u) = cpu.execute("ioctl_read_msr", MSR_RAPL_PWR_UNIT, false) {
                cpu.energy_unit = 1.0 / (1u64 << ((u >> 8) & 0x1F)) as f64;
            }
            Ok(cpu)
        }
    }

    fn execute(&self, func: &str, arg: u32, pci: bool) -> Option<u64> {
        let mut input = [0u8; 40];
        input[..func.len()].copy_from_slice(func.as_bytes());
        input[32..40].copy_from_slice(&(arg as u64).to_le_bytes());
        let mut out = 0u64;
        let mut ret = 0u32;
        unsafe {
            let locked = pci && !self.pci_mutex.is_null() && matches!(WaitForSingleObject(self.pci_mutex, 20), WAIT_OBJECT_0 | WAIT_ABANDONED);
            let ok = DeviceIoControl(self.dev, IOCTL_EXECUTE, input.as_ptr() as _, 40, &mut out as *mut u64 as _, 8, &mut ret, null_mut());
            if locked {
                ReleaseMutex(self.pci_mutex);
            }
            (ok != 0 && ret >= 8).then_some(out)
        }
    }

    fn read_smn(&self, addr: u32) -> Option<u32> {
        self.execute("ioctl_read_smn", addr, true).map(|v| v as u32)
    }

    pub fn power(&mut self) -> Option<f32> {
        if self.energy_unit == 0.0 {
            return None;
        }
        let raw = self.execute("ioctl_read_msr", MSR_PKG_ENERGY_STAT, false)? as u32;
        let now = crate::util::ticks();
        let prev = self.last_energy.replace((raw, now));
        let (e0, t0) = prev?;
        let dt = now.saturating_sub(t0) as f64 / 1000.0;
        if dt <= 0.0 {
            return None;
        }
        let w = raw.wrapping_sub(e0) as f64 * self.energy_unit / dt;
        (w > 0.0 && w < 1000.0).then_some(w as f32)
    }

    pub fn read(&self) -> Option<f32> {
        let raw = self.read_smn(THM_TCON_CUR_TMP)?;
        let shifted = raw & 0x80000 != 0 || raw & 0x30000 == 0x30000;
        let mut t = ((raw >> 21) * 125) as f32 * 0.001;
        if shifted {
            t -= 49.0;
        }
        t += self.offset;
        (t > 0.0 && t < 150.0).then_some(t)
    }
}

impl Drop for CpuTemp {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.dev);
            if !self.pci_mutex.is_null() {
                CloseHandle(self.pci_mutex);
            }
        }
    }
}
