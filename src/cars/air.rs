//! What flies: helicopters, planes and blimps that another player has.
//!
//! A car's copy is pushed along flat and left to its wheels and its weight for the rest. In the air there is nothing
//! under it: hovering, it counted as a car that stands and was left alone, fell, was caught and fell again; and in
//! flight it was put along its way with the calls that are kept away from anything that touches something. Here it
//! follows its owner on all three axes, its own weight is held up, and it is turned by the shortest way round.
//!
//! The way it is flown, the numbers, the blades and the anchor are from FasterMP (flight.rs and puppets.rs,
//! GPL-3.0-or-later), which measured them in this build of the game.
use std::collections::HashMap;
use std::sync::Mutex;

use super::{CONTACT, DRIVER, Entity, distance, game, in_use, may_put, nearby, places, theirs};
use crate::signals::ENGINE_RUNNING;
use crate::state::{self, State, Traffic};

// The table has no names for these (A76); FasterMP has. The last two look the vehicle up themselves and do nothing
// for one without blades (5A52A20).
const IS_HELI: &str = "_0x6241EB3F464A92E9"; // IS_THIS_MODEL_A_HELI
const IS_PLANE: &str = "_0x535078529427C5E3"; // IS_THIS_MODEL_A_PLANE
const FULL_SPEED: &str = "_0xEF04CB3267A60B06"; // SET_HELI_BLADES_FULL_SPEED
const BLADES: &str = "_0xA8495F4E84092CC4"; // SET_HELI_BLADES_SPEED, 0 to 1
const IN_AIR: &str = "IS_ENTITY_IN_AIR";
const BLIMP: u8 = 6;

const SNAP: f32 = 30.0;
const GAIN: f32 = 1.6;
const MOST: [f32; 2] = [8.0, 25.0];
const WEIGHT: f32 = 9.81;
const EASE: f32 = 0.15;
const MOST_SPIN: f32 = 4.0;
const SET_FROM: f32 = 1.0;
const REST_SPEED: f32 = 0.6;
const REST_OFF: f32 = 0.4;
const REST_TURN: f32 = 0.05;
const HOLD_MS: f64 = 5000.0;
const STUCK_MS: f64 = 3000.0;
const NO_USE_MS: f64 = 5000.0;
const LOOK_MS: f64 = 250.0;
const START_MS: f64 = 6000.0;
const STOP_MS: f64 = 10_000.0;
const BLADES_NEAR: f32 = 25.0;
const EMPTY_MS: f64 = 120_000.0;

pub fn model_flies(model: u64) -> bool {
    static KNOWN: Mutex<Vec<(u64, bool)>> = Mutex::new(Vec::new());
    if model == 0 || !game::exists(IS_HELI) || !game::exists(IS_PLANE) {
        return false;
    }
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = known.iter().find(|k| k.0 == model) {
        return k.1;
    }
    let is = [IS_HELI, IS_PLANE].into_iter().any(|n| game::yes(game::call(n, &[model])));
    if known.len() < 1000 && ![IS_HELI, IS_PLANE].into_iter().any(game::is_broken) {
        known.push((model, is));
    }
    is
}

pub fn flies(e: Entity) -> bool {
    static KNOWN: Mutex<Option<HashMap<Entity, bool>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let known = known.get_or_insert_default();
    if let Some(is) = known.get(&e) {
        return *is;
    }
    let (model, kind) = (game::model(e), theirs::kind(e).map(|k| k.0));
    let is = model_flies(model) || kind == Some(BLIMP);
    if model != 0 && (is || kind.is_some() || !theirs::readable()) {
        if known.len() >= 4000 {
            known.clear();
        }
        known.insert(e, is);
    }
    is
}

pub fn left_out(mut t: Traffic) -> Traffic {
    t.cars.retain(|c| !model_flies(c.model));
    t
}

pub fn apart(mut t: Traffic) -> (Traffic, Option<Traffic>) {
    let craft: Vec<_> = t.cars.extract_if(.., |c| model_flies(c.model)).collect();
    let time = t.time;
    (t, (!craft.is_empty()).then_some(Traffic { time, cars: craft }))
}

pub fn only(t: Traffic) -> Option<Traffic> {
    apart(t).1
}

pub fn flown_by_police(e: Entity) -> bool {
    if !flies(e) || game::dead(e) {
        return false;
    }
    let aboard = game::everyone_in(e);
    let is = aboard.iter().any(|p| game::police(*p));
    if !is && let Some(p) = aboard.first() {
        static SAID: Mutex<Vec<Entity>> = Mutex::new(Vec::new());
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if !said.contains(&e) {
            said.truncate(50);
            said.insert(0, e);
            crate::arms::told("aircraft near while wanted", &format!("{:016X} flown by {:016X} of group {:08X}", game::model(e), game::model(*p), game::group(*p)));
        }
    }
    is
}

fn in_air(e: Entity) -> Option<bool> {
    game::exists(IN_AIR).then(|| game::yes(game::call(IN_AIR, &[e.lo, e.hi])))
}

pub fn aloft(e: Entity) -> bool {
    flies(e) && (in_air(e) == Some(true) || game::speed(e) > 1.0)
}

type Quat = [f32; 4];

fn times(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn quat(r: [f32; 3]) -> Quat {
    let [(sx, cx), (sy, cy), (sz, cz)] = r.map(|v| (v / 2.0).sin_cos());
    times(times([0.0, 0.0, sz, cz], [sx, 0.0, 0.0, cx]), [0.0, sy, 0.0, cy])
}

#[cfg(test)]
pub fn turned(rot: [f32; 3], spin: [f32; 3], seconds: f32) -> [f32; 3] {
    let long = distance(spin, [0.0; 3]).max(1e-9);
    let (s, c) = (long * seconds / 2.0).sin_cos();
    let [x, y, z, w] = times([spin[0] / long * s, spin[1] / long * s, spin[2] / long * s, c], quat(rot));
    let pitch = (2.0 * (y * z + w * x)).clamp(-1.0, 1.0).asin();
    let roll = (-2.0 * (x * z - w * y)).atan2(1.0 - 2.0 * (x * x + y * y));
    [pitch, roll, (-2.0 * (x * y - w * z)).atan2(1.0 - 2.0 * (x * x + z * z))]
}

fn towards(from: [f32; 3], to: [f32; 3]) -> (f32, [f32; 3]) {
    let [x, y, z, w] = quat(from);
    let mut d = times(quat(to), [-x, -y, -z, w]);
    if d[3] < 0.0 {
        d = d.map(|v| -v);
    }
    let long = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let angle = 2.0 * long.atan2(d[3]);
    let rate = (angle / EASE).min(MOST_SPIN) / long.max(1e-6);
    (angle, [d[0] * rate, d[1] * rate, d[2] * rate])
}

fn speed_for(here: [f32; 3], pos: [f32; 3], vel: [f32; 3], most: f32, dt: f32) -> [f32; 3] {
    let gap: [f32; 3] = std::array::from_fn(|i| (pos[i] - here[i]) * GAIN);
    let share = (most / distance(gap, [0.0; 3]).max(0.001)).min(1.0);
    let lift = [0.0, 0.0, WEIGHT * dt.clamp(0.0, 0.1)];
    std::array::from_fn(|i| vel[i] + gap[i] * share + lift[i])
}

pub(super) fn held_up(here: [f32; 3], pos: [f32; 3], vel: [f32; 3], dt: f32) -> [f32; 3] {
    speed_for(here, pos, vel, MOST[0], dt)
}

struct Craft {
    e: Entity,
    since: f64,
    at: f64,
    hold: f64,
    behind: Option<(f64, f32)>,
    no_use: Option<f64>,
    look: f64,
    on: Option<f64>,
    off: Option<f64>,
    full: f64,
    turns: bool,
    through: Option<(Entity, f64)>,
    landed: Option<f64>,
}
static ALL: Mutex<Vec<Craft>> = Mutex::new(Vec::new());

impl Craft {
    fn new(e: Entity, now: f64) -> Craft {
        Craft { e, since: now, at: now, hold: 0.0, behind: None, no_use: None, look: 0.0, on: None, off: None, full: 0.0, turns: false, through: None, landed: None }
    }

    fn stuck(&mut self, now: f64, off: f32) -> bool {
        if off < 4.0 {
            self.behind = None;
            return false;
        }
        let (since, least) = self.behind.get_or_insert((now, off));
        if off < *least - 0.5 {
            (*since, *least) = (now, off);
        }
        now - *since > STUCK_MS
    }

    fn blades(&mut self, now: f64, up: bool) {
        let c = [self.e.lo, self.e.hi];
        let runs = if game::exists(ENGINE_RUNNING) { game::yes(game::call(ENGINE_RUNNING, &c)) } else { up };
        if !runs {
            self.on = None;
            if now - *self.off.get_or_insert(now) > STOP_MS && self.turns && !up {
                self.turns = false;
                if game::exists(BLADES) {
                    game::call(BLADES, &[c[0], c[1], game::f(0.0)]);
                }
            }
            return;
        }
        (self.off, self.turns) = (None, true);
        if up {
            self.on = Some(now - START_MS);
        }
        let share = ((now - *self.on.get_or_insert(now)) / START_MS) as f32;
        if share < 1.0 {
            if game::exists(BLADES) {
                game::call(BLADES, &[c[0], c[1], game::f(share)]);
            }
        } else if now >= self.full && game::exists(FULL_SPEED) {
            self.full = now + 1000.0;
            game::call(FULL_SPEED, &c);
        }
    }

    fn spare(&mut self, now: f64, here: [f32; 3]) {
        let me = game::player().filter(|me| game::alive(*me) && self.turns && !game::in_vehicle(*me) && distance(game::position(*me), here) < BLADES_NEAR);
        match me {
            Some(me) if self.through.is_none_or(|t| t.0 != me || now - t.1 >= 500.0) => {
                self.through = Some((me, now));
                game::pass_through(self.e, me);
            }
            Some(_) => {}
            None => self.solid(),
        }
    }

    fn solid(&mut self) {
        if let Some((me, _)) = self.through.take().filter(|t| game::alive(t.0) && game::alive(self.e)) {
            // With a 1 it holds only until the two no longer touch (FasterMP, race.rs).
            game::call("SET_ENTITY_NO_COLLISION_ENTITY", &[self.e.lo, self.e.hi, me.lo, me.hi, 1]);
        }
    }

    fn empty(&mut self, now: f64) -> bool {
        if !game::alive(self.e) {
            return false;
        }
        if now < self.look || !game::still(self.e) {
            return true;
        }
        self.look = now + LOOK_MS;
        if in_use(self.e) || game::in_seat(self.e, DRIVER).is_some() || now - self.at > EMPTY_MS {
            self.solid();
            return false;
        }
        self.spare(now, game::position(self.e));
        if aloft(self.e) {
            self.landed = None;
            return true;
        }
        let stands = now - *self.landed.get_or_insert(now);
        if stands > 3000.0 && self.off.is_none() {
            game::call("SET_VEHICLE_ENGINE_ON", &[self.e.lo, self.e.hi, 0, 0, 0]);
            (self.off, self.landed) = (Some(now), None);
        }
        if self.off.is_some() {
            self.blades(now, false);
        }
        if self.off.is_some() && !self.turns {
            self.solid();
            return false;
        }
        true
    }
}

pub(super) fn fly(e: Entity, pos: [f32; 3], rot: [f32; 3], vel: [f32; 3], player: [f32; 3]) -> bool {
    if !game::still(e) {
        return false;
    }
    let now = game::clock_ms();
    let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let i = all.iter().position(|c| c.e == e).unwrap_or_else(|| {
        all.push(Craft::new(e, now));
        all.len() - 1
    });
    let c = &mut all[i];
    let dt = ((now - std::mem::replace(&mut c.at, now)) / 1000.0) as f32;
    let here = places::position(e);
    let (off, slow) = (distance(here, pos), distance(vel, [0.0; 3]) < REST_SPEED);
    let up = now < c.hold || in_air(e).unwrap_or(true);
    c.landed = None;
    if now >= c.look {
        c.look = now + LOOK_MS;
        c.blades(now, up);
        c.spare(now, here);
        let bad = !(off <= SNAP) || game::dead(e) && !slow;
        c.no_use = if bad { c.no_use.or(Some(now)) } else { None };
    }
    if !up && crate::damage::loose(e) {
        return false;
    }
    let turned = game::rotation(e);
    let (angle, spin) = towards(turned, rot);
    if slow && !up && off < REST_OFF && angle < REST_TURN {
        c.behind = None;
        return true;
    }
    if slow && !(off < REST_OFF) {
        c.hold = now + HOLD_MS;
    }
    game::weigh_anchor(e);
    let asleep = game::asleep(e);
    if asleep && now - c.since > 1000.0 {
        game::wake(e);
    }
    let near = nearby(player, here, pos);
    let lost = !(off <= SNAP) || c.stuck(now, off) || asleep && off > 2.5;
    let far_round = !(angle <= SET_FROM);
    if !near && (lost || far_round) && may_put(e, here, if lost { pos } else { here }, CONTACT) {
        if lost {
            c.behind = None;
            game::place(e, pos);
        }
        if far_round {
            game::rotate(e, rot);
        }
        game::push(e, speed_for(pos, pos, vel, 0.0, dt));
        return false;
    }
    game::spin(e, spin);
    game::push(e, speed_for(here, pos, vel, MOST[usize::from(!near)], dt));
    false
}

pub(super) fn no_use(e: Entity) -> bool {
    static LAST: Mutex<Option<f64>> = Mutex::new(None);
    let now = game::clock_ms();
    let all = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if in_use(e) || !all.iter().any(|c| c.e == e && c.no_use.is_some_and(|t| now - t > NO_USE_MS)) {
        return false;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let may = last.is_none_or(|t| !(0.0..15_000.0).contains(&(now - t)));
    if may {
        *last = Some(now);
        crate::arms::told("aircraft", &format!("{:016X} can't keep up here, making it again", game::model(e)));
    }
    may
}

pub(super) fn after() {
    let now = game::clock_ms();
    ALL.lock().unwrap_or_else(|e| e.into_inner()).retain_mut(|c| now - c.at < 1000.0 || c.empty(now));
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fall {
    last: Option<f64>,
}

impl Fall {
    const FALLS: f32 = -8.0;
    const SINKS: f32 = -1.0;
    const DOWN_MS: f64 = 700.0;

    pub fn step(&mut self, now: f64, f: &State) -> bool {
        if f.flags & (state::IN_VEHICLE | state::DEAD) != 0 {
            self.last = None;
        } else if f.vel[2] < if self.last.is_some() { Self::SINKS } else { Self::FALLS } {
            self.last = Some(now);
        } else if self.last.is_some_and(|t| now - t > Self::DOWN_MS) {
            self.last = None;
        }
        self.last.is_some()
    }

    pub fn on(&self) -> bool {
        self.last.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after_turning(mut at: [f32; 3], to: [f32; 3], seconds: f32) -> f32 {
        for _ in 0..(seconds * 60.0) as u32 {
            at = turned(at, towards(at, to).1, 1.0 / 60.0);
        }
        towards(at, to).0
    }

    #[test]
    fn it_turns_the_short_way_round_from_any_angle_to_any_other() {
        let all = [[0.0; 3], [0.3, 0.0, 3.1], [0.2, 0.1, -3.1], [-1.3, 0.0, 1.0], [0.1, 3.0, 0.0], [0.0, -1.5, 2.0], [1.4, 2.0, -2.0]];
        for from in all {
            for to in all {
                let left = after_turning(from, to, 2.0);
                assert!(left < 0.05, "{from:?} to {to:?}: {left} off");
            }
        }
        assert!(towards([0.0, 0.0, 3.1], [0.0, 0.0, -3.1]).0 < 0.1);
        assert!(!(towards([f32::NAN; 3], [0.0; 3]).0 <= SET_FROM));
    }

    #[test]
    fn hovering_it_is_given_just_what_its_weight_takes() {
        let at = [10.0, 20.0, 30.0];
        assert_eq!(speed_for(at, at, [0.0; 3], 25.0, 0.02), [0.0, 0.0, WEIGHT * 0.02]);
        assert!(speed_for(at, at, [0.0; 3], 25.0, 1.0)[2] < 1.0);
        let v = speed_for([0.0; 3], [500.0, 0.0, 0.0], [0.0, 60.0, 0.0], 25.0, 0.0);
        assert!((v[0] - 25.0).abs() < 0.01 && v[1] == 60.0);
    }

    #[test]
    fn a_jump_off_a_wall_is_no_fall_and_a_parachute_belongs_to_one() {
        let run = |all: &[(f64, f32)], flags| {
            let (mut f, mut now, mut on) = (Fall::default(), 0.0, vec![]);
            for (ms, z) in all {
                let until = now + ms;
                while now < until {
                    f.step(now, &State { vel: [0.0, 0.0, *z], flags, ..State::default() });
                    now += 16.0;
                }
                on.push(f.on());
            }
            on
        };
        assert_eq!(run(&[(300.0, -3.0), (300.0, -7.0), (100.0, 0.0)], 0), [false; 3]);
        assert_eq!(run(&[(2000.0, -20.0), (60_000.0, -3.0), (400.0, 0.0), (3000.0, -3.0), (100.0, 0.0), (900.0, 0.0)], 0), [true, true, true, true, true, false]);
        assert_eq!(run(&[(2000.0, -20.0)], state::IN_VEHICLE), [false]);
    }
}
