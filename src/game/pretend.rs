use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard};

use super::{Entity, f, unf, xy};

#[derive(Clone, Default)]
pub struct Thing {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub rot: [f32; 3],
    pub model: u64,
    pub car: bool,
    pub seats: [Entity; 9],
    pub on: Entity,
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
}

thread_local!(static WORLD: RefCell<Option<World>> = const { RefCell::new(None) });
static ONE: Mutex<(u64, f64)> = Mutex::new((7_000_000, 1e6));

pub struct Game(MutexGuard<'static, (u64, f64)>);

impl Drop for Game {
    fn drop(&mut self) {
        let w = WORLD.with(|w| w.borrow_mut().take()).expect("a world");
        *self.0 = (w.hi, w.ms + 100_000.0);
    }
}

pub fn start() -> Game {
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    WORLD.with(|w| *w.borrow_mut() = Some(World { hi: one.0, ms: one.1, frame: one.1 as u32, ..World::default() }));
    let me = add(Thing::default());
    with(|w| w.me = me);
    Game(one)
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
    with(|w| {
        w.all.remove(&e);
        w.order.retain(|o| *o != e);
    });
}
pub fn step(ms: f64) {
    with(|w| {
        (w.ms, w.frame) = (w.ms + ms, w.frame + 1);
        for t in w.all.values_mut() {
            t.pos = std::array::from_fn(|i| t.pos[i] + t.vel[i] * ms as f32 / 1000.0);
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

pub fn call(name: &'static str, args: &[u64]) -> Option<[u64; 2]> {
    maybe(|w| {
        *w.calls.entry(name).or_default() += 1;
        let cells = |e: Entity| [e.lo, e.hi];
        if name == "PLAYER_PED_ID" {
            return cells(w.me);
        }
        let of = Entity { lo: args.first().copied().unwrap_or(0), hi: args.get(1).copied().unwrap_or(0) };
        let sits = w.all.iter().find(|(_, t)| t.seats.contains(&of)).map(|(e, _)| *e);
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
            "IS_ENTITY_ATTACHED" => [(t.on != Entity::default()).into(), 0],
            "IS_PED_IN_ANY_VEHICLE" => [sits.is_some().into(), 0],
            "GET_VEHICLE_PED_IS_USING" => cells(sits.unwrap_or_default()),
            "SET_ENTITY_COORDS_NO_OFFSET" => { t.pos = given(args); [0; 2] }
            "SET_ENTITY_VELOCITY" => { t.vel = given(args); [0; 2] }
            _ => [0; 2],
        }
    })
}
