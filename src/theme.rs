use crate::util::reg_dword;
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Normal,
    Warn,
    Hot,
    Good,
    Dim,
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub light_taskbar: bool,
    pub light_apps: bool,
}

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

impl Theme {
    pub fn read() -> Theme {
        Theme {
            light_taskbar: reg_dword(HKEY_CURRENT_USER, KEY, "SystemUsesLightTheme") == Some(1),
            light_apps: reg_dword(HKEY_CURRENT_USER, KEY, "AppsUseLightTheme") == Some(1),
        }
    }

    pub fn status(light: bool, s: Status) -> u32 {
        match (s, light) {
            (Status::Normal, false) => 0xFFFFFF,
            (Status::Normal, true) => 0x141414,
            (Status::Warn, false) => 0xFFC83C,
            (Status::Warn, true) => 0xB46E00,
            (Status::Hot, false) => 0xFF5A5A,
            (Status::Hot, true) => 0xC81E1E,
            (Status::Good, false) => 0x5ADC78,
            (Status::Good, true) => 0x148C3C,
            (Status::Dim, false) => 0x969696,
            (Status::Dim, true) => 0x828282,
        }
    }

    pub fn taskbar(&self, s: Status) -> u32 {
        Self::status(self.light_taskbar, s)
    }

    pub fn app(&self, s: Status) -> u32 {
        Self::status(self.light_apps, s)
    }

    pub fn back(&self) -> u32 {
        if self.light_apps { 0xF9F9F9 } else { 0x202020 }
    }

    pub fn text(&self) -> u32 {
        if self.light_apps { 0x191919 } else { 0xF0F0F0 }
    }

    pub fn muted(&self) -> u32 {
        if self.light_apps { 0x6E6E6E } else { 0x9B9B9B }
    }

    pub fn line(&self) -> u32 {
        if self.light_apps { 0xE1E1E1 } else { 0x373737 }
    }

    pub fn hover(&self) -> u32 {
        if self.light_apps { 0xEAEAEA } else { 0x2E2E2E }
    }

    pub fn control(&self) -> u32 {
        if self.light_apps { 0xFFFFFF } else { 0x2B2B2B }
    }

    pub fn border(&self) -> u32 {
        if self.light_apps { 0xCFCFCF } else { 0x454545 }
    }

    pub fn accent(&self) -> u32 {
        if self.light_apps { 0x005FB8 } else { 0x4CC2FF }
    }
}
