use crate::util::{exe_path, is_elevated, reg_delete_value, reg_set_string, reg_string};
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

const NAME: &str = "LiteMon";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> bool {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn task_exists() -> bool {
    schtasks(&["/Query", "/TN", NAME])
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn is_enabled() -> bool {
    reg_string(HKEY_CURRENT_USER, RUN, NAME).is_some() || task_exists()
}

pub fn set(enable: bool) -> bool {
    set_for(enable, &exe_path())
}

pub fn set_for(enable: bool, exe: &str) -> bool {
    let exe = exe.to_string();
    reg_delete_value(HKEY_CURRENT_USER, RUN, NAME);
    let elevated = is_elevated();
    if (elevated || !enable) && task_exists() {
        schtasks(&["/Delete", "/TN", NAME, "/F"]);
    }
    if !enable {
        return true;
    }
    if !elevated {
        return reg_set_string(HKEY_CURRENT_USER, RUN, NAME, &format!("\"{exe}\""));
    }
    let user = escape(&format!(
        "{}\\{}",
        std::env::var("USERDOMAIN").unwrap_or_default(),
        std::env::var("USERNAME").unwrap_or_default()
    ));
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId><Delay>PT5S</Delay></LogonTrigger></Triggers>
  <Principals><Principal id="Author"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author"><Exec><Command>{}</Command></Exec></Actions>
</Task>"#,
        escape(&exe)
    );
    let path = std::env::temp_dir().join("litemon-task.xml");
    let mut bytes = vec![0xFF, 0xFE];
    for u in xml.encode_utf16() {
        bytes.extend_from_slice(&u.to_le_bytes());
    }
    if std::fs::write(&path, bytes).is_err() {
        return false;
    }
    let ok = schtasks(&["/Create", "/TN", NAME, "/XML", &path.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(path);
    ok
}
