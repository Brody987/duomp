use super::{Code, Site, jump};

const ANSWER: usize = 99;
const COUNTED: usize = 100;
const CAST: usize = 101;
const LOWEST: [u8; 4] = [0, 0, 1, 0];

const ANSWER_IS: [u8; 17] = [0x4A, 0x8B, 0x94, 0x30, 0x90, 0x15, 0, 0, 0x4C, 0x8B, 0x34, 0x0A, 0x4D, 0x21, 0xEE, 0x74, 0xD1];
fn answer(data: usize, back: usize, nobody: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&ANSWER_IS[..15]);
    let none = c.hop(0x74);
    c.put(&[0x49, 0x81, 0xFE]).put(&LOWEST); // cmp r14, 10000h
    let free = c.hop(0x72);
    c.put(&jump(back));
    c.land(free);
    c.count(data, ANSWER).put(&[0xC7, 0x43, 0x18, 0, 0, 0, 0]); // mov dword [rbx+18h], 0
    c.land(none);
    c.put(&jump(nobody));
    c.0
}

const COUNTED_IS: [u8; 18] = [0xB9, 0x5F, 0, 0, 0, 0x4C, 0x89, 0xC6, 0x48, 0x8B, 0x1A, 0x31, 0xD2, 0xC4, 0xC1, 0x78, 0x29, 0x07];
fn count_of(data: usize, back: usize, wrong: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x81, 0xFA]).put(&LOWEST); // cmp rdx, 10000h
    let free = c.hop(0x72);
    c.put(&[0x48, 0x83, 0x3A, 0]); // cmp qword [rdx], 0
    let no_kind = c.hop(0x74);
    c.put(&COUNTED_IS).put(&jump(back));
    c.land(free);
    c.land(no_kind);
    c.count(data, COUNTED).put(&[0x31, 0xDB]).put(&jump(wrong)); // xor ebx, ebx
    c.0
}

const CAST_IS: [u8; 17] = [0x49, 0x8B, 0x45, 0, 0x4C, 0x8B, 0x48, 0xF8, 0x4D, 0x85, 0xC9, 0x0F, 0x84, 0x26, 0x5B, 0, 0];
fn cast(data: usize, back: usize, next: usize, wrong: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&CAST_IS[..11]);
    let none = c.hop(0x74);
    c.put(&[0x49, 0x81, 0xF9]).put(&LOWEST); // cmp r9, 10000h
    let free = c.hop(0x72);
    c.put(&[0x4D, 0x89, 0xC8, 0x49, 0xC1, 0xE8, 47]); // mov r8, r9; shr r8, 47: no address a program can have
    let nowhere = c.hop(0x75);
    c.put(&[0x49, 0x83, 0x39, 0]); // cmp qword [r9], 0
    let no_kind = c.hop(0x74);
    c.put(&jump(back));
    c.land(none);
    c.put(&jump(next));
    [free, nowhere, no_kind].into_iter().for_each(|h| c.land(h));
    c.count(data, CAST).put(&[0x48, 0x8D, 0x40, 0xF8]).put(&jump(wrong)); // lea rax, [rax-8]
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    vec![
        site(0x67_2076, &ANSWER_IS, answer(data, b + 0x67_2087, b + 0x67_2058)).out(b + 0x67_2058, &[0x45, 0x31, 0xF6, 0xEB, 0x36]),
        site(0x73_A304, &COUNTED_IS, count_of(data, b + 0x73_A316, b + 0x73_A451)).out(b + 0x73_A451, &[0x89, 0xD8, 0x48, 0x81, 0xC4, 0xD0, 0, 0, 0]),
        site(0x3DE_3AEE, &CAST_IS, cast(data, b + 0x3DE_3AFF, b + 0x3DE_9625, b + 0x3DE_3B5B)).out(b + 0x3DE_3B5B, &[0x48, 0xC7, 0, 0, 0, 0, 0, 0xE9]),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, R14, RAX, RCX, RDX, RSP, Rig, WAY, alike, at};
    use super::super::tests::{counted, made, thing};
    use super::super::{COUNTS, NAMES};
    use super::*;

    const RBX: usize = 3;
    const R8: usize = 8;
    const R9: usize = 9;
    const R13: usize = 13;
    const R15: usize = 15;

    #[test]
    fn an_answer_for_a_place_that_is_free_is_for_nobody() {
        let rig = Rig::new();
        let code = made(|d| answer(d, rig.way(1), rig.way(2)));
        let theirs = made(|_| [&ANSWER_IS[..15], &[0x74, 14], &jump(rig.way(1)), &jump(rig.way(2))].concat()).0;
        for (holds, way) in [(0x7FF6_1234_5678u64, 1), (0, 2), (0x7E, 2), (0xFFFF, 2), (0x1_0000, 1)] {
            let free = (1..0x1_0000).contains(&holds);
            let places = thing(&[(0x40, holds | 1 << 60)]);
            let (table, waits) = (thing(&[(0x590, at(&places))]), thing(&[(0x18, 0x1234_5678_8000_0042)]));
            let regs = [(RAX, at(&table) - 0x1000), (R14, 0), (RCX, 0x40), (R13, 0x0FFF_FFFF_FFFF_FFFF), (RBX, at(&waits))];
            let [ours, games] = [code.0, theirs].map(|c| rig.run(c, &regs));
            alike(&ours, &games, if free { &[WAY, FLAGS] } else { &[FLAGS] });
            assert_eq!((ours[WAY], ours[RSP], ours[R14]), (way, games[RSP], holds));
            assert_eq!(waits[3], if free { 0x1234_5678_0000_0000 } else { 0x1234_5678_8000_0042 });
        }
        assert_eq!(counted(code.1, ANSWER), 2);
    }

    #[test]
    fn an_object_without_a_kind_is_of_the_wrong_one() {
        let rig = Rig::new();
        let code = made(|d| count_of(d, rig.way(1), rig.way(2)));
        let room = [0u128; 2];
        let regs = |o| [(RDX, o), (R15, room.as_ptr() as u64)];
        let whole = thing(&[(0, 0x55)]);
        let [ours, games] = [code.0, rig.games(&COUNTED_IS)].map(|c| rig.run(c, &regs(at(&whole))));
        alike(&ours, &games, &[]);
        assert_eq!((ours[WAY], ours[RSP], ours[RBX], counted(code.1, COUNTED)), (1, games[RSP], 0x55, 0));
        let gone = thing(&[]);
        for (n, o) in [at(&gone), 0x7E, 0].into_iter().enumerate() {
            let [ours, straight] = [code.0, rig.way(2)].map(|c| rig.run(c, &regs(o)));
            alike(&ours, &straight, &[RBX, FLAGS]);
            assert_eq!((ours[WAY], ours[RSP], ours[RBX], counted(code.1, COUNTED)), (2, straight[RSP], 0, n as u32 + 1));
        }
    }

    #[test]
    fn what_cant_be_an_object_is_of_no_kind_a_script_asks_for() {
        let rig = Rig::new();
        let code = made(|d| cast(d, rig.way(1), rig.way(2), rig.way(3)));
        let (whole, gone) = (thing(&[(0, 0x55)]), thing(&[]));
        let mut bad = 0;
        for (holds, way) in [(at(&whole), 1), (0, 2), (0xE8, 3), (0xFFFF, 3), (1 << 47, 3), (u64::MAX, 3), (at(&gone), 3)] {
            let stack = [7, holds, 9];
            let top = at(&stack) + 16;
            let holder = [top];
            let regs = [(R13, at(&holder))];
            let [ours, straight] = [code.0, rig.way(way)].map(|c| rig.run(c, &regs));
            alike(&ours, &straight, &[RAX, R8, R9, FLAGS]);
            bad += u32::from(way == 3);
            assert_eq!((ours[WAY], ours[RSP], ours[R9], counted(code.1, CAST)), (u64::from(way), straight[RSP], holds, bad));
            assert_eq!(ours[RAX], if way == 3 { at(&stack) + 8 } else { top });
        }
    }

    #[test]
    fn the_places_are_in_the_order_of_their_names() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, at, name) in [(ANSWER, 0x67_2076, "late answer"), (COUNTED, 0x73_A304, "object without a kind"), (CAST, 0x3DE_3AEE, "no object")] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let own = [&[0xF0, 0xFF, 0x81][..], &((COUNTS + n * 4) as u32).to_le_bytes()].concat();
            assert!(all[n].code.windows(7).any(|w| *w == own[..]));
        }
    }
}
