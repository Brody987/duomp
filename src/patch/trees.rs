use super::{Code, Site, events, jump};

const BEGINS: usize = 102;
const ENDS: usize = 103;
const DESTROYED: usize = 104;
const WEAPON: usize = 105;
const MARK: usize = 106;
const MARK_ALL: usize = 107;
const MARK_CHILD: usize = 108;
const AT_THEM: usize = 0x8D0;
const _: () = assert!(AT_THEM >= events::AT_THEM + 4 && AT_THEM + 4 <= super::LOCKS);
pub(super) const TURNS: events::Turns = events::Turns { begins: BEGINS, ends: ENDS, at: AT_THEM, whole: false };

const BEGINS_IS: [u8; 16] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58];
const ENDS_IS: [u8; 15] = [0x80, 0xA6, 0xC9, 0, 0, 0, 0xFD, 0x48, 0x83, 0xC4, 0x58, 0x5B, 0x5D, 0x5F, 0x5E];

const DESTROYED_IS: [u8; 17] = [0x48, 0x8B, 0x0F, 0x4C, 0x8D, 0x05, 0x65, 0x25, 0xD8, 0xFA, 0x48, 0x8B, 0x91, 0x88, 3, 0, 0];
fn destroyed(data: usize, plain: usize, ended: usize, back: usize, over: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&DESTROYED_IS[..3]);
    c.put(&[0x49, 0xB8]).put(&ended.to_le_bytes()).put(&[0x4C, 0x39, 0xC1]); // mov r8, ended; cmp rcx, r8
    let gone = c.hop(0x74);
    c.put(&[0x49, 0xB8]).put(&plain.to_le_bytes()).put(&DESTROYED_IS[10..]).put(&jump(back)); // mov r8, plain
    c.land(gone);
    c.count(data, DESTROYED).put(&[0x31, 0xC0]).put(&jump(over)); // xor eax, eax
    c.0
}

const WEAPON_IS: [u8; 15] = [0x48, 0x85, 0xC0, 0x74, 0x11, 0x48, 0x8B, 0x88, 0xD0, 0x27, 0, 0, 0x48, 0x8B, 0x01];
fn weapon(data: usize, back: usize, without: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&WEAPON_IS[..3]);
    let none = c.hop(0x74);
    c.put(&WEAPON_IS[5..12]).put(&[0x48, 0x85, 0xC9]); // test rcx, rcx
    let empty = c.hop(0x74);
    c.put(&WEAPON_IS[12..]).put(&jump(back));
    c.land(empty);
    c.count(data, WEAPON);
    c.land(none);
    c.put(&jump(without));
    c.0
}

fn mark(data: usize, n: usize, is: &[u8], back: usize, first: &[u8], without: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let none = c.hop(0x74);
    c.put(is).put(&jump(back));
    c.land(none);
    c.count(data, n).put(first).put(&jump(without));
    c.0
}
const MARK_IS: [u8; 14] = [0x48, 0x8B, 0x40, 0x50, 0x89, 0xD9, 0x40, 0x08, 0xB4, 0x08, 0xF0, 0, 0, 0];
const MARK_ALL_IS: [u8; 16] = [0x8B, 0x93, 0xD0, 0, 0, 0, 0x48, 0x8B, 0x40, 0x50, 0x48, 0x89, 0xD9, 0xC1, 0xE2, 0x12];
const MARK_CHILD_IS: [u8; 15] = [0x4C, 0x8B, 0x70, 0x50, 0x48, 0x8D, 0x7C, 0x24, 0x27, 0x48, 0x89, 0xF2, 0x48, 0x89, 0xF9];

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    const LEAVES: &[u8] = &[0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0xC3]; // add rsp, 20h; pop rbx, rdi, rsi; ret
    vec![
        site(0x528_1FA0, &BEGINS_IS, events::begins(data, TURNS, &BEGINS_IS, b + 0x528_1FB0)),
        site(0x528_2237, &ENDS_IS, events::ends(data, TURNS, &ENDS_IS, b + 0x528_2246)),
        site(0x528_22A1, &DESTROYED_IS, destroyed(data, b + 0x4810, b + 0x66C_7160, b + 0x528_22B2, b + 0x528_22CB))
            .out(b + 0x528_22CB, &[0x0F, 0xB7, 0x8E, 0xD8, 0, 0, 0]),
        site(0x1D5_EC87, &WEAPON_IS, weapon(data, b + 0x1D5_EC96, b + 0x1D5_EC9D)).out(b + 0x1D5_EC9D, &[0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]),
        site(0x51B_A4B2, &MARK_IS, mark(data, MARK, &MARK_IS, b + 0x51B_A4C0, &[], b + 0x51B_A4C0)).out(b + 0x51B_A4C0, LEAVES),
        site(0x51B_A4D8, &MARK_ALL_IS, mark(data, MARK_ALL, &MARK_ALL_IS, b + 0x51B_A4E8, &MARK_ALL_IS[10..13], b + 0x51B_A4F7))
            .out(b + 0x51B_A4F7, &[0x40, 0x08, 0xB3, 0xC8, 0, 0, 0]),
        site(0x48_21F3, &MARK_CHILD_IS, mark(data, MARK_CHILD, &MARK_CHILD_IS, b + 0x48_2202, &[], b + 0x48_21CB))
            .out(b + 0x48_21CB, &[0x48, 0x83, 0xC4, 0x28, 0x5B]),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, R14, RAX, RCX, RDI, RDX, RSI, RSP, Rig, WAY, alike, at};
    use super::super::tests::{counted, made, thing};
    use super::super::{COUNTS, NAMES};
    use super::*;

    const RBX: usize = 3;
    const R8: usize = 8;

    fn comes_out(rig: &Rig, (code, data): (usize, usize), n: usize, regs: &[(usize, u64)], way: u8, but: &[usize], times: u32) -> [u64; 19] {
        let [ours, straight] = [code, rig.way(way)].map(|c| rig.run(c, regs));
        alike(&ours, &straight, &[but, &[FLAGS]].concat());
        assert_eq!((ours[WAY], ours[RSP], counted(data, n)), (u64::from(way), straight[RSP], times));
        ours
    }

    #[test]
    fn a_task_taken_down_meanwhile_ends_the_round() {
        let rig = Rig::new();
        let (whole, ended) = (thing(&[(0x388, 0x55)]), thing(&[(0x388, 0x66)]));
        let code = made(|d| destroyed(d, 0x4810, at(&ended) as usize, rig.way(1), rig.way(2)));
        let task = [at(&whole)];
        let out = comes_out(&rig, code, DESTROYED, &[(RDI, at(&task))], 1, &[RCX, RDX, R8], 0);
        assert_eq!((out[RCX], out[RDX], out[R8]), (at(&whole), 0x55, 0x4810));
        let task = [at(&ended)];
        assert_eq!(comes_out(&rig, code, DESTROYED, &[(RDI, at(&task))], 2, &[RAX, RCX, R8], 1)[RAX], 0);
    }

    #[test]
    fn someone_without_a_weapons_record_has_none_in_hand() {
        let rig = Rig::new();
        let code = made(|d| weapon(d, rig.way(1), rig.way(2)));
        let gun = thing(&[(0, 0x55)]);
        let (armed, bare) = (thing(&[(0x7D0, at(&gun))]), thing(&[]));
        let out = comes_out(&rig, code, WEAPON, &[(RAX, at(&armed) - 0x2000)], 1, &[RAX, RCX], 0);
        assert_eq!((out[RAX], out[RCX]), (0x55, at(&gun)));
        comes_out(&rig, code, WEAPON, &[(RAX, 0)], 2, &[], 0);
        comes_out(&rig, code, WEAPON, &[(RAX, at(&bare) - 0x2000)], 2, &[RCX], 1);
    }

    #[test]
    fn without_a_record_of_the_tasks_nothing_is_marked() {
        let rig = Rig::new();
        let marks = thing(&[]);
        let record = thing(&[(0x50, at(&marks))]);
        let one = made(|d| mark(d, MARK, &MARK_IS, rig.way(1), &[], rig.way(2)));
        let regs = |r| [(RAX, r), (RBX, 3), (RSI, 4)];
        let out = comes_out(&rig, one, MARK, &regs(at(&record)), 1, &[RAX, RCX], 0);
        assert_eq!((out[RCX], marks[0xF0 / 8]), (3, 4 << 24));
        comes_out(&rig, one, MARK, &regs(0), 2, &[], 1);

        let task = thing(&[(0xD0, 0x2000)]);
        let all = made(|d| mark(d, MARK_ALL, &MARK_ALL_IS, rig.way(1), &MARK_ALL_IS[10..13], rig.way(2)));
        let out = comes_out(&rig, all, MARK_ALL, &[(RAX, at(&record)), (RBX, at(&task))], 1, &[RAX, RCX, RDX], 0);
        assert_eq!((out[RAX], out[RCX], out[RDX]), (at(&marks), at(&task), 0x8000_0000));
        assert_eq!(comes_out(&rig, all, MARK_ALL, &[(RAX, 0), (RBX, at(&task))], 2, &[RCX], 1)[RCX], at(&task));

        let child = made(|d| mark(d, MARK_CHILD, &MARK_CHILD_IS, rig.way(1), &[], rig.way(2)));
        let out = comes_out(&rig, child, MARK_CHILD, &[(RAX, at(&record))], 1, &[R14, RDI, RDX, RCX], 0);
        assert_eq!((out[R14], out[RDX], out[RCX]), (at(&marks), out[RSI], out[RDI]));
        comes_out(&rig, child, MARK_CHILD, &[(RAX, 0)], 2, &[], 1);
    }

    #[test]
    fn the_places_are_in_the_order_of_their_names() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, at, name) in [
            (BEGINS, 0x528_1FA0, "tasks begun"), (ENDS, 0x528_2237, "tasks done"), (DESTROYED, 0x528_22A1, "destroyed task"),
            (WEAPON, 0x1D5_EC87, "weapon record"), (MARK, 0x51B_A4B2, "task record"), (MARK_ALL, 0x51B_A4D8, "task record above"),
            (MARK_CHILD, 0x48_21F3, "task record below"),
        ] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let own = [&[0xF0, 0xFF, 0x81][..], &((COUNTS + n * 4) as u32).to_le_bytes()].concat();
            assert_eq!(all[n].code.windows(7).any(|w| *w == own[..]), n != ENDS, "{name}");
        }
        let far = i32::from_le_bytes(DESTROYED_IS[6..10].try_into().unwrap());
        assert_eq!(0x528_22AB + i64::from(far), 0x4810);
    }
}
