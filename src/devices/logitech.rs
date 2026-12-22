use super::hid::{HidConn, HidInfo};
use super::{Charge, Device, Kind};

pub const VID: u16 = 0x046D;
const LONG: u8 = 0x11;
const SW: u8 = 0x0E;
const PROBE_MS: u32 = 200;
const CALL_MS: u32 = 400;

const F_NAME: u16 = 0x0005;
const F_BATTERY_STATUS: u16 = 0x1000;
const F_BATTERY_VOLTAGE: u16 = 0x1001;
const F_UNIFIED_BATTERY: u16 = 0x1004;

pub fn read(ifaces: &[HidInfo], log: &mut Vec<String>) -> Vec<Device> {
    let mut out = Vec::new();
    for info in ifaces.iter().filter(|i| i.vid == VID && i.usage_page == 0xFF00 && i.usage == 0x0002 && i.out_len == 20) {
        let Some(c) = HidConn::open(info) else {
            log.push(format!("logi: cannot open {}", info));
            continue;
        };
        let receiver = info.pid & 0xFF00 == 0xC500 || info.product.to_lowercase().contains("receiver");
        let indices: &[u8] = if receiver { &[1, 2, 3, 4, 5, 6] } else { &[0xFF] };
        for &dev in indices {
            if let Some(d) = read_device(&c, dev, log) {
                out.push(d);
            }
        }
    }
    out
}

fn read_device(c: &HidConn, dev: u8, log: &mut Vec<String>) -> Option<Device> {
    let Some(unified) = feature(c, dev, F_UNIFIED_BATTERY, PROBE_MS) else {
        log.push(format!("logi: dev {dev} no reply"));
        return None;
    };
    let name = read_name(c, dev).unwrap_or_else(|| format!("Logitech device {dev}"));
    let kind = read_kind(c, dev);
    log.push(format!("logi: dev {dev} \"{name}\" 0x1004@{unified}"));

    let mut percent = None;
    let mut charge = Charge::Unknown;
    let mut approx = false;

    if unified != 0 {
        let caps = call(c, dev, unified, 0, CALL_MS, &[]);
        let soc_supported = caps.as_ref().map_or(true, |r| r[5] & 0x02 != 0);
        if let Some(st) = call(c, dev, unified, 1, CALL_MS, &[]) {
            let (soc, level, chg) = (st[4], st[5], st[6]);
            if soc_supported && (1..=100).contains(&soc) {
                percent = Some(soc);
            } else {
                approx = true;
                percent = if level & 8 != 0 {
                    Some(100)
                } else if level & 4 != 0 {
                    Some(60)
                } else if level & 2 != 0 {
                    Some(20)
                } else if level & 1 != 0 {
                    Some(5)
                } else {
                    None
                };
            }
            charge = match chg {
                1 | 2 => Charge::Charging,
                3 => Charge::Full,
                _ => Charge::Discharging,
            };
        }
    } else if let Some(fi) = feature(c, dev, F_BATTERY_STATUS, CALL_MS).filter(|&f| f != 0) {
        if let Some(st) = call(c, dev, fi, 0, CALL_MS, &[]) {
            if (1..=100).contains(&st[4]) {
                percent = Some(st[4]);
            }
            charge = match st[6] {
                1 | 2 | 4 => Charge::Charging,
                3 => Charge::Full,
                _ => Charge::Discharging,
            };
        }
    } else if let Some(fi) = feature(c, dev, F_BATTERY_VOLTAGE, CALL_MS).filter(|&f| f != 0) {
        if let Some(st) = call(c, dev, fi, 0, CALL_MS, &[]) {
            let mv = ((st[4] as u32) << 8) | st[5] as u32;
            percent = Some(voltage_to_percent(mv));
            approx = true;
            charge = if st[6] & 0x80 == 0 {
                Charge::Discharging
            } else if st[6] & 0x07 == 2 {
                Charge::Full
            } else {
                Charge::Charging
            };
        }
    }

    Some(Device {
        key: format!("logi:{name}"),
        name,
        kind,
        percent,
        charge,
        approx,
        online: true,
        last_seen: 0,
    })
}

fn feature(c: &HidConn, dev: u8, id: u16, timeout: u32) -> Option<u8> {
    call(c, dev, 0, 0, timeout, &[(id >> 8) as u8, id as u8]).map(|r| r[4])
}

fn read_name(c: &HidConn, dev: u8) -> Option<String> {
    let fi = feature(c, dev, F_NAME, CALL_MS).filter(|&f| f != 0)?;
    let len = call(c, dev, fi, 0, CALL_MS, &[])?[4] as usize;
    let mut bytes = Vec::new();
    while bytes.len() < len {
        let Some(part) = call(c, dev, fi, 1, CALL_MS, &[bytes.len() as u8]) else { break };
        let take = 16.min(len - bytes.len());
        bytes.extend_from_slice(&part[4..4 + take]);
    }
    let s = String::from_utf8_lossy(&bytes).trim_end_matches(['\0', ' ']).to_string();
    (!s.is_empty()).then_some(s)
}

fn read_kind(c: &HidConn, dev: u8) -> Kind {
    let Some(fi) = feature(c, dev, F_NAME, CALL_MS).filter(|&f| f != 0) else { return Kind::Other };
    match call(c, dev, fi, 2, CALL_MS, &[]).map(|r| r[4]) {
        Some(0) | Some(2) => Kind::Keyboard,
        Some(3) | Some(4) | Some(5) => Kind::Mouse,
        Some(8) => Kind::Headset,
        _ => Kind::Other,
    }
}

fn call(c: &HidConn, dev: u8, feat: u8, func: u8, timeout: u32, args: &[u8]) -> Option<Vec<u8>> {
    let mut req = [0u8; 20];
    req[0] = LONG;
    req[1] = dev;
    req[2] = feat;
    req[3] = (func << 4) | SW;
    req[4..4 + args.len()].copy_from_slice(args);
    let fsw = req[3];
    let r = c.query(&req, timeout, |r| {
        r.len() >= 7
            && r[0] == LONG
            && r[1] == dev
            && ((r[2] == feat && r[3] == fsw) || (r[2] == 0xFF && r[3] == feat && r[4] == fsw))
    })?;
    (r[2] != 0xFF).then_some(r)
}

fn voltage_to_percent(mv: u32) -> u8 {
    const CURVE: [(u32, u32); 11] = [
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3500, 0),
    ];
    if mv >= CURVE[0].0 {
        return 100;
    }
    for i in 1..CURVE.len() {
        if mv >= CURVE[i].0 {
            let (hm, hp) = CURVE[i - 1];
            let (lm, lp) = CURVE[i];
            return (lp + (mv - lm) * (hp - lp) / (hm - lm)) as u8;
        }
    }
    0
}
