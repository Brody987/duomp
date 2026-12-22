use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard};

use super::{ASK_MS, Nearby, distance, game};
use crate::game::Entity;

const TOP: f32 = 150.0;
pub const GUARD_MS: f64 = 50.0;
pub const WIDE_MS: f64 = 250.0;

struct Row {
    e: Entity,
    pos: [f32; 3],
    since: f64,
    fresh: bool,
}

pub struct Places {
    known: HashMap<Entity, ([f32; 3], f64)>,
    rows: Vec<Row>,
    frame: u32,
    now: f64,
    before: f64,
}

impl Places {
    fn new() -> Places {
        Places { known: HashMap::new(), rows: Vec::new(), frame: u32::MAX, now: f64::NEG_INFINITY, before: f64::NEG_INFINITY }
    }

    fn at(&mut self, (frame, now): (u32, f64)) {
        if frame != self.frame {
            (self.before, self.frame, self.now) = (self.now, frame, now);
        }
    }

    fn know(&mut self, e: Entity, pos: [f32; 3]) {
        if self.known.len() >= 2048 {
            let now = self.now;
            self.known.retain(|_, k| now - k.1 < 1000.0);
        }
        self.known.insert(e, (pos, self.before));
    }

    fn look(&mut self, all: Vec<Entity>, old: f64, every: f64, ask: &mut impl FnMut(Entity) -> [f32; 3]) {
        let known = &self.known;
        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        rows.extend(all.into_iter().map(|e| {
            let (pos, since) = known.get(&e).copied().unwrap_or(([0.0; 3], f64::NEG_INFINITY));
            Row { e, pos, since, fresh: false }
        }));
        self.rows = rows;
        for i in 0..self.rows.len() {
            if !(self.now - self.rows[i].since <= old) {
                self.renew(i, ask);
            }
        }
        let lasts = (old / every.max(0.1)).floor() - 1.0;
        if lasts >= 1.0 {
            let mut left: Vec<usize> = (0..self.rows.len()).filter(|i| !self.rows[*i].fresh).collect();
            let some = self.rows.len().div_ceil(lasts as usize).saturating_sub(self.rows.len() - left.len()).min(left.len());
            if some > 0 && some < left.len() {
                left.select_nth_unstable_by(some, |a, b| self.rows[*a].since.total_cmp(&self.rows[*b].since));
            }
            left.into_iter().take(some).for_each(|i| self.renew(i, ask));
        }
    }

    fn renew(&mut self, i: usize, ask: &mut impl FnMut(Entity) -> [f32; 3]) {
        let e = self.rows[i].e;
        let pos = ask(e);
        self.know(e, pos);
        self.rows[i] = Row { e, pos, since: self.before, fresh: true };
    }

    fn is_near(&mut self, i: usize, spots: &[[f32; 3]], reach: f32, ask: &mut impl FnMut(Entity) -> [f32; 3]) -> bool {
        let near = |p: [f32; 3], reach: f32| spots.iter().any(|s| distance(p, *s) < reach);
        let r = &self.rows[i];
        if !r.fresh {
            let may = reach + TOP * ((self.now - r.since) / 1000.0) as f32;
            if !near(r.pos, may) && r.pos.iter().all(|v| v.is_finite()) {
                return false;
            }
            self.renew(i, ask);
        }
        near(self.rows[i].pos, reach)
    }

    fn near(&mut self, spots: &[[f32; 3]], reach: f32, ask: &mut impl FnMut(Entity) -> [f32; 3]) -> Vec<Nearby> {
        (0..self.rows.len()).filter_map(|i| self.is_near(i, spots, reach, ask).then(|| (self.rows[i].e, self.rows[i].pos))).collect()
    }

    fn moved(&mut self, e: Entity, from: Option<[f32; 3]>) {
        let gone = |o: Entity, p: [f32; 3]| o == e || from.is_none_or(|f| !(distance(p, f) >= 50.0));
        self.known.retain(|o, k| !gone(*o, k.0));
        for r in self.rows.iter_mut().filter(|r| gone(r.e, r.pos)) {
            (r.since, r.fresh) = (f64::NEG_INFINITY, false);
        }
    }
}

struct All {
    cars: Places,
    people: Places,
}
#[cfg(test)]
pub fn forget() {
    *ALL.lock().unwrap_or_else(|e| e.into_inner()) = All { cars: Places::new(), people: Places::new() };
}

static ALL: LazyLock<Mutex<All>> = LazyLock::new(|| Mutex::new(All { cars: Places::new(), people: Places::new() }));

fn time() -> (u32, f64) {
    static BEGAN: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);
    #[cfg(test)]
    if let Some(t) = game::pretend::time() {
        return t;
    }
    (game::FRAME.load(std::sync::atomic::Ordering::Relaxed), BEGAN.elapsed().as_secs_f64() * 1000.0)
}

fn all() -> MutexGuard<'static, All> {
    let mut a = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let t = time();
    a.cars.at(t);
    a.people.at(t);
    a
}

pub fn position(car: Entity) -> [f32; 3] {
    let pos = game::position(car);
    all().cars.know(car, pos);
    pos
}

pub fn lately(car: Entity) -> [f32; 3] {
    let known = {
        let a = all();
        a.cars.known.get(&car).filter(|k| a.cars.now - k.1 <= GUARD_MS).map(|k| k.0)
    };
    known.unwrap_or_else(|| position(car))
}

pub fn moved(e: Entity) {
    let mut a = all();
    let from = a.cars.known.get(&e).map(|k| k.0);
    if from.is_none() && a.people.known.remove(&e).is_some() {
        a.people.rows.iter_mut().filter(|r| r.e == e).for_each(|r| (r.since, r.fresh) = (f64::NEG_INFINITY, false));
        return;
    }
    a.cars.moved(e, from);
    a.people.moved(e, from);
}

pub fn look() {
    let there = game::vehicles();
    let cars = &mut all().cars;
    let every = cars.now - cars.before;
    cars.look(there, GUARD_MS, every, &mut game::position);
}

pub fn crowded(e: Entity, spots: &[[f32; 3]], reach: f32) -> bool {
    let cars = &mut all().cars;
    (0..cars.rows.len()).any(|i| cars.rows[i].e != e && cars.is_near(i, spots, reach, &mut game::position))
}

pub fn near(spots: &[[f32; 3]], reach: f32) -> Vec<Nearby> {
    all().cars.near(spots, reach, &mut game::position)
}

pub fn cars_near(spot: [f32; 3], reach: f32) -> Vec<Entity> {
    let there = game::vehicles();
    let cars = &mut all().cars;
    cars.look(there, WIDE_MS, f64::INFINITY, &mut game::position);
    cars.near(&[spot], reach, &mut game::position).into_iter().map(|c| c.0).collect()
}

pub fn people_near(spot: [f32; 3], reach: f32) -> Vec<Entity> {
    let there = game::peds();
    let people = &mut all().people;
    people.look(there, WIDE_MS, ASK_MS, &mut game::position);
    people.near(&[spot], reach, &mut game::position).into_iter().map(|p| p.0).collect()
}
