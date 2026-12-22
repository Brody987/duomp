use super::{Code, Site, jump};

const ASKED: [usize; 5] = [65, 66, 67, 68, 69];
const BARE: usize = 0x647_B528;

const ASKED_IS: [u8; 15] = [0x48, 0x8B, 0x88, 0x70, 0x6E, 0, 0, 0x48, 0x85, 0xC9, 0x74, 0x0B, 0x48, 0x8B, 0x01];
const ASKED_2_IS: [u8; 15] = [0x48, 0x8B, 0x88, 0x70, 0x6E, 0, 0, 0x48, 0x85, 0xC9, 0x74, 0x1C, 0x48, 0x8B, 0x01];
const ASKED_3_IS: [u8; 15] = [0x48, 0x8B, 0xB0, 0x70, 0x6E, 0, 0, 0x48, 0x85, 0xF6, 0x74, 0x41, 0x8B, 0x4E, 0x14];
fn asked(data: usize, n: usize, is: &[u8; 15], bare: usize, back: usize, none: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&is[..10]);
    let without = c.hop(0x74);
    c.put(&[0x48, 0x8B, is[9] & 7]).put(&[0x51, 0x48, 0xB9]).put(&bare.to_le_bytes());
    c.put(&[0x48, 0x39, 0xC8, 0x59]); // cmp rax, rcx; pop rcx
    let gone = c.hop(0x74);
    if is[12] != 0x48 {
        c.put(&is[12..]);
    }
    c.put(&jump(back));
    c.land(gone);
    c.count(data, n);
    c.land(without);
    c.put(&jump(none));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: &dyn Fn(usize) -> Vec<u8>| Site { at: b + at, expect, code: code(b + at + expect.len()), out: Vec::new(), framed: 0 };
    let ask = |n: usize, at: usize, is: &'static [u8; 15], none: usize| site(at, is, &|back| asked(data, ASKED[n], is, b + BARE, back, b + none));
    const FIFTH: &[u8] = &[0x48, 0x83, 0xC4, 0x28, 0x48, 0xFF, 0x60, 0x20];
    const SIXTH: &[u8] = &[0x48, 0x83, 0xC4, 0x28, 0x48, 0xFF, 0x60, 0x28];
    const SEVENTH: &[u8] = &[0x48, 0x83, 0xC4, 0x28, 0x48, 0xFF, 0x60, 0x30];
    const NO: &[u8] = &[0x31, 0xC0, 0x48, 0x83, 0xC4, 0x28, 0xC3];
    const ENDS: &[u8] = &[0x48, 0x8D, 0x05, 0x4C, 0xB9, 0x9E, 0x05, 0x48, 0x89, 0xCE, 0x48, 0x89, 0x01];
    vec![
        ask(0, 0xDB_B20E, &ASKED_IS, 0xDB_B225).out(b + 0xDB_B21D, SEVENTH).out(b + 0xDB_B225, NO).out(b + 0xA8_FBD5, ENDS),
        ask(1, 0x6E_3CCE, &ASKED_IS, 0x6E_3CE5).out(b + 0x6E_3CDD, SIXTH).out(b + 0x6E_3CE5, NO).out(b + 0xA8_FBD5, ENDS),
        ask(2, 0x17_81DE, &ASKED_IS, 0x17_81F5).out(b + 0x17_81ED, FIFTH).out(b + 0x17_81F5, &[0x90, 0x48, 0x83, 0xC4, 0x28, 0xC3]).out(b + 0xA8_FBD5, ENDS),
        ask(3, 0x4EA_D572, &ASKED_2_IS, 0x4EA_D59A)
            .out(b + 0x4EA_D581, &[0x48, 0x8D, 0x15, 0x78, 0, 0, 0, 0x48, 0x8B, 0x40, 0x18])
            .out(b + 0x4EA_D59A, &[0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3])
            .out(b + 0xA8_FBD5, ENDS),
        ask(4, 0xB5_F1F5, &ASKED_3_IS, 0xB5_F242)
            .out(b + 0xB5_F231, &[0x48, 0x8B, 0x06, 0x48, 0x89, 0xF1, 0xFF, 0x50, 0x10])
            .out(b + 0xB5_F242, &[0xE8, 0x69, 7, 0x37, 4])
            .out(b + 0xB5_F250, &[0xB0, 1])
            .out(b + 0xA8_FBD5, ENDS),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, RAX, RCX, RSI, RSP, Rig, WAY, alike, at, mark};
    use super::super::tests::{counted, made};
    use super::super::{COUNTS, NAMES};
    use super::*;

    const HELPER: usize = 0x6E70 / 8;

    fn untouched(out: &[u64; 19], regs: &[(usize, u64)], but: &[usize]) {
        for r in (0..16).filter(|r| *r != RSP && !but.contains(r)) {
            assert_eq!(out[r], regs.iter().find(|(i, _)| *i == r).map_or(mark(r), |(_, v)| *v), "register {r}");
        }
    }
    fn someone(helper: u64) -> Vec<u64> {
        let mut v = vec![0; HELPER + 2];
        v[HELPER] = helper;
        std::hint::black_box(v)
    }
    #[test]
    fn a_helper_being_destroyed_is_as_none() {
        let rig = Rig::new();
        const BARE_HERE: u64 = 0x1_4647_B528;
        for (n, is) in ASKED.into_iter().zip([&ASKED_IS, &ASKED_IS, &ASKED_IS, &ASKED_2_IS, &ASKED_3_IS]) {
            let into = if n == ASKED[4] { RSI } else { RCX };
            let (code, data) = made(|d| asked(d, n, is, BARE_HERE as usize, rig.way(1), rig.way(2)));
            let helper = [0x1_4647_CD10u64, 0, 0x77 << 32, 0];
            let one = someone(at(&helper));
            let [ours, theirs] = [code, rig.games(is)].map(|c| rig.run(c, &[(RAX, at(&one))]));
            alike(&ours, &theirs, &[FLAGS, RAX]);
            assert_eq!((ours[WAY], ours[RAX], ours[into], ours[RSP], counted(data, n)), (1, helper[0], at(&helper), theirs[RSP], 0));
            assert_eq!(theirs[RCX], if into == RSI { 0x77 } else { at(&helper) });
            let bare = [BARE_HERE, 0];
            for (helper, count) in [(0, 0), (at(&bare), 1)] {
                let one = someone(helper);
                let regs = [(RAX, at(&one))];
                let [out, straight] = [code, rig.way(2)].map(|c| rig.run(c, &regs));
                untouched(&out, &regs, &[RAX, into]);
                assert_eq!((out[WAY], out[RSP], counted(data, n)), (2, straight[RSP], count));
            }
        }
    }

    #[test]
    fn the_helpers_places_are_in_the_order_of_their_names() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, at, name) in [
            (ASKED[0], 0xDB_B20E, "destroyed helper"), (ASKED[1], 0x6E_3CCE, "destroyed helper 2"),
            (ASKED[2], 0x17_81DE, "destroyed helper 3"), (ASKED[3], 0x4EA_D572, "destroyed helper 4"),
            (ASKED[4], 0xB5_F1F5, "destroyed helper 5"),
        ] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let counts: Vec<&[u8]> = all[n].code.windows(7).filter(|w| w[..3] == [0xF0, 0xFF, 0x81]).map(|w| &w[3..]).collect();
            assert_eq!(counts, [((COUNTS + n * 4) as u32).to_le_bytes()], "{name}");
        }
    }
}
