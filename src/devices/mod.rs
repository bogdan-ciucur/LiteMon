pub mod bluetooth;
pub mod hid;
pub mod hyperx;
pub mod logitech;

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Keyboard,
    Headset,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Unknown,
    Discharging,
    Charging,
    Full,
}

#[derive(Clone)]
pub struct Device {
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub percent: Option<u8>,
    pub charge: Charge,
    pub approx: bool,
    pub online: bool,
    pub last_seen: u64,
}

pub fn read_all(log: &mut Vec<String>) -> Vec<Device> {
    let ifaces = hid::enumerate(&[logitech::VID, hyperx::VID]);
    for i in &ifaces {
        log.push(format!("hid: {i}"));
    }
    let mut found = logitech::read(&ifaces, log);
    found.extend(hyperx::read(&ifaces, log));
    for (name, connected) in bluetooth::connection_states() {
        log.push(format!("bt: {name} connected={connected}"));
    }
    for b in bluetooth::read() {
        if !found.iter().any(|f| f.name.eq_ignore_ascii_case(&b.name)) {
            found.push(b);
        }
    }
    found
}

pub fn spawn_monitor(notify_hwnd: isize, msg: u32, shared: Arc<Mutex<Vec<Device>>>, wake: Receiver<()>) {
    std::thread::Builder::new()
        .name("devices".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut known: HashMap<String, Device> = HashMap::new();
            let started = crate::util::ticks();
            loop {
                let now = crate::util::ticks();
                let mut scratch = Vec::new();
                let found = read_all(&mut scratch);
                let mut seen = Vec::new();
                for mut f in found {
                    seen.push(f.key.clone());
                    match known.get(&f.key) {
                        Some(old) if !f.online && old.percent.is_some() => {
                            let mut keep = old.clone();
                            keep.online = false;
                            known.insert(f.key.clone(), keep);
                        }
                        _ => {
                            f.last_seen = now;
                            known.insert(f.key.clone(), f);
                        }
                    }
                }
                known.retain(|k, d| {
                    if !seen.contains(k) {
                        d.online = false;
                    }
                    now.saturating_sub(d.last_seen) < 12 * 3600 * 1000
                });
                let mut list: Vec<Device> = known.values().cloned().collect();
                list.sort_by(|a, b| (a.kind as u8, &a.name).cmp(&(b.kind as u8, &b.name)));
                let fast = list.iter().any(|d| !d.online) || now.saturating_sub(started) < 180_000;
                *shared.lock().unwrap() = list;
                unsafe { PostMessageW(notify_hwnd as _, msg, 0, 0) };
                match wake.recv_timeout(Duration::from_secs(if fast { 20 } else { 60 })) {
                    Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                while wake.try_recv().is_ok() {}
            }
        })
        .ok();
}
