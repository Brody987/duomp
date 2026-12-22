use std::ffi::{CString, c_char, c_void};
use std::sync::OnceLock;

use windows_sys::Win32::System::{Diagnostics::Debug::ReadProcessMemory, Threading::GetCurrentProcess};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Entity {
    pub lo: u64,
    pub hi: u64,
}

impl Entity {
    pub fn some(self) -> Option<Entity> {
        (self.lo != 0 || self.hi != 0).then_some(self)
    }
}

#[repr(C)]
pub struct Api {
    size: u32,
    major: u16,
    minor: u16,
    log: unsafe extern "C" fn(*const c_char),
    game_name: *const c_void,
    game_build: unsafe extern "C" fn() -> u32,
    is_blocked: *const c_void,
    script_register: *const c_void,
    module_unregister: *const c_void,
    script_wait: *const c_void,
    native_init: unsafe extern "C" fn(u64),
    native_push64: unsafe extern "C" fn(u64),
    native_call: unsafe extern "C" fn() -> *const u64,
    global_ptr: *const c_void,
    keyboard_register: unsafe extern "C" fn(KeyFn, *mut c_void) -> i32,
    tick_register: unsafe extern "C" fn(*const c_void, TickFn, *mut c_void) -> i32,
    world_get_all: unsafe extern "C" fn(u32, *mut Entity, i32) -> i32,
    entity_ptr: *const c_void,
    static_ptr: *const c_void,
    present_register: *const c_void,
    present_unregister: *const c_void,
    native_exists: unsafe extern "C" fn(u64) -> i32,
    script_function_call: unsafe extern "C" fn(u32, u32, *const u64, u32, *mut u64, u32) -> i32,
    script_object_pin: unsafe extern "C" fn(u64, *mut u64) -> i32,
    script_object_unpin: unsafe extern "C" fn(u64) -> i32,
}
// SAFETY: a table of functions that never changes once handed over.
unsafe impl Send for Api {}
// SAFETY: as above.
unsafe impl Sync for Api {}

pub type KeyFn = unsafe extern "C" fn(u32, i32, *mut c_void);
pub type TickFn = unsafe extern "C" fn(*mut c_void);

pub const BUILD: u32 = 1_794_606_036;
static API: OnceLock<&'static Api> = OnceLock::new();

fn api() -> &'static Api {
    API.get().expect("the hook handed over its table")
}

/// # Safety
/// `table` is what the hook passed to `shvi_plugin_load`.
pub unsafe fn start(table: *const Api, tick: TickFn, key: KeyFn) -> Result<(), String> {
    // SAFETY: the hook's table, alive for the whole run; its header is checked before the rest.
    let api: &'static Api = unsafe { table.as_ref() }.ok_or("no function table")?;
    if api.major != 1 || (api.size as usize) < size_of::<Api>() {
        return Err("an unsupported script hook version".into());
    }
    // SAFETY: the table is whole.
    let build = unsafe { (api.game_build)() };
    if build != BUILD {
        return Err(format!("an unsupported game version ({build})"));
    }
    let _ = API.set(api);
    let missing: Vec<&str> = NEEDED.iter().copied().filter(|n| !exists(n)).collect();
    if !missing.is_empty() {
        return Err(format!("the script hook lacks {}", missing.join(", ")));
    }
    // SAFETY: both callbacks live as long as this module, which is never unloaded.
    let ok = unsafe {
        (api.tick_register)(tick as *const c_void, tick, std::ptr::null_mut()) == 0
            && (api.keyboard_register)(key, std::ptr::null_mut()) == 0
    };
    if ok { Ok(()) } else { Err("the script hook refused it".into()) }
}

pub fn log(text: &str) {
    if let Ok(text) = CString::new(text) {
        // SAFETY: a C string, copied by the hook.
        unsafe { (api().log)(text.as_ptr()) }
    }
}

pub const fn hash(name: &str) -> u64 {
    let (b, mut h, mut i) = (name.as_bytes(), 0u32, 0);
    while i < b.len() {
        h = h.wrapping_add(b[i].to_ascii_lowercase() as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    0x5649_0000_0000_0000 | h as u64
}

#[repr(C, align(16))]
pub struct Aligned(pub [u64; 2]);

pub fn exists(name: &str) -> bool {
    // SAFETY: a query the hook answers for any hash.
    unsafe { (api().native_exists)(hash(name)) != 0 }
}

pub fn call(name: &'static str, args: &[u64]) -> [u64; 2] {
    #[cfg(feature = "dev")]
    {
        if crate::dev::skipped(name) {
            return [0; 2];
        }
        crate::dev::chain("before", name);
        let r = call_it(name, args);
        crate::dev::chain("after", name);
        return r;
    }
    #[cfg(not(feature = "dev"))]
    call_it(name, args)
}

static BROKE: std::sync::Mutex<[&str; 16]> = std::sync::Mutex::new([""; 16]);
static ANY_BROKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn broke(name: &'static str) -> bool {
    let Ok(mut all) = BROKE.try_lock() else { return false };
    if all.contains(&name) {
        return false;
    }
    let Some(free) = all.iter_mut().find(|n| n.is_empty()) else { return false };
    *free = name;
    ANY_BROKE.store(true, std::sync::atomic::Ordering::Relaxed);
    JUST_BROKE.store(true, std::sync::atomic::Ordering::Relaxed);
    true
}
pub static ROUNDS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[allow(dead_code)]
pub fn watch_faults() {
    use windows_sys::Win32::System::Diagnostics::Debug::AddVectoredExceptionHandler;
    // SAFETY: the handler only looks at what it is given, and says a name.
    unsafe { AddVectoredExceptionHandler(0, Some(fault)) };
}

unsafe extern "system" fn fault(info: *mut windows_sys::Win32::System::Diagnostics::Debug::EXCEPTION_POINTERS) -> i32 {
    // SAFETY: the system hands a valid record; the other is a plain question.
    let (code, here) = unsafe { ((*(*info).ExceptionRecord).ExceptionCode as u32, windows_sys::Win32::System::Threading::GetCurrentThreadId()) };
    if matches!(code, 0xC000_0005 | 0xC000_001D | 0xC000_0096 | 0xC000_0094) && here == ROUNDS.load(std::sync::atomic::Ordering::Relaxed)
        && let Ok(last) = LAST.try_lock().map(|l| *l)
        && last.1
    {
        broke(last.0);
    }
    0 // EXCEPTION_CONTINUE_SEARCH: whatever would have happened still does.
}
static JUST_BROKE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn is_broken(name: &str) -> bool {
    ANY_BROKE.load(std::sync::atomic::Ordering::Relaxed) && BROKE.lock().unwrap_or_else(|e| e.into_inner()).contains(&name)
}

fn call_it(name: &'static str, args: &[u64]) -> [u64; 2] {
    if is_broken(name) {
        return [0; 2];
    }
    let new = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(name);
    if new && let Some(log) = LOG.get() {
        log(&format!("first {name}"));
    }
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = (name, true);
    let r = run(name, args);
    if JUST_BROKE.swap(false, std::sync::atomic::Ordering::Relaxed) {
        note(&format!("{name} broke: {}", crate::world::free_scripts_lock()));
    }
    LAST.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
    r
}

static KNOWN: std::sync::Mutex<std::collections::BTreeSet<&str>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
pub static LOG: std::sync::OnceLock<crate::link::Log> = std::sync::OnceLock::new();

pub static LAST: std::sync::Mutex<(&str, bool)> = std::sync::Mutex::new(("none", false));

fn run(name: &str, args: &[u64]) -> [u64; 2] {
    // SAFETY: the hook checks the name; the argument layouts follow this build's native table.
    unsafe {
        (api().native_init)(hash(name));
        for a in args {
            (api().native_push64)(*a);
        }
        let r = (api().native_call)();
        if r.is_null() { [0; 2] } else { [*r, *r.add(1)] }
    }
}

const NEEDED: &[&str] = &[
    "PLAYER_PED_ID", "GET_ENTITY_COORDS", "GET_ENTITY_HEADING", "GET_ENTITY_MODEL", "GET_ENTITY_HEALTH",
    "DOES_ENTITY_EXIST", "IS_ENTITY_DEAD", "IS_PED_IN_ANY_VEHICLE", "IS_PED_JUMPING",
    "SET_ENTITY_COORDS_NO_OFFSET", "SET_ENTITY_HEADING", "SET_ENTITY_VISIBLE", "SET_ENTITY_COLLISION",
    "SET_ENTITY_INVINCIBLE", "SET_ENTITY_NO_COLLISION_ENTITY", "REQUEST_MODEL", "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", "SET_PED_KEEP_TASK",
    "TASK_GO_TO_COORD_ANY_MEANS", "TASK_STAND_STILL", "TASK_JUMP", "SET_PED_DESIRED_HEADING",
    "SET_PED_DESIRED_MOVE_BLEND_RATIO", "SET_PED_MOVE_RATE_OVERRIDE", "GET_CLOCK_HOURS", "GET_CLOCK_MINUTES",
    "GET_CLOCK_SECONDS", "SET_CLOCK_TIME", "GET_SCREEN_COORD_FROM_WORLD_COORD", "REQUEST_COLLISION_AT_COORD",
    "GET_PED_RELATIONSHIP_GROUP_HASH", "SET_PED_RELATIONSHIP_GROUP_HASH", "IS_SCREEN_FADED_IN", "GET_VEHICLE_PED_IS_USING",
    "GET_PED_IN_VEHICLE_SEAT", "IS_VEHICLE_SEAT_FREE", "SET_PED_INTO_VEHICLE", "TASK_WARP_PED_INTO_VEHICLE", "TASK_LEAVE_VEHICLE", "CLEAR_PED_TASKS",
    "GET_ENTITY_ROTATION", "SET_ENTITY_ROTATION", "SET_ENTITY_VELOCITY", "SET_VEHICLE_ENGINE_ON", "DELETE_VEHICLE", "DELETE_PED",
    "SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME",
    "SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "SET_ENTITY_AS_NO_LONGER_NEEDED",
    "VI_COOP_REQUEST_PED_REMOVAL_CONTEXT",
    "UI_DRAW_RECT", "UI_DRAW_TEXT",
];

pub fn f(v: f32) -> u64 {
    u64::from(v.to_bits())
}
pub fn unf(v: u64) -> f32 {
    f32::from_bits(v as u32)
}
pub fn xy(p: [f32; 3]) -> u64 {
    f(p[0]) | f(p[1]) << 32
}
pub fn yes(r: [u64; 2]) -> bool {
    r[0] & 0xFF != 0
}

pub fn player() -> Option<Entity> {
    let r = call("PLAYER_PED_ID", &[]);
    Entity { lo: r[0], hi: r[1] }.some()
}
pub fn alive(e: Entity) -> bool {
    yes(call("DOES_ENTITY_EXIST", &[e.lo, e.hi]))
}
pub fn position(e: Entity) -> [f32; 3] {
    let r = call("GET_ENTITY_COORDS", &[e.lo, e.hi, 1]);
    [unf(r[0]), unf(r[0] >> 32), unf(r[1])]
}
pub fn heading(e: Entity) -> f32 {
    unf(call("GET_ENTITY_HEADING", &[e.lo, e.hi])[0])
}
pub fn model(e: Entity) -> u64 {
    call("GET_ENTITY_MODEL", &[e.lo, e.hi])[0]
}
pub fn health(e: Entity) -> u16 {
    (call("GET_ENTITY_HEALTH", &[e.lo, e.hi])[0] as i32).clamp(0, 65535) as u16
}
pub fn dead(e: Entity) -> bool {
    yes(call("IS_ENTITY_DEAD", &[e.lo, e.hi]))
}
pub fn in_vehicle(e: Entity) -> bool {
    yes(call("IS_PED_IN_ANY_VEHICLE", &[e.lo, e.hi, 0, 0, 0]))
}
pub fn jumping(e: Entity) -> bool {
    yes(call("IS_PED_JUMPING", &[e.lo, e.hi]))
}
pub fn screen_ready() -> bool {
    yes(call("IS_SCREEN_FADED_IN", &[]))
}

pub fn switching() -> bool {
    exists("IS_PLAYER_SWITCH_IN_PROGRESS") && yes(call("IS_PLAYER_SWITCH_IN_PROGRESS", &[]))
}

pub fn place(e: Entity, p: [f32; 3]) {
    if entering(e).is_some() {
        return;
    }
    static LATELY: std::sync::Mutex<Vec<(Entity, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    {
        let mut lately = LATELY.lock().unwrap_or_else(|e| e.into_inner());
        lately.retain(|l| l.1.elapsed().as_millis() < 400);
        if lately.iter().any(|l| l.0 == e) {
            return;
        }
        lately.push((e, std::time::Instant::now()));
    }
    when_still(e, "SET_ENTITY_COORDS_NO_OFFSET", &[e.lo, e.hi, xy(p), f(p[2]), 1, 0, 0, f(-1.0)]);
}

struct Held {
    of: Entity,
    name: &'static str,
    with: Vec<u64>,
    since: std::time::Instant,
}
static HELD: std::sync::Mutex<Vec<Held>> = std::sync::Mutex::new(Vec::new());
pub static WAITS: [std::sync::atomic::AtomicU32; 3] = [const { std::sync::atomic::AtomicU32::new(0) }; 3];
const HELD_MS: u128 = 2000;

pub fn still(e: Entity) -> bool {
    !crate::world::physics_at_work() && !crate::world::moves_at_work(e)
}

const INTO: &[&str] = &["SET_PED_INTO_VEHICLE", "TASK_WARP_PED_INTO_VEHICLE"];
const OUT: &[&str] = &["TASK_LEAVE_VEHICLE"];

fn take_back(held: &mut Vec<Held>, of: Entity, names: &[&str]) {
    held.retain(|h| h.of != of || !names.is_empty() && !names.contains(&h.name));
}
fn forget(of: Entity, names: &[&str]) {
    take_back(&mut HELD.lock().unwrap_or_else(|e| e.into_inner()), of, names);
}

fn when_still(of: Entity, name: &'static str, with: &[u64]) {
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    let since = held.iter().find(|h| h.of == of && h.name == name).map_or_else(std::time::Instant::now, |h| h.since);
    held.retain(|h| h.of != of || h.name != name);
    let waits = held.iter().any(|h| h.of == of) || !still(of);
    WAITS[usize::from(waits)].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if waits {
        held.push(Held { of, name, with: with.to_vec(), since });
    } else {
        drop(held);
        call(name, with);
    }
}

pub fn held_calls() {
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if held.is_empty() {
        return;
    }
    let mut blocked: Vec<Entity> = Vec::new();
    let mut go = Vec::new();
    held.retain(|h| {
        if h.since.elapsed().as_millis() > HELD_MS || !alive(h.of) {
            WAITS[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return false;
        }
        if blocked.contains(&h.of) || !still(h.of) {
            blocked.push(h.of);
            return true;
        }
        blocked.push(h.of);
        go.push((h.of, h.name, h.with.clone()));
        false
    });
    drop(held);
    for (of, name, with) in go {
        if INTO.contains(&name) && !(can_sit(of, Entity { lo: with[2], hi: with[3] }, with[4] as i32) && !down(of)) {
            continue;
        }
        if OUT.contains(&name) && with.len() > 3 && !alive(Entity { lo: with[2], hi: with[3] }) {
            continue;
        }
        call(name, &with);
    }
}
pub fn face(e: Entity, heading: f32) {
    static LATELY: Seldom = Seldom(std::sync::Mutex::new(Vec::new()), 100);
    if !LATELY.may(e) {
        return;
    }
    call("SET_ENTITY_HEADING", &[e.lo, e.hi, f(heading)]);
}
pub fn load_ground(p: [f32; 3]) {
    call("REQUEST_COLLISION_AT_COORD", &[xy(p), f(p[2])]);
}
pub fn show(e: Entity, on: bool) {
    call("SET_ENTITY_VISIBLE", &[e.lo, e.hi, on.into()]);
    call("SET_ENTITY_COLLISION", &[e.lo, e.hi, on.into(), 0, 0]);
}

pub fn pass_through(e: Entity, other: Entity) {
    call("SET_ENTITY_NO_COLLISION_ENTITY", &[e.lo, e.hi, other.lo, other.hi, 0]);
}

pub fn tame(e: Entity, player: Entity) {
    call("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", &[e.lo, e.hi, 1]);
    lawless(e);
    call("SET_PED_KEEP_TASK", &[e.lo, e.hi, 1]);
    call("SET_ENTITY_INVINCIBLE", &[e.lo, e.hi, 1]);
    let group = call("GET_PED_RELATIONSHIP_GROUP_HASH", &[player.lo, player.hi])[0] & 0xFFFF_FFFF;
    if group != 0 {
        call("SET_PED_RELATIONSHIP_GROUP_HASH", &[e.lo, e.hi, group]);
    }
}

#[allow(dead_code)]
pub fn falling(e: Entity) -> bool {
    ask("IS_PED_FALLING", e, false)
}

pub fn gait(e: Entity) -> u8 {
    if ask("IS_PED_SPRINTING", e, false) { 3 } else if ask("IS_PED_RUNNING", e, false) { 2 } else if ask("IS_PED_WALKING", e, false) { 1 } else { 0 }
}
/// Straight towards a point far ahead at a gait (1 to 3): the game runs the legs, and as the point is
/// never reached it never slows down or turns round (FasterMP's walk.rs, go_straight; GPL-3.0-or-later).
/// The argument block as FasterMP packs it: the point, the gait, no time limit, a 0.25 m slide, no heading.
pub fn go_straight(e: Entity, to: [f32; 3], gait: f32) -> bool {
    if !still(e) || in_vehicle(e) || down(e) || !to.iter().all(|v| v.is_finite()) {
        return false;
    }
    let pair = |lo: f32, hi: u32| u64::from(lo.to_bits()) | u64::from(hi) << 32;
    ordered(e);
    call("TASK_GO_STRAIGHT_TO_COORD", &[e.lo, e.hi, xy(to), f(to[2]), pair(gait.clamp(1.0, 3.0), u32::MAX), u64::from(0.25f32.to_bits()) << 32, f(40000.0), 0, 0, 0, 0, 0]);
    true
}
/// Takes a map blip away; whether it is gone. Only in a round on a script thread that may own things,
/// as blips are made, and only one that still exists: removed from anywhere else the game faulted
/// (game+5e5331d, twice in the 0.2.47 race test). FasterMP checks it exists first too.
pub fn remove_blip(b: i32) -> bool {
    #[repr(C, align(16))]
    struct Held([u64; 2]);
    if !owns_things() {
        return false;
    }
    if !yes(call("DOES_BLIP_EXIST", &[b as u32 as u64])) {
        return true;
    }
    let mut h = Held([b as u32 as u64, 0]);
    call("REMOVE_BLIP", &[h.0.as_mut_ptr() as u64]);
    true
}
/// What the game's own `_CREATE_MARKER` is handed, 8 bytes past a 16-byte boundary as it reads it: a
/// pointer to the kind's table, then its fields from +8 on. This is the race checkpoint: the place, the
/// finish flag (+18h), no trigger of its own (+19h: with one the game takes it away when reached), the
/// beam (+1Ah). Layout and meaning from FasterMP's script_markers.rs (GPL-3.0-or-later).
#[repr(C, align(16))]
struct Beam {
    before: u64,
    table: u64,
    at: [f32; 4],
    flags: [u8; 4],
    rest: [u8; 0x54],
}
const CREATE_MARKER: &str = "_0x3EE3A8EDB00C611A";
const REMOVE_MARKER: &str = "_0xAD5DE3C4D6CD6A2C";

fn beam(table: &[u64; 3], at: [f32; 3], finish: bool) -> Beam {
    Beam { before: 0, table: table.as_ptr() as u64, at: [at[0], at[1], at[2], 0.0], flags: [finish.into(), 1, 1, 0], rest: [0; 0x54] }
}

pub fn add_checkpoint(at: [f32; 3], finish: bool) -> Option<i32> {
    if !exists(CREATE_MARKER) || !exists(REMOVE_MARKER) {
        return None;
    }
    let table = [0u64, 0, 0xE13A_804E_0E7E_7522];
    let b = beam(&table, at, finish);
    let made = call(CREATE_MARKER, &[(&raw const b.table) as u64])[0] as i32;
    (made != 0).then_some(made)
}
pub fn remove_checkpoint(m: i32) -> bool {
    if !owns_things() {
        return false;
    }
    call(REMOVE_MARKER, &[m as u32 as u64]);
    true
}
pub fn achieve_heading(e: Entity, heading: f32) {
    call("TASK_ACHIEVE_HEADING", &[e.lo, e.hi, f(heading), 1000]);
}
pub fn walk(e: Entity, to: [f32; 3], pace: f32) -> bool {
    if !still(e) || in_vehicle(e) || !steady(e) { return false }
    ordered(e);
    call("TASK_GO_TO_COORD_ANY_MEANS", &[e.lo, e.hi, xy(to), f(to[2]), f(pace), 0, 0, 0, 0, 0]);
    true
}
pub fn steer(e: Entity, heading: f32, pace: f32, rate: f32) {
    call("SET_PED_DESIRED_HEADING", &[e.lo, e.hi, f(heading)]);
    call("SET_PED_DESIRED_MOVE_BLEND_RATIO", &[e.lo, e.hi, f(pace)]);
    call("SET_PED_MOVE_RATE_OVERRIDE", &[e.lo, e.hi, f(rate)]);
}
pub fn ordered(e: Entity) {
    forget(e, &["CLEAR_PED_TASKS"]);
}
pub fn stand(e: Entity) {
    ordered(e);
    call("TASK_STAND_STILL", &[e.lo, e.hi, -1i64 as u64]);
}
pub fn jump(e: Entity) {
    ordered(e);
    call("TASK_JUMP", &[e.lo, e.hi, 0]);
}

pub const DRIVER: i32 = -1;

pub fn ride(e: Entity) -> Option<(Entity, i32)> {
    if !in_vehicle(e) {
        return None;
    }
    let r = call("GET_VEHICLE_PED_IS_USING", &[e.lo, e.hi, 0]);
    let car = Entity { lo: r[0], hi: r[1] }.some()?;
    (DRIVER..8).find(|s| in_seat(car, *s) == Some(e)).map(|s| (car, s))
}
pub fn in_seat(car: Entity, seat: i32) -> Option<Entity> {
    let r = call("GET_PED_IN_VEHICLE_SEAT", &[car.lo, car.hi, seat as i64 as u64]);
    Entity { lo: r[0], hi: r[1] }.some()
}
pub fn seat_free(car: Entity, seat: i32) -> bool {
    in_seat(car, seat).is_none() && yes(call("IS_VEHICLE_SEAT_FREE", &[car.lo, car.hi, seat as i64 as u64]))
}
pub fn entering(e: Entity) -> Option<(Entity, i32)> {
    if !exists("GET_VEHICLE_PED_IS_ENTERING") || !exists("GET_SEAT_PED_IS_TRYING_TO_ENTER") {
        return None;
    }
    let r = call("GET_VEHICLE_PED_IS_ENTERING", &[e.lo, e.hi, 0]);
    let car = Entity { lo: r[0], hi: r[1] }.some().filter(|c| alive(*c))?;
    let seat = call("GET_SEAT_PED_IS_TRYING_TO_ENTER", &[e.lo, e.hi])[0] as i32;
    Some((car, if (DRIVER..8).contains(&seat) { seat } else { DRIVER }))
}
pub fn pulls_out(e: Entity, other: Entity) -> bool {
    ask("IS_PED_JACKING", e, false) && alive(other) && ask("IS_PED_BEING_JACKED", other, false)
}
fn has_seat(seat: i32, passengers: Option<i32>) -> bool {
    seat == DRIVER || (0..passengers.map_or(8, |n| n.clamp(0, 16))).contains(&seat)
}
fn can_sit(e: Entity, car: Entity, seat: i32) -> bool {
    let passengers = || exists("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS").then(|| call("GET_VEHICLE_MAX_NUMBER_OF_PASSENGERS", &[car.lo, car.hi])[0] as i32);
    let ok = alive(car) && has_seat(seat, passengers()) && in_seat(car, seat).is_none_or(|p| p == e);
    static TOLD: Seldom = Seldom(std::sync::Mutex::new(Vec::new()), 5000);
    if !ok && TOLD.may(car) {
        note(&format!("seats: seat {seat} isn't there or is taken: not put into it"));
    }
    ok
}
pub fn sit(e: Entity, car: Entity, seat: i32) {
    if !can_sit(e, car, seat) {
        return;
    }
    forget(e, OUT);
    when_still(e, "SET_PED_INTO_VEHICLE", &[e.lo, e.hi, car.lo, car.hi, seat as i64 as u64]);
}
pub fn attacker(e: Entity, player: Entity, friend: Option<Entity>) -> Option<(u64, u32)> {
    let at = |t: Entity| ask2("IS_PED_IN_COMBAT", e, t);
    if !at(player) && !friend.is_some_and(at) {
        return None;
    }
    let group = call("GET_PED_RELATIONSHIP_GROUP_HASH", &[e.lo, e.hi])[0] & 0xFFFF_FFFF;
    let was = if exists("GET_RELATIONSHIP_BETWEEN_PEDS") { call("GET_RELATIONSHIP_BETWEEN_PEDS", &[e.lo, e.hi, player.lo, player.hi])[0] as u32 } else { 3 };
    (group != 0).then_some((group, was))
}
fn ask2(what: &'static str, a: Entity, b: Entity) -> bool {
    exists(what) && yes(call(what, &[a.lo, a.hi, b.lo, b.hi]))
}
pub fn group(e: Entity) -> u64 {
    call("GET_PED_RELATIONSHIP_GROUP_HASH", &[e.lo, e.hi])[0] & 0xFFFF_FFFF
}
pub fn peace(me: Entity, group: u64, how: u32, on: bool) {
    let mine = self::group(me);
    if group == mine {
        return;
    }
    tell("SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP", &[me.lo, me.hi, (!on).into(), group]);
    tell("SET_RELATIONSHIP_BETWEEN_GROUPS", &[how.into(), group, mine]);
    tell("SET_RELATIONSHIP_BETWEEN_GROUPS", &[how.into(), mine, group]);
}
pub fn only_driver(car: Entity, who: Option<Entity>) {
    let who = who.unwrap_or_default();
    tell("SET_VEHICLE_EXCLUSIVE_DRIVER", &[car.lo, car.hi, who.lo, who.hi, 0]);
}
pub fn wanted(me: Entity) -> u8 {
    if !exists("GET_PLAYER_WANTED_LEVEL") {
        return 0;
    }
    (call("GET_PLAYER_WANTED_LEVEL", &[me.lo, me.hi])[0] as i32).clamp(0, 6) as u8
}
pub fn raise_wanted(me: Entity, stars: u8) {
    tell("VI_RAISE_PLAYER_WANTED_LEVEL", &[me.lo, me.hi, stars.min(5).into()]);
}
pub fn clear_wanted(me: Entity) {
    tell("CLEAR_PLAYER_WANTED_LEVEL", &[me.lo, me.hi]);
}
pub fn police(e: Entity) -> bool {
    group(e) == hash("COP") & 0xFFFF_FFFF
}
/// A copy made here never acts as this game's police: a police model brings the game's law duties with
/// it (answering crimes, arresting), which would run it over the mod's orders (Kerosene's finding).
pub fn lawless(e: Entity) {
    tell("_SET_PED_LAW_BEHAVIOUR", &[e.lo, e.hi, 0]);
}
/// The street's people: in the group the player is liked by, guards walked after the player, and left in
/// their own they went on shooting (FasterMP, npcs.rs, 2026-12-18).
const STREET: u64 = 0x7669_4550;
pub fn stand_down(e: Entity, group: u64, on: bool) -> bool {
    let join = |g: u64| call("SET_PED_RELATIONSHIP_GROUP_HASH", &[e.lo, e.hi, g]);
    join(if on { STREET } else { group });
    if on && self::group(e) != STREET {
        join(group);
        return false;
    }
    call("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", &[e.lo, e.hi, on.into()]);
    if on && (ask2("IS_PED_IN_COMBAT", e, Entity::default()) || ask("IS_PED_IN_MELEE_COMBAT", e, false)) && !limp(e) {
        finish(e);
    }
    true
}
pub fn no_police(me: Entity, on: bool) {
    tell("SET_MAX_WANTED_LEVEL", &[if on { 0 } else { 5 }]);
    if on && exists("GET_PLAYER_WANTED_LEVEL") && call("GET_PLAYER_WANTED_LEVEL", &[me.lo, me.hi])[0] as i32 > 0 {
        tell("CLEAR_PLAYER_WANTED_LEVEL", &[me.lo, me.hi]);
    }
    tell("SET_CREATE_RANDOM_COPS", &[(!on).into()]);
    tell("SET_POLICE_IGNORE_PLAYER", &[me.lo, me.hi, on.into()]);
}
pub fn board(me: Entity, car: Entity, seat: i32) {
    if !can_sit(me, car, seat) {
        return;
    }
    forget(me, OUT);
    when_still(me, "TASK_WARP_PED_INTO_VEHICLE", &[me.lo, me.hi, car.lo, car.hi, seat as i64 as u64]);
}
fn can_climb_out(upright: f32, speed: f32) -> bool {
    upright > 0.5 && speed < 3.0
}
pub fn get_out(e: Entity, car: Entity) {
    let get = |name: &'static str, missing: f32| if exists(name) { unf(call(name, &[car.lo, car.hi])[0]) } else { missing };
    if ride(e).is_none_or(|r| r.0 != car) || !can_climb_out(get("GET_ENTITY_UPRIGHT_VALUE", 1.0), get("GET_ENTITY_SPEED", 0.0)) {
        return get_out_now(e);
    }
    forget(e, INTO);
    when_still(e, "TASK_LEAVE_VEHICLE", &[e.lo, e.hi, car.lo, car.hi, 0, 0, 0, 0, 0]);
}
pub fn get_out_now(e: Entity) {
    forget(e, INTO);
    match ride(e) {
        Some((car, _)) => when_still(e, "TASK_LEAVE_VEHICLE", &[e.lo, e.hi, car.lo, car.hi, 16, 0, 0, 0, 0]),
        None => finish(e),
    };
}
pub fn holds_on(e: Entity, on: bool) {
    tell("SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE", &[e.lo, e.hi, on.into()]);
}
pub fn rotation(e: Entity) -> [f32; 3] {
    let r = call("GET_ENTITY_ROTATION", &[e.lo, e.hi, 2]);
    [unf(r[0]), unf(r[0] >> 32), unf(r[1])]
}
struct Seldom(std::sync::Mutex<Vec<(Entity, std::time::Instant)>>, u128);

impl Seldom {
    fn may(&self, e: Entity) -> bool {
        let mut lately = self.0.lock().unwrap_or_else(|e| e.into_inner());
        lately.retain(|l| l.1.elapsed().as_millis() < self.1);
        let may = lately.iter().all(|l| l.0 != e);
        if may {
            lately.push((e, std::time::Instant::now()));
        }
        may
    }
}

pub fn rotate(e: Entity, r: [f32; 3]) {
    static LATELY: Seldom = Seldom(std::sync::Mutex::new(Vec::new()), 400);
    if !LATELY.may(e) {
        return;
    }
    call("SET_ENTITY_ROTATION", &[e.lo, e.hi, xy(r), f(r[2]), 2, 1]);
}
pub fn whole(car: Entity) {
    tell("SET_DISABLE_SUPERDUMMY", &[car.lo, car.hi, 1]);
}

pub fn road_there(e: Entity) -> bool {
    ask("HAS_COLLISION_LOADED_AROUND_ENTITY", e, true)
}

pub fn asleep(e: Entity) -> bool {
    ask("IS_ENTITY_STATIC", e, false)
}

pub fn wake(e: Entity) {
    static LATELY: Seldom = Seldom(std::sync::Mutex::new(Vec::new()), 100);
    if ask("IS_ENTITY_STATIC", e, false) && LATELY.may(e) {
        tell("ACTIVATE_PHYSICS", &[e.lo, e.hi]);
    }
}
pub fn spin(e: Entity, v: [f32; 3]) -> bool {
    let can = exists("SET_ENTITY_ANGULAR_VELOCITY");
    if can {
        call("SET_ENTITY_ANGULAR_VELOCITY", &[e.lo, e.hi, xy(v), f(v[2])]);
    }
    can
}
pub fn push(e: Entity, v: [f32; 3]) {
    call("SET_ENTITY_VELOCITY", &[e.lo, e.hi, xy(v), f(v[2])]);
}
pub fn engine_on(car: Entity) {
    call("SET_VEHICLE_ENGINE_ON", &[car.lo, car.hi, 1, 1, 0]);
}
pub fn vehicles() -> Vec<Entity> {
    let mut all = vec![Entity::default(); 512];
    // SAFETY: our buffer with its length.
    let n = unsafe { (api().world_get_all)(1, all.as_mut_ptr(), all.len() as i32) };
    all.truncate(n.clamp(0, 512) as usize);
    all.retain(|e| e.some().is_some());
    all
}
pub fn normal_speed() {
    call("SET_TIME_SCALE", &[f(1.0)]);
}
pub fn no_own_traffic() {
    for n in ["SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", "SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME",
        "SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME"] {
        call(n, &[f(0.0)]);
    }
}
/// The game's own lasting limits on its traffic and its people in the street, 0 to 1.
const LIMITS: [&str; 2] = ["_0x5500241FDEFFE663", "_0x370CEFE995818886"];

/// What to set a limit to now, if anything: 0 again and again while it is on, as the game's scripts may
/// set it too, and 1 once when it is over.
fn limit(was: &mut Option<f64>, on: bool, now: f64) -> Option<f32> {
    if !on {
        return was.take().map(|_| 1.0);
    }
    if was.is_some_and(|at| now - at < 2000.0) {
        return None;
    }
    *was = Some(now);
    Some(0.0)
}

pub fn limits(now: f64, cars: bool, people: bool) {
    static WAS: std::sync::Mutex<[Option<f64>; 2]> = std::sync::Mutex::new([None; 2]);
    let mut was = WAS.lock().unwrap_or_else(|e| e.into_inner());
    for (i, on) in [cars, people].into_iter().enumerate() {
        let before = was[i].is_some();
        if let Some(v) = limit(&mut was[i], on, now) {
            tell(LIMITS[i], &[f(v)]);
            if on != before {
                note(&format!("own {} {}", ["traffic", "street people"][i], if on { "kept out" } else { "back as usual" }));
            }
        }
    }
}
/// Hands a car this mod held, with whoever drives it, to the game's own traffic: it drives on by itself
/// as one of this game's (the way ReVIved-MP hands cars between the games, 2026-12-20).
pub fn let_go(car: Entity, driver: Option<Entity>, speed: f32) {
    #[repr(C, align(16))]
    struct Held([u64; 2]);
    if let Some(d) = driver.filter(|d| alive(*d)) {
        call("SET_ENTITY_INVINCIBLE", &[d.lo, d.hi, 0]);
        call("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", &[d.lo, d.hi, 0]);
        visible(d, true);
        tell("TASK_VEHICLE_DRIVE_WANDER", &[d.lo, d.hi, car.lo, car.hi, f(speed.max(10.0)), 786_603, 0]);
        let h = Held([d.lo, d.hi]);
        call("SET_ENTITY_AS_NO_LONGER_NEEDED", &[h.0.as_ptr() as u64]);
    }
    if alive(car) {
        let h = Held([car.lo, car.hi]);
        call("SET_ENTITY_AS_NO_LONGER_NEEDED", &[h.0.as_ptr() as u64]);
    }
}
pub fn hold(car: Entity, driver: Option<Entity>) {
    whole(car);
    if let Some(d) = driver {
        finish(d);
        call("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", &[d.lo, d.hi, 1]);
        call("SET_PED_KEEP_TASK", &[d.lo, d.hi, 1]);
    }
}
pub fn clear(p: [f32; 3], radius: f32) {
    tell("CLEAR_AREA", &[xy(p), f(p[2]), f(radius), 0x0B5C_0583]);
}
pub fn put_away(car: Entity, on: bool) {
    if on {
        unseen(car);
    } else {
        in_and(car).into_iter().for_each(|e| visible(e, true));
    }
    call("SET_ENTITY_COLLISION", &[car.lo, car.hi, (!on).into(), 0, 0]);
    tell("FREEZE_ENTITY_POSITION", &[car.lo, car.hi, on.into()]);
}
fn in_and(car: Entity) -> Vec<Entity> {
    (DRIVER..8).filter_map(|s| in_seat(car, s)).chain([car]).collect()
}
pub fn set_aside(e: Entity, on: bool) {
    visible(e, !on);
    if on {
        tell("FREEZE_ENTITY_POSITION", &[e.lo, e.hi, 1]);
        call("SET_ENTITY_COLLISION", &[e.lo, e.hi, 0, 0, 0]);
    } else {
        call("SET_ENTITY_COLLISION", &[e.lo, e.hi, 1, 0, 0]);
        tell("FREEZE_ENTITY_POSITION", &[e.lo, e.hi, 0]);
    }
}
pub fn unseen(car: Entity) {
    in_and(car).into_iter().for_each(|e| visible(e, false));
}
pub fn owns_things() -> bool {
    let yes = call("VI_COOP_REQUEST_PED_REMOVAL_CONTEXT", &[])[0] as u32 != 0;
    AWAITED.store(!yes, std::sync::atomic::Ordering::Relaxed);
    yes
}
pub static AWAITED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn belongs_here(e: Entity) -> bool {
    ask("DOES_ENTITY_BELONG_TO_THIS_SCRIPT", e, true)
}
pub fn delete(e: Entity, vehicle: bool) -> bool {
    if !alive(e) {
        return true;
    }
    forget(e, &[]);
    #[cfg(windows)]
    if vehicle && crate::world::take_off(e) {
        note(&format!("a car deleted half made, taken off the game's list: {}", crate::world::line()));
    }
    let mut handed = Aligned([e.lo, e.hi]);
    call(if vehicle { "DELETE_VEHICLE" } else { "DELETE_PED" }, &[&raw mut handed.0 as u64]);
    !alive(e)
}
pub fn steady(e: Entity) -> bool {
    !dead(e) && !in_scene(e) && !["IS_PED_RAGDOLL", "IS_PED_IN_MELEE_COMBAT", "IS_PED_CLIMBING", "IS_PED_VAULTING", "IS_PED_JUMPING", "IS_PED_GETTING_UP"].into_iter().any(|n| ask(n, e, false))
}

pub fn clock() -> [u8; 3] {
    ["GET_CLOCK_HOURS", "GET_CLOCK_MINUTES", "GET_CLOCK_SECONDS"].map(|n| (call(n, &[])[0] as u32).min(59) as u8)
}
pub fn set_clock(c: [u8; 3]) {
    call("SET_CLOCK_TIME", &[c[0].into(), c[1].into(), c[2].into(), 0]);
}

pub fn on_screen(p: [f32; 3]) -> Option<(f32, f32)> {
    let mut at = [[0f32; 2]; 2];
    let [x, y] = &mut at;
    let args = [xy(p), f(p[2]), x.as_mut_ptr() as u64, y.as_mut_ptr() as u64];
    let seen = yes(call("GET_SCREEN_COORD_FROM_WORLD_COORD", &args));
    let (x, y) = (at[0][0], at[1][0]);
    (seen && (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y)).then_some((x, y))
}

enum Drawn {
    Rect([u64; 5]),
    Text(CString, [u64; 6]),
}
static DRAWN: std::sync::Mutex<Vec<Drawn>> = std::sync::Mutex::new(Vec::new());

pub static BUSY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn new_frame() -> bool {
    static SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
    let mut drawn = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    let busy = crate::world::physics_at_work();
    BUSY.fetch_add(busy.into(), std::sync::atomic::Ordering::Relaxed);
    if !busy && (!exists("GET_FRAME_COUNT") || {
        let n = call("GET_FRAME_COUNT", &[])[0] & 0xFFFF_FFFF;
        SEEN.swap(n, std::sync::atomic::Ordering::Relaxed) != n
    }) {
        drawn.clear();
        return true;
    }
    for d in drawn.iter() {
        match d {
            Drawn::Rect(a) => call("UI_DRAW_RECT", a),
            Drawn::Text(s, a) => call("UI_DRAW_TEXT", &[s.as_ptr() as u64, a[0], a[1], a[2], a[3], a[4], a[5]]),
        };
    }
    false
}

pub fn rect(x: f32, y: f32, w: f32, h: f32, rgba: u32) {
    let a = [f(x), f(y), f(w), f(h), rgba.into()];
    DRAWN.lock().unwrap_or_else(|e| e.into_inner()).push(Drawn::Rect(a));
    call("UI_DRAW_RECT", &a);
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Centre,
    Right,
}

pub fn text(s: &str, x: f32, y: f32, scale: f32, rgba: u32, align: Align) {
    let Ok(s) = CString::new(s) else { return };
    let a = [f(x), f(y), f(scale), 0, rgba.into(), align as u64];
    call("UI_DRAW_TEXT", &[s.as_ptr() as u64, a[0], a[1], a[2], a[3], a[4], a[5]]);
    DRAWN.lock().unwrap_or_else(|e| e.into_inner()).push(Drawn::Text(s, a));
}

pub fn hold_controls() {
    call("UI_DISABLE_MENU_CONTROLS", &[]);
}

pub fn vehicle_model(model: u64) -> bool {
    let ask = |name: &'static str| !exists(name) || yes(call(name, &[model]));
    model != 0 && ask("IS_MODEL_IN_CDIMAGE") && ask("IS_MODEL_A_VEHICLE")
}

pub const LUCIA: u64 = 0x6B13_B6B4_3F95_9856;
pub const JASON: u64 = 0xFBF1_DAE4_1545_B75D;

pub fn person_model(model: u64) -> bool {
    let ask = |name: &'static str, unknown: bool| if exists(name) { yes(call(name, &[model])) } else { unknown };
    model == LUCIA || model == JASON || model != 0 && ask("IS_MODEL_IN_CDIMAGE", true) && !ask("IS_MODEL_A_VEHICLE", false)
}
pub fn object_model(model: u64) -> bool {
    model != LUCIA && model != JASON && person_model(model) && !(exists("IS_MODEL_A_PED") && yes(call("IS_MODEL_A_PED", &[model])))
}

pub fn model_ready(model: u64) -> bool {
    if exists("HAS_MODEL_LOADED") && !yes(call("HAS_MODEL_LOADED", &[model])) {
        load_model(model);
        return false;
    }
    true
}

pub fn note(text: &str) {
    if let Some(log) = LOG.get() {
        log(text);
    }
}

pub fn hangs_on_a_vehicle(e: Entity) -> bool {
    ask("IS_ENTITY_ATTACHED_TO_ANY_VEHICLE", e, false)
}

pub fn load_model(model: u64) {
    MODELS.lock().unwrap_or_else(|e| e.into_inner()).entry(model).or_insert((0, std::time::Instant::now())).1 = std::time::Instant::now();
    call("REQUEST_MODEL", &[model, 0]);
}

static MODELS: std::sync::Mutex<std::collections::BTreeMap<u64, (u32, std::time::Instant)>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn unneeded(all: &mut std::collections::BTreeMap<u64, (u32, std::time::Instant)>, rest: std::time::Duration) -> Vec<u64> {
    let done: Vec<u64> = all.iter().filter(|(_, (making, at))| *making == 0 && at.elapsed() >= rest).map(|(m, _)| *m).collect();
    all.retain(|m, _| !done.contains(m));
    done
}

fn release_models() {
    let done = unneeded(&mut MODELS.lock().unwrap_or_else(|e| e.into_inner()), std::time::Duration::from_secs(3));
    if done.is_empty() {
        return;
    }
    let own = player().map(model);
    done.into_iter().filter(|m| Some(*m) != own).for_each(|m| tell("SET_MODEL_AS_NO_LONGER_NEEDED", &[m]));
}

pub struct Creating(std::sync::Arc<std::sync::Mutex<Asked>>, u64);

impl Drop for Creating {
    fn drop(&mut self) {
        if let Some(m) = MODELS.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&self.1) {
            *m = (m.0.saturating_sub(1), std::time::Instant::now());
        }
    }
}

enum Asked {
    Waiting { wrapper: u32, with: [u64; 13] },
    Running { task: u64, pin: u64 },
    Refused,
}

static ASKED: std::sync::Mutex<Vec<std::sync::Weak<std::sync::Mutex<Asked>>>> = std::sync::Mutex::new(Vec::new());

pub fn make_asked() {
    release_models();
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    asked.retain(|a| a.strong_count() > 0);
    if asked.is_empty() || !owns_things() {
        return;
    }
    for a in asked.drain(..).filter_map(|a| a.upgrade()) {
        let mut a = a.lock().unwrap_or_else(|e| e.into_inner());
        if let Asked::Waiting { wrapper, with } = &*a {
            *a = request(*wrapper, with).map_or(Asked::Refused, |(task, pin)| Asked::Running { task, pin });
        }
    }
}

fn ask_for(wrapper: u32, with: [u64; 13]) -> Option<Creating> {
    let one = std::sync::Arc::new(std::sync::Mutex::new(Asked::Waiting { wrapper, with }));
    ASKED.lock().unwrap_or_else(|e| e.into_inner()).push(std::sync::Arc::downgrade(&one));
    let model = with[0];
    MODELS.lock().unwrap_or_else(|e| e.into_inner()).entry(model).or_insert((0, std::time::Instant::now())).0 += 1;
    Some(Creating(one, model))
}

pub enum Created {
    Waiting,
    Done(Entity),
    Failed,
}

#[track_caller]
pub fn create(model: u64, at: [f32; 3], heading: f32) -> Option<Creating> {
    // A hundred characters being made at once freezes the game (ReVIved-MP found the list it fills),
    // and the friend saw a hundred of themselves come in before their game froze (0.2.36). However it
    // comes about, no more than this many of one kind in ten seconds, and the log says who asked.
    const MOST: usize = 8;
    static LATELY: std::sync::Mutex<Vec<(u64, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    static TOLD: std::sync::Mutex<Vec<(u64, &'static std::panic::Location<'static>, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());
    let caller = std::panic::Location::caller();
    if !room_to_make(caller) || crate::world::movements_left().is_some_and(|n| n <= 60) {
        return None;
    }
    {
        let mut lately = LATELY.lock().unwrap_or_else(|e| e.into_inner());
        lately.retain(|l| l.1.elapsed().as_secs() < 10);
        let made = lately.iter().filter(|l| l.0 == model).count();
        if made >= MOST {
            let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
            told.retain(|t| t.2.elapsed().as_secs() < 10);
            if !told.iter().any(|t| t.0 == model && t.1 == caller) {
                told.push((model, caller, std::time::Instant::now()));
                note(&format!("characters: refused another {model:016X} from {}:{}, {made} made in ten seconds", caller.file(), caller.line()));
            }
            return None;
        }
        lately.push((model, std::time::Instant::now()));
    }
    let mut a = [0u64; 13];
    (a[0], a[1], a[2], a[3], a[6], a[10]) = (model, xy(at), f(at[2]), f(heading), 1, 1);
    ask_for(0x18247, a)
}

/// The game keeps a hundred half-made characters and a hundred half-made vehicles at most, and freezes
/// past that (ReVIved-MP, a106). As ReVIved-MP does: nothing new while either list holds 60.
const MOST_UNFINISHED: u32 = 60;
#[track_caller]
fn room_to_make(caller: &'static std::panic::Location<'static>) -> bool {
    static TOLD: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    if !crate::world::script_room() {
        return false;
    }
    let Some(l) = crate::world::unfinished() else { return true };
    let full = l[1].0 >= MOST_UNFINISHED || l[2].0 >= MOST_UNFINISHED;
    if full {
        let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
        if told.is_none_or(|t| t.elapsed().as_secs() >= 5) {
            *told = Some(std::time::Instant::now());
            note(&format!("making refused: the game has {} people and {} vehicles half made (from {}:{})", l[1].0, l[2].0, caller.file(), caller.line()));
        }
    }
    !full
}

#[track_caller]
pub fn create_vehicle(model: u64, at: [f32; 3], heading: f32) -> Option<Creating> {
    if !room_to_make(std::panic::Location::caller()) || crate::world::drawables_left().is_some_and(|n| n <= 20) {
        return None;
    }
    let mut a = [0u64; 13];
    (a[0], a[3], a[4], a[5], a[6]) = (model, 0xFFFF_FFFF << 32, xy(at), f(at[2]), f(heading));
    (a[7], a[8], a[10]) = (1 << 16, 1 << 40, f(-1.0) << 32);
    ask_for(0xFFFF_FF01, a)
}

fn request(wrapper: u32, a: &[u64; 13]) -> Option<(u64, u64)> {
    let (mut task, mut pin) = (0, 0);
    // SAFETY: both wrappers take 13 cells in this build; the pin keeps the returned task alive.
    unsafe {
        if (api().script_function_call)(0x4839_1B87, wrapper, a.as_ptr(), 13, &mut task, 1) != 0 || task == 0 {
            return None;
        }
        if (api().script_object_pin)(task, &mut pin) != 0 {
            return None;
        }
    }
    if matches!(look(task), Some((true, None))) {
        // SAFETY: the pin came from the hook and is released once.
        unsafe { (api().script_object_unpin)(pin) };
        return None;
    }
    Some((task, pin))
}

fn look(task: u64) -> Option<(bool, Option<Entity>)> {
    let (mut w, mut got) = ([0u64; 7], 0);
    // SAFETY: a checked copy of our own process's memory; a bad address fails.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), task as _, w.as_mut_ptr().cast(), 56, &mut got) };
    (ok != 0 && got == 56).then(|| ((w[2] >> 16) & 0xFF == 5, Entity { lo: w[5], hi: w[6] }.some()))
}

impl Creating {
    pub fn poll(&self) -> Created {
        let task = match *self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            Asked::Waiting { .. } => return Created::Waiting,
            Asked::Refused => return Created::Failed,
            Asked::Running { task, .. } => task,
        };
        match look(task) {
            Some((_, Some(e))) if alive(e) => Created::Done(e),
            Some((true, None)) => Created::Failed,
            _ => Created::Waiting,
        }
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if let Asked::Running { pin, .. } = self {
            // SAFETY: the pin came from the hook and is released once.
            unsafe { (api().script_object_unpin)(*pin) };
        }
    }
}

/// Every character the game has right now; its own limit is 600.
pub fn peds() -> Vec<Entity> {
    let mut all = vec![Entity::default(); 768];
    // SAFETY: our buffer with its length.
    let n = unsafe { (api().world_get_all)(0, all.as_mut_ptr(), all.len() as i32) };
    all.truncate(n.clamp(0, 768) as usize);
    all.retain(|e| e.some().is_some());
    all
}
pub fn no_own_people() {
    static HAVE: OnceLock<Vec<&str>> = OnceLock::new();
    let all = ["SET_PED_DENSITY_MULTIPLIER_THIS_FRAME", "SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME",
        "_SET_AMBIENT_PED_DENSITY_MULTIPLIER_THIS_FRAME"];
    for n in HAVE.get_or_init(|| all.into_iter().filter(|n| exists(n)).collect()) {
        call(n, &[f(0.0)]);
    }
}
fn ask(name: &'static str, e: Entity, missing: bool) -> bool {
    if exists(name) { yes(call(name, &[e.lo, e.hi])) } else { missing }
}
fn tell(name: &'static str, args: &[u64]) {
    if exists(name) {
        call(name, args);
    }
}
pub fn collided(e: Entity) -> bool {
    ask("HAS_ENTITY_COLLIDED_WITH_ANYTHING", e, false)
}
pub fn is_player(e: Entity) -> bool {
    ask("IS_PED_A_PLAYER", e, false)
}
pub fn human(e: Entity) -> bool {
    ask("IS_PED_HUMAN", e, true)
}
pub fn in_story(e: Entity) -> bool {
    ask("IS_ENTITY_A_MISSION_ENTITY", e, true) || exists("VI_GET_SECONDARY_PLAYER_PED") && {
        let r = call("VI_GET_SECONDARY_PLAYER_PED", &[]);
        Entity { lo: r[0], hi: r[1] } == e
    }
}
pub fn limp(e: Entity) -> bool {
    ask("IS_PED_RAGDOLL", e, false)
}
pub fn down(e: Entity) -> bool {
    limp(e) || ask("IS_PED_GETTING_UP", e, false)
}
pub fn knocked_out(e: Entity) -> bool {
    ask("WAS_PED_KNOCKED_OUT", e, false)
}
pub fn max_health(e: Entity) -> u16 {
    if !exists("GET_ENTITY_MAX_HEALTH") {
        return 0;
    }
    (call("GET_ENTITY_MAX_HEALTH", &[e.lo, e.hi, 0])[0] as i32).clamp(0, 65535) as u16
}
pub fn passer_by(e: Entity) {
    call("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", &[e.lo, e.hi, 1]);
    call("SET_PED_KEEP_TASK", &[e.lo, e.hi, 1]);
    lawless(e);
    only_mine_to_hurt(e, true);
}
pub fn only_mine_to_hurt(e: Entity, on: bool) {
    tell("SET_ENTITY_ONLY_DAMAGED_BY_PLAYER", &[e.lo, e.hi, on.into()]);
}
pub fn hurt(e: Entity, by: u16) {
    tell("APPLY_DAMAGE_TO_PED", &[e.lo, e.hi, by.into(), -1i64 as u64, 0, 0, 0, 0]);
}
pub fn kill(e: Entity) {
    let most = max_health(e);
    if most > 1 && (1..most).contains(&health(e)) {
        tell("SET_ENTITY_HEALTH", &[e.lo, e.hi, 0, 0, 0, 0, 0]);
    } else {
        hurt(e, 1000);
    }
}
pub fn knock_out(e: Entity, ms: u32) {
    tell("TASK_KNOCKED_OUT", &[e.lo, e.hi, ms.into(), 0]);
}
pub fn scene(e: Entity) -> u32 {
    const NONE: u32 = 0x6C85_55B7;
    if !in_scene(e) || !exists("_GET_SCENARIO_POINT_TYPE_PED_IS_USING") {
        return 0;
    }
    let kind = call("_GET_SCENARIO_POINT_TYPE_PED_IS_USING", &[e.lo, e.hi])[0] as u32;
    if kind == NONE { 0 } else { kind }
}
pub fn in_scene(e: Entity) -> bool {
    exists("IS_PED_ACTIVE_IN_SCENARIO") && yes(call("IS_PED_ACTIVE_IN_SCENARIO", &[e.lo, e.hi, 0]))
}
pub fn cowering(e: Entity) -> bool {
    exists("GET_IS_TASK_ACTIVE") && yes(call("GET_IS_TASK_ACTIVE", &[e.lo, e.hi, 130]))
}
pub fn surrendering(e: Entity) -> bool {
    ask("_IS_PED_INTIMIDATED", e, false)
}
pub fn fleeing(e: Entity) -> bool {
    ask("IS_PED_FLEEING", e, false)
}
pub fn brawling(e: Entity, with: Entity) -> bool {
    ask("IS_PED_IN_MELEE_COMBAT", e, false)
        && exists("IS_PED_IN_COMBAT")
        && yes(call("IS_PED_IN_COMBAT", &[e.lo, e.hi, with.lo, with.hi]))
}
pub fn start_scene(e: Entity, kind: u32) {
    tell("TASK_START_SCENARIO_IN_PLACE_HASH", &[e.lo, e.hi, kind.into(), -1i64 as u64, 1, 0, f(-1.0), 0]);
}
pub fn use_spot(e: Entity, kind: u32, at: [f32; 3]) {
    if !exists("FIND_SCENARIO_OF_TYPE_HASH") {
        return;
    }
    let r = call("FIND_SCENARIO_OF_TYPE_HASH", &[xy(at), f(at[2]), kind.into(), f(1.5), 0, 0]);
    if let Some(spot) = (Entity { lo: r[0], hi: r[1] }).some() {
        tell("TASK_USE_SCENARIO_POINT", &[e.lo, e.hi, spot.lo, spot.hi, 0, -1i64 as u64, 1, 0, 0, 0, f(-1.0), 0, 0]);
    }
}
pub fn finish(e: Entity) {
    when_still(e, "CLEAR_PED_TASKS", &[e.lo, e.hi, 0, 0]);
}
pub fn cower(e: Entity, ms: u32) {
    tell("TASK_COWER", &[e.lo, e.hi, ms.into(), 0, 0, 0]);
}
pub fn surrender(e: Entity, to: Entity) {
    tell("_TASK_INTIMIDATED_2", &[e.lo, e.hi, to.lo, to.hi, 0, 0, 0, 0, 0, 0]);
}
pub fn brawl(e: Entity, with: Entity) {
    tell("TASK_COMBAT_PED", &[e.lo, e.hi, with.lo, with.hi, 0, 16, 0, 0]);
}
pub fn unhurt(e: Entity, on: bool) {
    call("SET_ENTITY_INVINCIBLE", &[e.lo, e.hi, on.into()]);
}
pub fn visible(e: Entity, on: bool) {
    call("SET_ENTITY_VISIBLE", &[e.lo, e.hi, on.into()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_function_that_broke_is_known_from_then_on() {
        assert!(!is_broken("A_TEST_FUNCTION"));
        assert!(broke("A_TEST_FUNCTION") && !broke("A_TEST_FUNCTION"));
        assert!(is_broken("A_TEST_FUNCTION") && !is_broken("ANOTHER"));
    }

    #[test]
    fn only_seats_a_car_has_and_only_standing_cars_are_climbed_out_of() {
        assert!(has_seat(DRIVER, Some(0)) && !has_seat(0, Some(0)) && has_seat(2, Some(3)) && !has_seat(3, Some(3)));
        assert!(has_seat(7, None) && !has_seat(8, None) && !has_seat(-2, None) && !has_seat(0, Some(-1)));
        assert!(can_climb_out(1.0, 0.0) && !can_climb_out(0.2, 0.0) && !can_climb_out(1.0, 3.5));
    }

    #[test]
    fn limits_are_set_again_and_put_back_once() {
        let mut was = None;
        assert_eq!(limit(&mut was, false, 0.0), None, "never touched, never put back");
        assert_eq!([0.0, 500.0, 2500.0].map(|t| limit(&mut was, true, t)), [Some(0.0), None, Some(0.0)]);
        assert_eq!([2600.0, 2700.0].map(|t| limit(&mut was, false, t)), [Some(1.0), None]);
        assert_eq!(limit(&mut was, true, 2800.0), Some(0.0));
    }

    #[test]
    fn models_are_let_go_once_nothing_is_made_of_them() {
        let now = std::time::Instant::now();
        let mut all = std::collections::BTreeMap::from([(1, (0, now)), (2, (1, now))]);
        assert!(unneeded(&mut all, std::time::Duration::from_secs(60)).is_empty());
        assert_eq!(unneeded(&mut all, std::time::Duration::ZERO), [1]);
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn climbing_out_takes_back_a_seat_still_waited_for() {
        let who = |lo| Entity { lo, hi: 0 };
        let one = |of, name| Held { of, name, with: Vec::new(), since: std::time::Instant::now() };
        let all = || vec![one(who(1), "SET_PED_INTO_VEHICLE"), one(who(1), "SET_ENTITY_COORDS_NO_OFFSET"), one(who(2), "SET_PED_INTO_VEHICLE")];
        let left = |names: &[&str]| { let mut h = all(); take_back(&mut h, who(1), names); h.iter().map(|h| (h.of.lo, h.name)).collect::<Vec<_>>() };
        assert_eq!(left(INTO), [(1, "SET_ENTITY_COORDS_NO_OFFSET"), (2, "SET_PED_INTO_VEHICLE")]);
        assert_eq!(left(OUT).len(), 3);
        assert_eq!(left(&[]), [(2, "SET_PED_INTO_VEHICLE")]);
    }

    #[test]
    fn names_and_the_table_match_the_hook() {
        assert_eq!(hash("ADDER"), 0x5649_0000_B779_A091);
        assert_eq!(std::mem::offset_of!(Api, native_call), 8 + 8 * 9);
        assert_eq!(std::mem::offset_of!(Api, tick_register), 8 + 8 * 12);
        assert_eq!(std::mem::offset_of!(Api, native_exists), 8 + 8 * 18);
        assert_eq!(std::mem::offset_of!(Api, script_object_unpin), 8 + 8 * 21);
    }

    #[test]
    fn a_checkpoint_is_laid_out_as_the_game_reads_it() {
        let table = [0u64, 0, 7];
        let b = beam(&table, [1.0, 2.0, 3.0], true);
        let at = &raw const b.table as usize;
        assert_eq!((at % 16, size_of::<Beam>() - 8 >= 0x70), (8, true));
        assert_eq!((&raw const b.at as usize - at, &raw const b.flags as usize - at), (8, 0x18));
        assert_eq!((b.table, b.flags, b.before, b.rest[0]), (table.as_ptr() as u64, [1, 1, 1, 0], 0, 0));
        assert_eq!(b.at, [1.0, 2.0, 3.0, 0.0]);
    }
}

#[repr(C)]
pub(crate) struct ClothingCommands {
    init: unsafe extern "C" fn(u64),
    push: unsafe extern "C" fn(u64),
    call: unsafe extern "C" fn() -> *const u64,
    wear: u64,
    remove: u64,
}

pub(crate) fn clothing_commands() -> Option<ClothingCommands> {
    commands(0x33E8_0177_B03D_A5B6, 0xD91A_A37E_72B9_1618)
}

pub(crate) fn commands(wear: u64, remove: u64) -> Option<ClothingCommands> {
    let api = api();
    let find = |id: u64| {
        // SAFETY: the hook accepts arbitrary IDs for its presence check.
        [id, hash(&format!("_0x{id:016X}"))].into_iter().find(|&h| unsafe { (api.native_exists)(h) != 0 })
    };
    Some(ClothingCommands {
        init: api.native_init, push: api.native_push64, call: api.native_call,
        wear: find(wear)?,
        remove: find(remove)?,
    })
}
