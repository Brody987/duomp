use super::{Code, Site, jump};

const LINED_UP: usize = 70;
const WORKED_ON: usize = 71;

const LINED_UP_IS: [u8; 14] = [0x41, 0x80, 0xBF, 0x56, 1, 0, 0, 3, 0x0F, 0x85, 0xB4, 1, 0, 0];
fn lined_up(data: usize, back: usize, other: usize, out: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x4D, 0x85, 0xFF]); // test r15, r15
    let first = c.hop(0x74);
    c.put(&[0x4D, 0x85, 0xF6]); // test r14, r14
    let second = c.hop(0x74);
    c.put(&LINED_UP_IS[..8]);
    let same = c.hop(0x74);
    c.put(&jump(other));
    c.land(same);
    c.put(&jump(back));
    [first, second].into_iter().for_each(|g| c.land(g));
    c.count(data, LINED_UP).put(&jump(out));
    c.0
}

const WORKED_ON_IS: [u8; 18] = [0x48, 0x8B, 0x8E, 0xC8, 0x0E, 2, 0, 0xF6, 0x43, 0x18, 2, 0x48, 0x8B, 0xA9, 0xF8, 0xC0, 0, 0];
fn worked_on(data: usize, back: usize, out: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xDB]); // test rbx, rbx
    let first = c.hop(0x74);
    c.put(&[0x48, 0x85, 0xFF]); // test rdi, rdi
    let second = c.hop(0x74);
    c.put(&WORKED_ON_IS).put(&jump(back));
    [first, second].into_iter().for_each(|g| c.land(g));
    c.count(data, WORKED_ON).put(&jump(out));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    vec![
        site(0x4BB_21E9, &LINED_UP_IS, lined_up(data, b + 0x4BB_21F7, b + 0x4BB_23AB, b + 0x4BB_2561))
            .out(b + 0x4BB_2561, &[0x48, 0x81, 0xC4, 0x48, 0x40, 0, 0, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C])
            .out(b + 0x4BB_23AB, &[0x41, 0x8A, 0x47, 0x1F]),
        site(0x34_05DA, &WORKED_ON_IS, worked_on(data, b + 0x34_05EC, b + 0x34_0740))
            .out(b + 0x34_0740, &[0x90, 0x48, 0x83, 0xC4, 0x78, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C]),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, R14, RBP, RCX, RDI, RSI, RSP, Rig, WAY, alike, at};
    use super::super::tests::{counted, made};
    use super::super::{COUNTS, NAMES};
    use super::*;

    const RBX: usize = 3;
    const R15: usize = 15;

    fn thing(words: usize, at: usize, is: u64) -> Vec<u64> {
        let mut v = vec![0; words];
        v[at / 8] = is << (at % 8 * 8);
        std::hint::black_box(v)
    }

    #[test]
    fn a_pair_lined_up_with_one_of_the_two_gone_is_passed_over() {
        let rig = Rig::new();
        let (code, data) = made(|d| lined_up(d, rig.way(1), rig.way(3), rig.way(2)));
        for (kind, way) in [(3, 1), (1, 3), (0, 3)] {
            let one = thing(0x30, 0x156, kind);
            let regs = [(R15, at(&one)), (R14, at(&one))];
            let [ours, straight] = [code, rig.way(way)].map(|c| rig.run(c, &regs));
            alike(&ours, &straight, &[FLAGS]);
            assert_eq!((ours[WAY], ours[RSP], counted(data, LINED_UP)), (u64::from(way), straight[RSP], 0), "kind {kind}");
        }
        let one = thing(0x30, 0x156, 3);
        for (n, (first, second)) in [(0, at(&one)), (at(&one), 0), (0, 0)].into_iter().enumerate() {
            let regs = [(R15, first), (R14, second)];
            let [ours, straight] = [code, rig.way(2)].map(|c| rig.run(c, &regs));
            alike(&ours, &straight, &[FLAGS]);
            assert_eq!((ours[WAY], ours[RSP], counted(data, LINED_UP)), (2, straight[RSP], n as u32 + 1));
        }
    }

    #[test]
    fn a_pair_is_worked_on_only_with_both_there() {
        let rig = Rig::new();
        let (code, data) = made(|d| worked_on(d, rig.way(1), rig.way(2)));
        let games = rig.games(&WORKED_ON_IS);
        let step = thing(0xC100 / 8, 0xC0F8, 0x77);
        let physics = thing(0x2_0ED0 / 8, 0x2_0EC8, at(&step));
        for awake in [0, 2] {
            let one = thing(8, 0x18, awake);
            let regs = [(RSI, at(&physics)), (RBX, at(&one)), (RDI, at(&one))];
            let [ours, theirs] = [code, games].map(|c| rig.run(c, &regs));
            alike(&ours, &theirs, &[]);
            assert_eq!((ours[WAY], ours[RCX], ours[RBP], ours[RSP], counted(data, WORKED_ON)), (1, at(&step), 0x77, theirs[RSP], 0));
        }
        let one = thing(8, 0x18, 2);
        for (n, (first, second)) in [(0, at(&one)), (at(&one), 0), (0, 0)].into_iter().enumerate() {
            let regs = [(RSI, at(&physics)), (RBX, first), (RDI, second)];
            let [ours, straight] = [code, rig.way(2)].map(|c| rig.run(c, &regs));
            alike(&ours, &straight, &[FLAGS]);
            assert_eq!((ours[WAY], ours[RSP], counted(data, WORKED_ON)), (2, straight[RSP], n as u32 + 1));
        }
    }

    #[test]
    fn the_pairs_places_are_in_the_order_of_their_names() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, at, name) in [(LINED_UP, 0x4BB_21E9, "pair lined up"), (WORKED_ON, 0x34_05DA, "pair worked on")] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let counts: Vec<&[u8]> = all[n].code.windows(7).filter(|w| w[..3] == [0xF0, 0xFF, 0x81]).map(|w| &w[3..]).collect();
            assert_eq!(counts, [((COUNTS + n * 4) as u32).to_le_bytes()], "{name}");
        }
    }
}
