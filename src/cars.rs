use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::game::{self, Created, Creating, DRIVER, Entity};
use crate::motion::{Push, chase, distance, faces_otherwise, spin};
use crate::state::{Car, MOST_CARS, Ride, Traffic};

pub const TOGETHER: f32 = 250.0;
const PART: f32 = 290.0;
pub const SHARE_FAR: f32 = 600.0;
const MAKE_FAR: f32 = 450.0;
const SIDE_GIVE: f32 = 15.0;

pub fn together(was: bool, far: f32) -> bool {
    far < if was { PART } else { TOGETHER }
}

fn on_my_side(to_me: f32, to_friend: f32, shown: bool) -> bool {
    to_me < to_friend + if shown { SIDE_GIVE } else { 0.0 }
}
const AROUND: f32 = 160.0;
const FORGET_MS: f64 = 2500.0;
pub const SAFE_CARS: u32 = 80;
static MADE: AtomicU32 = AtomicU32::new(0);

pub fn made() -> u32 {
    MADE.load(Relaxed)
}

static LATE: std::sync::Mutex<Vec<(Creating, std::time::Instant, bool)>> = std::sync::Mutex::new(Vec::new());
const MAKING_MS: f64 = 1500.0;
const LATE_S: u64 = 30;
const MOST_LATE: usize = 40;

fn room(unfinished: Option<u32>, late: usize) -> bool {
    unfinished.map_or(late, |n| n as usize) < MOST_LATE
}

pub static AT_A_TIME: AtomicU32 = AtomicU32::new(4);
pub static DRIVERS: AtomicU32 = AtomicU32::new(1);
pub static PAUSE_MS: AtomicU32 = AtomicU32::new(30);

const PACE_CARS: usize = 12;

#[derive(Default)]
pub struct Pace {
    begun: std::collections::VecDeque<f64>,
    held: u32,
}

impl Pace {
    const WINDOW_MS: f64 = 5000.0;

    pub fn may(&mut self, now: f64) -> bool {
        while self.begun.front().is_some_and(|t| now - t >= Self::WINDOW_MS) {
            self.begun.pop_front();
        }
        self.begun.len() < PACE_CARS
    }

    pub fn begin(&mut self, now: f64) {
        self.begun.push_back(now);
    }
}
pub static UP: AtomicU32 = AtomicU32::new(0);
pub static STEER: AtomicU32 = AtomicU32::new(1);
pub static HIDE: AtomicU32 = AtomicU32::new(1);
pub static APART: AtomicU32 = AtomicU32::new(1);
#[cfg(feature = "dev")]
pub static KEEP: AtomicU32 = AtomicU32::new(0);
pub static CLEAR: AtomicU32 = AtomicU32::new(1);
pub static WHOLE: AtomicU32 = AtomicU32::new(1000);
static WENT: AtomicU32 = AtomicU32::new(0);
pub static LET_GO: AtomicU32 = AtomicU32::new(0);
pub static ADOPTED: AtomicU32 = AtomicU32::new(0);
const LET_GO_MS: f64 = 600.0;
static TAKEN: AtomicU32 = AtomicU32::new(0);
static REFUSED: AtomicU32 = AtomicU32::new(0);

pub fn too_late(who: Creating, model: u64) {
    crate::arms::told("character never came", &format!("{model:016X}, asked for {:.0} s ago", TOO_LONG_MS / 1000.0));
    late().push((who, std::time::Instant::now(), false));
}
pub fn no_longer_wanted(who: Creating) {
    late().push((who, std::time::Instant::now(), false));
}
pub const TOO_LONG_MS: f64 = 10_000.0;

#[derive(Default)]
pub struct Wait {
    ms: f64,
    at: f64,
}
impl Wait {
    pub fn over(&mut self, now: f64) -> bool {
        self.ms += (now - std::mem::replace(&mut self.at, now)).clamp(0.0, 100.0);
        self.ms > TOO_LONG_MS
    }
}

fn late() -> std::sync::MutexGuard<'static, Vec<(Creating, std::time::Instant, bool)>> {
    LATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
pub struct Bin(Vec<Trash>);

struct Trash {
    entity: Entity,
    vehicle: bool,
    since: Option<f64>,
    next: f64,
}

const REST_MS: f64 = 200.0;
const GIVE_UP_MS: f64 = 120_000.0;

static IN_USE: std::sync::Mutex<Option<(Entity, std::time::Instant)>> = std::sync::Mutex::new(None);
const OUT_MS: u128 = 4000;

fn watch(me: Entity) {
    if let Some((car, _)) = game::ride(me).or_else(|| game::entering(me)) {
        *IN_USE.lock().unwrap_or_else(|e| e.into_inner()) = Some((car, std::time::Instant::now()));
    }
}

fn uses(last: Option<(Entity, std::time::Instant)>, e: Entity) -> bool {
    last.is_some_and(|(car, at)| car == e && at.elapsed().as_millis() < OUT_MS)
}

pub fn in_use(e: Entity) -> bool {
    uses(*IN_USE.lock().unwrap_or_else(|e| e.into_inner()), e)
}

impl Bin {
    pub fn people(&self) -> Vec<Entity> {
        self.0.iter().filter(|t| !t.vehicle).map(|t| t.entity).collect()
    }

    pub fn add(&mut self, e: Entity, vehicle: bool) {
        if !self.0.iter().any(|t| t.entity == e) {
            self.0.push(Trash { entity: e, vehicle, since: None, next: 0.0 });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn pick(&mut self, now: f64) -> Option<usize> {
        for t in self.0.iter_mut().filter(|t| t.since.is_none()) {
            (t.since, t.next) = (Some(now), now + REST_MS);
        }
        (0..self.0.len()).filter(|i| now >= self.0[*i].next).min_by_key(|i| self.0[*i].vehicle)
    }

    pub fn empty(&mut self, now: f64) {
        late().retain(|(c, since, vehicle)| since.elapsed().as_secs() < LATE_S && match c.poll() {
            Created::Waiting => true,
            Created::Failed => false,
            Created::Done(e) => {
                game::note(if *vehicle { "a car came after all, and goes away" } else { "a character came after all, and goes away" });
                self.add(e, *vehicle);
                false
            }
        });
        if self.0.is_empty() {
            return;
        }
        let mut most = if game::owns_things() { 3 } else { 1 };
        while most > 0 && let Some(i) = self.pick(now) {
            let t = &mut self.0[i];
            let (e, waited) = (t.entity, now - t.since.unwrap_or(now));
            t.next = now + 1.0;
            if !game::alive(e) {
                self.0.remove(i);
                continue;
            }
            if !game::belongs_here(e) {
                if waited > GIVE_UP_MS {
                    game::note("something made here can't be taken away: its script never ran again");
                    self.0.remove(i);
                }
                continue;
            }
            if !game::still(e) {
                continue;
            }
            let seated = || (DRIVER..8).filter_map(|s| game::in_seat(e, s)).collect::<Vec<_>>();
            if t.vehicle && (in_use(e) || Some(seated()).is_some_and(|s| !s.is_empty())) {
                if waited > GIVE_UP_MS {
                    game::note("a car made here stays: someone still sits in it");
                    self.0.remove(i);
                    continue;
                }
                t.next = now + 100.0;
                continue;
            }
            t.next = now + 100.0;
            #[cfg(feature = "dev")]
            if KEEP.load(Relaxed) & if t.vehicle { 2 } else { 1 } != 0 {
                if t.vehicle { game::put_away(e, true) } else { game::visible(e, false) }
                t.next = f64::MAX;
                continue;
            }
            let gone = game::delete(e, t.vehicle);
            #[cfg(feature = "dev")]
            game::note(&format!("deleted {gone} car {} in here: {}", t.vehicle, crate::dev::count_line()));
            if gone {
                self.0.remove(i);
            }
            most -= 1;
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

#[allow(unused_variables)]
fn tried(how: &str, model: u64, pos: [f32; 3], ms: f64) {
    #[cfg(feature = "dev")]
    if let Some(me) = game::player() {
        let all = game::vehicles();
        let near = all.iter().map(|e| (distance(game::position(*e), pos), game::model(*e) == model)).fold((999.0, false), |a, b| if b.0 < a.0 { b } else { a });
        game::note(&format!("try {how} {model:016X} {:.0} m away, {ms:.0} ms, vehicles {} nearest {:.1} same {}", distance(game::position(me), pos), all.len(), near.0, near.1));
    }
}

#[derive(Default)]
pub struct Wheels {
    steering: crate::motion::Steering,
    pub entity: Option<Entity>,
    pub model: u64,
    pub tries: u32,
    making: Option<Creating>,
    began: f64,
    at: [f32; 3],
    before: Vec<Entity>,
    made_at: f64,
    loading: Option<f64>,
    stuck: u32,
    refused: u32,
    retry_at: f64,
    fresh: Option<f64>,
}

impl Wheels {
    fn settled(&mut self, now: f64, e: Entity, pos: [f32; 3], rot: [f32; 3]) -> bool {
        match self.fresh {
            Some(at) if now < at => return false,
            Some(_) => {
                if !ready(e) { return false }
                self.fresh = None;
                if game::player().is_some_and(|p| !nearby(game::position(p), game::position(e), pos)) {
                    game::place(e, pos);
                    orient(e, rot, true);
                }
            }
            None => {}
        }
        true
    }

    pub fn busy(&self) -> bool {
        self.making.is_some()
    }

    fn newborn(&self) -> Option<Entity> {
        let new = game::vehicles().into_iter().filter(|e| !self.before.contains(e) && game::model(*e) == self.model);
        new.map(|e| (e, distance(game::position(e), self.at))).filter(|n| n.1 < 6.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| n.0)
    }

    pub fn make(&mut self, now: f64, model: u64, pos: [f32; 3], heading: f32) {
        if self.entity.is_some() {
            return;
        }
        if let Some(c) = self.making.take() {
            let how = match c.poll() {
                Created::Failed => self.newborn().map_or(Created::Failed, |e| {
                    tried("found", model, pos, now - self.began);
                    Created::Done(e)
                }),
                Created::Waiting if now - self.began > MAKING_MS => self.newborn().map_or(Created::Waiting, |e| {
                    tried("found late", model, pos, now - self.began);
                    Created::Done(e)
                }),
                how => how,
            };
            match how {
                Created::Waiting if now - self.began > MAKING_MS => {
                    tried("stuck", model, pos, now - self.began);
                    self.stuck += 1;
                    game::note(&format!("car {model:016X} stuck, time {}; {} unfinished", self.stuck, late().len() + 1));
                    late().push((c, std::time::Instant::now(), true));
                    self.retry_at = now + 500.0 * f64::from(self.stuck.min(10));
                }
                Created::Waiting => self.making = Some(c),
                Created::Failed => {
                    tried("refused", model, pos, now - self.began);
                    self.refused += 1;
                    REFUSED.fetch_add(1, Relaxed);
                    game::note(&format!("car {model:016X} refused, time {}, after {:.0} ms", self.refused, now - self.began));
                    self.retry_at = now + 3000.0 * f64::from(self.refused.min(10));
                }
                Created::Done(e) => {
                    tried("made", model, pos, now - self.began);
                    if now - self.began > 1500.0 {
                        game::note(&format!("car {model:016X} took {:.0} ms", now - self.began));
                    }
                    #[cfg(feature = "dev")]
                    crate::dev::EVER.lock().unwrap_or_else(|e| e.into_inner()).push(e);
                    game::engine_on(e);
                    if game::player().is_none_or(|p| distance(pos, game::position(p)) < WHOLE.load(Relaxed) as f32) {
                        game::whole(e);
                    }
                    (self.entity, self.fresh, self.made_at) = (Some(e), Some(now + REST_MS), now);
                }
            }
        } else if now >= self.retry_at && crate::world::script_cars().is_none_or(|n| n < 100) && crate::world::drawables_left().is_none_or(|n| n > 40) && room(crate::world::unfinished().map(|l| l[2].0), late().len()) {
            if !game::vehicle_model(model) {
                game::note(&format!("car {model:016X} isn't in this game: not made"));
                self.retry_at = f64::INFINITY;
                return;
            }
            let since = *self.loading.get_or_insert(now);
            if !game::model_ready(model) && now - since < 8000.0 {
                self.retry_at = now + 100.0;
                return;
            }
            self.loading = None;
            self.began = now;
            (self.at, self.before) = (pos, game::vehicles());
            self.tries += 1;
            self.retry_at = now + if self.tries < 100 { 100.0 } else { 2000.0 };
            (self.model, self.making) = (model, game::create_vehicle(model, [pos[0], pos[1], pos[2] + UP.load(Relaxed) as f32], heading));
            MADE.fetch_add(self.making.is_some().into(), Relaxed);
        }
    }
}

pub static EXACT: AtomicU32 = AtomicU32::new(0);
pub static SMOOTHED: AtomicU32 = AtomicU32::new(0);
pub static PLACED: AtomicU32 = AtomicU32::new(0);
pub static WAITED: AtomicU32 = AtomicU32::new(0);
pub static NEAR: AtomicU32 = AtomicU32::new(0);
const PLACE_NEAR: f32 = 12.0;
struct Wanted {
    e: Entity,
    pos: [f32; 3],
    rot: [f32; 3],
    vel: [f32; 3],
    at: std::time::Instant,
}
static WANTED: std::sync::LazyLock<std::sync::Mutex<HashMap<(u64, u64), Wanted>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

fn nearby(player: [f32; 3], from: [f32; 3], to: [f32; 3]) -> bool {
    let delta: [f32; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let square = delta.iter().map(|x| x * x).sum::<f32>();
    let along = (0..3).map(|i| (player[i] - from[i]) * delta[i]).sum::<f32>();
    let t = (along / square.max(0.0001)).clamp(0.0, 1.0);
    distance(player, std::array::from_fn(|i| from[i] + delta[i] * t)) < PLACE_NEAR
}

fn ready(e: Entity) -> bool {
    game::still(e) && !(DRIVER..8).filter_map(|s| game::in_seat(e, s)).any(|p| !game::still(p))
}

/// Only use the rate-limited hard turn for a large error far from the player.
/// In particular the exact path must never call SET_ENTITY_ROTATION every tick.
fn orient(e: Entity, rot: [f32; 3], hard: bool) {
    steer_rotation(e, rot, hard, None);
}

fn steer_rotation(e: Entity, rot: [f32; 3], hard: bool, yaw: Option<f32>) {
    let from = game::rotation(e);
    let error: [f32; 3] = std::array::from_fn(|i| crate::motion::wrap(rot[i] - from[i]));
    if yaw.is_none() && error.iter().all(|v| v.abs() < 0.035) { return }
    let angular = spin(from, rot);
    if hard && angular.is_none() && ready(e) {
        game::rotate(e, rot);
        return;
    }
    let mut limited = angular.unwrap_or_else(|| error.map(|v| (v * 4.0).clamp(-3.0, 3.0)));
    if let Some(rate) = yaw {
        limited[2] = crate::motion::Steering::yaw_command(rate, error[2], !hard);
    }
    if !game::spin(e, limited) && hard && error.iter().any(|v| v.abs() >= 0.035) && ready(e) {
        game::rotate(e, rot);
    }
}

const CONTACT: f32 = 6.0;
pub static CONTACT_PUSHED: AtomicU32 = AtomicU32::new(0);

pub fn place_wanted() {
    let mut wanted = WANTED.lock().unwrap_or_else(|e| e.into_inner());
    if wanted.is_empty() { return }
    let Some(me) = game::player() else { wanted.clear(); return };
    let here = game::position(me);
    let all: Vec<(Entity, [f32; 3])> = game::vehicles().into_iter().map(|e| (e, game::position(e))).collect();
    let crowded = |e: Entity, a: [f32; 3], b: [f32; 3]| all.iter().any(|(o, p)| *o != e && (distance(*p, a) < CONTACT || distance(*p, b) < CONTACT));
    for (_, w) in wanted.drain() {
        let t = w.at.elapsed().as_secs_f32();
        if t > 0.1 || !game::alive(w.e) || crate::damage::loose(w.e) || game::in_seat(w.e, DRIVER) == Some(me) {
            continue;
        }
        let p = std::array::from_fn(|i| w.pos[i] + w.vel[i] * t);
        if nearby(here, game::position(w.e), p) || !ready(w.e) {
            WAITED.fetch_add(1, Relaxed);
            continue;
        }
        if crowded(w.e, game::position(w.e), p) || game::collided(w.e) {
            CONTACT_PUSHED.fetch_add(1, Relaxed);
            game::push(w.e, w.vel);
            continue;
        }
        // A small gap is closed by its speed, not by putting it there: the predicted place wobbles a few
        // centimetres with the timing of what comes in, and put there each frame the car shook back and
        // forth (0.2.45). FasterMP drives its cars by speed too. Put there only when well off.
        let now_at = game::position(w.e);
        let gap: [f32; 3] = std::array::from_fn(|i| p[i] - now_at[i]);
        let off = distance(now_at, p);
        let speed = w.vel[0].hypot(w.vel[1]);
        if off < 1.5 + 0.05 * speed {
            let fix: [f32; 3] = std::array::from_fn(|i| (gap[i] * 3.0).clamp(-4.0, 4.0));
            orient(w.e, w.rot, false);
            game::push(w.e, std::array::from_fn(|i| w.vel[i] + fix[i]));
            SMOOTHED.fetch_add(1, Relaxed);
            continue;
        }
        game::call("SET_ENTITY_COORDS_NO_OFFSET", &[w.e.lo, w.e.hi, game::xy(p), game::f(p[2]), 1, 0, 0, game::f(-1.0)]);
        orient(w.e, w.rot, true);
        game::push(w.e, w.vel);
        PLACED.fetch_add(1, Relaxed);
    }
}

pub fn drive(e: Entity, pos: [f32; 3], rot: [f32; 3], vel: [f32; 3]) {
    let Some(me) = game::player() else { return };
    if game::in_seat(e, DRIVER) != Some(me) {
        drive_from(e, pos, rot, vel, game::position(me), None);
    }
}

fn steer(rate: f32, ahead: f32) -> f32 {
    if ahead.abs() > 1.0 { ((rate * 2.7 / ahead).atan() / 0.6).clamp(-1.0, 1.0) } else { 0.0 }
}

fn wheels(e: Entity, rot: [f32; 3], vel: [f32; 3]) {
    static TURN: std::sync::Mutex<Vec<(Entity, f32, f32, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    if !crate::world::steerable(e) { return }
    let yaw = rot[2];
    let mut turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    turn.retain(|t| t.3.elapsed().as_secs() < 2);
    let bias = match turn.iter_mut().find(|t| t.0 == e) {
        Some(t) => {
            let dt = t.3.elapsed().as_secs_f32().max(0.002);
            let want = steer(crate::motion::wrap(yaw - t.1) / dt, vel[1] * yaw.cos() - vel[0] * yaw.sin());
            t.2 += (want - t.2) * (1.0 - (-dt * 10.0).exp());
            (t.1, t.3) = (yaw, std::time::Instant::now());
            t.2
        }
        None => {
            turn.push((e, yaw, 0.0, std::time::Instant::now()));
            0.0
        }
    };
    game::call("SET_VEHICLE_STEER_BIAS", &[e.lo, e.hi, game::f(bias)]);
    game::call("SET_VEHICLE_BURNOUT", &[e.lo, e.hi, 0]);
    game::call("SET_VEHICLE_HANDBRAKE", &[e.lo, e.hi, 0]);
}

pub fn shield(e: Entity) {
    static DONE: std::sync::Mutex<Vec<Entity>> = std::sync::Mutex::new(Vec::new());
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    done.retain(|d| game::alive(*d));
    if done.contains(&e) {
        return;
    }
    done.push(e);
    for (name, on) in [("SET_DISABLE_VEHICLE_PETROL_TANK_FIRES", 1), ("SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE", 1), ("SET_ALLOW_VEHICLE_EXPLODES_ON_CONTACT", 0),
        ("SET_VEHICLE_EXPLODES_ON_HIGH_EXPLOSION_DAMAGE", 0), ("SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED", 0), ("SET_VEHICLE_CAN_BREAK", 0), ("SET_ENTITY_CAN_BE_DAMAGED", 0)] {
        if game::exists(name) {
            game::call(name, &[e.lo, e.hi, on]);
        }
    }
    game::note(&format!("car {:016X}: the other player's, so it only takes the damage their game tells", game::model(e)));
}

fn drive_from(e: Entity, pos: [f32; 3], rot: [f32; 3], vel: [f32; 3], player: [f32; 3], steering: Option<(&mut crate::motion::Steering, f64)>) {
    if crate::damage::loose(e) { return }
    wheels(e, rot, vel);
    let here = game::position(e);
    let near = nearby(player, here, pos);
    NEAR.fetch_add(u32::from(near), Relaxed);
    if EXACT.load(Relaxed) != 0 && distance(vel, [0.0; 3]) > 0.5 && !near {
        if let Some((history, _)) = steering { *history = Default::default(); }
        game::wake(e);
        WANTED.lock().unwrap_or_else(|e| e.into_inner()).insert((e.lo, e.hi),
            Wanted { e, pos, rot, vel, at: std::time::Instant::now() });
        return;
    }
    let motion = chase(here, pos, vel);
    let steering = match motion {
        Push::Go(_) => steering,
        _ => {
            if let Some((history, _)) = steering { *history = Default::default(); }
            None
        }
    };
    if motion == Push::Rest {
        if !near && faces_otherwise(game::rotation(e), rot) && ready(e) {
            game::rotate(e, rot);
        }
        return;
    }
    let jump = motion == Push::Jump || (!near && distance(here, pos) > 2.5 && game::asleep(e) && !game::road_there(e));
    if jump && !near {
        if !ready(e) { return }
        game::place(e, pos);
        orient(e, rot, true);
        game::push(e, vel);
        return;
    }
    game::wake(e);
    let mut yaw = None;
    let speed = match motion {
        Push::Go(v) => steering.map_or(v, |(history, now)| {
            if vel[0].hypot(vel[1]) >= 0.5 {
                yaw = Some(history.yaw(rot[2], now));
            } else {
                *history = Default::default();
            }
            history.ease(now, vel, v)
        }),
        _ => std::array::from_fn(|i| vel[i] + ((pos[i] - here[i]) * 2.0).clamp(-6.0, 6.0)),
    };
    steer_rotation(e, rot, !near, yaw);
    game::push(e, speed);
}

#[derive(Default)]
pub struct FriendCar {
    wheels: Wheels,
    ours: bool,
    id: u16,
    left: Vec<Entity>,
}

impl FriendCar {
    pub fn entity(&self) -> Option<Entity> {
        self.wheels.entity
    }

    pub fn knows(&self, e: Entity) -> bool {
        self.entity() == Some(e) || self.left.contains(&e)
    }

    pub fn copy(&self) -> Option<Entity> {
        self.entity().filter(|_| self.ours)
    }

    pub fn held(&self) -> u16 {
        if self.entity().is_some() { self.id } else { 0 }
    }

    pub fn theirs(&self, riding: bool) -> impl Iterator<Item = Entity> + '_ {
        self.entity().filter(|_| self.ours || riding).into_iter().chain(self.left.iter().copied())
    }

    pub fn hand_back(&mut self, fleet: &mut Fleet) {
        if let Some(e) = self.entity().filter(|_| self.id != 0 && self.ours)
            && fleet.give(self.id, e)
        {
            (self.wheels, self.id) = (Wheels::default(), 0);
        }
    }

    pub fn adopt(&mut self, e: Entity, model: u64, ours: bool) {
        if self.entity() != Some(e) {
            self.leave();
            (self.wheels, self.ours) = (Wheels { entity: Some(e), model, ..Wheels::default() }, ours);
        }
    }

    pub fn part(&mut self) {
        self.leave();
    }

    pub fn tries(&self) -> u32 {
        self.wheels.tries
    }

    pub fn run(&mut self, now: f64, me: Entity, mine: Option<(Entity, i32)>, r: &Ride, real: Option<(Entity, bool)>) -> Option<(Entity, i32)> {
        if self.entity().is_some_and(|e| !game::alive(e)) {
            self.wheels = Wheels::default();
        }
        if let Some((e, ours)) = real.filter(|r| self.entity() != Some(r.0) && !self.wheels.busy()) {
            self.leave();
            (self.wheels, self.ours) = (Wheels { entity: Some(e), model: r.model, ..Wheels::default() }, ours);
        }
        if !self.wheels.busy() && self.wheels.model != r.model {
            self.leave();
            self.wheels.model = r.model;
        }
        if self.entity().is_none() {
            if distance(r.pos, game::position(me)) > TOGETHER {
                return None;
            }
            if !self.wheels.busy()
                && let Some(e) = twin(standing(r.pos), r.model, r.pos)
            {
                (self.wheels, self.ours) = (Wheels { entity: Some(e), model: r.model, ..Wheels::default() }, false);
            } else {
                self.wheels.make(now, r.model, r.pos, 0.0);
                self.entity()?;
                self.ours = true;
            }
        }
        self.id = r.id;
        let e = self.entity()?;
        if !self.wheels.settled(now, e, r.pos, r.rot) {
            return None;
        }
        if mine != Some((e, DRIVER)) && game::in_seat(e, DRIVER) != Some(me) {
            if r.seat as i32 == DRIVER {
                shield(e);
            }
            drive_from(e, r.pos, r.rot, r.vel, game::position(me), Some((&mut self.wheels.steering, now)));
        } else {
            self.wheels.steering = Default::default();
        }
        Some((e, i32::from(r.seat)))
    }

    fn leave(&mut self) {
        self.id = 0;
        let was = std::mem::take(&mut self.wheels);
        self.left.extend(was.entity.filter(|_| self.ours));
    }

    pub fn tidy(&mut self, me: Entity, mine: Option<(Entity, i32)>, gone: bool, bin: &mut Bin) {
        if gone && !self.wheels.busy() {
            self.leave();
        }
        let here = game::position(me);
        let mut extra = self.left.len().saturating_sub(3);
        self.left.retain(|e| {
            let keep = mine.is_some_and(|m| m.0 == *e) || in_use(*e)
                || !gone && extra == 0 && game::alive(*e) && distance(game::position(*e), here) < TOGETHER;
            if !keep {
                extra = extra.saturating_sub(1);
                bin.add(*e, true);
            }
            keep
        });
    }
}

#[derive(Default)]
pub struct Sender {
    ids: HashMap<Entity, Known>,
    next: u16,
    turn: usize,
    pub sent: usize,
    pub moving: usize,
    pub police_only: bool,
    pub skip_police: bool,
}

struct Known {
    id: u16,
    pos: [f32; 3],
    vel: [f32; 3],
    at: f64,
    sent: bool,
}

impl Sender {
    pub fn police(mut self) -> Self {
        self.police_only = true;
        self
    }

    pub fn find(&self, id: u16) -> Option<Entity> {
        self.ids.iter().find(|(_, k)| k.id == id).map(|(e, _)| *e)
    }

    pub fn shown(&self) -> impl Iterator<Item = (u16, Entity)> + '_ {
        self.ids.iter().filter(|(_, k)| k.sent).map(|(e, k)| (k.id, *e))
    }

    pub fn id_of(&self, e: Entity) -> u16 {
        self.ids.get(&e).map_or(0, |k| k.id)
    }

    pub fn look(&mut self, now: f64, me: [f32; 3], friend: [f32; 3], mine_only: bool, not: &[Entity], people: &[Entity]) -> Vec<Traffic> {
        let (mut moving, mut standing) = (Vec::new(), Vec::new());
        for e in game::vehicles() {
            let pos = game::position(e);
            let (to_me, to_friend) = (distance(pos, me), distance(pos, friend));
            let shown = self.ids.get(&e).is_some_and(|k| k.sent);
            let far = if mine_only { to_me } else { to_me.min(to_friend) };
            if far > if shown { AROUND + 30.0 } else { AROUND } || game::hangs_on_a_vehicle(e)
                || mine_only && !on_my_side(to_me, to_friend, shown)
            {
                continue;
            }
            let next = &mut self.next;
            let k = self.ids.entry(e).or_insert_with(|| {
                *next = next.wrapping_add(1).max(1);
                Known { id: *next, pos, vel: [0.0; 3], at: now, sent: false }
            });
            let dt = ((now - k.at) / 1000.0) as f32;
            if dt > 0.01 {
                k.vel = std::array::from_fn(|i| (pos[i] - k.pos[i]) / dt);
            }
            (k.pos, k.at) = (pos, now);
            let cop = || game::in_seat(e, DRIVER).is_some_and(game::police);
            let wanted = if self.police_only { cop() } else { !self.skip_police || !cop() };
            if !not.contains(&e) && wanted {
                let goes = distance(k.vel, [0.0; 3]) > 0.5;
                (if goes { &mut moving } else { &mut standing }).push((rank(far, k.sent), k.id, e));
            }
            k.sent = false;
        }
        self.ids.retain(|_, k| now - k.at < 5000.0);
        let near = share(&mut moving, &mut standing, &mut self.turn);
        for (_, _, e) in moving.iter().chain(&standing) {
            self.ids.get_mut(e).expect("just seen").sent = true;
        }
        (self.sent, self.moving) = (moving.len() + standing.len(), moving.len());
        let cars = near.into_iter().map(|e| {
            let driver = game::in_seat(e, DRIVER).filter(|p| !people.contains(p)).map_or(0, game::model);
            let k = &self.ids[&e];
            Car { id: k.id, model: game::model(e), driver, pos: k.pos, rot: game::rotation(e), vel: k.vel }
        });
        packets(cars.collect(), now)
    }
}

fn packets(cars: Vec<Car>, now: f64) -> Vec<Traffic> {
    if cars.is_empty() {
        return vec![Traffic { time: now as u32, cars }];
    }
    cars.chunks(MOST_CARS).zip(now as u32..).map(|(c, time)| Traffic { time, cars: c.to_vec() }).collect()
}

fn rank(far: f32, sent: bool) -> f32 {
    far * if sent { 0.6 } else { 1.0 }
}

const ROOM: usize = 2 * MOST_CARS;
const MOST_MOVING: usize = 48;
const MOST_STANDING: usize = 60;

fn share<E: Copy>(moving: &mut Vec<(f32, u16, E)>, standing: &mut Vec<(f32, u16, E)>, turn: &mut usize) -> Vec<E> {
    for (list, most) in [(&mut *moving, MOST_MOVING), (&mut *standing, MOST_STANDING)] {
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        list.truncate(most);
    }
    standing.sort_by_key(|s| s.1);
    let room = (ROOM - moving.len()).min(standing.len());
    let from = *turn;
    *turn = if standing.is_empty() { 0 } else { (from + room) % standing.len() };
    moving.iter().map(|m| m.2).chain((0..room).map(|i| standing[(from + i) % standing.len()].2)).collect()
}

struct Shown {
    car: Car,
    stamp: u32,
    correction: [f32; 3],
    heard: f64,
    wheels: Wheels,
    driver: Option<Entity>,
    making: Option<Creating>,
    making_for: Wait,
    driver_retry: f64,
    seen: bool,
    sit_at: Option<f64>,
    twin: Option<(Entity, [f32; 3])>,
    beside: Option<Entity>,
}

#[derive(Default)]
pub struct Own {
    pub keep_police: bool,
    away: HashSet<Entity>,
    left: Vec<Entity>,
    next_at: f64,
    since: Option<f64>,
    removed: u32,
    put: Every,
    back: Every,
    cleared: Every,
}

const OWN_AROUND: f32 = 200.0;
const KNOWN_MS: f64 = 3000.0;

const AWAY_MS: f64 = 100.0;
const CLEAR_MS: f64 = 250.0;
const BACK_MS: f64 = 50.0;

#[derive(Default)]
pub struct Every(f64);

impl Every {
    pub fn may(&mut self, now: f64, ms: f64) -> bool {
        let yes = now >= self.0;
        if yes {
            self.0 = now + ms;
        }
        yes
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    Stays,
    Goes,
    AsIs,
}

fn fate(far: f32, driven: bool, story: bool, host_has: bool, known: bool, cover: f32) -> Fate {
    if far > OWN_AROUND {
        Fate::AsIs
    } else if story {
        Fate::Stays
    } else if driven {
        Fate::Goes
    } else if host_has {
        Fate::Stays
    } else if known && far < cover {
        Fate::Goes
    } else {
        Fate::AsIs
    }
}

impl Own {
    pub fn run(&mut self, now: f64, active: bool, here: [f32; 3], me: Option<[f32; 3]>, fleet: &Fleet, ours: impl Fn(Entity) -> bool) {
        if !active || !fleet.active(now) {
            self.left.clear();
            self.since = None;
            let some: Vec<Entity> = self.away.iter().copied().take(6).collect();
            for e in some {
                self.bring_back_gently(now, e);
            }
            return;
        }
        let known = now - *self.since.get_or_insert(now) > KNOWN_MS;
        if self.left.is_empty() {
            if now < self.next_at {
                return;
            }
            self.next_at = now + 100.0;
            self.left = game::vehicles();
            let left: HashSet<&Entity> = self.left.iter().collect();
            self.away.retain(|e| left.contains(e));
        }
        let cover = fleet.cover(here);
        for _ in 0..48 {
            let Some(e) = self.left.pop() else { return };
            if ours(e) || in_use(e) {
                self.bring_back(e);
                continue;
            }
            let pos = game::position(e);
            let far = distance(pos, here);
            if far > OWN_AROUND {
                continue;
            }
            if me.is_some_and(|m| on_my_side(distance(pos, m), far, true)) {
                self.bring_back_gently(now, e);
                continue;
            }
            let driven = game::in_seat(e, DRIVER).is_some_and(|d| !ours(d));
            if self.keep_police && game::in_seat(e, DRIVER).is_some_and(game::police) {
                self.bring_back(e);
                continue;
            }
            match fate(far, driven, game::in_story(e), !driven && fleet.stands_for(e, pos), known, cover) {
                Fate::Goes if HIDE.load(Relaxed) == 0 => {}
                Fate::Goes if !self.away.contains(&e) => {
                    if ready(e) && self.put.may(now, AWAY_MS) {
                        self.away.insert(e);
                        game::put_away(e, true);
                        crate::arms::told("own car put away", &format!("{far:.0} m, driven {driven}, {} away", self.away.len()));
                    }
                }
                Fate::Goes => {
                    game::unseen(e);
                    if CLEAR.load(Relaxed) != 0 && ready(e) && self.cleared.may(now, CLEAR_MS) {
                        game::clear(pos, 1.0);
                        self.removed += 1;
                    }
                }
                Fate::Stays => self.bring_back_gently(now, e),
                Fate::AsIs => {
                    if self.away.contains(&e) {
                        game::unseen(e);
                    }
                }
            }
        }
    }

    #[cfg(feature = "dev")]
    pub fn census(&self, here: [f32; 3], fleet: &Fleet, ours: impl Fn(Entity) -> bool) -> String {
        let (mut driven, mut extra, mut same, mut story, mut put) = (0, 0, 0, 0, 0);
        let (mut all, mut over) = (0, 0);
        let copies: Vec<[f32; 3]> = fleet.copies().map(|c| game::position(c.1)).collect();
        for e in game::vehicles() {
            all += 1;
            let pos = game::position(e);
            if ours(e) || distance(pos, here) > 150.0 {
                continue;
            }
            let put_away = self.away.contains(&e);
            match () {
                () if put_away => put += 1,
                () if game::in_story(e) => story += 1,
                () if game::in_seat(e, DRIVER).is_some() => driven += 1,
                () if fleet.stands_for(e, pos) => same += 1,
                () => extra += 1,
            }
            over += usize::from(!put_away && copies.iter().any(|c| distance(*c, pos) < 2.5));
        }
        format!("own near: driven {driven} extra {extra} same {same} story {story} hidden {put} overlapping {over}, removed {}, cover {:.0}, vehicles {all}, copies {}", self.removed, fleet.cover(here), copies.len())
    }

    pub fn hide(&mut self, now: f64, e: Entity) {
        if !in_use(e) && !self.away.contains(&e) && ready(e) && self.put.may(now, AWAY_MS) {
            self.away.insert(e);
            game::put_away(e, true);
        }
    }

    fn bring_back_gently(&mut self, now: f64, e: Entity) {
        if self.away.contains(&e) && (!game::alive(e) || ready(e) && self.back.may(now, BACK_MS)) {
            self.bring_back(e);
        }
    }

    fn bring_back(&mut self, e: Entity) {
        if self.away.remove(&e) && game::alive(e) {
            game::put_away(e, false);
        }
    }

    pub fn away(&self) -> &HashSet<Entity> {
        &self.away
    }
}

fn squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

type Nearby = (Entity, [f32; 3]);

fn scan(vehicles: impl Iterator<Item = Entity>, mut position: impl FnMut(Entity) -> [f32; 3],
        spot: [f32; 3], moving: Option<[f32; 3]>) -> Vec<Nearby> {
    vehicles.filter_map(|e| {
        let p = position(e);
        (squared(p, spot) < SAME_SPOT * SAME_SPOT || moving.is_some_and(|at| squared(p, at) < 64.0))
            .then_some((e, p))
    }).collect()
}

// ReVIved-MP nearest_free, adapted to vehicle handles (GPL-3.0-or-later).
// Test expensive ownership and seat predicates only for a potential winner.
fn nearest_eligible(all: &[Nearby], at: [f32; 3], mut eligible: impl FnMut(Entity) -> bool) -> Option<(Entity, f32)> {
    let mut limit = 64.0;
    let mut best = None;
    for &(e, p) in all {
        let d = squared(p, at);
        if d < limit && eligible(e) {
            best = Some(e);
            limit = d;
        }
    }
    best.map(|e| (e, limit.sqrt()))
}

fn empty(e: Entity) -> bool {
    (DRIVER..8).all(|seat| game::in_seat(e, seat).is_none())
}

fn vacant(all: &[Nearby], at: [f32; 3], mut reserved: impl FnMut(Entity) -> bool) -> Vec<(Entity, u64, [f32; 3])> {
    all.iter().copied().filter(|&(e, p)| squared(p, at) < SAME_SPOT * SAME_SPOT
        && !reserved(e) && empty(e) && !game::in_story(e))
        .map(|(e, p)| (e, game::model(e), p)).collect()
}

fn standing(at: [f32; 3]) -> Vec<(Entity, u64, [f32; 3])> {
    let nearby = scan(game::vehicles().into_iter(), game::position, at, None);
    vacant(&nearby, at, |_| false)
}

const SAME_SPOT: f32 = 4.0;

fn twin(cars: Vec<(Entity, u64, [f32; 3])>, model: u64, at: [f32; 3]) -> Option<Entity> {
    let near = cars.into_iter().filter(|c| c.1 == model && distance(c.2, at) < SAME_SPOT);
    near.min_by(|a, b| distance(a.2, at).total_cmp(&distance(b.2, at))).map(|c| c.0)
}

#[derive(Default)]
pub struct Fleet {
    cars: HashMap<u16, Shown>,
    time: u32,
    received: u8,
    recovered: u32,
    ignored: u32,
    heard: f64,
    next_at: f64,
    apart_at: f64,
    pace: Pace,
    letting: Every,
    pub gone: Vec<Entity>,
}

impl Fleet {
    pub fn hear(&mut self, t: Traffic, now: f64) {
        let restart = self.received == 0 || self.time.saturating_sub(t.time) >= 5000;
        if restart {
            for s in self.cars.values_mut() { s.heard = f64::MIN; }
            self.received = 1;
        } else if t.time > self.time {
            self.received = if t.time - self.time == 1 { 3 } else { 1 };
        } else if self.time - t.time == 1 && self.received == 1 && now - self.heard <= 250.0 {
            self.received = 3;
            self.recovered = self.recovered.saturating_add(1);
        } else {
            self.ignored = self.ignored.saturating_add(1);
            return;
        }
        if restart || t.time > self.time {
            (self.time, self.heard) = (t.time, now);
        }
        for car in t.cars {
            match self.cars.get_mut(&car.id) {
                Some(s) if s.car.model == car.model && (s.heard == f64::MIN || t.time > s.stamp) => {
                    let prior = s.due(now);
                    let error = distance(prior, car.pos);
                    s.correction = if now - s.heard <= 500.0 && (0.03..4.0).contains(&error)
                        && distance(car.vel, [0.0; 3]) > 0.5 && distance(s.car.vel, [0.0; 3]) > 0.5
                        && (0..3).map(|i| s.car.vel[i] * car.vel[i]).sum::<f32>() > 0.0
                    {
                        std::array::from_fn(|i| prior[i] - car.pos[i])
                    } else { [0.0; 3] };
                    (s.car, s.heard, s.stamp) = (car, now, t.time);
                }
                Some(_) => {}
                None => {
                    let shown = Shown { car, correction: [0.0; 3], stamp: t.time, heard: now, wheels: Wheels::default(), driver: None, making: None, making_for: Wait::default(), driver_retry: 0.0, seen: false, sit_at: None, twin: None, beside: None };
                    self.cars.insert(shown.car.id, shown);
                }
            }
        }
    }

    pub fn stop(&mut self) {
        (self.time, self.heard, self.received) = (0, f64::MIN, 0);
        self.cars.values_mut().for_each(|s| s.heard = f64::MIN);
    }

    fn stands_for(&self, e: Entity, pos: [f32; 3]) -> bool {
        let model = game::model(e);
        let same = self.cars.values().find(|s| s.wheels.entity.is_none() && s.car.model == model && distance(s.car.pos, pos) < SAME_SPOT && distance(s.car.vel, [0.0; 3]) < 0.5);
        same.is_some_and(|s| !faces_otherwise(game::rotation(e), s.car.rot))
    }

    fn cover(&self, here: [f32; 3]) -> f32 {
        let standing = self.cars.values().filter(|s| distance(s.car.vel, [0.0; 3]) < 0.5).map(|s| distance(s.car.pos, here));
        covered(standing.collect())
    }

    pub fn active(&self, now: f64) -> bool {
        self.received != 0 && now - self.heard < FORGET_MS
    }

    pub fn id_of(&self, e: Entity) -> u16 {
        self.cars.iter().find(|(_, s)| s.wheels.entity == Some(e)).map_or(0, |(id, _)| *id)
    }

    pub fn busy(&self) -> bool {
        self.cars.values().filter(|s| s.making()).count() >= AT_A_TIME.load(Relaxed) as usize
    }

    pub fn has(&self, e: Entity) -> bool {
        self.cars.values().any(|s| s.wheels.entity == Some(e) || s.driver == Some(e))
    }

    pub fn copies(&self) -> impl Iterator<Item = (u16, Entity)> + '_ {
        self.cars.iter().filter_map(|(id, s)| Some((*id, s.wheels.entity?)))
    }

    pub fn here(&self) -> Vec<(u16, Entity)> {
        self.cars.iter().filter_map(|(id, s)| Some((*id, s.wheels.entity.or(s.twin.map(|t| t.0))?))).collect()
    }

    pub fn drivers(&self) -> Vec<Entity> {
        self.cars.values().filter_map(|s| s.driver).collect()
    }

    pub fn making(&self, id: u16) -> bool {
        self.cars.get(&id).is_some_and(|s| s.wheels.busy())
    }

    pub fn take(&mut self, id: u16, bin: &mut Bin) -> Option<Entity> {
        let e = self.cars.get(&id).filter(|s| s.making.is_none())?.wheels.entity?;
        self.cars.remove(&id)?.driver.into_iter().for_each(|d| bin.add(d, false));
        Some(e)
    }

    fn give(&mut self, id: u16, e: Entity) -> bool {
        let Some(s) = self.cars.get_mut(&id).filter(|s| s.wheels.entity.is_none() && !s.wheels.busy()) else { return false };
        s.wheels = Wheels { entity: Some(e), model: s.car.model, ..Wheels::default() };
        true
    }

    pub fn gaps(&self, now: f64) -> Vec<(bool, f32)> {
        let there = self.cars.values().filter_map(|s| s.wheels.entity.filter(|e| game::alive(*e)).map(|e| (e, s)));
        there.map(|(e, s)| (distance(s.car.vel, [0.0; 3]) > 0.5, distance(game::position(e), s.due(now)))).collect()
    }

    #[cfg(feature = "dev")]
    pub fn on_all(&self, name: &'static str, args: &[u64]) {
        for e in self.cars.values().filter(|s| distance(s.car.vel, [0.0; 3]) > 0.5).filter_map(|s| s.wheels.entity) {
            game::call(name, &[&[e.lo, e.hi], args].concat());
        }
    }

    #[cfg(feature = "dev")]
    pub fn each(&self, now: f64, me: [f32; 3]) {
        let all = self.cars.values().filter_map(|s| s.wheels.entity.filter(|e| game::alive(*e)).map(|e| (e, s)));
        let health = |e: Entity, n| f32::from_bits(game::call(n, &[e.lo, e.hi])[0] as u32);
        let hurt: Vec<String> = self.copies().map(|c| format!("{:.0}/{:.0}", health(c.1, "GET_VEHICLE_ENGINE_HEALTH"), health(c.1, "GET_VEHICLE_BODY_HEALTH"))).collect();
        game::note(&format!("hurt copies {}", hurt.join(" ")));
        for (e, s) in all.filter(|(_, s)| distance(s.car.vel, [0.0; 3]) > 0.5) {
            let (at, due) = (game::position(e), s.due(now));
            let has = f32::from_bits(game::call("GET_ENTITY_SPEED", &[e.lo, e.hi])[0] as u32);
            let speed = distance(s.car.vel, [0.0; 3]);
            let along: f32 = (0..3).map(|i| (due[i] - at[i]) * s.car.vel[i] / speed).sum();
            let sees = |n| game::exists(n) && game::call(n, &[e.lo, e.hi])[0] as u8 != 0;
            game::note(&format!("gap {:.0} m away off {:.2} behind {along:.2} up {:.2} speed {speed:.1} has {:.1} static {} ground {} driver {} model {:016X} {}", distance(at, me), distance(at, due), due[2] - at[2],
                has, sees("IS_ENTITY_STATIC"), sees("HAS_COLLISION_LOADED_AROUND_ENTITY"), s.driver.is_some(), s.car.model, crate::dev::insides(e)));
        }
    }

    pub fn line(&self) -> String {
        let n = |f: &dyn Fn(&Shown) -> bool| self.cars.values().filter(|s| f(s)).count();
        let goes = |s: &Shown| distance(s.car.vel, [0.0; 3]) > 0.5;
        format!("reordered {} duplicates/late {}  moving {} of {}  parked made {} same {} of {}  being made {}  stuck {}  refused {}  went {}  taken {}  handed over: let go {} taken over {}", self.recovered, self.ignored, n(&|s| goes(s) && s.wheels.entity.is_some()), n(&goes),
            n(&|s| !goes(s) && s.wheels.entity.is_some()), n(&|s| !goes(s) && s.wheels.entity.is_none() && s.twin.is_some()), n(&|s| !goes(s)),
            n(&|s| s.making()), late().len(), REFUSED.load(Relaxed), WENT.load(Relaxed), TAKEN.load(Relaxed), LET_GO.load(Relaxed), ADOPTED.load(Relaxed))
    }

    pub fn count(&self) -> (usize, usize) {
        (self.cars.values().filter(|s| s.wheels.entity.is_some()).count(), self.cars.len())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run(&mut self, now: f64, me: Entity, ahead: [f32; 3], mine: Option<Entity>, held: u16, wait: bool, most: u32, away: &HashSet<Entity>, bin: &mut Bin, apart: bool) {
        let here = game::position(me);
        watch(me);
        let letting = &mut self.letting;
        self.cars.retain(|_, s| {
            let riding = mine.is_some() && s.wheels.entity == mine;
            if let Some(e) = mine.filter(|_| riding) {
                s.wheels.steering = Default::default();
                s.correction = [0.0; 3];
                (s.heard, s.car.pos, s.car.rot, s.car.vel) = (now, game::position(e), game::rotation(e), [0.0; 3]);
            }
            let moving = distance(s.car.vel, [0.0; 3]) > 0.5;
            let forget = if apart && moving { LET_GO_MS } else { FORGET_MS };
            if now - s.heard < forget || riding || s.wheels.entity.is_some_and(in_use) || s.wheels.busy() || s.making.is_some() {
                return true;
            }
            // The other game no longer has it, near enough to be seen: it drives on as this game's own,
            // not taken away and made again (as ReVIved-MP hands cars over, 2026-12-20).
            if let (Some(e), Some(d)) = (s.wheels.entity, s.driver)
                && moving && apart
                && game::alive(e)
                && game::in_seat(e, DRIVER) == Some(d)
                && distance(game::position(e), here) < 220.0
            {
                if !ready(e) || !letting.may(now, AWAY_MS) {
                    return true;
                }
                game::let_go(e, Some(d), distance(s.car.vel, [0.0; 3]));
                LET_GO.fetch_add(1, Relaxed);
                return false;
            }
            s.driver.into_iter().for_each(|d| bin.add(d, false));
            s.wheels.entity.into_iter().for_each(|e| {
                WENT.fetch_add(1, Relaxed);
                bin.add(e, true);
            });
            false
        });
        let mut next = None;
        let paced = !self.pace.may(now);
        if paced && !wait && !self.busy() && now >= self.next_at {
            self.pace.held += 1;
            if self.pace.held.is_power_of_two() {
                game::note(&format!("traffic: held back by the pace {} times, {} in the last 5 s", self.pace.held, PACE_CARS));
            }
            self.next_at = now + 100.0;
        }
        if !paced && !wait && !self.busy() && now >= self.next_at {
            let far = |s: &Shown| distance(s.car.pos, ahead);
            let wanting = self.cars.values().filter(|s| s.car.id != held && !s.making() && s.wants(now) && (s.wheels.entity.is_some() || made() < most)
                && now - s.heard < FORGET_MS && (s.wheels.entity.is_some() || distance(s.car.pos, ahead) < MAKE_FAR));
            next = wanting.min_by(|a, b| far(a).total_cmp(&far(b))).map(|s| s.car.id);
            self.next_at = now + f64::from(PAUSE_MS.load(Relaxed));
        }
        let candidate = next.and_then(|id| self.cars.get(&id)).filter(|s| s.wheels.entity.is_none());
        let moving = candidate.filter(|s| distance(s.car.vel, [0.0; 3]) > 0.5).map(|s| s.due(now));
        let nearby = candidate.map(|s| scan(game::vehicles().into_iter(), game::position, s.car.pos, moving))
            .unwrap_or_default();
        let used: HashSet<Entity> = if nearby.is_empty() { HashSet::new() } else {
            mine.into_iter().chain(self.cars.iter().filter(|(id, _)| Some(**id) != next)
                .filter_map(|(_, s)| s.wheels.entity.or(s.twin.map(|t| t.0)))).collect()
        };
        if let Some(at) = moving {
            let s = self.cars.get_mut(&next.expect("chosen")).expect("there");
            let found = nearest_eligible(&nearby, at, |e| {
                !used.contains(&e) && game::model(e) == s.car.model && !game::in_story(e)
                    && !(DRIVER..8).filter_map(|n| game::in_seat(e, n)).any(|p| p == me || game::is_player(p))
            });
            if let Some((e, off)) = found.filter(|_| crate::world::script_room()) {
                let d = game::in_seat(e, DRIVER);
                game::hold(e, d);
                if away.contains(&e) {
                    game::put_away(e, false);
                }
                s.wheels = Wheels { entity: Some(e), model: s.car.model, ..Wheels::default() };
                (s.driver, s.seen, s.sit_at) = (d, d.is_some(), None);
                ADOPTED.fetch_add(1, Relaxed);
                game::note(&format!("traffic: took over this game's own {:016X} as car {}, {off:.1} m from where it is", s.car.model, s.car.id));
                next = None;
            }
        }
        if let Some(s) = next.and_then(|id| self.cars.get_mut(&id)).filter(|s| s.wheels.entity.is_none())
            && nearby.iter().any(|(e, p)| !away.contains(e) && squared(*p, s.car.pos) < 9.0)
        {
            s.wheels.retry_at = now + 500.0;
            let (cars, c) = (vacant(&nearby, s.car.pos, |e| used.contains(&e)), &s.car);
            s.twin = twin(cars.clone(), c.model, c.pos).filter(|e| !faces_otherwise(game::rotation(*e), c.rot)).map(|e| (e, c.pos));
            if s.twin.is_none() {
                self.gone.extend(cars.into_iter().filter(|c| distance(c.2, s.car.pos) < 3.0).map(|c| c.0));
            }
            next = None;
        }
        if let Some(s) = next.and_then(|id| self.cars.get_mut(&id))
            && let Some((e, spot)) = s.twin.take_if(|t| distance(t.1, s.car.pos) > SAME_SPOT)
            && game::alive(e)
            && distance(game::position(e), spot) < 1.0
        {
            if !used.contains(&e) && empty(e) && !game::in_story(e) {
                self.gone.push(e);
            }
        }
        if APART.load(Relaxed) != 0 && now >= self.apart_at {
            self.apart_at = now + 250.0;
            self.keep_apart();
        }
        if next.and_then(|id| self.cars.get(&id)).is_some_and(|s| s.wheels.entity.is_none()) {
            self.pace.begin(now);
        }
        let player_pos = here;
        for s in self.cars.values_mut() {
            if s.car.driver == 0 {
                s.driver.take().into_iter().for_each(|d| bin.add(d, false));
            }
            s.run(now, me, player_pos, mine, next == Some(s.car.id));
        }
    }
}

impl Fleet {
    fn keep_apart(&mut self) {
        let mut all: Vec<_> = self.copies().map(|(id, e)| Neighbour {
            id, e, pos: game::position(e), best: 400.0, other: None,
        }).collect();
        neighbours(&mut all);
        for car in all {
            let Some(s) = self.cars.get_mut(&car.id) else { continue };
            if let Some(o) = car.other.filter(|o| s.beside != Some(*o)) {
                game::pass_through(car.e, o);
            }
            s.beside = car.other;
        }
    }
}

struct Neighbour {
    id: u16,
    e: Entity,
    pos: [f32; 3],
    best: f32,
    other: Option<Entity>,
}

fn neighbours(mut all: &mut [Neighbour]) {
    while let Some((a, tail)) = all.split_first_mut() {
        for b in tail.iter_mut() {
            if a.e == b.e { continue }
            let d = squared(a.pos, b.pos);
            if d < a.best { (a.best, a.other) = (d, Some(b.e)); }
            if d < b.best { (b.best, b.other) = (d, Some(a.e)); }
        }
        all = tail;
    }
}

fn covered(standing: Vec<f32>) -> f32 {
    if standing.len() + 5 < MOST_STANDING { OWN_AROUND } else { standing.into_iter().fold(0.0, f32::max) - 3.0 }
}

impl Shown {
    fn due(&self, now: f64) -> [f32; 3] {
        let age = ((now - self.heard) / 1000.0).clamp(0.0, 0.25) as f32;
        let weight = (1.0 - age * 10.0).max(0.0);
        std::array::from_fn(|i| self.car.pos[i] + self.car.vel[i] * age + self.correction[i] * weight)
    }

    fn velocity(&self, now: f64) -> [f32; 3] {
        if now - self.heard >= 250.0 { [0.0; 3] } else { self.car.vel }
    }

    fn making(&self) -> bool {
        self.wheels.busy() || self.making.is_some()
    }

    fn wants(&self, now: f64) -> bool {
        match self.wheels.entity {
            None => now >= self.wheels.retry_at && !self.twin.is_some_and(|t| crate::damage::loose(t.0)),
            Some(_) => DRIVERS.load(Relaxed) != 0 && self.car.driver != 0 && self.driver.is_none() && now >= self.driver_retry,
        }
    }

    fn run(&mut self, now: f64, me: Entity, player_pos: [f32; 3], mine: Option<Entity>, start: bool) {
        let c = &self.car;
        let pos = self.due(now);
        if let Some(m) = self.making.take() {
            match m.poll() {
                Created::Waiting if self.making_for.over(now) => {
                    too_late(m, c.driver);
                    self.driver_retry = now + 10_000.0;
                }
                Created::Waiting => self.making = Some(m),
                Created::Failed => self.driver_retry = now + 3000.0,
                Created::Done(d) => {
                    game::tame(d, me);
                    game::visible(d, false);
                    (self.driver, self.sit_at, self.seen) = (Some(d), Some(now + REST_MS), false);
                }
            }
        }
        if self.wheels.entity.is_some_and(|e| !game::alive(e)) {
            TAKEN.fetch_add(1, Relaxed);
            game::note(&format!("the game took car {:016X} away, {:.0} m from me", c.model, distance(pos, game::position(me))));
            self.wheels = Wheels { retry_at: now + 2000.0, ..Wheels::default() };
            self.sit_at = self.driver.map(|_| now);
        }
        let Some(e) = self.wheels.entity else {
            if start || self.wheels.busy() {
                self.wheels.make(now, c.model, pos, 0.0);
            }
            return;
        };
        if mine == Some(e) {
            return;
        }
        if !self.wheels.settled(now, e, pos, c.rot) {
            return;
        }
        if STEER.load(Relaxed) != 0 {
            #[cfg(feature = "dev")]
            let before = (crate::dev::WATCH.load(Relaxed) != 0 && c.id % 5 == 0 && now - self.wheels.made_at < 5000.0).then(|| crate::dev::kind(e));
            drive_from(e, pos, c.rot, self.velocity(now), player_pos, Some((&mut self.wheels.steering, now)));
            #[cfg(feature = "dev")]
            if let Some(k) = before {
                let act = match chase(game::position(e), pos, c.vel) { Push::Rest => "rest", Push::Jump => "jump", Push::Go(_) => "go" };
                game::note(&format!("trace {} {:.0} ms {k}>{} {act} off {:.1} speed {:.0}", c.id, now - self.wheels.made_at, crate::dev::kind(e), distance(game::position(e), pos), distance(c.vel, [0.0; 3])));
                crate::dev::changed(c.id, e, now - self.wheels.made_at);
            }
        }
        if self.driver.is_some_and(|d| !game::alive(d)) {
            (self.driver, self.driver_retry) = (None, now + 5000.0);
        }
        if let Some(d) = self.driver.filter(|d| self.sit_at.is_some_and(|at| now >= at) && !in_use(e) && game::steady(*d)) {
            self.sit_at = Some(now + 500.0);
            if game::in_seat(e, DRIVER) == Some(d) {
                self.sit_at = None;
                game::visible(d, true);
                self.seen = true;
            } else if game::in_seat(e, DRIVER).is_none() {
                game::sit(d, e, DRIVER);
                self.sit_at = Some(now + 100.0);
            }
        }
        if let Some(d) = self.driver.filter(|_| self.seen)
            && game::in_seat(e, DRIVER) != Some(d)
        {
            game::visible(d, false);
            (self.seen, self.sit_at) = (false, Some(now));
        }
        if start && DRIVERS.load(Relaxed) != 0 && c.driver != 0 && self.driver.is_none() && self.making.is_none() {
            if !game::person_model(c.driver) {
                self.driver_retry = now + 60_000.0;
                return;
            }
            self.making_for = Wait::default();
            game::load_model(c.driver);
            self.driver_retry = now + 300.0;
            self.making = game::create(c.driver, [pos[0], pos[1], pos[2] + 2.5], 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_street_is_put_away_one_car_at_a_time() {
        let mut e = Every::default();
        let went: Vec<f64> = (0..300).map(|i| f64::from(i) * 16.0).flat_map(|t| [t; 50]).filter(|t| e.may(*t, AWAY_MS)).collect();
        assert!((40..=48).contains(&went.len()), "{}", went.len());
        assert!(went.windows(2).all(|w| w[1] - w[0] >= AWAY_MS));
    }

    #[test]
    fn waiting_counts_the_frames_that_ran() {
        let mut w = Wait::default();
        assert!(!w.over(500_000.0) && !w.over(560_000.0));
        let mut t = 560_000.0;
        while !w.over(t) {
            t += 16.0;
        }
        assert!((569_000.0..571_000.0).contains(&t), "{t}");
    }

    #[test]
    fn a_whole_street_comes_over_half_a_minute_and_driving_about_isnt_held_up() {
        let (mut p, mut made, mut t) = (Pace::default(), vec![], 0.0);
        while made.len() < 70 {
            if p.may(t) {
                p.begin(t);
                made.push(t);
            }
            t += 16.0;
        }
        assert!((25_000.0..31_000.0).contains(&t), "{t}");
        assert!(made.windows(PACE_CARS + 1).all(|w| w[PACE_CARS] - w[0] >= Pace::WINDOW_MS));
        let mut p = Pace::default();
        assert!((0..120).all(|i| {
            let t = f64::from(i) * 500.0;
            let ok = p.may(t);
            p.begin(t);
            ok
        }));
    }

    #[test]
    fn a_car_is_in_use_while_getting_in_and_a_while_after() {
        let (a, b, now) = (Entity { lo: 1, hi: 1 }, Entity { lo: 2, hi: 1 }, std::time::Instant::now());
        assert!(uses(Some((a, now)), a) && !uses(Some((a, now)), b) && !uses(None, a));
        assert!(now.checked_sub(std::time::Duration::from_secs(5)).is_none_or(|then| !uses(Some((a, then)), a)));
    }

    #[test]
    fn cars_never_heard_of_again_dont_stop_the_traffic() {
        assert!(room(Some(0), 200));
        assert!(!room(Some(60), 0));
        assert!(room(None, 5) && !room(None, 40));
    }

    #[test]
    fn own_cars_go_unless_the_host_has_them_too() {
        let f = |far, driven, story, host, known| fate(far, driven, story, host, known, 120.0);
        assert_eq!(f(50.0, true, false, false, false), Fate::Goes, "driven ones at once");
        assert_eq!(f(50.0, false, false, false, true), Fate::Goes, "parked in this save only");
        assert_eq!(f(50.0, false, false, true, true), Fate::Stays, "parked in both");
        assert_eq!(f(50.0, false, false, false, false), Fate::AsIs, "not known yet");
        assert_eq!(f(150.0, false, false, false, true), Fate::AsIs, "further than the host tells");
        assert_eq!(f(50.0, true, true, false, true), Fate::Stays, "the story's");
        assert_eq!(f(250.0, true, false, false, true), Fate::AsIs);
        assert_eq!(covered(vec![10.0, 90.0]), OWN_AROUND);
        assert_eq!(covered(vec![90.0; MOST_STANDING]), 87.0);
    }

    #[test]
    fn an_empty_street_is_still_said() {
        let one = packets(Vec::new(), 7.0);
        assert_eq!(one, [Traffic { time: 7, cars: Vec::new() }]);
        let back = crate::state::Message::decode(&crate::state::Message::Traffic(one[0].clone()).encode());
        assert_eq!(back, Some(crate::state::Message::Traffic(one[0].clone())));
        let many = packets(vec![Car::default(); MOST_CARS + 1], 7.0);
        assert_eq!((many.len(), many[1].time), (2, 8));
    }

    #[test]
    fn together_and_apart_dont_swap_back_and_forth() {
        assert!(together(false, 200.0) && !together(false, 260.0));
        assert!(together(true, 260.0) && !together(true, 300.0));
    }

    #[test]
    fn apart_each_shares_the_cars_on_its_side() {
        assert!(on_my_side(100.0, 150.0, false) && !on_my_side(150.0, 100.0, false));
        assert!(on_my_side(110.0, 100.0, true) && !on_my_side(120.0, 100.0, true));
    }

    #[test]
    fn a_copy_goes_through_the_one_nearest_to_it() {
        let e = |lo| Entity { lo, hi: 0 };
        let mut all = [0.0, 9.0, 4.0, 50.0, 70.0].into_iter().enumerate().map(|(i, x)| Neighbour {
            id: i as u16, e: e(i as u64), pos: [x, 0.0, 0.0], best: 400.0, other: None,
        }).collect::<Vec<_>>();
        neighbours(&mut all);
        assert!(all[0].other == Some(e(2)) && all[1].other == Some(e(2)));
        assert!(all[2].other == Some(e(0)));
        assert!(all[3].other.is_none() && all[4].other.is_none());
    }

    #[test]
    fn moving_cars_are_in_every_message_and_standing_ones_before_they_are_forgotten() {
        let list = |n: u16, from: u16| (from..from + n).map(|i| (f32::from(i), i, i)).collect::<Vec<_>>();
        for (goes, stands) in [(40, 60), (3, 60), (0, 10), (5, 0), (0, 0)] {
            let (mut turn, mut seen) = (3, HashMap::new());
            for message in 0..60 {
                let (mut m, mut s) = (list(goes, 0), list(stands, 100));
                let sent = share(&mut m, &mut s, &mut turn);
                assert!(sent.len() <= ROOM);
                assert!(m.iter().all(|c| sent.contains(&c.2)));
                assert_eq!(sent.iter().collect::<HashSet<_>>().len(), sent.len(), "none twice");
                sent.iter().for_each(|c| _ = seen.insert(*c, message));
                assert!(message < 10 || s.iter().all(|c| (message - seen[&c.2]) as f64 * 100.0 < FORGET_MS * 0.6));
            }
        }
        assert!(rank(50.0, true) < rank(48.0, false), "a shown one is not dropped for a tie");
    }

    #[test]
    fn a_car_taken_in_the_other_game_is_the_same_one_here_and_not_a_second() {
        let e = |n| Entity { lo: n, hi: 1 };
        let cars = || vec![(e(1), 7, [10.0, 0.0, 0.0]), (e(2), 7, [2.0, 0.0, 0.0]), (e(3), 7, [0.5, 0.0, 0.0]), (e(4), 8, [0.0; 3])];
        assert_eq!(twin(cars(), 7, [0.0; 3]), Some(e(3)));
        assert_eq!(twin(cars(), 8, [0.0; 3]), Some(e(4)));
        assert_eq!(twin(cars(), 9, [0.0; 3]), None, "another kind is another car");
        assert_eq!(twin(cars(), 7, [30.0, 0.0, 0.0]), None);
    }

    #[test]
    fn what_is_thrown_away_rests_first_and_goes_one_by_one_people_first() {
        let e = |n| Entity { lo: n, hi: 1 };
        let mut b = Bin::default();
        b.add(e(1), true);
        b.add(e(2), false);
        b.add(e(2), false);
        assert_eq!(b.len(), 2);
        assert_eq!(b.pick(1000.0), None);
        assert_eq!(b.pick(1000.0 + REST_MS - 1.0), None);
        let i = b.pick(1000.0 + REST_MS).unwrap();
        assert_eq!(b.0.remove(i).entity, e(2));
        assert_eq!(b.pick(1000.0 + REST_MS).map(|i| b.0[i].entity), Some(e(1)));
        b.add(e(3), false);
        assert_eq!(b.pick(1000.0 + REST_MS).map(|i| b.0[i].entity), Some(e(1)), "the new one rests");
    }

    #[test]
    fn hard_corrections_never_cross_the_local_player() {
        let me = [0.0; 3];
        let car = [40.0, 0.0, 0.0];
        assert!(nearby(me, car, [1.0, 0.0, 0.0]));
        assert!(nearby(me, car, [-40.0, 0.0, 0.0]));
        assert!(nearby(me, me, car));
        assert!(!nearby(me, car, car));
        assert!(!nearby(me, car, [40.0, 60.0, 0.0]));
    }

    #[test]
    fn reversed_traffic_packets_keep_both_halves_and_reject_replays() {
        let mut f = Fleet::default();
        let cars = (1..=48).map(|id| Car { id, model: 1, vel: [20.0, 0.0, 0.0], ..Car::default() }).collect();
        let split = packets(cars, 100.0);
        for p in split.iter().rev() { f.hear(p.clone(), 1.0); }
        assert_eq!(f.cars.len(), 48);
        assert_eq!(f.recovered, 1);
        f.cars.remove(&1);
        f.hear(split[0].clone(), 5.0);
        assert!(!f.cars.contains_key(&1));
        let s = &f.cars[&2];
        assert_eq!(s.due(901.0), [5.0, 0.0, 0.0]);
        assert_eq!(s.velocity(901.0), [0.0; 3]);
        assert_eq!(s.velocity(100.0), [20.0, 0.0, 0.0]);
        f.stop();
        assert!(!f.active(10.0));
        f.hear(split[0].clone(), 11.0);
        assert_eq!(f.cars[&2].heard, 11.0);
    }

    #[test]
    fn one_scan_keeps_both_centres_and_checks_only_possible_winners() {
        let mut reads = 0;
        let mut checks = 0;
        let spot = [100.0, 0.0, 0.0];
        let at = [2.0, 0.0, 0.0];
        let all = scan((1..=512).map(|lo| Entity { lo, hi: 1 }), |e| {
            reads += 1;
            [e.lo as f32, 0.0, 0.0]
        }, spot, Some(at));
        assert_eq!(reads, 512);
        assert_eq!(all.len(), 16);
        assert!(all.iter().any(|(_, p)| *p == spot));
        let best = nearest_eligible(&all, at, |e| {
            checks += 1;
            e.lo != 2 // nearest vehicle is reserved
        }).unwrap();
        assert_eq!((best.0.lo, best.1, checks), (1, 1.0, 2));
        assert!(nearest_eligible(&all, at, |_| false).is_none());
    }

    #[test]
    fn traffic_recovers_without_a_jump_and_stops_immediately() {
        let mut f = Fleet::default();
        let packet = |time, x, speed| Traffic { time, cars: vec![Car {
            id: 1, model: 1, pos: [x, 0.0, 0.0], vel: [speed, 0.0, 0.0], ..Car::default()
        }] };
        f.hear(packet(1, 0.0, 10.0), 0.0);
        f.hear(packet(301, 3.0, 10.0), 300.0);
        assert_eq!(f.cars[&1].due(300.0)[0], 2.5);
        assert_eq!(f.cars[&1].due(350.0)[0], 3.25);
        assert_eq!(f.cars[&1].due(400.0)[0], 4.0);
        f.hear(packet(401, 40.0, 10.0), 400.0);
        assert_eq!(f.cars[&1].due(400.0)[0], 40.0);
        f.hear(packet(451, 41.0, 0.0), 450.0);
        assert_eq!(f.cars[&1].due(450.0)[0], 41.0);
    }

    #[test]
    fn overtaken_sibling_cannot_rewind_the_same_car() {
        let mut f = Fleet::default();
        for time in [201, 200, 201, 199] {
            let car = Car { id: 9, model: 1, pos: [time as f32, 0.0, 0.0], ..Car::default() };
            f.hear(Traffic { time, cars: vec![car] }, 1.0);
        }
        assert_eq!(f.cars[&9].car.pos[0], 201.0);
    }

    #[test]
    fn late_messages_are_dropped_and_a_restarted_host_is_heard() {
        let t = |time, x| Traffic { time, cars: vec![Car { id: 3, model: 1, pos: [x, 0.0, 0.0], ..Car::default() }] };
        let mut f = Fleet::default();
        f.hear(t(20_000, 1.0), 0.0);
        f.hear(t(19_900, 9.0), 10.0);
        assert_eq!(f.cars[&3].car.pos[0], 1.0);
        f.hear(t(100, 2.0), 20.0);
        assert_eq!(f.cars[&3].car.pos[0], 2.0);
        assert!(f.active(1000.0) && !f.active(3000.0));
        assert_eq!(f.count(), (0, 1));
    }

    #[test]
    fn a_copys_wheels_turn_with_its_corner() {
        let left = steer(1.0, 8.0);
        assert!((0.5..0.6).contains(&left) && steer(-1.0, 8.0) == -left);
        assert_eq!(steer(1.0, -8.0), -left);
        assert_eq!((steer(0.0, 30.0), steer(2.0, 0.2), steer(9.0, 2.0)), (0.0, 0.0, 1.0));
    }
}
