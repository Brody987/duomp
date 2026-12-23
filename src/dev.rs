use std::path::Path;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use crate::game::{self, Entity};

static SKIP: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SKIPS: AtomicBool = AtomicBool::new(false);

fn gun_at(e: Entity, place: u64) -> Option<Entity> {
    let r = game::call("GET_CURRENT_PED_WEAPON_ENTITY_INDEX", &[e.lo, e.hi, place]);
    Entity { lo: r[0], hi: r[1] }.some().filter(|g| *g != e && game::alive(*g))
}

pub fn skipped(name: &str) -> bool {
    SKIPS.load(Relaxed) && SKIP.lock().unwrap().iter().any(|s| s == name)
}

pub static WATCH: AtomicU32 = AtomicU32::new(0);
static BROKEN: AtomicBool = AtomicBool::new(false);
static LENGTH: AtomicU32 = AtomicU32::new(0);

pub fn chain(when: &str, name: &str) {
    static BASE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let base = *BASE.get_or_init(|| crate::boot::game().map_or(0, |g| g.0 as usize));
    if base == 0 || WATCH.load(Relaxed) == 0 || BROKEN.load(Relaxed) {
        return;
    }
    // SAFETY: test builds only, for this one build of the game.
    unsafe {
        let sim = ((base + 0xABB_F348) as *const usize).read_volatile();
        if sim == 0 {
            return;
        }
        let list = ((sim + 0x14188) as *const usize).read_volatile();
        let room = ((sim + 0x14190) as *const u32).read_volatile();
        let free = u32::from(((sim + 0x14186) as *const u16).read_volatile());
        let mut at = u32::from(((sim + 0x14198) as *const u16).read_volatile());
        if list == 0 {
            return;
        }
        let mut n = 0;
        while at != 0 && at < room && n <= room {
            at = u32::from(((list + at as usize * 0x90 + 0x4E) as *const u16).read_volatile());
            n += 1;
        }
        let before = LENGTH.swap(n, Relaxed);
        let used = room - free.min(room);
        let was = USED.swap(used, Relaxed);
        if was != used || n != before {
            let mut c = CHANGES.lock().unwrap();
            let e = c.entry(format!("{when} {name}")).or_default();
            (e.0, e.1, e.2) = (e.0 + 1, e.1 + i64::from(used) - i64::from(was), e.2 + i64::from(n) - i64::from(before));
        }
        if at != 0 {
            BROKEN.store(true, Relaxed);
            game::note(&format!("CHAIN BROKEN {when} {name}: at {at} after {n} of {room}, free {free}, {before} long the last time"));
            game::note(&format!("changes: {}", changes()));
        }
    }
}

static USED: AtomicU32 = AtomicU32::new(0);
type Counts = std::collections::BTreeMap<String, (u32, i64, i64)>;
static CHANGES: Mutex<Counts> = Mutex::new(Counts::new());

fn changes() -> String {
    let c = CHANGES.lock().unwrap();
    let mut all: Vec<_> = c.iter().collect();
    all.sort_by_key(|a| std::cmp::Reverse(a.1.0));
    all.into_iter().map(|(n, c)| format!("{n} {}x {:+} {:+}", c.0, c.1, c.2)).collect::<Vec<_>>().join(", ")
}

pub fn chain_line() -> String {
    format!("{} used {}{}", LENGTH.load(Relaxed), USED.load(Relaxed), if BROKEN.load(Relaxed) { " BROKEN" } else { "" })
}

pub fn orders(dir: &Path) -> Vec<String> {
    let file = dir.join("do.txt");
    let Ok(text) = std::fs::read_to_string(&file) else { return Vec::new() };
    let _ = std::fs::remove_file(&file);
    text.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

pub fn insides(e: Entity) -> String {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let read = |at: usize, n: usize| {
        let mut b = vec![0u8; n];
        let mut got = 0;
        // SAFETY: a checked copy of our own process's memory.
        let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as _, b.as_mut_ptr().cast(), n, &mut got) };
        (ok != 0).then_some(b)
    };
    let Some(base) = crate::boot::game().map(|g| g.0 as usize) else { return String::new() };
    // SAFETY: test builds only: the game's own look-up, for anything there is.
    let at = unsafe { crate::safely::call("a test's look-up", base + 0x35_0170, [&raw const e as u64]) }.unwrap_or(0) as usize;
    let word = |at: usize| read(at, 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()) as usize);
    if at == 0 {
        return "no object".into();
    }
    let (id, body) = (word(at + 0x9C) as u32, word(at + 0x38));
    let hex = |b: Option<Vec<u8>>| b.map_or("-".into(), |b| b.iter().map(|b| format!("{b:02x}")).collect::<String>());
    if body == 0 {
        return format!("id {id:X} NO BODY flags {}", hex(read(at + 0x60, 0x40)));
    }
    let table = word(body);
    let f = |at: usize| word(table + at).wrapping_sub(base);
    format!("id {id:X} ent {} refuse {:x} {:x} kind {} in world {} body {} sim {:X} flags {}", hex(read(at + 0x30, 8)), f(0x308), f(0x3C8), hex(read(body + 0x156, 1)), hex(read(body + 0x1D, 1)), hex(read(body + 0x10, 0x18)), word(body + 0x20), hex(read(at + 0x60, 0x40)))
}

pub fn kind(e: Entity) -> u8 {
    let t = insides(e);
    t.split("kind 0").nth(1).and_then(|t| t[..1].parse().ok()).unwrap_or(0)
}

pub fn changed(id: u16, e: Entity, age: f64) {
    static LAST: std::sync::Mutex<std::collections::BTreeMap<u16, String>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let t = insides(e);
    let around = game::call("HAS_COLLISION_LOADED_AROUND_ENTITY", &[e.lo, e.hi])[0] & 1;
    let key = format!("road {around} {}", t.split(" flags").next().unwrap_or("").split(" body").next().unwrap_or(""));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.get(&id) != Some(&key) {
        game::note(&format!("flip {id} {age:.0} ms waiting {} {key}", game::call("IS_ENTITY_WAITING_FOR_WORLD_COLLISION", &[e.lo, e.hi])[0] & 1));
        last.insert(id, key);
    }
}

pub static EVER: std::sync::Mutex<Vec<Entity>> = std::sync::Mutex::new(Vec::new());
pub fn count_line() -> String {
    let all = EVER.lock().unwrap_or_else(|e| e.into_inner());
    format!("script cars {:?}, ever {}, alive {}", crate::world::script_cars(), all.len(), all.iter().filter(|e| game::alive(**e)).count())
}

pub static FRIEND: std::sync::Mutex<Option<Entity>> = std::sync::Mutex::new(None);

pub fn obey(order: &str, me: Entity) {
    let words: Vec<&str> = order.split_whitespace().collect();
    let numbers: Vec<f32> = words[1..].iter().filter_map(|w| w.parse().ok()).collect();
    let here = game::position(me);
    let far = |e: &Entity| crate::motion::distance(game::position(*e), here);
    match (words[0], &numbers[..]) {
        ("tp", [x, y, z]) if game::steady(me) => {
            game::load_ground([*x, *y, *z]);
            game::place(me, [*x, *y, *z]);
        }
        ("doors", _) => crate::doors::list_for_test(here, words.get(1).and_then(|w| w.parse().ok()).unwrap_or(40.0)),
        ("swing", _) => {
            if let (Some(id), Some(to)) = (words.get(1).and_then(|w| u64::from_str_radix(w, 16).ok()), words.get(2).and_then(|w| w.parse().ok())) {
                crate::doors::swing_for_test(id, to);
            }
        }
        ("tpwp", _) if game::steady(me) => match crate::map::read() {
            Some(w) => {
                let to = [w[0], w[1], if w[2].abs() > 0.5 { w[2] + 1.0 } else { here[2] + 1.0 }];
                game::load_ground(to);
                game::place(me, to);
                game::note(&format!("tpwp {to:?}"));
            }
            None => game::note("tpwp: no marker"),
        },
        ("end", _) => {
            let want = words.get(1).and_then(|w| u32::from_str_radix(w, 16).ok());
            let hit: Vec<u32> = crate::world::threads().into_iter().filter(|t| Some(t.hash) == want).map(|t| t.id).collect();
            for id in &hit {
                game::call("TERMINATE_THREAD", &[u64::from(*id)]);
            }
            game::note(&format!("end {:08X}: stopped {hit:?}", want.unwrap_or(0)));
        }
        ("state", _) => {
            let tasks: Vec<u64> = (0..700).filter(|t| game::yes(game::call("GET_IS_TASK_ACTIVE", &[me.lo, me.hi, *t]))).collect();
            let of_me = ["IS_ENTITY_ATTACHED", "IS_PED_ACTIVE_IN_SCENARIO", "IS_PED_STILL"].map(|n| (n, game::exists(n) && game::yes(game::call(n, &[me.lo, me.hi, 0]))));
            let of_all = ["IS_PLAYER_SWITCH_IN_PROGRESS", "IS_CINEMATIC_IDLE_CAM_RENDERING", "IS_PLAYER_TELEPORT_ACTIVE"].map(|n| (n, game::exists(n) && game::yes(game::call(n, &[]))));
            game::note(&format!("state: at {here:?} tasks {tasks:?} {of_me:?} {of_all:?} scene {}", game::in_scene(me)));
        }
        ("ride", _) => {
            let cars = game::vehicles().into_iter().filter(|e| game::in_seat(*e, game::DRIVER).is_none() && !game::hangs_on_a_vehicle(*e));
            if let Some(car) = cars.min_by(|a, b| far(a).total_cmp(&far(b))) {
                game::board(me, car, game::DRIVER);
            }
        }
        ("wander", speed) => {
            if let Some((car, _)) = game::ride(me) {
                let speed = speed.first().copied().unwrap_or(14.0);
                game::call("TASK_VEHICLE_DRIVE_WANDER", &[me.lo, me.hi, car.lo, car.hi, u64::from(speed.to_bits()), 786_468, 0]);
            }
        }
        ("drive", [x, y, z, speed]) => {
            if let Some((car, _)) = game::ride(me) {
                game::call("TASK_VEHICLE_DRIVE_TO_COORD", &[me.lo, me.hi, car.lo, car.hi, game::xy([*x, *y, *z]), game::f(*z), game::f(*speed), 0, game::model(car) & 0xFFFF_FFFF, 786_468, game::f(8.0), game::f(500.0)]);
            }
        }
        ("skip", _) => {
            let mut s = SKIP.lock().unwrap();
            *s = words[1..].iter().map(|w| w.to_string()).collect();
            SKIPS.store(!s.is_empty(), Relaxed);
        }
        ("set", [n]) => {
            use crate::cars::{CLEAR, KEEP, APART, WHOLE, AT_A_TIME, DRIVERS, HIDE, PAUSE_MS, STEER, UP};
            let what = match words[1] {
                "making" => &AT_A_TIME,
                "drivers" => &DRIVERS,
                "pause" => &PAUSE_MS,
                "up" => &UP,
                "steer" => &STEER,
                "hide" => &HIDE,
                "watch" => &WATCH,
                "apart" => &APART,
                "clear" => &CLEAR,
                "keep" => &KEEP,
                "whole" => &WHOLE,
                _ => return,
            };
            what.store(*n as u32, std::sync::atomic::Ordering::Relaxed);
        }
        ("has", _) => {
            let found: Vec<String> = words[1..].iter().map(|w| format!("{w} {}", game::exists(Box::leak(w.to_string().into_boxed_str())))).collect();
            game::note(&format!("has: {}", found.join(", ")));
        }
        ("wanted", [n]) => {
            game::call("CLEAR_PLAYER_WANTED_LEVEL", &[me.lo, me.hi]);
            if *n > 0.0 && game::exists("VI_RAISE_PLAYER_WANTED_LEVEL") {
                game::call("VI_RAISE_PLAYER_WANTED_LEVEL", &[me.lo, me.hi, *n as u64]);
            }
            game::note(&format!("wanted asked {n}"));
        }
        ("cops", _) => {
            let index = game::call("GET_PLAYER_INDEX", &[])[0];
            let level = if game::exists("GET_PLAYER_WANTED_LEVEL") { game::call("GET_PLAYER_WANTED_LEVEL", &[index])[0] as i32 } else { -1 };
            let cop = (game::hash("COP") & 0xFFFF_FFFF) as u64;
            let kind = |e: Entity| if game::exists("GET_PED_TYPE") { game::call("GET_PED_TYPE", &[e.lo, e.hi])[0] as i32 } else { -1 };
            let fights = |e: Entity| game::exists("IS_PED_IN_COMBAT") && game::yes(game::call("IS_PED_IN_COMBAT", &[e.lo, e.hi, me.lo, me.hi]));
            let mut near: Vec<(f32, String)> = game::peds().into_iter().filter(|e| *e != me).map(|e| (far(&e), e)).filter(|p| p.0 < 150.0 && game::group(p.1) == cop).map(|(d, e)| {
                (d, format!("{d:.0}m cop {} type {} group {:08X} model {:X} car {} armed {} fights {}", (game::group(e) == cop) as u8, kind(e), game::group(e), game::model(e), game::in_vehicle(e) as u8, crate::moves::held(e) != 0, fights(e) as u8))
            }).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let list: Vec<String> = near.into_iter().take(25).map(|p| p.1).collect();
            let cops = game::peds().into_iter().filter(|e| game::group(*e) == cop).count();
            let cop_cars = game::vehicles().into_iter().filter(|v| game::in_seat(*v, game::DRIVER).is_some_and(|d| game::group(d) == cop)).count();
            game::note(&format!("cops: wanted {level} (player {index}), police {cops}, police driving {cop_cars}, me group {:08X}; {}", game::group(me), list.join(" | ")));
        }
        ("stars", _) => {
            let i = game::call("GET_PLAYER_INDEX", &[])[0];
            let g = |n: &'static str, a: &[u64]| if game::exists(n) { game::call(n, a)[0] as i32 } else { -9 };
            game::note(&format!("stars: by id {} | named ped {} index {} | score ped {} index {} none {} | greater0 ped {} index {}",
                game::wanted(me), g("GET_PLAYER_WANTED_LEVEL", &[me.lo, me.hi]), g("GET_PLAYER_WANTED_LEVEL", &[i]),
                g("GET_WANTED_SCORE", &[me.lo, me.hi]), g("GET_WANTED_SCORE", &[i]), g("GET_WANTED_SCORE", &[]),
                g("IS_PLAYER_WANTED_LEVEL_GREATER", &[me.lo, me.hi, 0]) & 0xFF, g("IS_PLAYER_WANTED_LEVEL_GREATER", &[i, 0]) & 0xFF));
        }
        ("arm", _) => {
            let has = |w: u32| game::exists("HAS_PED_GOT_WEAPON") && game::yes(game::call("HAS_PED_GOT_WEAPON", &[me.lo, me.hi, w.into(), 0, 0]));
            let best = if game::exists("GET_BEST_PED_WEAPON") { game::call("GET_BEST_PED_WEAPON", &[me.lo, me.hi, 0, 1])[0] as u32 } else { 0 };
            let known = [0x362C_337E_u32, 0x6390_0E61, 0xF238_661C, 0x5DD5_E66D, 0x5875_B5DC];
            let owned: Vec<String> = known.iter().filter(|w| has(**w)).map(|w| format!("{w:X}")).collect();
            let pick = Some(best).filter(|b| *b != 0 && *b != 0x5595_784F).or_else(|| known.into_iter().find(|w| has(*w)));
            if let Some(w) = pick {
                game::call("SET_CURRENT_PED_WEAPON", &[me.lo, me.hi, w.into(), 1, 0, 0, 0, 4]);
            }
            game::note(&format!("arm: best {best:X}, owned {owned:?}, drew {pick:X?}, holding {:X}", crate::moves::held(me)));
        }
        ("shoot", [ahead, side]) => {
            let h = game::heading(me);
            let (s, c) = h.sin_cos();
            let at = [here[0] - s * ahead + c * side, here[1] + c * ahead + s * side, here[2] - 0.8];
            game::call("TASK_SHOOT_AT_COORD", &[me.lo, me.hi, game::xy(at), game::f(at[2]), 2000, 0xC6EE_6B4C]);
            game::note(&format!("shooting at {at:?}, holding {:X}, stand-in fired {}", crate::moves::held(me), crate::moves::FIRED.load(std::sync::atomic::Ordering::Relaxed)));
        }
        ("fire", [way, ahead, side]) => {
            let h = game::heading(me);
            let (s, c) = h.sin_cos();
            let at = [here[0] - s * ahead + c * side, here[1] + c * ahead + s * side, here[2] - 0.8];
            let w = crate::moves::held(me);
            let ammo = |w: u32| if game::exists("GET_AMMO_IN_PED_WEAPON") { game::call("GET_AMMO_IN_PED_WEAPON", &[me.lo, me.hi, w.into()])[0] as i32 } else { -9 };
            let name = match *way as i32 {
                1 => "SET_PED_SHOOTS_AT_COORD",
                2 => "_SHOOT_TRIGGER_AT_COORDS",
                _ => "TASK_AIM_GUN_AT_COORD",
            };
            let has = game::exists(name);
            if has {
                match *way as i32 {
                    1 => { game::call(name, &[me.lo, me.hi, game::xy(at), game::f(at[2]), 1]); }
                    2 => { game::call(name, &[me.lo, me.hi, game::xy(at), game::f(at[2]), 1, 0, 0, 0]); }
                    _ => { game::call(name, &[me.lo, me.hi, game::xy(at), game::f(at[2]), 1500, 1, 0]); }
                }
            }
            game::note(&format!("fire {name} exists {has}, holding {w:X}, ammo before {}", ammo(w)));
        }
        ("ammo", _) => {
            let w = crate::moves::held(me);
            let n = if game::exists("GET_AMMO_IN_PED_WEAPON") { game::call("GET_AMMO_IN_PED_WEAPON", &[me.lo, me.hi, w.into()])[0] as i32 } else { -9 };
            game::note(&format!("ammo {n} holding {w:X} shooting {}", game::exists("IS_PED_SHOOTING") && game::yes(game::call("IS_PED_SHOOTING", &[me.lo, me.hi]))));
        }
        ("look", at) => {
            let p = match at {
                [x, y] => Some([*x, *y, here[2]]),
                _ => FRIEND.lock().unwrap_or_else(|e| e.into_inner()).filter(|e| game::alive(*e)).map(game::position),
            };
            if let Some(p) = p {
                game::face(me, (-(p[0] - here[0])).atan2(p[1] - here[1]));
                if game::exists("SET_GAMEPLAY_CAM_RELATIVE_HEADING") {
                    game::call("SET_GAMEPLAY_CAM_RELATIVE_HEADING", &[game::f(0.0), game::f(1.0)]);
                }
                game::note(&format!("look: {:.1} m away", crate::motion::distance(p, here)));
            }
        }
        ("code", _) => {
            let Some(base) = crate::world::base() else { return };
            let friend = FRIEND.lock().unwrap_or_else(|e| e.into_inner()).filter(|e| game::alive(*e));
            // SAFETY: test builds only, for this one build of the game, on its own thread.
            let run = |rva: usize, a: [u64; 4]| unsafe { crate::safely::call("a test's own call", base + rva, a) }.unwrap_or(0);
            let hex = |w: &str| u64::from_str_radix(w.trim_start_matches("0x"), 16).unwrap_or(0);
            let (mut a, mut n, mut off) = ([0u64; 4], 0, None);
            for w in &words[2..] {
                let v = match w.as_ref() {
                    w if w.starts_with('+') => { off = Some(hex(&w[1..]) as usize); continue }
                    "pme" | "pfriend" | "nme" | "nfriend" => {
                        let Some(e) = (if w.ends_with("me") { Some(me) } else { friend }) else { return game::note("code: no friend") };
                        let id = [e.lo, e.hi];
                        let ped = run(0x526_E340, [&raw const id as u64, 0, 0, 0]);
                        if w.starts_with('p') { ped } else {
                            crate::world::bytes(ped as usize + 0x9C, 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]).into())
                        }
                    }
                    w => hex(w),
                };
                if n < 4 { (a[n], n) = (v, n + 1) }
            }
            let r = run(hex(&words[1]) as usize, a);
            let more = off.and_then(|o| crate::world::bytes((r as usize).checked_add(o)?, 64)).map(|b| b.chunks(4).map(|c| format!("{:08X}", u32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect::<Vec<_>>().join(" "));
            game::note(&format!("code {}: {r:X} {}", words[1..].join(" "), more.unwrap_or_default()));
        }
        ("heat", _) => crate::heat::ASKED.store(true, Relaxed),
        ("guns", _) => {
            let friend = FRIEND.lock().unwrap_or_else(|e| e.into_inner()).filter(|e| game::alive(*e));
            for (who, e) in [("me", Some(me)), ("friend", friend)] {
                let Some(e) = e else { continue };
                let all: Vec<String> = (0..18u64).filter_map(|p| {
                    let g = gun_at(e, p)?;
                    let bone = |a: Entity| game::position(a).map(|v| (v * 100.0).round() / 100.0);
                    Some(format!("{p}: visible {} model {:X} at {:?}", game::yes(game::call("IS_ENTITY_VISIBLE", &[g.lo, g.hi])), game::model(g), bone(g)))
                }).collect();
                game::note(&format!("guns of {who} at {:?}: {}", game::position(e), all.join(" | ")));
            }
        }
        ("native", _) => {
            static BUF: Mutex<[u64; 8]> = Mutex::new([0; 8]);
            let friend = FRIEND.lock().unwrap_or_else(|e| e.into_inner()).filter(|e| game::alive(*e));
            let mut buf = BUF.lock().unwrap_or_else(|e| e.into_inner());
            let Some(name) = words.get(1) else { return };
            let name: &'static str = Box::leak(name.to_string().into_boxed_str());
            let mut args: Vec<u64> = Vec::new();
            for w in &words[2..] {
                match w.as_ref() {
                    "me" => args.extend([me.lo, me.hi]),
                    "friend" | "gun" => {
                        let e = if w.starts_with('g') { friend.and_then(crate::moves::gun) } else { friend };
                        let Some(e) = e else { return game::note(&format!("native {name}: no {w}")) };
                        args.extend([e.lo, e.hi]);
                    }
                    w if w.starts_with("mine") || w.starts_with("their") => {
                        let who = if w.starts_with('m') { Some(me) } else { friend };
                        let place = w.trim_start_matches(char::is_alphabetic).parse().unwrap_or(0);
                        let Some(g) = who.and_then(|e| gun_at(e, place)) else { return game::note(&format!("native {name}: no {w}")) };
                        args.extend([g.lo, g.hi]);
                    }
                    "buf" => args.push(buf.as_mut_ptr() as u64),
                    w if w.starts_with("0x") => args.push(u64::from_str_radix(&w[2..], 16).unwrap_or(0)),
                    w if w.contains('.') => args.push(game::f(w.parse().unwrap_or(0.0))),
                    w => args.push(w.parse::<i64>().unwrap_or(0) as u64),
                }
            }
            if !game::exists(name) {
                return game::note(&format!("native {name}: unknown"));
            }
            let r = game::call(name, &args);
            game::note(&format!("native {name}: {:X} {:X} buf {:X?}", r[0], r[1], &buf[..4]));
        }
        ("facecops", _) => {
            let mut cops: Vec<(f32, Entity)> = game::peds().into_iter().filter(|e| *e != me && game::police(*e)).map(|e| (far(&e), e)).collect();
            cops.sort_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((d, e)) = cops.first() {
                let p = game::position(*e);
                let yaw = (-(p[0] - here[0])).atan2(p[1] - here[1]);
                game::face(me, yaw);
                if game::exists("SET_GAMEPLAY_CAM_RELATIVE_HEADING") {
                    game::call("SET_GAMEPLAY_CAM_RELATIVE_HEADING", &[game::f(0.0), game::f(1.0)]);
                }
                game::note(&format!("facecops: {} police, nearest {d:.0} m, visible {}", cops.len(), game::exists("IS_ENTITY_VISIBLE") && game::yes(game::call("IS_ENTITY_VISIBLE", &[e.lo, e.hi]))));
            } else {
                game::note("facecops: none");
            }
        }
        ("facefight", _) => {
            let mut near: Vec<(f32, Entity)> = game::peds().into_iter().filter(|e| *e != me && game::human(*e)).map(|e| (far(&e), e)).filter(|p| p.0 < 40.0).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let melee = |e: Entity| game::exists("IS_PED_IN_MELEE_COMBAT") && game::yes(game::call("IS_PED_IN_MELEE_COMBAT", &[e.lo, e.hi]));
            let fighting: Vec<String> = near.iter().filter(|p| melee(p.1)).map(|(d, e)| format!("{d:.1}m hp {}/{}", game::health(*e), game::max_health(*e))).collect();
            if let Some((_, e)) = near.iter().find(|p| melee(p.1)).or(near.first()) {
                let p = game::position(*e);
                game::face(me, (-(p[0] - here[0])).atan2(p[1] - here[1]));
                if game::exists("SET_GAMEPLAY_CAM_RELATIVE_HEADING") {
                    game::call("SET_GAMEPLAY_CAM_RELATIVE_HEADING", &[game::f(0.0), game::f(1.0)]);
                }
            }
            game::note(&format!("facefight: {} near, fighting: {fighting:?}", near.len()));
        }
        ("fired", _) => game::note(&format!("stand-in fired {}", crate::moves::FIRED.load(std::sync::atomic::Ordering::Relaxed))),
        ("changes", _) => game::note(&format!("changes: {}", changes())),
        ("cars", _) => {
            for c in game::vehicles().into_iter().filter(|c| f32::from_bits(game::call("GET_ENTITY_SPEED", &[c.lo, c.hi])[0] as u32) > 1.0).take(12) {
                game::note(&format!("own moving {:.0} m away: {}", far(&c), insides(c)));
            }
            for c in game::vehicles().into_iter().filter(|c| far(c) < 60.0).take(8) {
                game::note(&format!("own near {:.0} m away: {}", far(&c), insides(c)));
            }
        }
        ("out", _) => {
            if let Some((car, _)) = game::ride(me) {
                game::get_out(me, car);
            }
        }
        ("stop", _) => {
            game::call("CLEAR_PED_TASKS", &[me.lo, me.hi, 0, 0]);
        }
        _ => game::note(&format!("dev: what is {order:?}?")),
    }
}

pub fn sample() {
    static SEEN: std::sync::Mutex<(u32, u32, Vec<(String, u32)>)> = std::sync::Mutex::new((0, 0, Vec::new()));
    let Some(me) = game::player() else { return };
    let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let frame = game::call("GET_FRAME_COUNT", &[])[0] as u32;
    s.1 = if s.0 == frame { s.1 + 1 } else { 0 };
    s.0 = frame;
    let line = format!("round {} {}", s.1.min(12), crate::world::moves_line(me));
    match s.2.iter_mut().find(|l| l.0 == line) {
        Some(l) => l.1 += 1,
        None => s.2.push((line, 1)),
    }
    if s.2.iter().map(|l| l.1).sum::<u32>() >= 6000 {
        s.2.sort_by_key(|l| std::cmp::Reverse(l.1));
        let all: Vec<String> = s.2.iter().take(24).map(|l| format!("\n      {}x {}", l.1, l.0)).collect();
        game::note(&format!("moves:{}", all.concat()));
        s.2.clear();
    }
}
