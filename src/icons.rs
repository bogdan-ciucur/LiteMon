use crate::gfx::{add, raster, sub, Mask, Op, Prim::*};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub struct IconDef {
    pub id: &'static str,
    pub name: &'static str,
    pub ops: &'static [Op],
}

const PINS: [f32; 3] = [4.6, 7.4, 10.2];

static THERMO: [Op; 6] = [
    add(RRect(5.6, 0.8, 10.4, 11.5, 2.4)),
    add(Circle(8.0, 12.0, 3.8)),
    sub(RRect(7.0, 2.2, 9.0, 11.5, 1.0)),
    sub(Circle(8.0, 12.0, 2.4)),
    add(Circle(8.0, 12.0, 1.7)),
    add(Rect(7.4, 5.5, 8.6, 12.0)),
];

static CHIP: [Op; 15] = [
    add(RRect(3.0, 3.0, 13.0, 13.0, 1.6)),
    sub(RRect(4.6, 4.6, 11.4, 11.4, 0.8)),
    add(RRect(6.2, 6.2, 9.8, 9.8, 0.6)),
    add(Rect(PINS[0], 0.6, PINS[0] + 1.2, 3.0)),
    add(Rect(PINS[1], 0.6, PINS[1] + 1.2, 3.0)),
    add(Rect(PINS[2], 0.6, PINS[2] + 1.2, 3.0)),
    add(Rect(PINS[0], 13.0, PINS[0] + 1.2, 15.4)),
    add(Rect(PINS[1], 13.0, PINS[1] + 1.2, 15.4)),
    add(Rect(PINS[2], 13.0, PINS[2] + 1.2, 15.4)),
    add(Rect(0.6, PINS[0], 3.0, PINS[0] + 1.2)),
    add(Rect(0.6, PINS[1], 3.0, PINS[1] + 1.2)),
    add(Rect(0.6, PINS[2], 3.0, PINS[2] + 1.2)),
    add(Rect(13.0, PINS[0], 15.4, PINS[0] + 1.2)),
    add(Rect(13.0, PINS[1], 15.4, PINS[1] + 1.2)),
    add(Rect(13.0, PINS[2], 15.4, PINS[2] + 1.2)),
];

static GPU: [Op; 10] = [
    add(RRect(0.6, 2.5, 15.4, 11.6, 1.4)),
    sub(RRect(2.0, 3.9, 14.0, 10.2, 0.7)),
    add(Circle(6.2, 7.05, 2.7)),
    sub(Circle(6.2, 7.05, 1.4)),
    add(Circle(6.2, 7.05, 0.7)),
    add(Rect(10.4, 4.9, 12.7, 5.9)),
    add(Rect(10.4, 6.55, 12.7, 7.55)),
    add(Rect(10.4, 8.2, 12.7, 9.2)),
    add(Rect(3.0, 11.6, 11.4, 13.9)),
    sub(Rect(6.6, 11.6, 7.4, 13.9)),
];

static RAM: [Op; 7] = [
    add(RRect(0.6, 3.4, 15.4, 10.8, 0.9)),
    sub(RRect(1.9, 4.7, 14.1, 9.5, 0.4)),
    add(Rect(2.9, 5.6, 5.5, 8.6)),
    add(Rect(6.7, 5.6, 9.3, 8.6)),
    add(Rect(10.5, 5.6, 13.1, 8.6)),
    add(Rect(1.6, 11.4, 7.3, 13.4)),
    add(Rect(8.5, 11.4, 14.4, 13.4)),
];

static GAUGE: [Op; 7] = [
    add(Circle(8.0, 10.0, 7.3)),
    sub(Circle(8.0, 10.0, 5.8)),
    sub(Rect(0.0, 10.6, 16.0, 16.0)),
    add(Line(8.0, 10.0, 11.8, 5.0, 1.7)),
    add(Circle(8.0, 10.0, 1.9)),
    add(Rect(0.7, 11.6, 3.3, 12.9)),
    add(Rect(12.7, 11.6, 15.3, 12.9)),
];

static BOLT_PTS: [(f32, f32); 7] = [(9.8, 0.5), (3.0, 9.3), (7.4, 9.3), (6.0, 15.5), (13.0, 6.5), (8.6, 6.5), (10.4, 0.5)];
static BOLT: [Op; 1] = [add(Poly(&BOLT_PTS))];

static FAN: [Op; 8] = [
    add(Circle(8.0, 8.0, 7.4)),
    sub(Circle(8.0, 8.0, 6.1)),
    add(Circle(8.0, 4.9, 2.3)),
    add(Circle(11.1, 8.0, 2.3)),
    add(Circle(8.0, 11.1, 2.3)),
    add(Circle(4.9, 8.0, 2.3)),
    sub(Circle(8.0, 8.0, 1.8)),
    add(Circle(8.0, 8.0, 1.0)),
];

static MOUSE: [Op; 3] = [
    add(RRect(3.6, 0.8, 12.4, 15.2, 4.4)),
    sub(RRect(5.0, 2.2, 11.0, 13.8, 3.0)),
    add(RRect(7.2, 3.3, 8.8, 6.8, 0.8)),
];

static HEADSET: [Op; 5] = [
    add(Circle(8.0, 8.6, 7.0)),
    sub(Circle(8.0, 8.6, 5.6)),
    sub(Rect(0.0, 8.6, 16.0, 16.0)),
    add(RRect(0.8, 8.0, 5.0, 15.2, 1.6)),
    add(RRect(11.0, 8.0, 15.2, 15.2, 1.6)),
];

static EARBUDS: [Op; 6] = [
    add(Circle(4.6, 5.6, 3.4)),
    add(RRect(3.5, 6.0, 5.7, 14.8, 1.1)),
    add(Circle(11.4, 5.6, 3.4)),
    add(RRect(10.3, 6.0, 12.5, 14.8, 1.1)),
    sub(Circle(4.6, 5.6, 1.3)),
    sub(Circle(11.4, 5.6, 1.3)),
];

static KEYBOARD: [Op; 8] = [
    add(RRect(0.4, 3.4, 15.6, 12.6, 1.4)),
    sub(RRect(1.7, 4.7, 14.3, 11.3, 0.6)),
    add(Rect(2.8, 5.9, 4.3, 7.4)),
    add(Rect(5.2, 5.9, 6.7, 7.4)),
    add(Rect(7.6, 5.9, 9.1, 7.4)),
    add(Rect(10.0, 5.9, 11.5, 7.4)),
    add(Rect(12.0, 5.9, 13.3, 7.4)),
    add(Rect(4.6, 8.6, 11.4, 10.0)),
];

static GAMEPAD: [Op; 7] = [
    add(RRect(0.8, 4.2, 15.2, 11.0, 3.4)),
    add(Circle(4.0, 11.0, 3.0)),
    add(Circle(12.0, 11.0, 3.0)),
    sub(Rect(2.5, 7.2, 5.9, 8.4)),
    sub(Rect(3.6, 6.1, 4.8, 9.5)),
    sub(Circle(11.3, 6.9, 0.95)),
    sub(Circle(12.9, 8.6, 0.95)),
];

static PHONE: [Op; 3] = [
    add(RRect(4.0, 0.6, 12.0, 15.4, 1.8)),
    sub(RRect(5.3, 2.4, 10.7, 12.6, 0.4)),
    sub(Circle(8.0, 14.0, 0.8)),
];

static BATTERY: [Op; 4] = [
    add(RRect(0.6, 4.0, 13.8, 12.0, 1.4)),
    sub(RRect(1.9, 5.3, 12.5, 10.7, 0.6)),
    add(Rect(13.8, 6.4, 15.4, 9.6)),
    add(RRect(3.0, 6.5, 9.6, 9.5, 0.4)),
];

static MONITOR: [Op; 4] = [
    add(RRect(0.6, 1.6, 15.4, 11.4, 1.2)),
    sub(RRect(1.9, 2.9, 14.1, 10.1, 0.4)),
    add(Rect(7.0, 11.4, 9.0, 13.6)),
    add(RRect(4.4, 13.4, 11.6, 14.9, 0.6)),
];

static MIC: [Op; 6] = [
    add(Circle(8.0, 6.6, 5.3)),
    sub(Circle(8.0, 6.6, 4.0)),
    sub(Rect(0.0, 0.0, 16.0, 6.6)),
    add(Rect(7.35, 11.6, 8.65, 14.0)),
    add(RRect(4.8, 13.7, 11.2, 15.2, 0.6)),
    add(RRect(5.6, 0.6, 10.4, 9.8, 2.4)),
];

static HEART_PTS: [(f32, f32); 4] = [(1.75, 7.4), (8.0, 14.6), (14.25, 7.4), (8.0, 5.0)];
static HEART: [Op; 3] = [add(Circle(5.2, 6.0, 3.6)), add(Circle(10.8, 6.0, 3.6)), add(Poly(&HEART_PTS))];

static FLAME_PTS: [(f32, f32); 5] = [(3.3, 9.8), (6.0, 4.8), (7.8, 0.6), (10.4, 4.6), (12.7, 9.8)];
static FLAME_IN: [(f32, f32); 3] = [(6.3, 12.2), (8.2, 7.6), (9.7, 12.2)];
static FLAME: [Op; 5] = [
    add(Circle(8.0, 10.6, 4.8)),
    add(Poly(&FLAME_PTS)),
    sub(Circle(8.0, 12.0, 2.5)),
    add(Poly(&FLAME_IN)),
    add(Circle(8.0, 12.3, 1.6)),
];

static DOT: [Op; 1] = [add(Circle(8.0, 8.0, 4.6))];

pub static ICONS: &[IconDef] = &[
    IconDef { id: "thermo", name: "Thermometer", ops: &THERMO },
    IconDef { id: "chip", name: "Processor", ops: &CHIP },
    IconDef { id: "gpu", name: "Graphics card", ops: &GPU },
    IconDef { id: "ram", name: "Memory", ops: &RAM },
    IconDef { id: "gauge", name: "Gauge", ops: &GAUGE },
    IconDef { id: "bolt", name: "Power", ops: &BOLT },
    IconDef { id: "fan", name: "Fan", ops: &FAN },
    IconDef { id: "flame", name: "Flame", ops: &FLAME },
    IconDef { id: "mouse", name: "Mouse", ops: &MOUSE },
    IconDef { id: "headset", name: "Headset", ops: &HEADSET },
    IconDef { id: "earbuds", name: "Earbuds", ops: &EARBUDS },
    IconDef { id: "keyboard", name: "Keyboard", ops: &KEYBOARD },
    IconDef { id: "gamepad", name: "Gamepad", ops: &GAMEPAD },
    IconDef { id: "phone", name: "Phone", ops: &PHONE },
    IconDef { id: "battery", name: "Battery", ops: &BATTERY },
    IconDef { id: "monitor", name: "Monitor", ops: &MONITOR },
    IconDef { id: "mic", name: "Microphone", ops: &MIC },
    IconDef { id: "heart", name: "Heart", ops: &HEART },
    IconDef { id: "dot", name: "Dot", ops: &DOT },
];

pub fn find(id: &str) -> &'static IconDef {
    ICONS.iter().find(|i| i.id == id).unwrap_or(&ICONS[ICONS.len() - 1])
}

thread_local! {
    static CACHE: RefCell<HashMap<(&'static str, i32), Rc<Mask>>> = RefCell::new(HashMap::new());
}

pub fn mask(id: &str, size: i32) -> Rc<Mask> {
    let def = find(id);
    CACHE.with(|c| {
        c.borrow_mut()
            .entry((def.id, size))
            .or_insert_with(|| Rc::new(raster(def.ops, size, size, size as f32 / 16.0)))
            .clone()
    })
}
