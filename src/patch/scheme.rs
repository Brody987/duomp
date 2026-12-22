use super::{Code, Site, jump};

const EXCHANGE: usize = 122;
const TICKS: u32 = 2_000_000;

const EXCHANGE_IS: [u8; 16] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x58];
fn exchange(data: usize, row: usize, back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x49, 0xB8]).put(&row.to_le_bytes()).put(&[0x41, 0x0F, 0xB6, 0x00]); // mov r8, row; movzx eax, byte [r8]
    c.put(&[0x8D, 0x04, 0x40, 0x01, 0xC0]); // lea eax, [rax+rax*2]; add eax, eax: six numbers in each
    c.put(&[0x4C, 0x8D, 0x44, 0x01, 0x19]); // lea r8, [rcx+rax+19h]
    c.put(&[0x45, 0x31, 0xC9, 0x45, 0x31, 0xDB]); // xor r9d, r9d; xor r11d, r11d
    let next = c.0.len();
    c.put(&[0x43, 0x0F, 0xB6, 0x04, 0x08, 0x3C, 0x1E]); // movzx eax, byte [r8+r9]; cmp al, 1Eh: none
    let none = c.hop(0x74);
    c.put(&[0x4C, 0x8B, 0x94, 0xC1, 0xA0, 0, 0, 0, 0x4D, 0x85, 0xD2]); // mov r10, [rcx+rax*8+0A0h]; test r10, r10
    let gone = c.hop(0x74);
    let far = |c: &Code, to: usize| (to as i64 - (c.0.len() as i64 + 2)) as i8 as u8;
    let look = c.0.len();
    c.put(&[0x41, 0x80, 0xBA, 0xFE, 0, 0, 0, 0]); // cmp byte [r10+0FEh], 0
    let done = c.hop(0x74);
    const NOW: [u8; 9] = [0x0F, 0x31, 0x48, 0xC1, 0xE2, 0x20, 0x48, 0x09, 0xD0]; // rdtsc; shl rdx, 20h; or rax, rdx
    c.put(&[0x4D, 0x85, 0xDB]); // test r11, r11
    let waited = c.hop(0x75);
    c.count(data, EXCHANGE).put(&NOW).put(&[0x4C, 0x8D, 0x98]).put(&TICKS.to_le_bytes()); // lea r11, [rax+TICKS]
    c.land(waited);
    c.put(&[0xF3, 0x90]).put(&NOW).put(&[0x4C, 0x39, 0xD8]); // pause; cmp rax, r11
    let again = far(&c, look);
    c.put(&[0x72, again]); // jb look
    let enough = c.hop(0xEB);
    [none, gone, done].into_iter().for_each(|h| c.land(h));
    c.put(&[0x41, 0xFF, 0xC1, 0x41, 0x83, 0xF9, 5]); // inc r9d; cmp r9d, 5
    let again = far(&c, next);
    c.put(&[0x72, again]); // jb next
    c.land(enough);
    c.put(&EXCHANGE_IS).put(&jump(back));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let at = b + 0x2BB_3900;
    vec![Site { at, expect: &EXCHANGE_IS, code: exchange(data, b + 0x9E4_0E88, at + EXCHANGE_IS.len()), out: Vec::new(), framed: 0 }]
}

#[cfg(test)]
mod tests {
    use super::super::NAMES;
    use super::super::more::tests::{RAX, RCX, RDX, Rig, WAY, alike, at};
    use super::super::tests::{counted, made, thing};
    use super::*;

    #[test]
    fn what_is_still_worked_with_is_waited_for_and_not_for_ever() {
        let rig = Rig::new();
        let row = thing(&[(0, 1)]);
        let (code, data) = made(|d| exchange(d, at(&row) as usize, rig.way(1)));
        let (idle, busy) = (thing(&[(0xF8, 0)]), thing(&[(0xF8, 1 << 48)]));
        let who = |parts: [u8; 5], third: &Vec<u64>| {
            let mut w = thing(&[(0xA0, at(&idle)), (0xB8, at(third))]);
            // SAFETY: ours, long enough.
            let bytes = unsafe { std::slice::from_raw_parts_mut(w.as_mut_ptr().cast::<u8>(), w.len() * 8) };
            bytes[0x1F..0x24].copy_from_slice(&parts);
            w
        };
        let but = [RAX, RDX, 8, 9, 10, 11, super::super::more::tests::FLAGS];
        let run = |w: &Vec<u64>| {
            let began = std::time::Instant::now();
            let ours = rig.run(code, &[(RCX, at(w))]);
            let took = began.elapsed();
            alike(&ours, &rig.run(rig.games(&EXCHANGE_IS), &[(RCX, at(w))]), &but);
            assert_eq!(ours[WAY], 1);
            took
        };
        for (parts, third) in [([0x1E; 5], &busy), ([0, 3, 0x1E, 0, 3], &idle), ([1, 1, 1, 1, 1], &busy), ([0, 0, 0, 0, 0x1E], &busy)] {
            run(&who(parts, third));
            assert_eq!(counted(data, EXCHANGE), 0);
        }
        let took = run(&who([0x1E, 0x1E, 0, 0, 3], &busy));
        assert_eq!(counted(data, EXCHANGE), 1);
        assert!(took.as_micros() >= 300 && took.as_millis() < 500, "{took:?}");
        let w = who([3, 3, 3, 3, 3], &busy);
        let mark = at(&busy) as usize + 0xFE;
        let done = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_micros(50));
            // SAFETY: kept until this thread is joined.
            unsafe { (mark as *mut u8).write_volatile(0) }
        });
        run(&w);
        done.join().unwrap();
        assert_eq!(busy[0xFE / 8], 0);
    }

    #[test]
    fn the_place_is_in_the_order_of_its_name() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        assert_eq!((all[EXCHANGE].at, NAMES[EXCHANGE]), (0x1_42BB_3900, "pose parts exchanged"));
    }
}
