//! What a car shows (engine, siren, horn, lights) and explosions, told to the other game.
//!
//! Headlights and indicators are read from the car itself and set on its copy. Which functions do that,
//! the channels' names and the short gaps at night are from FasterMP (vehicle_lights.rs,
//! GPL-3.0-or-later, in turn from GotTwoApples by TideOPL, GPL-3.0-or-later). The menu's own switches
//! ([`Chosen`]) still work on the player's car, and are all there is where those functions are missing.
use std::collections::VecDeque;
use std::hash::{BuildHasher, RandomState};
use std::time::Instant;

use crate::game::{self, Entity, f, xy, yes};
use crate::motion::distance;

pub const TAG: u8 = 8;
const CAR: u8 = 1;
const BLASTS: u8 = 2;
const SIRENS: u8 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lights {
    #[default]
    Auto,
    Off,
    Low,
    High,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub lights: Lights,
    pub left: bool,
    pub right: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lamps {
    pub engine: Option<bool>,
    pub siren: bool,
    pub wail: bool,
    pub horn: bool,
    pub chosen: Chosen,
}

const ENGINE_RUNNING: &str = "_0xD33613CFE552CF8A"; // GET_IS_VEHICLE_ENGINE_RUNNING
const SET_SIREN: &str = "_0x1B9107B9A2DDFF65"; // SET_VEHICLE_SIREN
const PLAY_HORN: &str = "_0x73018455AC002583";
const LIGHTS_MODE: &str = "_0x869C1F4818C690F1";
const SET_LIGHTS_MODE: &str = "_0x4F5D183C846CFE99";
const LIT: &str = "_0x67AB7A0838693A63";
const SET_LIT: &str = "_0x322DBCF7D628E999";
const LOW: u64 = 0xC6A2_C4F2;
const HIGH: u64 = 0xE3A0_BAC9;
const LEFT: u64 = 0xE91D_4563;
const RIGHT: u64 = 0xF9C8_D7FC;
const BOTH: u64 = 0x4549_7C0D;
const SET_FLASHING: &str = "_0x23E82748BCEE97B8";
const INPUT_VEH_HORN: u64 = 0x63A0_D258;

fn ask(name: &'static str, e: Entity) -> Option<bool> {
    game::exists(name).then(|| yes(game::call(name, &[e.lo, e.hi])))
}

fn tell(name: &'static str, e: Entity, rest: &[u64]) {
    if game::exists(name) {
        game::call(name, &[&[e.lo, e.hi], rest].concat());
    }
}

fn lit(car: Entity) -> Option<Chosen> {
    if !game::exists(LIT) {
        return None;
    }
    let on = |lamp| yes(game::call(LIT, &[car.lo, car.hi, lamp]));
    Some(lamps_of(on(LOW), on(HIGH), on(LEFT), on(RIGHT), on(BOTH)))
}

fn lamps_of(low: bool, high: bool, left: bool, right: bool, both: bool) -> Chosen {
    let lights = if high { Lights::High } else if low { Lights::Low } else { Lights::Off };
    Chosen { lights, left: left || both, right: right || both }
}

#[derive(Clone, Copy, Default)]
struct Steady {
    car: Option<Entity>,
    was: Lights,
    off_since: Option<f64>,
}

impl Steady {
    const GAP_MS: f64 = 600.0;

    fn see(&mut self, now: f64, car: Entity, lights: Lights, auto: bool) -> Lights {
        if self.car != Some(car) {
            *self = Steady { car: Some(car), was: lights, off_since: None };
        }
        if lights == Lights::Off && auto && matches!(self.was, Lights::Low | Lights::High) {
            if now - *self.off_since.get_or_insert(now) < Self::GAP_MS {
                return self.was;
            }
        }
        (self.was, self.off_since) = (lights, None);
        lights
    }
}

fn read(car: Entity, chosen: Chosen) -> Lamps {
    let siren = ask("IS_VEHICLE_SIREN_ON", car) == Some(true);
    Lamps {
        engine: ask(ENGINE_RUNNING, car),
        siren,
        wail: siren && ask("IS_VEHICLE_SIREN_AUDIO_ON", car) != Some(false),
        horn: game::exists("IS_CONTROL_PRESSED") && yes(game::call("IS_CONTROL_PRESSED", &[0, INPUT_VEH_HORN])),
        chosen,
    }
}

#[derive(Debug, PartialEq)]
enum Order {
    Engine(bool),
    Siren { on: bool, wail: bool },
    Lights(Lights),
    Indicators { left: bool, right: bool },
}

fn orders(was: Lamps, want: Lamps) -> Vec<Order> {
    let mut v = Vec::new();
    if let Some(on) = want.engine.filter(|_| want.engine != was.engine) {
        v.push(Order::Engine(on));
    }
    if (was.siren, was.wail) != (want.siren, want.wail) {
        v.push(Order::Siren { on: want.siren, wail: want.wail });
    }
    let (a, b) = (was.chosen, want.chosen);
    if a.lights != b.lights {
        v.push(Order::Lights(b.lights));
    }
    if (a.left, a.right) != (b.left, b.right) {
        v.push(Order::Indicators { left: b.left, right: b.right });
    }
    v
}

fn obey(car: Entity, orders: Vec<Order>) {
    for o in orders {
        match o {
            Order::Engine(on) => tell("SET_VEHICLE_ENGINE_ON", car, &[on.into(), 1, (!on).into()]),
            Order::Siren { on, wail } => {
                if on {
                    tell("SET_SIREN_WITH_NO_DRIVER", car, &[1]);
                    tell("SET_VEHICLE_HAS_MUTED_SIRENS", car, &[(!wail).into()]);
                }
                tell(SET_FLASHING, car, &[on.into(), 0, 0]);
                tell(SET_SIREN, car, &[on.into()]);
            }
            Order::Lights(l) => {
                let mode = match l {
                    Lights::Auto => 0,
                    Lights::Off => 1,
                    Lights::Low | Lights::High => 2,
                };
                tell(SET_LIGHTS_MODE, car, &[mode, 0, 0]);
                tell("SET_VEHICLE_LIGHTS", car, &[mode]);
                light(car, HIGH, l == Lights::High, || tell("SET_VEHICLE_FULLBEAM", car, &[(l == Lights::High).into()]));
            }
            Order::Indicators { left, right } => {
                let (both, single) = (left && right, |side| tell("SET_VEHICLE_INDICATOR_LIGHTS", car, &[u64::from(side), u64::from(if side { left } else { right })]));
                let mut all = [(BOTH, both), (LEFT, left && !both), (RIGHT, right && !both)];
                all.sort_by_key(|l| l.1);
                if game::exists(SET_LIT) {
                    all.into_iter().for_each(|(lamp, on)| light(car, lamp, on, || {}));
                } else {
                    single(true);
                    single(false);
                }
            }
        }
    }
}

fn light(car: Entity, lamp: u64, on: bool, or: impl FnOnce()) {
    if game::exists(SET_LIT) { tell(SET_LIT, car, &[lamp, on.into(), 0, 0]) } else { or() }
}

#[derive(Default)]
struct Horn {
    heard: Option<u8>,
    at: Option<f64>,
}

impl Horn {
    const AGAIN_MS: f64 = 350.0;

    fn sounds(&mut self, now: f64, presses: u8, held: bool) -> bool {
        let new = self.heard.replace(presses).is_some_and(|n| n != presses);
        let go = (new || held) && self.at.is_none_or(|t| now - t >= Self::AGAIN_MS);
        if go {
            self.at = Some(now);
        }
        go
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CarPacket {
    from: u32,
    number: u32,
    lamps: Option<Lamps>,
    presses: u8,
}

impl CarPacket {
    fn encode(&self) -> Vec<u8> {
        let l = self.lamps.unwrap_or_default();
        let bits = [self.lamps.is_some(), l.horn, l.engine.is_some(), l.engine == Some(true), l.siren, l.wail, l.chosen.left, l.chosen.right];
        let mut b = vec![TAG, CAR];
        b.extend(self.from.to_le_bytes());
        b.extend(self.number.to_le_bytes());
        b.push(bits.iter().enumerate().fold(0, |n, (i, on)| n | u8::from(*on) << i));
        b.extend([l.chosen.lights as u8, self.presses]);
        b
    }

    fn decode(b: &[u8]) -> Option<CarPacket> {
        let b: &[u8; 13] = b.try_into().ok()?;
        let on = |i: u8| b[10] >> i & 1 != 0;
        let lights = *[Lights::Auto, Lights::Off, Lights::Low, Lights::High].get(usize::from(b[11]))?;
        let lamps = Lamps {
            horn: on(1),
            engine: on(2).then(|| on(3)),
            siren: on(4),
            wail: on(5),
            chosen: Chosen { lights, left: on(6), right: on(7) },
        };
        (b[..2] == [TAG, CAR]).then(|| CarPacket { from: number(b, 2), number: number(b, 6), lamps: on(0).then_some(lamps), presses: b[12] })
    }
}

#[derive(Clone, Debug, PartialEq)]
struct SirenPacket {
    from: u32,
    number: u32,
    police: bool,
    on: Vec<u16>,
}

const MOST_SIRENS: usize = 32;

impl SirenPacket {
    fn encode(&self) -> Vec<u8> {
        let mut b = vec![TAG, SIRENS];
        [self.from, self.number].iter().for_each(|v| b.extend(v.to_le_bytes()));
        b.push(self.police.into());
        self.on.iter().for_each(|id| b.extend(id.to_le_bytes()));
        b
    }

    fn decode(b: &[u8]) -> Option<SirenPacket> {
        let (head, rest) = b.split_at_checked(11)?;
        if head[..2] != [TAG, SIRENS] || head[10] > 1 || rest.len() % 2 != 0 || rest.len() > MOST_SIRENS * 2 {
            return None;
        }
        let on = rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(SirenPacket { from: number(head, 2), number: number(head, 6), police: head[10] == 1, on })
    }
}

#[derive(Default)]
struct Sirens {
    on: Vec<u16>,
    looked: Option<f64>,
    told: (u32, f64),
    theirs: Option<(Vec<u16>, u32, f64)>,
    lit: Vec<Entity>,
}

impl Sirens {
    fn due(&mut self, now: f64) -> bool {
        let due = self.looked.is_none_or(|t| now - t >= 300.0);
        if due {
            self.looked = Some(now);
        }
        due
    }

    fn tells(&mut self, now: f64, mut on: Vec<u16>) -> bool {
        on.sort_unstable();
        on.truncate(MOST_SIRENS);
        if on != self.on {
            (self.on, self.told.0) = (on, 0);
        } else if self.told == (0, 0.0) {
            return false;
        }
        let tell = self.told.0 < 3 || !self.on.is_empty() && now - self.told.1 >= 1000.0;
        if tell {
            self.told = (self.told.0 + 1, now);
        }
        tell
    }

    fn switch(&mut self, now: f64, here: &[(u16, Entity)]) -> Vec<(Entity, bool)> {
        let on: &[u16] = self.theirs.as_ref().filter(|t| now - t.2 < 5000.0).map_or(&[], |t| &t.0);
        let want: Vec<Entity> = here.iter().filter(|(id, _)| on.contains(id)).map(|h| h.1).collect();
        let off: Vec<Entity> = self.lit.iter().copied().filter(|e| !want.contains(e)).collect();
        let new: Vec<Entity> = want.iter().copied().filter(|e| !self.lit.contains(e)).collect();
        self.lit = want;
        off.into_iter().map(|e| (e, false)).chain(new.into_iter().map(|e| (e, true))).collect()
    }
}

fn number(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

const TYPES: u8 = 81;
const REACH: f32 = 250.0;
const LOOK_MS: f64 = 66.0;
const SAME: f32 = 3.0;
const ECHO: f32 = 5.0;
const CELL: f32 = 0.25;
const GONE: u32 = 5;
const COPY_GONE: u32 = 45;
const FRESH: u32 = 15;
const MOST: usize = 16;
const OLD_MS: f64 = 2000.0;
const RESEND_MS: f64 = 150.0;
const A_SECOND: f64 = 8.0;

type Place = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Blast {
    kind: u8,
    pos: Place,
}

fn find(at: Place, mut inside: impl FnMut(Place, Place) -> bool) -> Option<Vec<Place>> {
    let mut found: Vec<Place> = Vec::new();
    let mut boxes = vec![(at.map(|v| v - REACH), at.map(|v| v + REACH))];
    let mut asked = 0;
    while let Some((lo, hi)) = boxes.pop() {
        let farthest = |p: &Place| distance(*p, std::array::from_fn(|i| if p[i] - lo[i] > hi[i] - p[i] { lo[i] } else { hi[i] }));
        if found.iter().any(|p| farthest(p) < SAME) {
            continue;
        }
        asked += 1;
        if asked > 1500 {
            return None;
        }
        if !inside(lo, hi) {
            continue;
        }
        let axis = (0..3).max_by(|a, b| (hi[*a] - lo[*a]).total_cmp(&(hi[*b] - lo[*b]))).unwrap_or(0);
        let middle: Place = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0);
        if hi[axis] - lo[axis] <= CELL {
            found.push(middle);
            if found.len() > MOST {
                return None;
            }
            continue;
        }
        let (mut left, mut right) = (hi, lo);
        (left[axis], right[axis]) = (middle[axis], middle[axis]);
        boxes.extend([(lo, left), (right, hi)]);
    }
    Some(found)
}

struct Cap {
    left: f64,
    at: f64,
}

impl Default for Cap {
    fn default() -> Cap {
        Cap { left: A_SECOND, at: 0.0 }
    }
}

impl Cap {
    fn take(&mut self, now: f64) -> bool {
        self.left = (self.left + (now - self.at).max(0.0) / 1000.0 * A_SECOND).min(A_SECOND);
        self.at = now;
        let ok = self.left >= 1.0;
        if ok {
            self.left -= 1.0;
        }
        ok
    }
}

struct Going {
    blast: Blast,
    unseen: u32,
    looks: u32,
}

impl Going {
    fn new(blast: Blast) -> Going {
        Going { blast, unseen: 0, looks: 0 }
    }
}

struct Waiting {
    id: u32,
    blast: Blast,
    at: f64,
}

#[derive(Clone, Debug, PartialEq)]
struct BlastPacket {
    from: u32,
    to: u32,
    got: u32,
    blasts: Vec<(u32, u16, Blast)>,
}

impl BlastPacket {
    fn encode(&self) -> Vec<u8> {
        let mut b = vec![TAG, BLASTS];
        [self.from, self.to, self.got].iter().for_each(|v| b.extend(v.to_le_bytes()));
        for (id, age, x) in &self.blasts {
            b.extend(id.to_le_bytes());
            b.extend(age.to_le_bytes());
            b.push(x.kind);
            x.pos.iter().for_each(|v| b.extend(v.to_le_bytes()));
        }
        b
    }

    fn decode(b: &[u8]) -> Option<BlastPacket> {
        let (head, rest) = b.split_at_checked(14)?;
        let each = rest.chunks_exact(19);
        if head[..2] != [TAG, BLASTS] || !each.remainder().is_empty() || each.len() > MOST {
            return None;
        }
        let (mut blasts, mut last) = (Vec::new(), 0);
        for c in each {
            let (id, age, kind) = (number(c, 0), u16::from_le_bytes([c[4], c[5]]), c[6]);
            let pos = [7, 11, 15].map(|i| f32::from_bits(number(c, i)));
            if id <= last || kind >= TYPES || !pos.iter().all(|v| v.abs() <= 50_000.0) {
                return None;
            }
            last = id;
            blasts.push((id, age, Blast { kind, pos }));
        }
        Some(BlastPacket { from: number(head, 2), to: number(head, 6), got: number(head, 10), blasts })
    }
}

pub struct Signals {
    me: u32,
    peer: u32,
    gone: VecDeque<u32>,

    mine: Option<Lamps>,
    presses: u8,
    number: u32,
    told: (u32, f64),
    theirs: Option<(CarPacket, f64)>,
    horn: Horn,
    copy: Option<(Entity, Lamps, f64)>,
    again: u32,
    theirs_at: f64,
    own: Option<(Entity, Chosen)>,
    steady: Steady,
    sirens: [Sirens; 2],

    looked_at: f64,
    going: Vec<Going>,
    copies: Vec<Going>,
    waiting: VecDeque<Waiting>,
    next: u32,
    sent_at: f64,
    out_cap: Cap,
    got: u32,
    owe: bool,
    to_show: VecDeque<(Blast, f64)>,
    in_cap: Cap,
    embers: VecDeque<(Place, f64)>,
    last: Option<(&'static str, u8)>,
}

impl Default for Signals {
    fn default() -> Signals {
        Signals {
            me: (RandomState::new().hash_one(Instant::now()) as u32).max(1),
            peer: 0, gone: VecDeque::new(), mine: None, presses: 0, number: 0, told: (u32::MAX, f64::MIN), theirs: None,
            horn: Horn::default(), copy: None, again: 0, theirs_at: f64::MIN, own: None, steady: Steady::default(), sirens: Default::default(), looked_at: f64::MIN, going: Vec::new(), copies: Vec::new(),
            waiting: VecDeque::new(), next: 1, sent_at: f64::MIN, out_cap: Cap::default(), got: 0, owe: false,
            to_show: VecDeque::new(), in_cap: Cap::default(), embers: VecDeque::new(), last: None,
        }
    }
}

impl Signals {
    pub fn dress(&mut self, car: Entity, chosen: Chosen) {
        let was = self.own.filter(|o| o.0 == car).map_or(Chosen::default(), |o| o.1);
        self.own = Some((car, chosen));
        obey(car, orders(Lamps { chosen: was, ..Lamps::default() }, Lamps { chosen, ..Lamps::default() }));
    }

    pub fn read(&mut self, now: f64, car: Entity, chosen: Chosen) -> Lamps {
        let mut l = read(car, chosen);
        if let Some(mut is) = lit(car) {
            let auto = game::exists(LIGHTS_MODE) && game::call(LIGHTS_MODE, &[car.lo, car.hi])[0] & 7 == 0;
            is.lights = self.steady.see(now, car, is.lights, auto);
            l.chosen = is;
        }
        l
    }

    pub fn sirens(&mut self, now: f64, police: bool, cars: impl Iterator<Item = (u16, Entity)>) -> Option<Vec<u8>> {
        let s = &mut self.sirens[usize::from(police)];
        if !s.due(now) {
            return None;
        }
        let on = cars.filter(|c| ask("IS_VEHICLE_SIREN_ON", c.1) == Some(true)).map(|c| c.0).collect();
        s.tells(now, on).then(|| {
            self.number += 1;
            SirenPacket { from: self.me, number: self.number, police, on: self.sirens[usize::from(police)].on.clone() }.encode()
        })
    }

    pub fn wail(&mut self, now: f64, police: bool, here: &[(u16, Entity)]) {
        for (e, on) in self.sirens[usize::from(police)].switch(now, here) {
            if game::alive(e) {
                obey(e, vec![Order::Siren { on, wail: on }]);
            }
        }
    }

    pub fn outgoing(&mut self, now: f64, mine: Option<Lamps>) -> Option<Vec<u8>> {
        self.drive(mine);
        self.blast_packet(now).map(|p| p.encode()).or_else(|| self.car_packet(now).map(|p| p.encode()))
    }

    fn drive(&mut self, mine: Option<Lamps>) {
        let honks = |l: Option<Lamps>| l.is_some_and(|l| l.horn);
        if honks(mine) && !honks(self.mine) {
            self.presses = self.presses.wrapping_add(1);
        }
        if mine != self.mine {
            (self.mine, self.told.0) = (mine, 0);
        }
    }

    fn car_packet(&mut self, now: f64) -> Option<CarPacket> {
        let gap = match self.told.0 {
            0 => 50.0,
            1..4 => 150.0,
            _ if self.mine.is_some() => 1000.0,
            _ => return None,
        };
        if now - self.told.1 < gap {
            return None;
        }
        self.told = (self.told.0 + 1, now);
        self.number += 1;
        Some(CarPacket { from: self.me, number: self.number, lamps: self.mine, presses: self.presses })
    }

    fn blast_packet(&mut self, now: f64) -> Option<BlastPacket> {
        self.waiting.retain(|w| now - w.at < OLD_MS);
        if !self.owe && (self.waiting.is_empty() || now - self.sent_at < RESEND_MS) {
            return None;
        }
        (self.owe, self.sent_at) = (false, now);
        let blasts = self.waiting.iter().map(|w| (w.id, (now - w.at).max(0.0) as u16, w.blast)).collect();
        Some(BlastPacket { from: self.me, to: self.peer, got: self.got, blasts })
    }

    pub fn hear(&mut self, now: f64, packet: &[u8]) -> bool {
        if packet.first() != Some(&TAG) {
            return false;
        }
        if let Some(p) = CarPacket::decode(packet) {
            if self.know(p.from) && self.theirs.is_none_or(|(t, _)| p.number > t.number) {
                self.theirs = Some((p, now));
            }
        } else if let Some(p) = SirenPacket::decode(packet) {
            if self.know(p.from) {
                let s = &mut self.sirens[usize::from(p.police)];
                if s.theirs.as_ref().is_none_or(|t| p.number > t.1) {
                    s.theirs = Some((p.on, p.number, now));
                }
            }
        } else if let Some(p) = BlastPacket::decode(packet).filter(|p| self.know(p.from)) {
            if p.to == self.me {
                self.waiting.retain(|w| w.id > p.got);
            }
            self.owe |= !p.blasts.is_empty();
            for (id, age, blast) in p.blasts {
                if id <= self.got {
                    continue;
                }
                self.got = id;
                if f64::from(age) < OLD_MS && self.to_show.len() < MOST && self.in_cap.take(now) {
                    self.to_show.push_back((blast, now - f64::from(age)));
                }
            }
        }
        true
    }

    fn know(&mut self, from: u32) -> bool {
        if from == self.peer {
            return from != 0;
        }
        if from == 0 || from == self.me || self.gone.contains(&from) {
            return false;
        }
        self.gone.push_back(std::mem::replace(&mut self.peer, from));
        if self.gone.len() > 8 {
            self.gone.pop_front();
        }
        (self.got, self.theirs, self.horn) = (0, None, Horn::default());
        self.sirens.iter_mut().for_each(|s| s.theirs = None);
        true
    }

    pub fn apply(&mut self, now: f64, car: Entity) {
        let Some((p, heard)) = self.theirs else { return };
        let Some(want) = p.lamps else { return };
        if self.horn.sounds(now, p.presses, want.horn && now - heard < 3000.0) {
            tell(PLAY_HORN, car, &[Horn::AGAIN_MS as u64 + 50]);
        }
        self.theirs_at = now;
        if self.copy.is_some_and(|c| c.0 != car) {
            self.give_back();
        }
        let (mut was, mut checked) = self.copy.map_or((Lamps::default(), f64::MIN), |c| (c.1, c.2));
        if was != want {
            self.again = 0;
        }
        if now - checked > 1000.0 {
            checked = now;
            was.engine = ask(ENGINE_RUNNING, car).or(was.engine);
            was.siren = ask("IS_VEHICLE_SIREN_ON", car).unwrap_or(was.siren);
            if let Some(is) = lit(car).filter(|is| *is != want.chosen && want.chosen.lights != Lights::Auto && self.again < 20) {
                (was.chosen, self.again) = (is, self.again + 1);
            }
        }
        obey(car, orders(was, want));
        self.copy = Some((car, want, checked));
    }

    pub fn undriven(&mut self, now: f64) {
        if self.copy.is_some() && now - self.theirs_at > 1000.0 {
            self.give_back();
        }
    }

    fn give_back(&mut self) {
        if let Some((car, was, _)) = self.copy.take().filter(|c| game::alive(c.0)) {
            let chosen = Chosen::default();
            obey(car, orders(was, Lamps { chosen, ..was }));
        }
        self.again = 0;
    }

    pub fn look(&mut self, now: f64, me: Entity) {
        if now - self.looked_at < LOOK_MS || !game::exists("IS_EXPLOSION_IN_SPHERE") || !game::exists("IS_EXPLOSION_IN_AREA") {
            return;
        }
        self.looked_at = now;
        let at = game::position(me);
        let mut found = Vec::new();
        for kind in 0..TYPES {
            if !yes(game::call("IS_EXPLOSION_IN_SPHERE", &[kind.into(), xy(at), f(at[2]), f(REACH)])) {
                continue;
            }
            let places = find(at, |a, b| yes(game::call("IS_EXPLOSION_IN_AREA", &[kind.into(), xy(a), f(a[2]), xy(b), f(b[2])])));
            found.extend(places.into_iter().flatten().map(|pos| Blast { kind, pos }));
        }
        self.saw(now, at, &found);
    }

    fn saw(&mut self, now: f64, at: Place, found: &[Blast]) {
        for g in self.copies.iter_mut().chain(&mut self.going) {
            g.unseen += u32::from(distance(g.blast.pos, at) < REACH - ECHO);
            g.looks += 1;
        }
        for b in found {
            let near = |g: &Going, most: f32| distance(g.blast.pos, b.pos) < most;
            if let Some(c) = self.copies.iter_mut().find(|c| c.blast.kind == b.kind && near(c, ECHO)) {
                c.unseen = 0;
            } else if let Some(g) = self.going.iter_mut().find(|g| g.blast.kind == b.kind && near(g, SAME)) {
                (g.blast.pos, g.unseen) = (b.pos, 0);
            } else if self.copies.iter().any(|c| c.looks <= FRESH && near(c, ECHO)) {
                self.copies.push(Going::new(*b));
            } else {
                self.going.push(Going::new(*b));
                if self.waiting.len() < MOST && self.out_cap.take(now) {
                    self.waiting.push_back(Waiting { id: self.next, blast: *b, at: now });
                    (self.next, self.sent_at, self.last) = (self.next + 1, f64::MIN, Some(("seen", b.kind)));
                }
            }
        }
        self.copies.retain(|c| c.unseen < COPY_GONE);
        self.going.retain(|g| g.unseen < GONE);
    }

    pub fn run(&mut self, now: f64, me: Entity, hurts: bool) {
        let at = game::position(me);
        while let Some(b) = self.due(now, at) {
            if game::exists("ADD_EXPLOSION") {
                let args = [xy(b.pos), f(b.pos[2]), b.kind.into(), f(if hurts { 1.0 } else { 0.0 }), 1, 0, f(1.0)];
                game::call("ADD_EXPLOSION", &args);
            }
        }
        self.embers.retain(|e| now < e.1);
        if !hurts && self.embers.iter().any(|e| distance(e.0, at) < 10.0) {
            let around = [xy(at), f(at[2]), f(2.5)];
            if game::exists("GET_NUMBER_OF_FIRES_IN_RANGE") && game::call("GET_NUMBER_OF_FIRES_IN_RANGE", &around)[0] as i32 > 0
                && game::exists("STOP_FIRE_IN_RANGE")
            {
                game::call("STOP_FIRE_IN_RANGE", &around);
            }
            if ask("IS_ENTITY_ON_FIRE", me) == Some(true) {
                tell("STOP_ENTITY_FIRE", me, &[0, 1]);
            }
        }
    }

    fn due(&mut self, now: f64, at: Place) -> Option<Blast> {
        while let Some((b, when)) = self.to_show.pop_front() {
            let here = |g: &Going| g.blast.kind == b.kind && distance(g.blast.pos, b.pos) < ECHO;
            if now - when > OLD_MS || distance(b.pos, at) > REACH || self.going.iter().any(here) {
                continue;
            }
            self.copies.push(Going::new(b));
            self.embers.push_back((b.pos, now + 30_000.0));
            if self.embers.len() > MOST {
                self.embers.pop_front();
            }
            self.last = Some(("shown", b.kind));
            return Some(b);
        }
        None
    }

    pub fn stop(&mut self) {
        let (copies, embers, own) = (std::mem::take(&mut self.copies), std::mem::take(&mut self.embers), self.own);
        let (copy, theirs_at) = (self.copy, self.theirs_at);
        let sirens = std::mem::take(&mut self.sirens).map(|s| Sirens { lit: s.lit, ..Sirens::default() });
        *self = Signals { copies, embers, own, copy, theirs_at, sirens, ..Signals::default() };
    }

    pub fn status(&self) -> String {
        let last = self.last.map_or("none".into(), |(how, kind)| format!("{how} type {kind}"));
        let car = self.theirs.and_then(|t| t.0.lamps);
        format!("explosions: here {}  copies {}  waiting {}  last {last}  friend's car {car:?}", self.going.len(), self.copies.len(), self.waiting.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Place = [100.0, -200.0, 10.0];

    fn blast(kind: u8, x: f32) -> Blast {
        Blast { kind, pos: [HERE[0] + x, HERE[1], HERE[2]] }
    }

    #[derive(Default)]
    struct Game {
        s: Signals,
        world: Vec<(Blast, f64)>,
        shown: Vec<Blast>,
        made: Vec<Blast>,
    }

    impl Game {
        fn boom(&mut self, now: f64, b: Blast) {
            self.world.push((b, now + 800.0));
            self.made.push(b);
        }

        fn tick(&mut self, now: f64) -> Option<Vec<u8>> {
            while let Some(b) = self.s.due(now, HERE) {
                self.world.push((b, now + 800.0));
                self.shown.push(b);
            }
            self.world.retain(|w| now < w.1);
            let found: Vec<Blast> = self.world.iter().map(|w| w.0).collect();
            self.s.saw(now, HERE, &found);
            self.s.blast_packet(now).map(|p| p.encode())
        }
    }

    struct Luck(u32);
    impl Luck {
        fn below(&mut self, n: u32) -> u32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 16) % n
        }
    }

    #[test]
    fn explosions_appear_once_over_a_bad_line_and_never_echo() {
        for seed in 0..40 {
            let (mut a, mut b, mut luck) = (Game::default(), Game::default(), Luck(seed));
            let mut line: Vec<(f64, bool, Vec<u8>)> = Vec::new();
            for step in 0..400 {
                let now = f64::from(step) * 66.0;
                if step % 40 == 5 && step < 300 {
                    a.boom(now, blast((step / 40) as u8, step as f32 / 4.0));
                }
                if step % 70 == 20 && step < 300 {
                    b.boom(now, blast(40, -(step as f32) / 4.0));
                }
                for (to_b, sent) in [(true, a.tick(now)), (false, b.tick(now))] {
                    for _ in 0..1 + luck.below(2) {
                        if let Some(p) = sent.clone().filter(|_| luck.below(3) > 0) {
                            line.push((now + f64::from(luck.below(300)), to_b, p));
                        }
                    }
                }
                line.retain(|(at, to_b, p)| {
                    if *at <= now {
                        let to = if *to_b { &mut b } else { &mut a };
                        assert!(to.s.hear(now, p));
                    }
                    *at > now
                });
            }
            let sorted = |v: &[Blast]| {
                let mut v = v.to_vec();
                v.sort_by(|a, b| a.pos[0].total_cmp(&b.pos[0]));
                v
            };
            assert_eq!(sorted(&a.shown), sorted(&b.made), "seed {seed}");
            assert_eq!(sorted(&b.shown), sorted(&a.made), "seed {seed}");
            assert!(a.s.waiting.is_empty() && b.s.waiting.is_empty() && line.is_empty(), "seed {seed}");
        }
    }

    #[test]
    fn a_copy_is_known_while_it_lasts_and_so_is_what_it_sets_off() {
        let mut s = Signals::default();
        s.to_show.push_back((blast(3, 0.0), 0.0));
        assert_eq!(s.due(0.0, HERE), Some(blast(3, 0.0)));
        for i in 1..1000 {
            let found = [blast(3, 1.5), blast(9, 2.0)];
            s.saw(f64::from(i) * 66.0, HERE, &found[..if i > 2 { 2 } else { 1 }]);
        }
        assert!(s.waiting.is_empty() && s.going.is_empty());
        let away = [HERE[0] + 900.0, HERE[1], HERE[2]];
        (1000..2000).for_each(|i| s.saw(f64::from(i) * 66.0, away, &[]));
        s.saw(2000.0 * 66.0, HERE, &[blast(3, 0.0), blast(9, 2.0)]);
        assert!(s.waiting.is_empty());
        s.stop();
        s.saw(2001.0 * 66.0, HERE, &[blast(3, 0.0)]);
        assert!(s.waiting.is_empty());
        s.saw(2002.0 * 66.0, HERE, &[blast(3, 40.0)]);
        assert_eq!(s.waiting.len(), 1);
        (2003..2060).for_each(|i| s.saw(f64::from(i) * 66.0, HERE, &[]));
        s.saw(2060.0 * 66.0, HERE, &[blast(3, 0.0)]);
        assert_eq!(s.waiting.len(), 2);
    }

    #[test]
    fn one_that_both_games_had_is_not_doubled() {
        let mut s = Signals::default();
        s.saw(0.0, HERE, &[blast(7, 0.0)]);
        s.to_show.push_back((blast(7, 3.5), 0.0));
        assert_eq!(s.due(10.0, HERE), None);
    }

    fn packet(from: u32, to: u32, got: u32, ids: std::ops::Range<u32>) -> Vec<u8> {
        let blasts = ids.map(|i| (i, 0, blast(1, i as f32 * 10.0))).collect();
        BlastPacket { from, to, got, blasts }.encode()
    }

    #[test]
    fn either_side_may_start_again() {
        let mut s = Signals::default();
        s.hear(0.0, &packet(5, 0, 0, 1..3));
        s.hear(0.0, &packet(5, 0, 0, 1..4));
        assert_eq!((s.to_show.len(), s.got), (3, 3));
        s.hear(1.0, &packet(6, 0, 0, 1..2));
        s.hear(2.0, &packet(5, 0, 0, 1..4));
        s.hear(3.0, &packet(6, 0, 0, 1..2));
        assert_eq!((s.to_show.len(), s.got, s.peer), (4, 1, 6));
        s.saw(4.0, HERE, &[blast(2, 0.0)]);
        s.hear(5.0, &packet(6, s.me ^ 1, 9, 0..0));
        assert_eq!(s.waiting.len(), 1);
        s.hear(5.0, &packet(6, s.me, 1, 0..0));
        assert!(s.waiting.is_empty());
        let before = s.me;
        s.stop();
        assert!(s.me != before && s.to_show.is_empty() && s.peer == 0);
    }

    #[test]
    fn floods_and_old_news_are_dropped() {
        let mut s = Signals::default();
        for n in 0..1000u32 {
            s.hear(f64::from(n), &packet(n + 7, 0, 0, 1..17));
            while s.due(f64::from(n), HERE).is_some() {}
        }
        assert!(s.copies.len() <= 2 * A_SECOND as usize, "{}", s.copies.len());
        let mut s = Signals::default();
        let old = BlastPacket { from: 1, to: 0, got: 0, blasts: vec![(1, 2500, blast(1, 0.0)), (2, 1500, blast(1, 0.0))] };
        s.hear(0.0, &old.encode());
        assert_eq!(s.to_show.len(), 1);
        assert_eq!(s.due(600.0, HERE), None);
        s.hear(0.0, &packet(1, 0, 0, 60..61));
        assert_eq!(s.to_show.len(), 1);
        assert_eq!(s.due(0.0, HERE), None);
        for i in 0..100u8 {
            s.saw(f64::from(i), HERE, &[blast(i % 80, f32::from(i) * 2.0)]);
        }
        assert!(s.waiting.len() <= A_SECOND as usize);
        assert!(s.blast_packet(1000.0).unwrap().encode().len() < 400);
        assert!(s.blast_packet(9000.0).is_none());
    }

    #[test]
    fn malformed_packets_are_refused() {
        let good = packet(1, 2, 3, 1..3);
        let p = BlastPacket::decode(&good).unwrap();
        assert_eq!((p.from, p.to, p.got, p.blasts.len(), p.encode() == good), (1, 2, 3, 2, true));
        let chosen = Chosen { lights: Lights::High, left: true, right: false };
        let lamps = Lamps { engine: Some(false), siren: true, wail: true, horn: true, chosen };
        let car = CarPacket { from: 9, number: 4, presses: 200, lamps: Some(lamps) };
        assert_eq!(CarPacket::decode(&car.encode()), Some(car));
        let none = CarPacket { lamps: None, ..car };
        assert_eq!(CarPacket::decode(&none.encode()), Some(none));
        let mut s = Signals::default();
        for whole in [&good, &car.encode()] {
            for cut in 1..whole.len() {
                let b = &whole[..cut];
                assert!(CarPacket::decode(b).is_none() && BlastPacket::decode(b).is_none_or(|_| cut % 19 == 14), "{cut}");
                assert!(s.hear(0.0, b));
            }
        }
        for bad in [Blast { kind: TYPES, pos: HERE }, Blast { kind: 1, pos: [f32::NAN; 3] }, Blast { kind: 1, pos: [0.0, f32::INFINITY, 0.0] },
            Blast { kind: 1, pos: [0.0, 0.0, 1e9] }] {
            assert!(BlastPacket::decode(&BlastPacket { from: 1, to: 0, got: 0, blasts: vec![(1, 0, bad)] }.encode()).is_none());
        }
        let same = BlastPacket { from: 1, to: 0, got: 0, blasts: vec![(4, 0, blast(1, 0.0)); 2] };
        assert!(BlastPacket::decode(&same.encode()).is_none());
        assert!(BlastPacket::decode(&packet(1, 0, 0, 1..40)).is_none());
        let mut b = car.encode();
        b[11] = 4;
        assert!(CarPacket::decode(&b).is_none());
        let mut luck = Luck(1);
        for _ in 0..20_000 {
            let mut b = vec![TAG, 1 + luck.below(2) as u8];
            b.extend((0..luck.below(60)).map(|_| luck.below(256) as u8));
            s.hear(0.0, &b);
        }
        assert!(!s.hear(0.0, &[1, 2, 3]) && !s.hear(0.0, &[]));
    }

    #[test]
    fn explosions_are_found_where_they_are() {
        let spots = [[150.3, -330.0, 12.2], [101.0, -200.0, 10.0], [104.5, -200.0, 10.0], HERE, [-149.9, 49.9, 250.0]];
        let mut asked = 0;
        let found = find(HERE, |lo, hi| {
            asked += 1;
            spots.iter().any(|p| (0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i])))
        });
        let found = found.unwrap();
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(spots.iter().all(|s| found.iter().any(|p| distance(*p, *s) < 1.3)));
        assert!(asked < 1000, "{asked}");
        assert_eq!(find(HERE, |_, _| false), Some(vec![]));
        assert_eq!(find(HERE, |_, _| true), None);
        let wide = find(HERE, |lo, hi| distance(std::array::from_fn(|i| spots[0][i].clamp(lo[i], hi[i])), spots[0]) < 6.0);
        assert!(wide.is_none_or(|w| w.len() <= MOST));
    }

    #[test]
    fn lights_are_what_the_car_shows_without_the_short_gaps_at_night() {
        let c = |lights, left, right| Chosen { lights, left, right };
        assert_eq!(lamps_of(true, false, false, false, false), c(Lights::Low, false, false));
        assert_eq!(lamps_of(true, true, true, false, false), c(Lights::High, true, false));
        assert_eq!(lamps_of(false, false, false, false, true), c(Lights::Off, true, true));
        let (a, b) = (Entity { lo: 1, hi: 1 }, Entity { lo: 2, hi: 1 });
        let mut s = Steady::default();
        assert_eq!(s.see(0.0, a, Lights::Low, true), Lights::Low);
        assert_eq!(s.see(100.0, a, Lights::Off, true), Lights::Low, "a gap");
        assert_eq!(s.see(300.0, a, Lights::Low, true), Lights::Low);
        assert_eq!(s.see(900.0, a, Lights::Off, true), Lights::Low, "another gap, counted anew");
        assert_eq!(s.see(1600.0, a, Lights::Off, true), Lights::Off, "day has come");
        s.see(1700.0, a, Lights::High, false);
        assert_eq!(s.see(1716.0, a, Lights::Off, false), Lights::Off, "switched off: at once");
        s.see(1800.0, a, Lights::Low, true);
        assert_eq!(s.see(1816.0, b, Lights::Off, true), Lights::Off, "another car");
        assert_eq!(orders(Lamps::default(), Lamps { chosen: c(Lights::Low, true, true), ..Lamps::default() }),
            [Order::Lights(Lights::Low), Order::Indicators { left: true, right: true }]);
    }

    #[test]
    fn sirens_of_the_traffic_go_on_and_off() {
        let e = |n| Entity { lo: n, hi: 1 };
        let p = SirenPacket { from: 3, number: 4, police: true, on: vec![5, 9] };
        let b = p.encode();
        assert_eq!(SirenPacket::decode(&b), Some(p.clone()));
        assert!(SirenPacket::decode(&b[..b.len() - 1]).is_none() && SirenPacket::decode(&b[..10]).is_none());
        assert!(SirenPacket::decode(&SirenPacket { on: vec![1; 33], ..p.clone() }.encode()).is_none());
        let mut s = Sirens::default();
        assert!(!s.tells(0.0, vec![]));
        assert_eq!((1..12).filter(|i| s.tells(f64::from(*i) * 300.0, vec![9, 5])).count(), 5);
        assert_eq!((12..40).filter(|i| s.tells(f64::from(*i) * 300.0, vec![])).count(), 3);
        let mut s = Signals::default();
        assert!(s.hear(0.0, &b));
        let s = &mut s.sirens[1];
        assert_eq!(s.switch(10.0, &[(5, e(5)), (6, e(6))]), [(e(5), true)]);
        assert!(s.switch(20.0, &[(5, e(5)), (6, e(6))]).is_empty());
        assert_eq!(s.switch(6000.0, &[(5, e(5))]), [(e(5), false)]);
    }

    #[test]
    fn the_newest_state_of_the_car_wins() {
        let mut s = Signals::default();
        let on = |siren| Some(Lamps { siren, ..Lamps::default() });
        let p = |from, number, siren| CarPacket { from, number, lamps: on(siren), presses: 0 }.encode();
        let siren = |s: &Signals| s.theirs.unwrap().0.lamps.unwrap().siren;
        s.hear(0.0, &p(1, 5, true));
        s.hear(0.0, &p(1, 4, false));
        assert!(siren(&s));
        s.hear(0.0, &p(2, 1, false));
        s.hear(0.0, &p(1, 6, true));
        assert!(!siren(&s));

        let mut sent = |from: u32, to: u32, l| (from..to).filter(|t| s.outgoing(f64::from(*t) * 16.0, l).is_some()).count();
        assert_eq!(sent(0, 10, None), 0);
        assert_eq!(sent(10, 11, on(true)), 1);
        assert_eq!(sent(11, 73, on(true)), 3);
        assert_eq!(sent(73, 700, on(true)), 10);
        assert_eq!(sent(700, 5000, None), 4);
    }

    #[test]
    fn a_short_tap_of_the_horn_is_heard_once_and_a_long_one_goes_on() {
        let mut s = Signals::default();
        let l = |horn| Some(Lamps { horn, ..Lamps::default() });
        for horn in [false, true, false, false] {
            s.drive(l(horn));
        }
        assert_eq!((s.presses, s.mine), (1, l(false)));
        let mut h = Horn::default();
        assert!(!h.sounds(0.0, 4, false));
        assert!(h.sounds(16.0, 5, false));
        assert!(!h.sounds(500.0, 5, false));
        let long = (0..120).filter(|i| h.sounds(1000.0 + f64::from(*i) * 16.0, 6, true)).count();
        assert_eq!(long, 6);
    }

    #[test]
    fn a_car_is_only_told_what_changed() {
        assert!(orders(Lamps::default(), Lamps::default()).is_empty());
        let chosen = Chosen { lights: Lights::High, left: true, right: false };
        let a = Lamps { engine: Some(true), siren: true, wail: false, horn: true, chosen };
        let all = [Order::Engine(true), Order::Siren { on: true, wail: false }, Order::Lights(Lights::High), Order::Indicators { left: true, right: false }];
        assert_eq!(orders(Lamps::default(), a), all);
        assert!(orders(a, a).is_empty());
        assert!(orders(a, Lamps { engine: None, horn: false, ..a }).is_empty());
        assert_eq!(orders(a, Lamps { engine: Some(false), ..a }), [Order::Engine(false)]);
    }
}
