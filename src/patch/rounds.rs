use super::{Site, events};

const ROUND: usize = 116;
const LAST: usize = 118;
const FIRST: usize = 120;
const AT_THEM: usize = 0x8D8;
const _: () = assert!(AT_THEM >= super::contacts::TURNS.at + 4 && AT_THEM + 4 <= events::GAVE_UP);
const fn turns(begins: usize) -> events::Turns {
    events::Turns { begins, ends: begins + 1, at: AT_THEM, whole: true }
}
pub(super) const TURNS: [events::Turns; 3] = [turns(ROUND), turns(LAST), turns(FIRST)];

const ROUND_IS: [u8; 14] = [0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x31, 0x48, 0x89, 0xCF];
const ROUND_ENDS: [u8; 18] = [0x48, 0x8B, 0x06, 0x48, 0x89, 0xF1, 0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0x5F, 0x5E, 0x48, 0xFF, 0x60, 0x10];
const LAST_IS: [u8; 15] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x31, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x06];
const LAST_ENDS: [u8; 16] = [0x48, 0x8B, 0x06, 0x48, 0x89, 0xF1, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0x48, 0xFF, 0x60, 0x10];
const FIRST_IS: [u8; 14] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0x31, 0x48, 0x8B, 0x06, 0x48, 0x89, 0xF1];
const FIRST_ENDS: [u8; 15] = [0x48, 0x89, 0xF1, 0x48, 0x8B, 0x06, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0x48, 0xFF, 0x60, 0x10];

const PLACES: [(usize, &[u8], usize, &[u8]); 3] = [
    (0x257_06F0, &ROUND_IS, 0x257_086F, &ROUND_ENDS),
    (0x257_0890, &LAST_IS, 0x257_08E1, &LAST_ENDS),
    (0x257_06B0, &FIRST_IS, 0x257_06D3, &FIRST_ENDS),
];

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    let both = |(t, (begin, is, end, over)): (events::Turns, (usize, &'static [u8], usize, &'static [u8]))| {
        [
            site(begin, is, events::begins(data, t, is, b + begin + is.len())),
            site(end, over, events::ends(data, t, over, b + end + over.len())),
        ]
    };
    TURNS.into_iter().zip(PLACES).flat_map(both).collect()
}

#[cfg(test)]
mod tests {
    use super::super::NAMES;
    use super::super::more::tests::{RAX, RCX, RDX, RSI, Rig, WAY, at, mark};
    use super::super::tests::{made, thing};
    use super::*;

    #[test]
    fn it_ends_where_the_game_goes_on_with_what_the_game_has() {
        for (t, (_, _, _, over)) in TURNS.into_iter().zip(PLACES) {
            let rig = Rig::new();
            let (code, data) = made(|d| [&[0x48, 0x81, 0xEC, 0, 1, 0, 0], &events::ends(d, t, over, 0)[..]].concat()); // sub rsp, 100h: what it gives back
            let table = thing(&[(0x10, rig.way(1) as u64)]);
            let who = thing(&[(0, at(&table))]);
            // SAFETY: a page `made` handed over, kept.
            let at_them = unsafe { &*((data + AT_THEM) as *const std::sync::atomic::AtomicI32) };
            at_them.store(2, std::sync::atomic::Ordering::SeqCst);
            let out = rig.run(code, &[(RSI, at(&who))]);
            assert_eq!((out[WAY], out[RAX], out[RCX], out[RDX]), (1, at(&table), at(&who), mark(RDX)));
            assert_eq!(at_them.load(std::sync::atomic::Ordering::SeqCst), 1);
        }
    }

    #[test]
    fn the_places_are_in_the_order_of_their_names_and_go_in_together() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, (at, name)) in [(0x257_06F0, "round begun"), (0x257_086F, "round done"), (0x257_0890, "last round begun"), (0x257_08E1, "last round done"),
            (0x257_06B0, "first round begun"), (0x257_06D3, "first round done")].into_iter().enumerate()
        {
            let n = ROUND + n;
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            assert_eq!(events::with(n), &[n & !1, n | 1]);
        }
    }
}
