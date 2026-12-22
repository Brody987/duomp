use super::{Code, Site, jump};

const TOLD: usize = 74;
const HOLD: usize = 75;
const HOLD_TWIN: usize = 76;
const SPEED: usize = 77;
const PART: usize = 78;
const PART_IS_THERE: usize = 79;
const PART_WORN: usize = 80;
const RIM_AFTER: usize = 81;

pub(super) fn with(n: usize) -> &'static [usize] {
    if n == PART { &[PART, PART_IS_THERE, PART_WORN] } else { &[] }
}

const TOLD_IS: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x60];
fn told(data: usize, back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xC9]); // test rcx, rcx
    let gone = c.hop(0x74);
    c.put(&TOLD_IS).put(&jump(back));
    c.land(gone);
    c.count(data, TOLD).put(&[0xC3]); // ret
    c.0
}

const HOLD_IS: [u8; 17] = [0x48, 0x8B, 0x0E, 0x48, 0x89, 0xC3, 0xB0, 0xFF, 0xF6, 0x81, 0x6E, 2, 0, 0, 2, 0x74, 8];
fn hold(data: usize, back: usize, whole: usize, held: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&HOLD_IS[..6]).put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let gone = c.hop(0x74);
    c.put(&HOLD_IS[6..15]);
    let one = c.hop(0x74);
    c.put(&jump(back));
    c.land(one);
    c.put(&jump(whole));
    c.land(gone);
    c.count(data, HOLD);
    c.put(&[0xC6, 0x86, 0x90, 0, 0, 0, 0xFF]); // mov byte [rsi+90h], 0FFh: no part of it
    c.put(&[0x4C, 0x8D, 0x74, 0x24, 0x50, 0x49, 0xC7, 0x06, 0, 0, 0, 0]); // lea r14, [rsp+50h]; mov qword [r14], 0
    c.put(&jump(held));
    c.0
}

const HOLD_TWIN_IS: [u8; 19] = [0x48, 0x8B, 0x0E, 0x48, 0x89, 0xC7, 0xF6, 0x81, 0x6E, 2, 0, 0, 2, 0x0F, 0x84, 0xFA, 0, 0, 0];
fn hold_twin(data: usize, back: usize, whole: usize, held: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&HOLD_TWIN_IS[..6]).put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let gone = c.hop(0x74);
    c.put(&HOLD_TWIN_IS[6..13]);
    let one = c.hop(0x74);
    c.put(&jump(back));
    c.land(one);
    c.put(&jump(whole));
    c.land(gone);
    c.count(data, HOLD_TWIN);
    c.put(&[0xC6, 0x86, 0x90, 0, 0, 0, 0xFF]); // mov byte [rsi+90h], 0FFh
    c.put(&[0x48, 0x8D, 0x5C, 0x24, 0x38, 0x48, 0xC7, 0x03, 0, 0, 0x80, 0x3F]); // lea rbx, [rsp+38h]; mov qword [rbx], 1.0 and 0
    c.put(&jump(held));
    c.0
}

const SPEED_IS: [u8; 18] = [0xC4, 0x41, 0x78, 0x29, 0x4F, 0x30, 0xC4, 0xC1, 0x78, 0x29, 0x4F, 0x10, 0xC4, 0xC1, 0x78, 0x29, 0x47, 0x20];
fn speed(data: usize, back: usize, both: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&SPEED_IS).put(&[0x4D, 0x85, 0xF6]); // test r14, r14
    let there = c.hop(0x75);
    c.count(data, SPEED);
    c.put(&[0x48, 0x8D, 0x9C, 0x24, 0x80, 0, 0, 0]); // lea rbx, [rsp+80h]
    c.put(&[0xC5, 0xF8, 0x57, 0xC0, 0xC5, 0xF8, 0x29, 0x03, 0xC4, 0xC1, 0x78, 0x29, 0x04, 0x24]).put(&jump(both));
    c.land(there);
    c.put(&jump(back));
    c.0
}

const PART_IS: [u8; 16] = [0x48, 0x8B, 0x7E, 0x30, 0x48, 0x85, 0xFF, 0x0F, 0x84, 0x7C, 2, 0, 0, 0x48, 0x89, 0xCB];
fn part(back: usize, none: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&PART_IS[..7]);
    let gone = c.hop(0x74);
    c.put(&PART_IS[13..]).put(&[0x48, 0x89, 0x4C, 0x24, 0x20]).put(&jump(back)); // mov [rsp+20h], rcx
    c.land(gone);
    c.put(&jump(none));
    c.0
}
const PART_IS_THERE_IS: [u8; 15] = [0x48, 0x8B, 0x4E, 0x30, 0x49, 0x69, 0xC7, 0xB0, 1, 0, 0, 0x48, 3, 0x41, 0x18];
const PART_WORN_IS: [u8; 15] = [0x48, 0x8B, 0x46, 0x30, 0x49, 0x69, 0xCF, 0xB0, 1, 0, 0, 0x48, 0x8B, 0x40, 0x18];
fn part_gone(c: &mut Code, data: usize, n: usize, answered: usize) {
    c.count(data, n);
    c.put(&[0x48, 0x8B, 0x44, 0x24, 0x20, 0x48, 0x8B, 0x40, 0x08]).put(&jump(answered)); // mov rax, [rsp+20h]; mov rax, [rax+8]
}
fn part_is_there(data: usize, answered: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&PART_IS_THERE_IS[..4]).put(&[0x48, 0x85, 0xC9]); // test rcx, rcx
    let a = c.hop(0x74);
    c.put(&[0x48, 0x8B, 0x49, 0x18, 0x48, 0x85, 0xC9]); // mov rcx, [rcx+18h]; test rcx, rcx
    let b = c.hop(0x74);
    c.put(&PART_IS_THERE_IS[4..11]).put(&[0x48, 0x01, 0xC8]).put(&jump(answered)); // add rax, rcx
    c.land(a);
    c.land(b);
    part_gone(&mut c, data, PART_IS_THERE, answered);
    c.0
}
fn part_worn(data: usize, back: usize, answered: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&PART_WORN_IS[..4]).put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let a = c.hop(0x74);
    c.put(&PART_WORN_IS[4..]).put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let b = c.hop(0x74);
    c.put(&jump(back));
    c.land(a);
    c.land(b);
    part_gone(&mut c, data, PART_WORN, answered);
    c.0
}

const RIM_AFTER_IS: [u8; 16] = [0x48, 0x8B, 0x46, 0x70, 0x48, 0x8B, 0x44, 0xE8, 8, 0x8B, 0, 0x89, 3, 0x4D, 0x85, 0xFF];
fn rim_after(data: usize, back: usize, end: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&RIM_AFTER_IS[..4]).put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let no_list = c.hop(0x74);
    c.put(&RIM_AFTER_IS[4..9]).put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let no_rim = c.hop(0x74);
    c.put(&RIM_AFTER_IS[9..]).put(&jump(back));
    c.land(no_list);
    c.land(no_rim);
    c.count(data, RIM_AFTER).put(&jump(end));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    const ANSWERED: &[u8] = &[0x8B, 0x0D, 0xDE, 0x28, 0xFE, 1];
    vec![
        site(0x54B_31C0, &TOLD_IS, told(data, b + 0x54B_31CE)),
        site(0x9B_71D4, &HOLD_IS, hold(data, b + 0x9B_71E5, b + 0x9B_71ED, b + 0x9B_720A))
            .out(b + 0x9B_71ED, &[0x88, 0x86, 0x90, 0, 0, 0, 0x4C, 0x8D, 0x74, 0x24, 0x50])
            .out(b + 0x9B_720A, &[0xC4, 0xC1, 0x7A, 0x10, 0x06]),
        site(0x12A_D2F8, &HOLD_TWIN_IS, hold_twin(data, b + 0x12A_D30B, b + 0x12A_D405, b + 0x12A_D330))
            .out(b + 0x12A_D405, &[0xB0, 0xFF, 0xE9, 7, 0xFF, 0xFF, 0xFF])
            .out(b + 0x12A_D323, &[0x48, 0x8D, 0x5C, 0x24, 0x38])
            .out(b + 0x12A_D330, &[0xC5, 0xFA, 0x10, 0x03]),
        site(0x3_977C, &SPEED_IS, speed(data, b + 0x3_978E, b + 0x3_97D8))
            .out(b + 0x3_95DE, &[0x4C, 0x8D, 0xA4, 0x24, 0x90, 0, 0, 0])
            .out(b + 0x3_97D8, &[0x48, 0x89, 0xF1, 0x4C, 0x89, 0xFA, 0x49, 0x89, 0xD8, 0x4D, 0x89, 0xE1]),
        site(0x4E2_61AB, &PART_IS, part(b + 0x4E2_61BB, b + 0x4E2_6434)).out(b + 0x4E2_6434, &[0x48, 0x8B, 0x41, 8, 0x48, 0x83, 0xC4, 0x38]),
        site(0x4E2_6239, &PART_IS_THERE_IS, part_is_there(data, b + 0x4E2_6248)).out(b + 0x4E2_6248, ANSWERED),
        site(0x4E2_6565, &PART_WORN_IS, part_worn(data, b + 0x4E2_6574, b + 0x4E2_6248)).out(b + 0x4E2_6248, ANSWERED),
        site(0xAF_EBF2, &RIM_AFTER_IS, rim_after(data, b + 0xAF_EC02, b + 0xAF_ED10)).out(b + 0xAF_ED10, &[0xC5, 0xF8, 0x28, 0xB4, 0x24, 0xC0, 0, 0, 0]),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, R14, RAX, RBP, RCX, RDX, RSI, RSP, Rig, WAY, alike, at, mark};
    use super::super::tests::{counted, made, thing};
    use super::super::{COUNTS, NAMES};
    use super::*;

    const RBX: usize = 3;
    const RDI: usize = 7;
    const R12: usize = 12;
    const R15: usize = 15;

    fn roomy(code: usize) -> usize {
        made(|_| [&[0x48, 0x81, 0xEC, 0, 2, 0, 0, 0x48, 0x83, 0xE4, 0xF0][..], &jump(code)].concat()).0
    }
    fn looks(rig: &Rig, n: u8, look: &[u8]) -> usize {
        let to = rig.way(n);
        made(|_| [look, &jump(to)].concat()).0
    }

    #[test]
    fn nobody_is_told_of_a_touch_that_is_gone() {
        let rig = Rig::new();
        let (code, data) = made(|d| told(d, rig.way(1)));
        let games = rig.games(&TOLD_IS);
        let regs = [(RCX, 0x1234)];
        let [ours, theirs] = [code, games].map(|c| rig.run(c, &regs));
        alike(&ours, &theirs, &[FLAGS]);
        assert_eq!((ours[WAY], ours[RSP], counted(data, TOLD)), (1, theirs[RSP], 0));
        let after = rig.way(2);
        let call = made(|_| {
            let mut c = Code(Vec::new());
            c.call(code).put(&jump(after));
            c.0
        });
        let [ours, straight] = [call.0, after].map(|c| rig.run(c, &[(RCX, 0)]));
        alike(&ours, &straight, &[FLAGS]);
        assert_eq!((ours[WAY], ours[RSP], counted(data, TOLD)), (2, straight[RSP], 1));
    }

    #[test]
    fn what_hangs_on_nothing_any_more_does_not_hold() {
        for (n, by, look, numbers) in [(HOLD, R14, [0x49, 0x8B, 0x16], 0), (HOLD_TWIN, RBX, [0x48, 0x8B, 0x13], u64::from(1f32.to_bits()))] {
            let rig = Rig::new();
            let held = looks(&rig, 4, &look); // mov rdx, [r14] or [rbx]
            let (code, data) = made(|d| if n == HOLD { hold(d, rig.way(2), rig.way(3), held) } else { hold_twin(d, rig.way(2), rig.way(3), held) });
            let code = roomy(code);
            for (kind, way) in [(2, 2), (0, 3), (0xFD, 3)] {
                let body = thing(&[(0x268, kind << 48)]);
                let it = thing(&[(0, at(&body)), (0x90, 0x77)]);
                let regs = [(RAX, 0xABC0), (RSI, at(&it))];
                let out = rig.run(code, &regs);
                let straight = rig.run(roomy(rig.way(way)), &regs);
                let holds = if n == HOLD { RBX } else { RDI };
                alike(&out, &straight, &[RAX, RCX, holds, WAY, FLAGS]);
                assert_eq!((out[WAY], out[RCX], out[holds], out[RSP], it[0x90 / 8], counted(data, n)), (u64::from(way), at(&body), 0xABC0, straight[RSP], 0x77, 0));
                assert_eq!(out[RAX], if n == HOLD { 0xABFF } else { 0xABC0 });
            }
            let body = thing(&[(0x268, 2 << 48)]);
            let it = thing(&[(0, at(&body)), (0x90, 0x7700)]);
            let out = rig.run(code, &[(RAX, 0), (RSI, at(&it))]);
            // SAFETY: ours; the code just run wrote there.
            let part = unsafe { ((at(&it) + 0x90) as *const u64).read_volatile() };
            assert_eq!((out[WAY], out[RDX], part, out[RSI], counted(data, n)), (4, numbers, 0x77FF, at(&it), 1));
            assert_eq!(out[by] % 16, if n == HOLD { 0 } else { 8 });
        }
    }

    #[test]
    fn what_is_gone_neither_moves_nor_turns() {
        let rig = Rig::new();
        let both = looks(&rig, 2, &[0x48, 0x8B, 0x13, 0x48, 0x0B, 0x53, 8, 0x49, 0x0B, 0x14, 0x24, 0x49, 0x0B, 0x54, 0x24, 8]);
        let (code, data) = made(|d| speed(d, rig.way(1), both));
        let code = roomy(code);
        let run = |code: usize, thing_: u64| {
            let (place, moves) = (thing(&[(0x10, 7), (0x20, 7), (0x30, 7), (0x40, 7)]), thing(&[(0, 5), (8, 5), (16, 5)]));
            let out = rig.run(code, &[(R14, thing_), (R15, at(&place)), (R12, at(&moves))]);
            // SAFETY: both ours; the code just run wrote there.
            let read = |v: &[u64], i: usize| unsafe { v.as_ptr().add(i).read_volatile() };
            ([0x10, 0x20, 0x40].map(|i| read(&place, i / 8)), [0, 1, 2].map(|i| read(&moves, i)), out)
        };
        let (place, moves, out) = run(code, 0x1230);
        assert_eq!((place[1], place[2], moves, out[WAY], out[RBX], out[R14], counted(data, SPEED)), (0, 7, [5, 5, 5], 1, mark(RBX), 0x1230, 0));
        let (place, moves, out) = run(code, 0);
        assert_eq!((place[1], place[2], moves, out[WAY], out[RDX], out[R14], counted(data, SPEED)), (0, 7, [0, 0, 5], 2, 0, 0, 1));
        assert_eq!(out[RBX] % 16, 0);
    }

    #[test]
    fn a_part_of_a_model_that_went_is_as_of_a_thing_that_is_gone() {
        let rig = Rig::new();
        let asked = thing(&[(8, 0xA115)]);
        let kept = looks(&rig, 1, &[0x48, 0x8B, 0x54, 0x24, 0x20]);
        let code = roomy(made(|_| part(kept, rig.way(2))).0);
        let whole = thing(&[(0x30, 0x5550)]);
        let out = rig.run(code, &[(RSI, at(&whole)), (RCX, at(&asked))]);
        assert_eq!((out[WAY], out[RDX], out[RBX], out[RCX], out[RDI]), (1, at(&asked), at(&asked), at(&asked), 0x5550));
        let out = rig.run(code, &[(RSI, at(&thing(&[]))), (RCX, at(&asked))]);
        assert_eq!((out[WAY], out[RBX], out[RCX], out[RDI]), (2, mark(RBX), at(&asked), 0));

        let after = |code: usize| roomy(made(|_| [&[0x48, 0x89, 0x54, 0x24, 0x20][..], &jump(code)].concat()).0);
        let (there, data) = made(|d| part_is_there(d, rig.way(3)));
        let (worn, data_2) = made(|d| part_worn(d, rig.way(1), rig.way(3)));
        let model = thing(&[(0x18, 0x10_0000)]);
        let whole = thing(&[(0x30, at(&model))]);
        let regs = [(RSI, at(&whole)), (R15, 3), (RDX, at(&asked))];
        let out = rig.run(after(there), &regs);
        assert_eq!((out[WAY], out[RAX], counted(data, PART_IS_THERE)), (3, 0x10_0000 + 3 * 0x1B0, 0));
        let [out, theirs] = [worn, rig.games(&PART_WORN_IS)].map(|c| rig.run(after(c), &regs));
        alike(&out, &theirs, &[FLAGS]);
        assert_eq!((out[WAY], out[RAX], out[RCX], counted(data_2, PART_WORN)), (1, 0x10_0000, 3 * 0x1B0, 0));
        let bare = thing(&[]);
        for (n, whole) in [thing(&[]), thing(&[(0x30, at(&bare))])].iter().enumerate() {
            for (code, data, which) in [(there, data, PART_IS_THERE), (worn, data_2, PART_WORN)] {
                let out = rig.run(after(code), &[(RSI, at(whole)), (R15, 3), (RDX, at(&asked))]);
                assert_eq!((out[WAY], out[RAX], out[R15], out[RSI], counted(data, which)), (3, 0xA115, 3, at(whole), n as u32 + 1));
            }
        }
    }

    #[test]
    fn a_wheel_that_went_while_its_rim_was_sized_ends_the_round() {
        let rig = Rig::new();
        let (code, data) = made(|d| rim_after(d, rig.way(1), rig.way(2)));
        let games = rig.games(&RIM_AFTER_IS);
        let rim = thing(&[(0, 0x4142_4344)]);
        let list = thing(&[(8 + 2 * 8, at(&rim))]);
        let car = thing(&[(0x70, at(&list))]);
        for whose in [0, 0x99] {
            let run = |code: usize| {
                let size = thing(&[]);
                let out = rig.run(code, &[(RSI, at(&car)), (RBP, 2), (RBX, at(&size)), (R15, whose)]);
                // SAFETY: ours; the code just run wrote there.
                (out, unsafe { size.as_ptr().read_volatile() })
            };
            let (ours, theirs) = (run(code), run(games));
            alike(&ours.0, &theirs.0, &[RBX]);
            assert_eq!((ours.0[WAY], ours.1, theirs.1, counted(data, RIM_AFTER)), (1, 0x4142_4344, 0x4142_4344, 0));
        }
        let empty = thing(&[]);
        for (n, car) in [thing(&[]), thing(&[(0x70, at(&empty))])].iter().enumerate() {
            let out = rig.run(code, &[(RSI, at(car)), (RBP, 2), (RBX, 0)]);
            assert_eq!((out[WAY], out[RSI], out[RBP], counted(data, RIM_AFTER)), (2, at(car), 2, n as u32 + 1));
        }
    }

    #[test]
    fn the_known_places_are_in_the_order_of_their_names() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, at, name, counts) in [
            (TOLD, 0x54B_31C0, "touch told", 1), (HOLD, 0x9B_71D4, "hold of a touch", 1), (HOLD_TWIN, 0x12A_D2F8, "hold of a touch twin", 1),
            (SPEED, 0x3_977C, "speed of nothing", 1), (PART, 0x4E2_61AB, "part asked about", 0), (PART_IS_THERE, 0x4E2_6239, "part of a model", 1),
            (PART_WORN, 0x4E2_6565, "part of a model twin", 1), (RIM_AFTER, 0xAF_EBF2, "after a wheel rim", 1),
        ] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let own: Vec<&[u8]> = all[n].code.windows(7).filter(|w| w[..3] == [0xF0, 0xFF, 0x81]).map(|w| &w[3..]).collect();
            assert_eq!(own, vec![((COUNTS + n * 4) as u32).to_le_bytes(); counts], "{name}");
        }
        assert_eq!((super::super::more::with(PART), super::super::more::with(PART_WORN).len()), (&[PART, PART_IS_THERE, PART_WORN][..], 0));
    }
}
