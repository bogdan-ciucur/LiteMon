use super::hid::{HidConn, HidInfo};
use super::{Charge, Device, Kind};

pub const VID: u16 = 0x03F0;
const PIDS: [u16; 2] = [0x05B7, 0x0C9D];
const REPORT: u8 = 0x66;
const CMD_CONNECTION: u8 = 0x82;
const CMD_BATTERY: u8 = 0x89;
const CMD_CHARGING: u8 = 0x8A;
const TIMEOUT: u32 = 800;

pub fn read(ifaces: &[HidInfo], log: &mut Vec<String>) -> Option<Device> {
    let info = ifaces
        .iter()
        .find(|i| i.vid == VID && PIDS.contains(&i.pid) && i.usage_page >= 0xFF00 && i.out_len >= 62)?;
    let c = HidConn::open(info)?;
    let ask = |cmd: u8| c.query(&[REPORT, cmd], TIMEOUT, |r| r.len() >= 5 && r[0] == REPORT && r[1] == cmd);
    let hex = |r: &Option<Vec<u8>>| r.as_ref().map_or("(none)".to_string(), |r| r[..8.min(r.len())].iter().map(|b| format!("{b:02X}")).collect());

    let conn = ask(CMD_CONNECTION);
    let bat = ask(CMD_BATTERY);
    let chg = ask(CMD_CHARGING);
    log.push(format!("hyperx: connection {} battery {} charging {}", hex(&conn), hex(&bat), hex(&chg)));
    if conn.is_none() && bat.is_none() {
        return None;
    }

    let percent = bat.as_ref().filter(|r| !(r[2] == 0 && r[3] == 0) && (1..=100).contains(&r[4])).map(|r| r[4]);
    let online = percent.is_some() || conn.as_ref().is_some_and(|r| r[2] == 1);
    let charge = match chg.as_ref().map(|r| r[2]) {
        _ if !online => Charge::Unknown,
        Some(1) => Charge::Charging,
        Some(2) => Charge::Full,
        Some(_) => Charge::Discharging,
        None => Charge::Unknown,
    };
    let name = if info.product.is_empty() { "HyperX Cloud III Wireless".to_string() } else { info.product.clone() };
    Some(Device {
        key: format!("hyperx:{:04X}", info.pid),
        name,
        kind: Kind::Headset,
        percent,
        charge,
        approx: false,
        online,
        last_seen: 0,
    })
}
