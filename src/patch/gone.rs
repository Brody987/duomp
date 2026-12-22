use super::{Code, Site, jump};

const EVENT: usize = 123;

const EVENT_IS: [u8; 14] = [0x48, 0x85, 0xDB, 0x74, 0x0C, 0x48, 0x8B, 3, 0x48, 0x89, 0xD9, 0xFF, 0x50, 0x18];
fn event(data: usize, lists: (usize, u32), stops: [usize; 2], back: usize, none: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&EVENT_IS[..3]);
    let nobody = c.hop(0x74);
    c.put(&EVENT_IS[5..8]).put(&[0xA8, 7]); // mov rax, [rbx]; test al, 7
    let odd = c.hop(0x75);
    c.put(&[0x49, 0xBB]).put(&lists.0.to_le_bytes()); // mov r11, lists
    c.put(&[0x48, 0x89, 0xC1, 0x4C, 0x29, 0xD9, 0x48, 0x81, 0xF9]).put(&(lists.1 - 0x20).to_le_bytes()); // mov rcx, rax; sub rcx, r11; cmp rcx, long
    let outside = c.hop(0x73);
    let down = stops.map(|stop| {
        c.put(&[0x49, 0xBB]).put(&stop.to_le_bytes()).put(&[0x4C, 0x39, 0x58, 0x18]); // mov r11, stop; cmp [rax+18h], r11
        c.hop(0x74)
    });
    c.put(&EVENT_IS[8..11]).call_for(&[0xFF, 0x60, 0x18], back); // mov rcx, rbx; jmp [rax+18h]
    [odd, outside].into_iter().chain(down).for_each(|h| c.land(h));
    c.count(data, EVENT).put(&[0x31, 0xDB]); // xor ebx, ebx
    c.land(nobody);
    c.put(&jump(none));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let code = event(data, (b + super::more::LISTS.0, super::more::LISTS.1), [b + super::more::STOP, b + super::more::PURE], b + 0xA7_6CB7, b + 0xA7_6CBA);
    vec![Site { at: b + 0xA7_6CA9, expect: &EVENT_IS, code, out: Vec::new(), framed: 0 }]
}

#[cfg(test)]
mod tests {
    use super::super::NAMES;
    use super::super::more::tests::{RAX, RCX, RSP, Rig, WAY, at, mark};
    use super::super::tests::{counted, made, thing};
    use super::*;
    const RBX: usize = 3;

    #[test]
    fn an_event_that_is_gone_is_as_none_and_any_other_is_asked() {
        let rig = Rig::new();
        let (kind, stop, pure) = (made(|_| vec![0x48, 0x89, 0xC8, 0x48, 0x83, 0xC0, 7, 0xC3]).0, rig.way(8), rig.way(9));
        let lists = thing(&[(0x118, kind as u64), (0x218, pure as u64), (0x318, stop as u64)]);
        let (code, data) = made(|d| event(d, (at(&lists) as usize, 0x800), [stop, pure], rig.way(1), rig.way(2)));
        let good = thing(&[(0, at(&lists) + 0x100)]);
        let ours = rig.run(code, &[(RBX, at(&good))]);
        assert_eq!((ours[WAY], ours[RAX], ours[RCX], ours[RBX], counted(data, EVENT)), (1, at(&good) + 7, at(&good), at(&good), 0));
        let stack = ours[RSP];
        assert_eq!((rig.run(code, &[(RBX, 0)])[WAY], counted(data, EVENT)), (2, 0));
        for (n, list) in [0x7FFA_0000_007D, 0x10, at(&lists) + 0x7E0, at(&lists) - 8, at(&lists) + 0x200, at(&lists) + 0x300].into_iter().enumerate() {
            let gone = thing(&[(0, list)]);
            let ours = rig.run(code, &[(RBX, at(&gone))]);
            assert_eq!((ours[WAY], ours[RBX], ours[RSP], ours[12], counted(data, EVENT)), (2, 0, stack, mark(12), n as u32 + 1));
        }
    }

    #[test]
    fn the_place_is_in_the_order_of_its_name() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        assert_eq!((all[EVENT].at, NAMES[EVENT]), (0x1_40A7_6CA9, "event gone"));
    }
}
