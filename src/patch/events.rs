use super::{Code, DATA, Site, is_in, jump, step};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

const BEGINS: usize = 97;
const ENDS: usize = 98;
pub(super) const AT_THEM: usize = 0x8CC;
const _: () = assert!(AT_THEM >= step::CHANGING + 4 && AT_THEM + 4 <= super::LOCKS);

#[derive(Clone, Copy)]
pub(super) struct Turns {
    pub begins: usize,
    pub ends: usize,
    pub at: usize,
}
const TURNS: Turns = Turns { begins: BEGINS, ends: ENDS, at: AT_THEM };
const BOTH: [Turns; 2] = [TURNS, super::trees::TURNS];

pub(super) fn with(n: usize) -> &'static [usize] {
    const PAIRS: [[usize; 2]; 2] = [[BOTH[0].begins, BOTH[0].ends], [BOTH[1].begins, BOTH[1].ends]];
    PAIRS.iter().find(|p| p.contains(&n)).map_or(&[], |p| p)
}

const BEGINS_IS: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xD8, 0, 0, 0];
pub(super) fn begins(data: usize, turns: Turns, is: &[u8], back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x9C, 0x50, 0x51, 0x52, 0x53]); // pushfq; push rax, rcx, rdx, rbx
    c.put(&[0x48, 0xB9]).put(&(data + turns.at).to_le_bytes()).put(&[0xF0, 0xFF, 0x01]); // mov rcx, at them; lock inc dword [rcx]
    step::wait(&mut c, data, turns.begins);
    c.put(&[0x5B, 0x5A, 0x59, 0x58, 0x9D]).put(is).put(&jump(back)); // pop rbx, rdx, rcx, rax; popfq
    c.0
}

const ENDS_IS: [u8; 15] = [0x48, 0x8D, 0x88, 0xB0, 0, 0, 0, 0x31, 0xD2, 0x41, 0xB0, 1, 0x48, 0x89, 0xC7];
pub(super) fn ends(data: usize, turns: Turns, is: &[u8], back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0xB9]).put(&(data + turns.at).to_le_bytes()).put(&[0x83, 0x39, 0]); // mov rcx, at them; cmp dword [rcx], 0
    let none = c.hop(0x7E);
    c.put(&[0xF0, 0xFF, 0x09]); // lock dec dword [rcx]
    c.land(none);
    c.put(is).put(&jump(back));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    const CALLS: &[u8] = &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0xE8, 0x02, 0x04, 0, 0];
    vec![
        site(0xA7_6B40, &BEGINS_IS, begins(data, TURNS, &BEGINS_IS, b + 0xA7_6B53)).out(b + 0xA7_6730, CALLS),
        site(0xA7_674D, &ENDS_IS, ends(data, TURNS, &ENDS_IS, b + 0xA7_675C)).out(b + 0xA7_6730, CALLS),
    ]
}

fn counts() -> impl Iterator<Item = &'static AtomicI32> {
    let data = DATA.load(SeqCst);
    // SAFETY: our own page, there until the game ends, on a border of four.
    BOTH.into_iter().filter(move |t| data != 0 && is_in(t.begins) && is_in(t.ends)).map(move |t| unsafe { &*((data + t.at) as *const AtomicI32) })
}
pub fn heeded() -> bool {
    counts().next().is_some()
}
pub fn at_work() -> bool {
    counts().any(|n| n.load(SeqCst) > 0)
}
pub fn forget() {
    counts().for_each(|n| n.store(0, SeqCst));
}

pub fn deletes(name: &str) -> bool {
    ["TASK_", "_TASK_", "CLEAR_PED_", "FORCE_PED_", "SET_PED_TO_"].iter().any(|s| name.starts_with(s))
        || matches!(name, "SET_BLOCKING_OF_NON_TEMPORARY_EVENTS" | "SET_PED_KEEP_TASK" | "MAKE_PED_RELOAD")
        || step::changes(name)
}

#[cfg(test)]
mod tests {
    use super::super::NAMES;
    use super::super::more::tests::{RAX, RCX, RSP, Rig, WAY, alike};
    use super::super::tests::{counted, made};
    use super::*;
    use std::sync::atomic::AtomicU32;

    fn at_them(data: usize, turns: Turns) -> &'static AtomicI32 {
        // SAFETY: a page `made` handed over, kept.
        unsafe { &*((data + turns.at) as *const AtomicI32) }
    }
    fn changing(data: usize) -> &'static AtomicU32 {
        // SAFETY: as above.
        unsafe { &*((data + step::CHANGING) as *const AtomicU32) }
    }

    #[test]
    fn it_says_when_it_is_at_them_and_changes_nothing_else() {
        says_when_it_begins(TURNS, &BEGINS_IS);
        says_when_it_begins(super::super::trees::TURNS, &super::super::sites(0x1_4000_0000, 0x5000)[super::super::trees::TURNS.begins].expect);
    }
    fn says_when_it_begins(turns: Turns, is: &[u8]) {
        let rig = Rig::new();
        let (code, data) = made(|d| begins(d, turns, is, rig.way(1)));
        let theirs = rig.run(rig.games(is), &[]);
        let ours = rig.run(code, &[]);
        alike(&ours, &theirs, &[]);
        assert_eq!((ours[WAY], ours[RSP]), (1, theirs[RSP]));
        assert_eq!((at_them(data, turns).load(SeqCst), counted(data, turns.begins)), (1, 0));
        changing(data).store(u32::MAX, SeqCst);
        let began = std::time::Instant::now();
        alike(&rig.run(code, &[]), &theirs, &[]);
        assert!(began.elapsed().as_micros() >= 500 && began.elapsed().as_secs() < 2);
        assert_eq!((at_them(data, turns).load(SeqCst), counted(data, turns.begins)), (2, 1));
        // By itself it isn't kept waiting.
        // SAFETY: a plain question.
        changing(data).store(unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }, SeqCst);
        rig.run(code, &[]);
        assert_eq!(counted(data, turns.begins), 1);
    }

    #[test]
    fn it_says_when_it_is_done_and_never_goes_under_none() {
        let rig = Rig::new();
        let (code, data) = made(|d| ends(d, TURNS, &ENDS_IS, rig.way(1)));
        let theirs = rig.run(rig.games(&ENDS_IS), &[]);
        at_them(data, TURNS).store(2, SeqCst);
        for left in [1, 0, 0] {
            let ours = rig.run(code, &[]);
            alike(&ours, &theirs, &[]);
            assert_eq!((ours[WAY], ours[RCX], at_them(data, TURNS).load(SeqCst)), (1, ours[RAX] + 0xB0, left));
        }
    }

    #[test]
    fn what_deletes_events_is_kept_out_and_questions_are_not() {
        for name in ["SET_PED_INTO_VEHICLE", "SET_ENTITY_COORDS_NO_OFFSET", "RESURRECT_PED", "TASK_LEAVE_VEHICLE", "_TASK_INTIMIDATED_2", "CLEAR_PED_TASKS", "DELETE_PED"] {
            assert!(deletes(name), "{name}");
        }
        for name in ["GET_IS_TASK_ACTIVE", "IS_PED_IN_ANY_VEHICLE", "GET_ENTITY_COORDS", "PLAYER_PED_ID", "SET_ENTITY_VELOCITY_X"] {
            assert!(!deletes(name), "{name}");
        }
    }

    #[test]
    fn the_places_are_in_the_order_of_their_names_and_go_in_together() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        assert_eq!((all[BEGINS].at, NAMES[BEGINS]), (0x1_40A7_6B40, "events begun"));
        assert_eq!((all[ENDS].at, NAMES[ENDS]), (0x1_40A7_674D, "events done"));
        assert_eq!((with(BEGINS), with(ENDS), with(ENDS - 2).len()), (&[BEGINS, ENDS][..], &[BEGINS, ENDS][..], 0));
    }
}
