//! The game's three lists of things still being made. Each has a hundred places and the game doesn't
//! check: one too many lands on a lock, and everything waits for ever (found by ReVIved, A106).
use std::sync::OnceLock;

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const MANAGER: usize = 0x99A_AD30;
const LISTS: [(usize, usize); 3] = [(0x2F60, 0x3428), (0x30F8, 0x3440), (0x3290, 0x3458)];

pub fn read<const N: usize>(at: usize) -> Option<[u32; N]> {
    let (mut v, mut got) = ([0u32; N], 0);
    // SAFETY: a checked copy of our own process's memory; a bad address fails.
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as _, v.as_mut_ptr().cast(), N * 4, &mut got) };
    (ok != 0 && got == N * 4).then_some(v)
}

pub fn bytes(at: usize, n: usize) -> Option<Vec<u8>> {
    let (mut v, mut got) = (vec![0u8; n], 0);
    // SAFETY: as in [`read`].
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), at as _, v.as_mut_ptr().cast(), n, &mut got) };
    (ok != 0 && got == n).then_some(v)
}

const SCRIPTS_LOCK: usize = 0xAAD_44E0;
const GIVE_BACK: usize = 0x4D9_DAB0;
const GIVE_BACK_IS: [u8; 24] = [
    0x48, 0x8B, 0x01, 0xFF, 0x49, 0x10, 0x75, 0x2A, 0x49, 0xB8, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0x44, 0x8D, 0x48, 0xFF, 0x48, 0x89,
];

fn held(words: [u32; 5]) -> Option<(u32, u32)> {
    (words[1] != u32::MAX && (1..100).contains(&words[4])).then_some((words[1], words[4]))
}

pub fn free_scripts_lock() -> String {
    let Some(b) = base() else { return "another build of the game".into() };
    let look = || read::<5>(b + SCRIPTS_LOCK).and_then(held);
    let Some(first) = look() else { return "the scripts' lock is free".into() };
    for _ in 0..25 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        if look() != Some(first) {
            return "the scripts' lock is in use by others".into();
        }
    }
    if bytes(b + GIVE_BACK, GIVE_BACK_IS.len()).is_none_or(|now| now != GIVE_BACK_IS) {
        return "the scripts' lock is stuck, and what frees it isn't as expected".into();
    }
    // SAFETY: the game's own function, checked to be there; it takes the lock's address and nothing else.
    let give_back: extern "win64" fn(usize) = unsafe { std::mem::transmute(b + GIVE_BACK) };
    (0..first.1).for_each(|_| give_back(b + SCRIPTS_LOCK));
    format!("the scripts' lock was stuck {} deep, given back", first.1)
}

const PHYSICS: usize = 0xA95_DEE0;
const AT_WORK: usize = 0x2_0C34;

pub const SIZE: u32 = 0x0B06_D000;

pub fn base() -> Option<usize> {
    static BASE: OnceLock<Option<usize>> = OnceLock::new();
    *BASE.get_or_init(|| crate::boot::game().filter(|g| g.1 == SIZE as _).map(|g| g.0 as usize))
}

fn pointer(at: usize) -> Option<usize> {
    let [lo, hi] = read::<2>(at)?;
    Some((lo as usize) | (hi as usize) << 32).filter(|p| *p != 0)
}

pub fn physics_at_work() -> bool {
    base().and_then(|b| read::<1>(pointer(b + PHYSICS)? + AT_WORK)).is_some_and(|b| b[0] & 0xFF != 0)
}

const OBJECT: usize = 0x35_0170;
const ANIMATED: usize = 0x4D9_FA40;

fn parts(rows: [u32; 4]) -> impl Iterator<Item = u8> {
    rows.into_iter().flat_map(u32::to_le_bytes).take(12).enumerate().filter(|(i, p)| i % 6 != 0 && *p < 30).map(|(_, p)| p)
}

fn object(e: crate::game::Entity) -> Option<(usize, u32)> {
    let base = base()?;
    // SAFETY: the game's own look-up, at its place in the one build `base` accepts. It only reads.
    let object = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*const crate::game::Entity) -> usize>(base + OBJECT)(&e) };
    let id = read::<1>(object.checked_add(0x9C).filter(|_| object != 0)?)?[0];
    Some((object, id))
}

pub fn place_of(e: crate::game::Entity) -> Option<usize> {
    object(e).map(|o| o.0)
}

const GUN: usize = 0x523_F870;
pub fn gun_of(e: crate::game::Entity) -> Option<usize> {
    static SAME: OnceLock<bool> = OnceLock::new();
    let base = base()?;
    let first = [0x48, 0x83, 0xEC, 0x28, 0xE8, 0x57, 0xA7, 0xCF, 0xFF, 0x48, 0x85, 0xC0, 0x74, 0x0C, 0x48, 0x8B, 0x80, 0x08, 0x1F, 0x00, 0x00, 0x48, 0x83, 0xC4, 0x28, 0xC3];
    if !*SAME.get_or_init(|| bytes(base + GUN, first.len()).is_some_and(|b| b == first)) {
        return None;
    }
    let (_, id) = object(e)?;
    // SAFETY: the game's own look-up, its bytes just checked. It only reads, and gives 0 for anything else.
    Some(unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(u32) -> usize>(base + GUN)(id) }).filter(|g| *g != 0)
}

const CONTROLS: usize = 0x4EC_2D10;
/// Whether it can be steered. The game's steering and handbrake functions read through this without
/// looking, and end the game for something without it, such as a trailer (found by larp-coop,
/// https://github.com/d1ll3x3/larp-coop, GPL-3.0-or-later).
pub fn steerable(e: crate::game::Entity) -> bool {
    fn look(e: crate::game::Entity) -> Option<bool> {
        static SAME: OnceLock<bool> = OnceLock::new();
        let base = base()?;
        if !*SAME.get_or_init(|| bytes(base + CONTROLS, 12).is_some_and(|b| b == [0x89, 0xC8, 0x25, 0, 0, 0x3E, 0, 0x3D, 0, 0, 0x04, 0])) {
            return None;
        }
        let (_, id) = object(e)?;
        // SAFETY: the game's own look-up, its first bytes just checked. It only reads.
        Some(unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(u32) -> usize>(base + CONTROLS)(id) } != 0)
    }
    look(e).unwrap_or(false)
}

const TAKE_OFF: usize = 0x3F3_0D40;
/// Takes a vehicle about to be deleted off the list of half-made ones: a deleted one would hold its
/// place there for good (ReVIved-MP's veh_pending_drop, GPL-3.0). Whether it was still on it.
pub fn take_off(e: crate::game::Entity) -> bool {
    fn look(e: crate::game::Entity) -> Option<bool> {
        static SAME: OnceLock<bool> = OnceLock::new();
        let base = base()?;
        let manager = pointer(base + MANAGER)?;
        let list = manager + LISTS[2].0;
        let [room, n] = read::<2>(list)?;
        if room != 100 || n == 0 {
            return None;
        }
        let (object, id) = object(e)?;
        if id & 0x3E_0000 != 0x4_0000 || !read::<100>(list + 8)?[..n.min(100) as usize].contains(&id) {
            return None;
        }
        let same = *SAME.get_or_init(|| {
            bytes(base + TAKE_OFF, 22).is_some_and(|b| b == [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x8B, 0x81, 0x58, 0x34, 0, 0])
                && bytes(base + TAKE_OFF + 0xEF, 11).is_some_and(|b| b == [0x48, 0x81, 0xC7, 0x90, 0x32, 0, 0, 0x48, 0x89, 0xFA, 0xE8])
        });
        if !same {
            return None;
        }
        // SAFETY: the game's own function, checked just now; it takes the list's lock itself.
        unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize)>(base + TAKE_OFF)(manager, object) };
        Some(true)
    }
    look(e).unwrap_or(false)
}

pub fn moves_at_work(e: crate::game::Entity) -> bool {
    fn look(e: crate::game::Entity) -> Option<bool> {
        let base = base()?;
        // SAFETY: the game's own look-ups, at their places in the one build `base` accepts. They only read.
        let object = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*const crate::game::Entity) -> usize>(base + OBJECT)(&e) };
        let id = read::<1>(object.checked_add(0x9C).filter(|_| object != 0)?)?[0];
        // SAFETY: as above.
        let moves = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(u32) -> usize>(base + ANIMATED)(id) };
        let rows = read::<4>(moves.checked_add(0x18).filter(|_| moves != 0)?)?;
        Some(parts(rows).any(|p| {
            let state = pointer(moves + 0xA0 + usize::from(p) * 8).and_then(|t| read::<1>(t + 0x38 + 0xC5));
            state.is_some_and(|s| s[0] & 0xFFFF != 0)
        }))
    }
    look(e).unwrap_or(false)
}

#[cfg(feature = "dev")]
pub fn moves_line(e: crate::game::Entity) -> String {
    let Some(base) = base() else { return "?".into() };
    // SAFETY: as in [`moves_at_work`].
    let object = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*const crate::game::Entity) -> usize>(base + OBJECT)(&e) };
    if object == 0 { return "none".into() }
    let id = read::<1>(object + 0x9C).map_or(0, |i| i[0]);
    // SAFETY: as above.
    let moves = unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(u32) -> usize>(base + ANIMATED)(id) };
    if moves == 0 { return "no moves".into() }
    let Some(rows) = read::<4>(moves + 0x18) else { return "?".into() };
    let state = |p: u8| if p >= 30 { "--".to_string() } else {
        pointer(moves + 0xA0 + usize::from(p) * 8).and_then(|t| read::<1>(t + 0x38 + 0xC5)).map_or("??".into(), |s| format!("{:x}{:x}", s[0] & 0xFF, s[0] >> 8 & 0xFF))
    };
    let row: Vec<String> = rows.iter().flat_map(|r| r.to_le_bytes()).take(12).map(state).collect();
    let n = |at: usize| read::<1>(base + at).map_or(9, |v| v[0] & 0xFF);
    format!("{} / {} rows {}{} ph {}", row[..6].join(" "), row[6..].join(" "), n(0x9E4_0E88), n(0x9E3_9D98), u8::from(physics_at_work()))
}

const THREADS: usize = 0x9DF_7858;
const THREAD_COUNT: usize = 0x9DF_7860;

#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    pub id: u32,
    pub state: u8,
    pub hash: u32,
    pub text: String,
}

pub fn threads() -> Vec<Thread> {
    let Some(base) = base() else { return Vec::new() };
    let (Some(list), Some(n)) = (pointer(base + THREADS), read::<1>(base + THREAD_COUNT)) else { return Vec::new() };
    let n = (n[0] & 0xFFFF).min(512) as usize;
    (0..n).filter_map(|i| {
        let t = pointer(list + i * 8)?;
        let [id] = read::<1>(t + 0x348)?;
        let state = (read::<1>(t + 0x344)?[0] & 0xFF) as u8;
        let [hash] = read::<1>(t + 0x2B8)?;
        let raw: Vec<u8> = read::<16>(t + 0x278)?.into_iter().flat_map(u32::to_le_bytes).collect();
        let text = printable(&raw);
        (id != 0 && state < 4).then_some(Thread { id, state, hash, text })
    }).collect()
}

fn printable(raw: &[u8]) -> String {
    raw.split(|b| !(0x20..0x7F).contains(b)).filter(|r| r.len() >= 4).max_by_key(|r| r.len()).map_or(String::new(), |r| String::from_utf8_lossy(r).into())
}

const SCRIPT_CARS: usize = 0xA4A_CA50;

pub fn script_cars() -> Option<u32> {
    read::<1>(base()? + SCRIPT_CARS).map(|b| b[0]).filter(|n| *n < 1000)
}

pub fn unfinished() -> Option<[(u32, u32); 3]> {
    let manager = pointer(base()? + MANAGER)?;
    let mut all = [(0, 0); 3];
    for (out, (list, lock)) in all.iter_mut().zip(LISTS) {
        let [room, n] = read::<2>(manager + list)?;
        if room != 100 {
            return None;
        }
        *out = (n, read::<1>(manager + lock)?[0]);
    }
    Some(all)
}

/// Pools of the game with a fixed number of places: it doesn't look, and ends or misbehaves without one.
/// Where the pointer to each is, the size of a thing in it, and the bits of a place's number, which one
/// less than all of ends the list of free places. From FasterMP (drawable_health.rs, script_tracker.rs,
/// GPL-3.0-or-later).
struct Pool(usize, u32, u32);
const SCRIPT_THINGS: Pool = Pool(0x7BC_4FD8, 120, 0x1_FFFF);
const MOVEMENTS: Pool = Pool(0xA9E_8AD0, 1536, 0xFF_FFFF);
const DRAWABLES: Pool = Pool(0x8FE_0848, 1792, 0x1_FFFF);

fn places_left(p: &Pool, w: [u32; 13]) -> Option<u32> {
    let (room, used, first, end) = (w[3], w[4], w[8], p.2 - 1);
    let sound = w[2] == p.1 && w[12] == p.2 && room != 0 && room <= end && used <= room && (first < room || first == end);
    sound.then(|| if first == end { 0 } else { room - used })
}
fn left_in(p: &Pool) -> Option<u32> {
    places_left(p, read(pointer(base()? + p.0)?)?)
}

pub fn script_room() -> bool {
    left_in(&SCRIPT_THINGS).is_none_or(|n| n >= 48)
}
pub fn movements_left() -> Option<u32> {
    left_in(&MOVEMENTS)
}
pub fn drawables_left() -> Option<u32> {
    left_in(&DRAWABLES)
}

pub fn pools_line() -> String {
    let n = |v: Option<u32>| v.map_or("?".into(), |n| n.to_string());
    format!("room left: script things {}  movements {}  drawables {}", n(left_in(&SCRIPT_THINGS)), n(movements_left()), n(drawables_left()))
}

pub fn line() -> String {
    unfinished().map_or("unknown".into(), |l| format!("objects {} people {} vehicles {}  locks {:x} {:x} {:x}", l[0].0, l[1].0, l[2].0, l[0].1, l[1].1, l[2].1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_nobody_has_is_free() {
        assert_eq!(held([0, u32::MAX, 0, 0, 0]), None);
        assert_eq!(held([3, 7, 0, 0, 1]), Some((7, 1)));
        assert_eq!([0, 5000].map(|n| held([1, 7, 0, 0, n])), [None; 2]);
        assert_eq!(free_scripts_lock(), "another build of the game");
    }

    #[test]
    fn names_are_found_among_bytes() {
        assert_eq!(printable(b"\0\x01ab\0main_story\0\xff"), "main_story");
        assert_eq!(printable(b"\0abc\0"), "");
    }

    #[test]
    fn places_left_are_told_only_from_a_sound_pool() {
        let head = |size, room, used, first, bits| {
            let mut w = [0; 13];
            (w[2], w[3], w[4], w[8], w[12]) = (size, room, used, first, bits);
            w
        };
        let left = |w| places_left(&DRAWABLES, w);
        assert_eq!(left(head(1792, 200, 150, 3, 0x1_FFFF)), Some(50));
        assert_eq!((left(head(1792, 200, 200, 0x1_FFFE, 0x1_FFFF)), left(head(1792, 200, 199, 0x1_FFFE, 0x1_FFFF))), (Some(0), Some(0)));
        for bad in [head(1536, 200, 1, 3, 0x1_FFFF), head(1792, 0, 0, 0, 0x1_FFFF), head(1792, 200, 201, 3, 0x1_FFFF), head(1792, 200, 1, 200, 0x1_FFFF), head(1792, 200, 1, 3, 0)] {
            assert_eq!(left(bad), None);
        }
    }

    #[test]
    fn the_first_byte_of_a_row_is_no_part() {
        let bytes = [30, 3, 4, 5, 6, 7, 1, 30, 30, 30, 30, 30, 9, 9, 9, 9];
        let rows = std::array::from_fn(|i| u32::from_le_bytes(std::array::from_fn(|n| bytes[i * 4 + n])));
        assert_eq!(parts(rows).collect::<Vec<_>>(), [3, 4, 5, 6, 7]);
    }
}
