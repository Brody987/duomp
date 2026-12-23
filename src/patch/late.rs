use super::{Code, Site, jump};

const FREED: usize = 124;
const SHAPE: usize = 125;
const PLACE: usize = 126;
const WALKED: usize = 127;
const WALKED_LARGE: usize = 128;

const FREED_IS: [u8; 17] = [0xC4, 0x62, 0xB9, 0xF7, 0xC5, 0x4D, 0x09, 0xC1, 0x4C, 0x89, 0x4C, 0xD1, 0x30, 0x48, 0x8B, 0x58, 0x08];
fn freed(data: usize, back: usize, next: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x89, 0xC3, 0x48, 0xC1, 0xEB, 32]);
    let none = c.hop(0x74);
    c.put(&FREED_IS).put(&jump(back));
    c.land(none);
    c.count(data, FREED).put(&jump(next));
    c.0
}

const WALKED_IS: [u8; 15] = [0x48, 0xBA, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0x48, 0x39, 0xD0, 0x74, 0xE9];
const LARGE_IS: [u8; 15] = [0x49, 0xBB, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0x4C, 0x39, 0xD8, 0x74, 0xDB];
fn walked(data: usize, n: usize, further: usize, back: usize, next: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    let (is, high): (&[u8], [u8; 7]) = if n == WALKED {
        (&WALKED_IS, [0x48, 0x89, 0xC2, 0x48, 0xC1, 0xEA, 32]) // mov rdx, rax; shr rdx, 32
    } else {
        (&LARGE_IS, [0x49, 0x89, 0xC3, 0x49, 0xC1, 0xEB, 32]) // mov r11, rax; shr r11, 32
    };
    c.put(&high);
    let none = c.hop(0x74);
    c.put(&is[..13]);
    let filling = c.hop(0x74);
    c.put(&jump(back));
    c.land(filling);
    c.put(&jump(further));
    c.land(none);
    c.count(data, n).put(&jump(next));
    c.0
}

const SHAPE_IS: [u8; 18] = [0xC4, 0xA2, 0x79, 0x18, 0x6C, 0x27, 0x38, 0x0F, 0xB7, 0xC0, 0x48, 0x8B, 0x04, 0xC1, 0xC5, 0xF8, 0x59, 0xC6];
fn shape(data: usize, back: usize, next: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&SHAPE_IS[..14]).put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let none = c.hop(0x74);
    c.put(&SHAPE_IS[14..]).put(&jump(back));
    c.land(none);
    c.count(data, SHAPE).put(&jump(next));
    c.0
}

const PLACE_IS: [u8; 16] = [0x49, 0x8B, 0x07, 0xC4, 0xC2, 0x18, 0xF7, 0xCE, 0x41, 0x83, 0xE6, 0x0F, 0x41, 0xC1, 0xE6, 0x06];
fn place(data: usize, back: usize, nobody: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&PLACE_IS);
    c.put(&[0x4E, 0x8B, 0x84, 0x30, 0xA0, 0x15, 0, 0, 0x4D, 0x85, 0xC0]); // mov r8, [rax+r14+15A0h]; test r8, r8
    let no_table = c.hop(0x74);
    c.put(&[0x41, 0x0F, 0xA3, 0x08]); // bt [r8], ecx
    let free = c.hop(0x73);
    c.put(&jump(back));
    c.land(no_table);
    c.land(free);
    c.count(data, PLACE).put(&[0xC7, 0x43, 0x18, 0, 0, 0, 0]).put(&jump(nobody)); // mov dword [rbx+18h], 0
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    vec![
        site(0x1C_45C3, &FREED_IS, freed(data, b + 0x1C_45D4, b + 0x1C_469B))
            .out(b + 0x1C_469B, &[0x4C, 0x89, 0xE0, 0x49, 0x83, 0xC7, 8, 0x48, 0xD1, 0xE8, 0x49, 0x83, 0xFC, 2]),
        site(0x4C_2710, &SHAPE_IS, shape(data, b + 0x4C_2722, b + 0x4C_2871))
            .out(b + 0x4C_2871, &[0x8D, 0x55, 1, 0x66, 0x39, 0xDA, 0x0F, 0x83, 0x4A, 0xFC, 0xFF, 0xFF]),
        site(0x67_205D, &PLACE_IS, place(data, b + 0x67_206D, b + 0x67_2058)).out(b + 0x67_2058, &[0x45, 0x31, 0xF6, 0xEB, 0x36]),
        site(0x538_22AF, &WALKED_IS, walked(data, WALKED, b + 0x538_22A7, b + 0x538_22BE, b + 0x538_22E9))
            .out(b + 0x538_22A7, &[0x48, 0x8B, 0x41, 8, 0x48, 0x83, 0xC1, 8])
            .out(b + 0x538_22E9, &[0x4D, 1, 0xFD, 0x4D, 1, 0xFE]),
        site(0x538_242C, &LARGE_IS, walked(data, WALKED_LARGE, b + 0x538_2416, b + 0x538_243B, b + 0x538_2491))
            .out(b + 0x538_2416, &[0x48, 0x8B, 0x41, 8, 0x4C, 0x89, 0xD2])
            .out(b + 0x538_2491, &[0x4C, 1, 0xFB, 0x4D, 1, 0xFC]),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, R9, R14, RAX, RBP, RCX, RDI, RDX, RSP, Rig, WAY, XMM0, alike, at};
    use super::super::tests::{counted, made, thing};
    use super::super::{COUNTS, NAMES};
    use super::*;

    const RBX: usize = 3;
    const R8: usize = 8;
    const R12: usize = 12;
    const R15: usize = 15;

    fn comes_out(rig: &Rig, (code, data): (usize, usize), n: usize, regs: &[(usize, u64)], way: u8, but: &[usize], times: u32) -> [u64; 19] {
        let [ours, straight] = [code, rig.way(way)].map(|c| rig.run(c, regs));
        alike(&ours, &straight, &[but, &[FLAGS]].concat());
        assert_eq!((ours[WAY], ours[RSP], counted(data, n)), (u64::from(way), straight[RSP], times));
        ours
    }

    #[test]
    fn an_object_freed_before_is_neither_marked_nor_looked_through() {
        let rig = Rig::new();
        let code = made(|d| freed(d, rig.way(1), rig.way(2)));
        let kind = thing(&[(8, 0x55)]);
        let block = thing(&[(0x40, 0x100)]);
        let regs = |kind| [(RAX, kind), (RCX, at(&block)), (RDX, 2), (RBP, 1), (R8, 5), (R9, 0x100)];
        comes_out(&rig, code, FREED, &regs(0), 2, &[RBX], 1);
        comes_out(&rig, code, FREED, &regs(0x5_0000), 2, &[RBX], 2);
        assert_eq!(std::hint::black_box(&block)[8], 0x100);
        let out = comes_out(&rig, code, FREED, &regs(at(&kind)), 1, &[RBX, R8, R9], 2);
        assert_eq!((out[RBX], out[R8], out[R9], std::hint::black_box(&block)[8]), (0x55, 0x20, 0x120, 0x120));
    }

    #[test]
    fn a_place_with_a_small_number_in_it_is_walked_past() {
        const FILLING: u64 = 0xCCCC_CCCC_CCCC_CCCC;
        for (n, reg) in [(WALKED, RDX), (WALKED_LARGE, 11)] {
            let rig = Rig::new();
            let code = made(|d| walked(d, n, rig.way(3), rig.way(1), rig.way(2)));
            let mut times = 0;
            for kind in [0x1_0000, 0x5_0000, 0xFFFF_FFFF, 0] {
                times += 1;
                comes_out(&rig, code, n, &[(RAX, kind)], 2, &[reg], times);
            }
            for (kind, way) in [(0x1_0000_0000, 1), (0x7FFC_922B_24F0, 1), (FILLING, 3)] {
                let out = comes_out(&rig, code, n, &[(RAX, kind)], way, &[reg], times);
                assert_eq!((out[RAX], out[reg]), (kind, FILLING));
            }
        }
    }

    #[test]
    fn a_part_without_a_shape_doesnt_count() {
        let rig = Rig::new();
        let code = made(|d| shape(d, rig.way(1), rig.way(2)));
        let (bones, whole) = (thing(&[]), thing(&[]));
        let shapes = thing(&[(8, at(&whole))]);
        let regs = |n: u64| [(RAX, 0x7_0000 | n), (RCX, at(&shapes)), (RDI, at(&bones)), (R12, 0x40)];
        assert_eq!(comes_out(&rig, code, SHAPE, &regs(1), 1, &[RAX, XMM0], 0)[RAX], at(&whole));
        assert_eq!(comes_out(&rig, code, SHAPE, &regs(2), 2, &[RAX], 1)[RAX], 0);
    }

    #[test]
    fn an_answer_for_a_place_that_isnt_taken_is_for_nobody() {
        let rig = Rig::new();
        let code = made(|d| place(d, rig.way(1), rig.way(2)));
        let taken = thing(&[(0, 1 << 37)]);
        let tables = thing(&[(0x5A0 + 2 * 0x40, at(&taken))]);
        let all = [at(&tables) - 0x1000];
        let mut times = 0;
        for (table, n, way) in [(2, 37, 1), (2, 36, 2), (2, 5, 2), (2, 69, 2), (1, 37, 2)] {
            let number = 0x8000_0000 | n << 4 | table;
            let waits = thing(&[(0x18, 0x1234_5678 << 32 | number)]);
            let regs = [(R15, at(&all)), (R12, 0x1004), (R14, number), (RBX, at(&waits))];
            times += u32::from(way == 2);
            let out = comes_out(&rig, code, PLACE, &regs, way, &[RAX, RCX, R8, R14], times);
            assert_eq!((out[RAX], out[RCX], out[R14]), (all[0], n, table << 6));
            assert_eq!(std::hint::black_box(&waits)[3], 0x1234_5678 << 32 | if way == 2 { 0 } else { number });
        }
    }

    #[test]
    fn the_places_are_in_the_order_of_their_names() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, at, name) in [(FREED, 0x1C_45C3, "freed object held"), (SHAPE, 0x4C_2710, "part without a shape"), (PLACE, 0x67_205D, "answer for a free place"),
            (WALKED, 0x538_22AF, "freed object walked"), (WALKED_LARGE, 0x538_242C, "freed object walked, large")] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let own = [&[0xF0, 0xFF, 0x81][..], &((COUNTS + n * 4) as u32).to_le_bytes()].concat();
            assert!(all[n].code.windows(7).any(|w| *w == own[..]), "{name}");
        }
    }
}
