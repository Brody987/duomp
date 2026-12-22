use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard};

use super::{Entity, f, unf, xy};

pub const BOAT: u64 = 90;

#[derive(Clone, Default)]
pub struct Thing {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub rot: [f32; 3],
    pub model: u64,
    pub car: bool,
    pub seats: [Entity; 9],
    pub on: Entity,
    pub spin: [f32; 3],
    pub hit: f64,
    pub dead: bool,
    pub anchored: bool,
    pub born: Option<f64>,
}

#[derive(Default)]
pub struct World {
    pub all: HashMap<Entity, Thing>,
    pub order: Vec<Entity>,
    pub me: Entity,
    pub calls: BTreeMap<&'static str, u32>,
    pub frame: u32,
    pub ms: f64,
    hi: u64,
    coming: HashMap<usize, f64>,
    gone: Vec<f64>,
    pub odd: BTreeMap<String, u32>,
}

impl World {
    fn check(&mut self, name: &'static str, e: Entity, args: &[u64]) {
        let mut odd = |what: &str| *self.odd.entry(format!("{name}: {what}")).or_default() += 1;
        let to = |a: &[u64]| [unf(a[2]), unf(a[2] >> 32), unf(a[3])];
        let moves = matches!(name, "SET_ENTITY_COORDS_NO_OFFSET" | "SET_ENTITY_ROTATION");
        if (moves || matches!(name, "SET_ENTITY_VELOCITY" | "SET_ENTITY_ANGULAR_VELOCITY")) && !to(args).iter().all(|v| v.is_finite()) {
            odd("not a number");
        }
        let order = ["SET_", "TASK_", "CLEAR_", "ACTIVATE_", "DELETE_"].iter().any(|s| name.starts_with(s));
        let Some(t) = self.all.get(&e) else {
            if order { odd("nobody there") }
            return;
        };
        if name == "CLEAR_PED_TASKS" && t.dead {
            odd("someone dead");
        }
        let delete = name == "DELETE_VEHICLE";
        if !t.car || !moves && !delete {
            return;
        }
        if t.hit > self.ms {
            odd("in the middle of a crash");
        }
        if moves && t.born.is_some_and(|b| self.ms - b < 190.0) {
            odd("just made");
        }
        if delete && t.seats.iter().any(|s| self.all.contains_key(s)) {
            odd("with someone in it");
        }
        let near = |p: [f32; 3]| (0..3).map(|i| (p[i] - to(args)[i]).powi(2)).sum::<f32>() < 1.9 * 1.9;
        if name == "SET_ENTITY_COORDS_NO_OFFSET" && self.all.iter().any(|(o, t)| *o != e && t.car && near(t.pos)) {
            odd("into another car");
        }
    }

    fn delete(&mut self, e: Entity) {
        let ms = self.ms;
        self.gone.retain(|t| ms - t < 100.0);
        self.gone.push(ms);
        if self.gone.len() > 3 {
            *self.odd.entry("more than three deleted in a tenth of a second".into()).or_default() += 1;
        }
        self.take(e);
    }

    fn take(&mut self, e: Entity) {
        self.all.remove(&e);
        self.order.retain(|o| *o != e);
        self.all.values_mut().for_each(|t| t.seats.iter_mut().filter(|s| **s == e).for_each(|s| *s = Entity::default()));
    }
}

thread_local!(static WORLD: RefCell<Option<World>> = const { RefCell::new(None) });
static ONE: Mutex<(u64, f64)> = Mutex::new((7_000_000, 1e6));

pub struct Game(MutexGuard<'static, (u64, f64)>, #[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Game {
    fn drop(&mut self) {
        let w = WORLD.with(|w| w.borrow_mut().take()).expect("a world");
        *self.0 = (w.hi, w.ms + 100_000.0);
    }
}

pub fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let one = ALONE.lock().unwrap_or_else(|e| e.into_inner());
    crate::cars::places::forget();
    one
}

pub fn start() -> Game {
    let alone = alone();
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    WORLD.with(|w| *w.borrow_mut() = Some(World { hi: one.0, ms: one.1, frame: one.1 as u32, ..World::default() }));
    let me = add(Thing::default());
    with(|w| w.me = me);
    Game(one, alone)
}

pub fn with<T>(f: impl FnOnce(&mut World) -> T) -> T {
    WORLD.with(|w| f(w.borrow_mut().as_mut().expect("a world")))
}
fn maybe<T>(f: impl FnOnce(&mut World) -> T) -> Option<T> {
    WORLD.with(|w| w.borrow_mut().as_mut().map(f))
}

pub fn add(t: Thing) -> Entity {
    with(|w| {
        w.hi += 1;
        let e = Entity { lo: 77, hi: w.hi };
        w.all.insert(e, t);
        w.order.push(e);
        e
    })
}
pub fn remove(e: Entity) {
    with(|w| w.take(e));
}
pub fn step(ms: f64) {
    with(|w| {
        (w.ms, w.frame) = (w.ms + ms, w.frame + 1);
        for t in w.all.values_mut() {
            t.pos = std::array::from_fn(|i| t.pos[i] + t.vel[i] * ms as f32 / 1000.0);
            t.rot = std::array::from_fn(|i| t.rot[i] + t.spin[i] * ms as f32 / 1000.0);
        }
    });
}
pub fn asked() -> u32 {
    with(|w| std::mem::take(&mut w.calls).values().sum())
}
pub fn often(name: &str) -> u32 {
    with(|w| w.calls.get(name).copied().unwrap_or(0))
}
pub fn time() -> Option<(u32, f64)> {
    maybe(|w| (w.frame, w.ms))
}

pub fn exists() -> Option<bool> {
    maybe(|_| true)
}
pub fn list(cars: bool) -> Option<Vec<Entity>> {
    maybe(|w| {
        *w.calls.entry(if cars { "all cars" } else { "all people" }).or_default() += 1;
        w.order.iter().copied().filter(|e| w.all[e].car == cars).collect()
    })
}

pub fn make(which: usize, car: bool, model: u64, pos: [f32; 3], heading: f32) -> Option<Entity> {
    let ready = with(|w| {
        let ms = w.ms;
        let at = *w.coming.entry(which).or_insert(ms + 100.0 + (w.hi % 11) as f64 * 10.0);
        (ms >= at).then(|| {
            w.coming.remove(&which);
            *w.calls.entry("made").or_default() += 1;
            ms
        })
    })?;
    Some(add(Thing { pos, car, model, rot: [0.0, 0.0, heading], born: Some(ready), ..Thing::default() }))
}

pub fn call(name: &'static str, args: &[u64]) -> Option<[u64; 2]> {
    maybe(|w| {
        *w.calls.entry(name).or_default() += 1;
        let cells = |e: Entity| [e.lo, e.hi];
        if name == "PLAYER_PED_ID" {
            return cells(w.me);
        }
        match name {
            "HAS_MODEL_LOADED" | "IS_MODEL_IN_CDIMAGE" | "VI_COOP_REQUEST_PED_REMOVAL_CONTEXT" => return [1, 0],
            "IS_MODEL_A_VEHICLE" => return [(args[0] < 100).into(), 0],
            "IS_THIS_MODEL_A_BOAT" => return [(args[0] == BOAT).into(), 0],
            "GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS" => return [3, 0],
            "DELETE_VEHICLE" | "DELETE_PED" | "SET_ENTITY_AS_NO_LONGER_NEEDED" => {
                // SAFETY: the mod hands over an entity of its own.
                let e = unsafe { *(args[0] as *const Entity) };
                w.check(name, e, args);
                if name.starts_with("DELETE") { w.delete(e) } else { w.all.entry(e).and_modify(|t| t.born = None); }
                return [0; 2];
            }
            _ => {}
        }
        let of = Entity { lo: args.first().copied().unwrap_or(0), hi: args.get(1).copied().unwrap_or(0) };
        w.check(name, of, args);
        let sits = match name {
            "IS_PED_IN_ANY_VEHICLE" | "GET_VEHICLE_PED_IS_USING" => w.all.iter().find(|(_, t)| t.seats.contains(&of)).map(|(e, _)| *e),
            "SET_PED_INTO_VEHICLE" => {
                let car = Entity { lo: args[2], hi: args[3] };
                w.all.values_mut().for_each(|t| t.seats.iter_mut().filter(|s| **s == of).for_each(|s| *s = Entity::default()));
                if let Some(t) = w.all.get_mut(&car) { t.seats[(args[4] as i64 + 1) as usize] = of }
                return [0; 2];
            }
            _ => None,
        };
        let ms = w.ms;
        let Some(t) = w.all.get_mut(&of) else { return [0; 2] };
        let place = |p: [f32; 3]| [xy(p), f(p[2])];
        let given = |a: &[u64]| [unf(a[2]), unf(a[2] >> 32), unf(a[3])];
        match name {
            "DOES_ENTITY_EXIST" => [1, 0],
            "GET_ENTITY_COORDS" => place(t.pos),
            "GET_ENTITY_ROTATION" => place(t.rot),
            "GET_ENTITY_MODEL" => [t.model, 0],
            "GET_ENTITY_SPEED" => [f(t.vel.iter().map(|v| v * v).sum::<f32>().sqrt()), 0],
            "GET_PED_IN_VEHICLE_SEAT" => cells(t.seats[(args[2] as i64 + 1) as usize]),
            "GET_ENTITY_ATTACHED_TO" => cells(t.on),
            "IS_ENTITY_A_PED" => [(!t.car).into(), 0],
            "IS_ENTITY_ATTACHED" => [(t.on != Entity::default()).into(), 0],
            "IS_PED_IN_ANY_VEHICLE" => [sits.is_some().into(), 0],
            "GET_VEHICLE_PED_IS_USING" => cells(sits.unwrap_or_default()),
            "SET_ENTITY_COORDS_NO_OFFSET" => { t.pos = given(args); [0; 2] }
            "SET_ENTITY_VELOCITY" => {
                t.vel = if t.anchored { [0.0; 3] } else { given(args) };
                t.anchored |= t.model == BOAT && t.vel == [0.0; 3];
                [0; 2]
            }
            "SET_BOAT_ANCHOR" => { t.anchored = args[2] != 0; [0; 2] }
            "SET_ENTITY_ROTATION" => { (t.rot, t.spin) = (given(args), [0.0; 3]); [0; 2] }
            "SET_ENTITY_ANGULAR_VELOCITY" => { t.spin = given(args); [0; 2] }
            "HAS_ENTITY_COLLIDED_WITH_ANYTHING" => [(t.hit > ms).into(), 0],
            "IS_ENTITY_DEAD" => [t.dead.into(), 0],
            "DOES_ENTITY_BELONG_TO_THIS_SCRIPT" => [t.born.is_some().into(), 0],
            _ => [0; 2],
        }
    })
}
