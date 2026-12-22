use super::{Code, Site, events, jump};

const BEGINS: usize = 111;
const ENDS: usize = 112;
const LAST: usize = 113;
const BODY: usize = 114;
const FIRST: usize = 115;
const AT_THEM: usize = 0x8D4;
const _: () = assert!(AT_THEM >= super::trees::TURNS.at + 4 && AT_THEM + 4 <= super::LOCKS);
pub(super) const TURNS: events::Turns = events::Turns { begins: BEGINS, ends: ENDS, at: AT_THEM, whole: false };

const BEGINS_IS: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xA8, 0, 0, 0];
const ENDS_IS: [u8; 14] = [0x90, 0x48, 0x81, 0xC4, 0xA8, 0, 0, 0, 0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C];

const LAST_IS: [u8; 17] = [0x48, 0x8B, 0x56, 0x10, 0x80, 0xE1, 0x01, 0x24, 0x01, 0x41, 0x89, 0xD8, 0xC5, 0xFA, 0x10, 0x42, 0x58];
fn last(data: usize, back: usize, out: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&LAST_IS[..4]).put(&[0x48, 0x85, 0xD2]); // test rdx, rdx
    let none = c.hop(0x74);
    c.put(&LAST_IS[4..]).put(&jump(back));
    c.land(none);
    c.count(data, LAST).put(&jump(out));
    c.0
}

const BODY_IS: [u8; 16] = [0x44, 0x0F, 0xB6, 0xA7, 0x55, 1, 0, 0, 0x44, 0x0F, 0xB6, 0x93, 0x55, 1, 0, 0];
fn body(data: usize, back: usize, out: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xFF]); // test rdi, rdi
    let one = c.hop(0x74);
    c.put(&[0x48, 0x85, 0xDB]); // test rbx, rbx
    let other = c.hop(0x74);
    c.put(&BODY_IS).put(&jump(back));
    c.land(one);
    c.land(other);
    c.count(data, BODY).put(&jump(out));
    c.0
}

const FIRST_IS: [u8; 20] = [0x49, 0x8B, 0x4E, 0x10, 0x48, 0x8B, 0x94, 0x24, 0x90, 0, 0, 0, 0x4C, 0x8B, 0x8C, 0x24, 0x88, 0, 0, 0];
fn first(data: usize, back: usize, without: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&FIRST_IS[..4]).put(&[0x48, 0x85, 0xC9]); // test rcx, rcx
    let none = c.hop(0x74);
    c.put(&FIRST_IS[4..]).put(&jump(back));
    c.land(none);
    c.count(data, FIRST).put(&jump(without));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: Vec<u8>| Site { at: b + at, expect, code, out: Vec::new(), framed: 0 };
    let out = b + 0x11_5485;
    const LEAVES: &[u8] = &[0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xC3];
    vec![
        site(0x11_5100, &BEGINS_IS, events::begins(data, TURNS, &BEGINS_IS, b + 0x11_5113)).out(b + 0x11_5493, LEAVES),
        site(0x11_5485, &ENDS_IS, events::ends(data, TURNS, &ENDS_IS, b + 0x11_5493)).out(b + 0x11_5493, LEAVES),
        site(0x11_5459, &LAST_IS, last(data, b + 0x11_546A, out)).out(b + 0x11_5493, LEAVES),
        site(0x11_5189, &BODY_IS, body(data, b + 0x11_5199, out)).out(b + 0x11_5493, LEAVES),
        site(0x11_5317, &FIRST_IS, first(data, b + 0x11_532B, b + 0x11_5313)).out(b + 0x11_5313, &[0x31, 0xF6, 0xEB, 0x36]),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, R14, RAX, RCX, RDI, RDX, RSI, RSP, Rig, WAY, XMM0, alike, at};
    use super::super::tests::{counted, made, thing};
    use super::super::{COUNTS, NAMES};
    use super::*;

    const RBX: usize = 3;
    const R9: usize = 9;
    const R10: usize = 10;
    const R12: usize = 12;

    fn both(rig: &Rig, (code, data): (usize, usize), n: usize, is: &[u8], with: &[(usize, u64)], without: &[&[(usize, u64)]], but: &[usize]) -> [u64; 19] {
        let [ours, theirs] = [code, rig.games(is)].map(|c| rig.run(c, with));
        alike(&ours, &theirs, &[FLAGS]);
        assert_eq!((ours[WAY], ours[RSP], counted(data, n)), (1, theirs[RSP], 0));
        for (i, regs) in without.iter().enumerate() {
            let [ours, straight] = [code, rig.way(2)].map(|c| rig.run(c, regs));
            alike(&ours, &straight, &[but, &[FLAGS]].concat());
            assert_eq!((ours[WAY], ours[RSP], counted(data, n)), (2, straight[RSP], i as u32 + 1));
        }
        ours
    }

    #[test]
    fn a_pair_emptied_meanwhile_ends_the_telling() {
        let rig = Rig::new();
        let contact = thing(&[(0x58, 0x3F80_0000)]);
        let (pair, empty) = (thing(&[(0x10, at(&contact))]), thing(&[]));
        let code = made(|d| last(d, rig.way(1), rig.way(2)));
        let out = both(&rig, code, LAST, &LAST_IS, &[(RSI, at(&pair)), (RAX, 3), (RCX, 2)], &[&[(RSI, at(&empty))]], &[RDX]);
        assert_eq!((out[RDX], out[XMM0], out[RAX], out[RCX]), (at(&contact), 0x3F80_0000, 1, 0));

        let (code, data) = made(|d| first(d, rig.way(1), rig.way(2)));
        let [ours, theirs] = [code, rig.games(&FIRST_IS[..4])].map(|c| rig.run(c, &[(R14, at(&pair))]));
        alike(&ours, &theirs, &[RDX, R9, FLAGS]);
        assert_eq!((ours[WAY], ours[RSP], ours[RCX], counted(data, FIRST)), (1, theirs[RSP], at(&contact), 0));
    }

    #[test]
    fn a_contact_that_went_before_it_was_handed_on_is_as_when_nobody_asks() {
        let rig = Rig::new();
        let empty = thing(&[]);
        let (code, data) = made(|d| first(d, rig.way(1), rig.way(2)));
        let [ours, straight] = [code, rig.way(2)].map(|c| rig.run(c, &[(R14, at(&empty))]));
        alike(&ours, &straight, &[RCX, FLAGS]);
        assert_eq!((ours[WAY], ours[RSP], ours[RCX], counted(data, FIRST)), (2, straight[RSP], 0, 1));
    }

    #[test]
    fn a_body_with_an_old_number_ends_the_telling() {
        let rig = Rig::new();
        let (a, b) = (thing(&[(0x150, 9 << 40)]), thing(&[(0x150, 12 << 40)]));
        let code = made(|d| body(d, rig.way(1), rig.way(2)));
        let regs = |a, b| [(RDI, a), (RBX, b)];
        let without = [regs(0, at(&b)), regs(at(&a), 0), regs(0, 0)];
        let out = both(&rig, code, BODY, &BODY_IS, &regs(at(&a), at(&b)), &without.each_ref().map(|r| &r[..]), &[]);
        assert_eq!((out[R12], out[R10]), (9, 12));
    }

    #[test]
    fn the_places_are_in_the_order_of_their_names() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        for (n, at, name) in [
            (BEGINS, 0x11_5100, "contacts begun"), (ENDS, 0x11_5485, "contacts done"), (LAST, 0x11_5459, "contact gone"),
            (BODY, 0x11_5189, "body of a contact"), (FIRST, 0x11_5317, "contact gone early"),
        ] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let own = [&[0xF0, 0xFF, 0x81][..], &((COUNTS + n * 4) as u32).to_le_bytes()].concat();
            assert_eq!(all[n].code.windows(7).any(|w| *w == own[..]), n != ENDS, "{name}");
        }
    }
}
