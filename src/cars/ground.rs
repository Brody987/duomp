//! Whatever isn't a plain car: things on two wheels, things on rails, and what hangs behind a lorry.
//!
//! The kinds of vehicle, as the model's own number says (+1DCh; read out of the game's IS_THIS_MODEL_A_...
//! functions, and named after FasterMP, carinput.rs, GPL-3.0-or-later, where the game has no question for one):
//! 0 car, 1 plane, 2 quad, 3 and 4 drawn or ridden, 5 helicopter, 6 airship, 7 motorbike, 8 bicycle, 9 boat or jet
//! ski, 10 canoe, 11 rowing boat, 12 and 13 train, 14 most likely one too. Lorries, buses, tractors, diggers and
//! tanks have none of their own.
use super::*;
use crate::state::Message;

pub const TAG: u8 = 57;

fn kind(e: Entity) -> Option<u8> {
    theirs::kind(e).map(|k| k.0)
}

pub fn two_wheels(e: Entity) -> bool {
    matches!(kind(e), Some(7 | 8))
}

pub fn has_windows(e: Entity) -> bool {
    #[cfg(test)]
    if let Some(k) = game::pretend::kind(e) {
        return k <= 6 && k != game::pretend::HITCHED;
    }
    kind(e).map_or(cfg!(test), |k| k <= 6 && theirs::body(e).is_some())
}

pub fn fell_over(e: Entity, is: [f32; 3], should: [f32; 3]) -> bool {
    static LATELY: game::Seldom = game::Seldom::new(5000.0);
    crate::motion::wrap(is[1] - should[1]).abs() > 0.6 && two_wheels(e) && LATELY.may(e)
}

#[derive(Default)]
pub struct Aboard {
    on: bool,
    look: Every,
}

const RUNS: f32 = 9.0;
const CARRIAGE: f32 = 15.0;

impl Aboard {
    pub fn look(&mut self, now: f64, pos: [f32; 3], vel: [f32; 3], mine: Option<Entity>) -> bool {
        if let Some(car) = mine {
            self.on = game::train_model(game::model(car));
        } else if (self.on || vel[0].hypot(vel[1]) > RUNS && vel[2].abs() < 6.0) && self.look.may(now, 500.0) {
            self.on = places::cars_near(pos, CARRIAGE).into_iter().any(|e| game::train_model(game::model(e)));
        }
        self.on
    }
}

const MOST: usize = 4;

fn hitched_to(car: Entity) -> Option<Entity> {
    const TRAILER: &str = "GET_VEHICLE_TRAILER_VEHICLE";
    if !game::exists(TRAILER) {
        return None;
    }
    let mut out = game::Aligned([0; 2]);
    let yes = game::yes(game::call(TRAILER, &[car.lo, car.hi, out.0.as_mut_ptr() as u64]));
    Entity { lo: out.0[0], hi: out.0[1] }.some().filter(|_| yes)
}

fn behind(car: Entity) -> Vec<Entity> {
    let mut all = vec![car];
    let mut i = 0;
    while i < all.len() && all.len() <= MOST {
        let of = all[i];
        let trailer = hitched_to(of);
        for v in places::cars_near(game::position(of), HOLD_AROUND) {
            if all.len() <= MOST && !all.contains(&v) && (trailer == Some(v) || game::hangs_on(v, of)) {
                all.push(v);
            }
        }
        i += 1;
    }
    all.remove(0);
    all
}

pub fn joined(e: Entity) -> bool {
    game::hangs_on_a_vehicle(e) || !behind(e).is_empty()
}

static PULLED: std::sync::Mutex<Vec<Entity>> = std::sync::Mutex::new(Vec::new());

pub fn keep_up(e: Entity, here: [f32; 3], pos: [f32; 3], vel: [f32; 3]) -> [f32; 3] {
    if !PULLED.lock().unwrap_or_else(|e| e.into_inner()).contains(&e) {
        return vel;
    }
    std::array::from_fn(|i| vel[i] + ((pos[i] - here[i]) * 2.0).clamp(-6.0, 6.0))
}

struct Known {
    e: Entity,
    id: u16,
    pos: [f32; 3],
    at: f64,
}

#[derive(Default)]
pub struct Tow {
    fleet: Fleet,
    hitched: Vec<Entity>,
    dropped: Vec<Entity>,
    known: Vec<Known>,
    pub me: Id,
    next: u16,
    look: Every,
    end: u8,
    told: Vec<(Entity, Entity)>,
}

const LET_GO_MS: f64 = 500.0;
const LET_GO_TIMES: u8 = 8;

impl Tow {
    pub fn stop(&mut self) {
        PULLED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.fleet.stop();
    }

    pub fn stop_from(&mut self, id: Id) {
        self.fleet.stop_from(id);
    }

    pub fn copies(&self) -> impl Iterator<Item = Entity> + '_ {
        self.fleet.copies().map(|c| c.1)
    }

    pub fn knows(&self, e: Entity) -> bool {
        self.fleet.has(e) || self.hitched.contains(&e) || self.dropped.contains(&e)
    }

    pub fn look(&mut self, now: f64, me: [f32; 3], car: Option<Entity>, not: &[Entity]) -> Option<Vec<u8>> {
        if !self.look.may(now, 100.0) {
            return None;
        }
        let id = self.me;
        self.known.retain(|k| sides::is_from(k.id, id));
        let car = car.filter(|c| game::alive(*c) && distance(game::position(*c), me) < AROUND);
        let is = car.map(behind).unwrap_or_default();
        let was = std::mem::replace(&mut self.hitched, is);
        for e in was {
            if !self.dropped.contains(&e) {
                self.dropped.push(e);
            }
        }
        let extra = self.dropped.len().saturating_sub(MOST);
        self.dropped.drain(..extra);
        self.dropped.retain(|e| !self.hitched.contains(e) && game::alive(*e) && distance(game::position(*e), me) < TOGETHER);
        let mine: Vec<Entity> = self.hitched.iter().copied().filter(|e| !not.contains(e) && !self.fleet.has(*e) && !game::train_model(game::model(*e))).collect();
        self.known.retain(|k| mine.contains(&k.e));
        let cars: Vec<Car> = mine.into_iter().map(|e| self.tell(now, e)).collect();
        if cars.is_empty() {
            self.end = self.end.checked_sub(1)?;
        } else {
            self.end = LET_GO_TIMES;
        }
        Some([TAG].into_iter().chain(Message::Traffic(Traffic { time: now as u32, cars }).encode()).collect())
    }

    fn tell(&mut self, now: f64, e: Entity) -> Car {
        let pos = places::position(e);
        let (id, vel) = match self.known.iter_mut().find(|k| k.e == e) {
            Some(k) => {
                let dt = ((now - k.at) / 1000.0).max(0.01) as f32;
                let vel = std::array::from_fn(|i| (pos[i] - k.pos[i]) / dt);
                (k.pos, k.at) = (pos, now);
                (k.id, if distance(vel, [0.0; 3]) < 150.0 { vel } else { [0.0; 3] })
            }
            None => {
                let known = &self.known;
                let id = sides::next_number(self.me, &mut self.next, |n| known.iter().any(|k| k.id == n));
                self.known.push(Known { e, id, pos, at: now });
                (id, [0.0; 3])
            }
        };
        Car { id, model: game::model(e), driver: 0, pos, rot: game::rotation(e), vel }
    }

    #[cfg(test)]
    pub fn hear(&mut self, now: f64, p: &[u8]) -> bool {
        self.hear_from(crate::link::HOST_ID, now, p)
    }

    pub fn hear_from(&mut self, from: Id, now: f64, p: &[u8]) -> bool {
        let Some((&TAG, rest)) = p.split_first() else { return false };
        if let Some(Message::Traffic(mut t)) = Message::decode(rest).filter(|m| matches!(m, Message::Traffic(t) if t.cars.len() <= MOST)) {
            t.cars.iter_mut().for_each(|c| c.driver = 0);
            self.fleet.hear_from(from, t, now);
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run(&mut self, now: f64, me: Entity, ahead: [f32; 3], mine: Option<Entity>, lorries: &[Entity], wait: bool, most: u32, keeps: bool, fleet: &mut Fleet, friends: &mut [(Id, &mut FriendCar)],
        away: &HashSet<Entity>, bin: &mut Bin) -> Vec<Entity> {
        self.take_over(fleet, friends);
        self.hand_on(now, keeps, fleet, friends, bin);
        self.fleet.not = fleet.copies().map(|c| c.1).chain(friends.iter().flat_map(|f| f.1.entity().into_iter().chain(f.1.left.iter().copied())))
            .chain(self.dropped.iter().copied()).chain(lorries.iter().copied()).collect();
        self.fleet.pulled = self.hitched.clone();
        self.fleet.run(now, me, ahead, mine, &[], wait, most, away, bin, None);
        self.apart(lorries);
        fleet.not = self.copies().chain(self.hitched.iter().copied()).collect();
        fleet.pulled = self.hitched.clone();
        std::mem::take(&mut self.fleet.gone)
    }

    fn take_over(&mut self, fleet: &mut Fleet, friends: &mut [(Id, &mut FriendCar)]) {
        for s in self.fleet.cars.values_mut().filter(|s| s.wheels.entity.is_none() && !s.wheels.busy()) {
            let same = |model: u64, e: Entity| model == s.car.model && !BORN.did(e) && game::alive(e) && distance(places::lately(e), s.car.pos) < SAME_SPOT;
            let street = fleet.cars.iter().find(|(_, f)| f.driver.is_none() && f.making.is_none() && f.wheels.entity.is_some_and(|e| same(f.car.model, e))).map(|f| *f.0);
            if let Some(f) = street.and_then(|id| fleet.cars.remove(&id)) {
                s.wheels = f.wheels;
            } else if let Some(e) = friends.iter().flat_map(|f| f.1.left.iter().copied()).find(|e| same(game::model(*e), *e)) {
                friends.iter_mut().for_each(|f| _ = f.1.left_here(e));
                s.wheels = Wheels { entity: Some(e), model: s.car.model, made_at: 1.0, ..Wheels::default() };
            }
        }
    }

    fn hand_on(&mut self, now: f64, keeps: bool, fleet: &mut Fleet, friends: &mut [(Id, &mut FriendCar)], bin: &mut Bin) {
        let speaks = |from: Id| now - self.fleet.sources[usize::from(from)].heard <= LET_GO_MS;
        let over = self.fleet.cars.iter().filter(|(_, s)| speaks(s.from) && now - s.heard > LET_GO_MS && s.wheels.entity.is_some_and(game::alive));
        for id in over.map(|s| *s.0).collect::<Vec<u16>>() {
            let car = &self.fleet.cars[&id].car;
            let street = fleet.cars.values_mut().find(|f| f.wheels.entity.is_none() && !f.wheels.busy() && f.car.model == car.model && distance(f.car.pos, car.pos) < SAME_SPOT);
            if street.is_none() && !keeps {
                continue;
            }
            let Shown { wheels, from, .. } = self.fleet.cars.remove(&id).expect("just seen");
            match street {
                Some(f) => (f.wheels, f.twin) = (wheels, None),
                None if wheels.made_at > 0.0 => {
                    let i = friends.iter().position(|f| f.0 == from).unwrap_or(0);
                    if let Some(f) = friends.get_mut(i) {
                        f.1.left.extend(wheels.entity);
                    } else {
                        wheels.entity.into_iter().for_each(|e| bin.add(e, true));
                    }
                }
                None => {}
            }
        }
    }

    fn apart(&mut self, lorries: &[Entity]) {
        self.told.retain(|(a, b)| game::alive(*a) && game::alive(*b));
        let all: Vec<Entity> = self.fleet.cars.values().filter(|s| s.wheels.fresh.is_none()).filter_map(|s| s.wheels.entity).chain(lorries.iter().copied()).filter(|e| game::alive(*e)).collect();
        *PULLED.lock().unwrap_or_else(|e| e.into_inner()) = if self.fleet.cars.is_empty() { Vec::new() } else { all.clone() };
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                if a != b && !self.told.contains(&(*a, *b)) && !self.told.contains(&(*b, *a)) && self.told.len() < 64 {
                    game::pass_through(*a, *b);
                    self.told.push((*a, *b));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
