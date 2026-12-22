//! More guards: people torn down in their seats, aiming at someone who just died, cars and what they are made of
//! going away in the middle of an update, and questions about what isn't there. Xbox 1.0.2.1 only, put in by
//! [`super::start`] with the others.
//!
//! The places and what goes wrong there are from FasterMP (native_guards.rs, crashfix.rs and title_fault.rs,
//! https://github.com/traidy2222/FasterMP, GPL-3.0-or-later; pull requests 477, 905, 913, 945, 991, 993, 1018, 1114
//! and 1125). Each was read again in the game's own code; where ours does something else than theirs, it says so.
//! None of them mends why something went missing.

use super::more::{LISTS, PURE, STOP, TEXT, flip};
use super::{Code, Site, jump};

const MODEL: usize = 44;
const BODY: usize = 45;
const SEAT: usize = 46;
const SEAT_END: usize = 47;
const LISTENER: usize = 48;
const AIMED_AT: usize = 49;
const LATE: usize = 50;
const LINK: usize = 51;
const SHORTER: usize = 52;
const AIM_LIST: usize = 53;
const HANDBRAKE: usize = 54;
const CONTROLS: usize = 55;
const MARKS: usize = 56;
const GROUND: usize = 57;
const UNLOAD: usize = 58;
const TAKEN: usize = 59;
const TAKEN_END: usize = 60;
const IN_USE: usize = 61;
const IN_USE_END: usize = 62;
const AIM_LIST_END: usize = 63;
const ACTION: usize = 64;

impl Code {
    pub(super) fn call_for(&mut self, how: &[u8], back: usize) -> &mut Code {
        self.put(&[0xFF, 0x35, how.len() as u8, 0, 0, 0]).put(how).put(&back.to_le_bytes()) // push [the number after how]
    }
}

/// Whether one person can be asked something about another is looked up in the other's model, which can have no
/// record: the answer is no then, the function's own for someone it can't ask about. FasterMP goes on as for a
/// record with neither of the two marks, but the next step asks another record of the same model, and reads
/// through none too. Put in after the look-up, not over it as theirs, so that it stays the game's own call.
const MODEL_IS: [u8; 20] = [0xF6, 0x40, 0x15, 0x20, 0x40, 0xB5, 1, 0x0F, 0x85, 0x14, 0xFF, 0xFF, 0xFF, 0xF6, 0x80, 0xA1, 0, 0, 0, 0x20];
fn model(data: usize, n: usize, back: usize, marked: usize, no: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let gone = c.hop(0x74);
    c.put(&MODEL_IS[..7]); // test byte [rax+15h], 20h; mov bpl, 1
    let first = c.hop(0x75);
    c.put(&MODEL_IS[13..]).put(&jump(back)); // test byte [rax+A1h], 20h, which the game goes by next
    c.land(first);
    c.put(&jump(marked));
    c.land(gone);
    c.count(data, n).put(&jump(no));
    c.0
}

const BODY_IS: [u8; 16] = [0x48, 0x8B, 0x90, 0x18, 1, 0, 0, 0x48, 0x8B, 3, 0x48, 0x89, 0xD9, 0x41, 0xB0, 1];
fn body(data: usize, n: usize, back: usize, end: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xDB]); // test rbx, rbx
    let gone = c.hop(0x74);
    c.put(&BODY_IS).put(&jump(back));
    c.land(gone);
    c.count(data, n).put(&jump(end));
    c.0
}

/// Someone taken down in a seat: those who listen are told of what they did there, and its owner holds a pointer
/// to who tells them for that long. One without an owner never got past the function's first step, so it does
/// nothing for it now, and its caller goes on as when it finds nothing to tell of. FasterMP looks at the first
/// step and undoes what the function had begun; this looks before it begins, which comes to the same, and leaves
/// the call in it the game's own. Two more begin and end the same way, when a seat is taken and while it is in
/// use: their callers too go on from there as when they find nothing.
const SEAT_IS: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCF];
const TAKEN_IS: [u8; 16] = [0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x4A, 0x20, 0x48, 0x89, 0xD6];
const IN_USE_IS: [u8; 15] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30];
fn seat(data: usize, n: usize, first: &[u8], back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x83, 0x7A, 0x20, 0]); // cmp qword [rdx+20h], 0
    let gone = c.hop(0x74);
    c.put(first).put(&jump(back));
    c.land(gone);
    c.count(data, n).put(&[0xC3]);
    c.0
}
const SEAT_END_IS: [u8; 20] = [0x48, 0x8B, 0x4E, 0x20, 0x48, 0x83, 0xC4, 0x20, 0x5B, 0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F, 0xE9, 0x24, 0x20, 0xED, 4];
const TAKEN_END_IS: [u8; 15] = [0x48, 0x8B, 0x4E, 0x20, 0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E, 0xE9, 0x20, 0x82, 0xE0, 4];
const IN_USE_END_IS: [u8; 24] =
    [0x48, 0x8B, 0x4E, 0x20, 0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F, 0xE9, 0x8C, 9, 0xED, 4];
fn seat_end(data: usize, n: usize, last: &[u8], take_back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&last[..last.len() - 5]).put(&[0x48, 0x85, 0xC9]); // mov rcx, [rsi+20h]; the function's end; test rcx, rcx
    let gone = c.hop(0x74);
    c.put(&jump(take_back));
    c.land(gone);
    c.count(data, n).put(&[0xC3]);
    c.0
}
const LISTENER_IS: [u8; 16] = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x85, 0xD2, 0x74, 0x14, 0x40, 0xB6, 1, 0x48, 0x85, 0xC9];
fn listener(data: usize, n: usize, back: usize, no: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&LISTENER_IS[5..8]); // test rdx, rdx: without a listener no, whoever it is
    let nobody = c.hop(0x74);
    c.put(&LISTENER_IS[13..]); // test rcx, rcx: one that wants all of them isn't asked
    let all = c.hop(0x74);
    c.put(&[0x4D, 0x85, 0xC0]); // test r8, r8
    let some = c.hop(0x75);
    c.count(data, n).put(&[0x31, 0xC0, 0xC3]); // xor eax, eax; ret
    [nobody, all, some].into_iter().for_each(|h| c.land(h));
    c.put(&LISTENER_IS[..8]); // push rsi; sub rsp, 20h; test rdx, rdx
    let none = c.hop(0x74);
    c.put(&LISTENER_IS[10..]).put(&jump(back)); // mov sil, 1; test rcx, rcx, which the game goes by next
    c.land(none);
    c.put(&jump(no));
    c.0
}

/// A point on someone's body that is aimed at, asked of one who isn't there or has no body any more (police
/// aiming at someone who just died): nothing to work out, as where the look-up that comes next gives nought.
/// FasterMP doesn't ask whether the place in the table is still theirs. For one given to someone else since, that
/// look-up gives FFh, which is taken for a point and read far past the points there are; so ours asks first.
const AIMED_AT_IS: [u8; 17] = [0x0F, 0xB7, 0xCA, 0xC1, 0xE1, 4, 0x48, 0x8B, 4, 8, 0x48, 0x8B, 0x58, 0x20, 0x48, 0x89, 0xD9];
fn aimed_at(data: usize, n: usize, back: usize, none: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&AIMED_AT_IS[..6]); // movzx ecx, dx; shl ecx, 4
    c.put(&[0x41, 0x89, 0xD0, 0x41, 0xC1, 0xE8, 16, 0x66, 0x44, 0x39, 0x44, 0x08, 8]); // mov r8d, edx; shr r8d, 16; cmp [rax+rcx+8], r8w
    let another = c.hop(0x75);
    c.put(&AIMED_AT_IS[6..10]).put(&[0x48, 0x85, 0xC0]); // mov rax, [rax+rcx]; test rax, rax
    let nobody = c.hop(0x74);
    c.put(&AIMED_AT_IS[10..14]).put(&[0x48, 0x85, 0xDB]); // mov rbx, [rax+20h]; test rbx, rbx
    let no_body = c.hop(0x74);
    c.put(&AIMED_AT_IS[14..]).put(&jump(back)); // mov rcx, rbx
    [another, nobody, no_body].into_iter().for_each(|h| c.land(h));
    c.count(data, n).put(&jump(none));
    c.0
}

/// A second update of the kind of [`super::more`]'s handle: looks its object up again half way, without asking
/// whether it is still there. It ends then, as it does for one that isn't there at the start and, after the
/// same steps as here, for one that is done. FasterMP asks only for a page without anything; a number given to
/// something else since gave no object, which is read all the same (at 4F12424h), so ours asks for that too, and
/// for the number that stands for none. The last 16 bytes stay in the game as they are, unused.
const LATE_ALL: [u8; 80] = [
    0x8B, 0x46, 0x18, 0xBA, 0x11, 5, 0, 0, 0x41, 0xB9, 0x11, 0x0A, 0, 0, 0xC5, 0xF8, 0x28, 0xD6, 0xC4, 0xE2, 0x68, 0xF7, 0xD0, 0x89, 0xC1,
    0xC1, 0xE8, 0x16, 0x48, 0x8B, 0x14, 0xD3, 0x81, 0xE1, 0xFF, 0xFF, 1, 0, 0x4C, 0x8B, 0x42, 0x28, 0x44, 0x8B, 0x52, 0x30, 0x45, 0x8B, 4, 0x88,
    0x0F, 0xAF, 0x4A, 8, 0x48, 3, 0x0A, 0x31, 0xD2, 0xC4, 0x42, 0x30, 0xF7, 0xC8, 0x45, 0x21, 0xD0, 0x45, 0x31, 0xD0, 0x44, 0x31, 0xC8, 0x44, 9, 0xC0,
    0x48, 0x0F, 0x44, 0xD1,
];
const LATE_IS: [u8; 64] = *LATE_ALL.first_chunk().unwrap();
const PAGE_FOUND: usize = 32;
fn late(data: usize, n: usize, after: usize, end: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&LATE_ALL[..PAGE_FOUND]).put(&[0x48, 0x85, 0xD2]); // up to mov rdx, [rbx+rdx*8]; test rdx, rdx
    let no_page = c.hop(0x74);
    c.put(&[0x48, 0x83, 0x3A, 0]); // cmp qword [rdx], 0
    let empty = c.hop(0x74);
    c.put(&LATE_ALL[PAGE_FOUND..PAGE_FOUND + 6]).put(&[0x81, 0xF9, 0xFF, 0xFF, 1, 0]); // and ecx, 1FFFFh; cmp ecx, 1FFFFh
    let none = c.hop(0x74);
    c.put(&LATE_ALL[PAGE_FOUND + 6..]).put(&[0x48, 0x85, 0xD2]); // up to cmove rdx, rcx; test rdx, rdx
    let another = c.hop(0x74);
    c.put(&jump(after));
    [no_page, empty, none, another].into_iter().for_each(|h| c.land(h));
    c.count(data, n).put(&jump(end));
    c.0
}

const LINK_IS: [u8; 16] = [0x31, 0xC9, 0x80, 0xB8, 0x56, 1, 0, 0, 1, 0x0F, 0x94, 0xC1, 0x8D, 0x7C, 9, 4];
fn link(data: usize, n: usize, back: usize, on: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xC0]); // test rax, rax
    let none = c.hop(0x74);
    c.put(&LINK_IS).put(&jump(back));
    c.land(none);
    c.count(data, n).put(&jump(on));
    c.0
}

const SHORTER_IS: [u8; 24] =
    [0x8B, 0x46, 0x1C, 0x48, 0x83, 0xC3, 8, 0x48, 0xC1, 0xE0, 3, 0x48, 3, 0x46, 0x20, 0x48, 0x39, 0xC3, 0x0F, 0x85, 0x25, 0xFF, 0xFF, 0xFF];
fn shorter(data: usize, n: usize, back: usize, next: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&SHORTER_IS[..18]); // rbx the next one, rax the end; cmp rbx, rax
    let done = c.hop(0x74);
    let past = c.hop(0x77);
    c.put(&[0x48, 0x3B, 0x5E, 0x20]); // cmp rbx, [rsi+20h]
    let before = c.hop(0x72);
    c.put(&jump(next));
    c.land(past);
    c.land(before);
    c.count(data, n);
    c.land(done);
    c.put(&jump(back));
    c.0
}

/// What the player can aim at is kept in two buffers, emptied at each new search, each move and each new start.
/// What a buffer holds is told to stop and then deleted, both through its list of functions, and it can be gone
/// by then, or its place never have been used: a read of nowhere, or a run into it (9B2AEAh to 9B2B05h).
/// FasterMP waits for the fault and takes the game past it. This looks first: what isn't whole ([`whole`]) is
/// forgotten, not touched, and the buffer goes on as one that held nothing. Mostly it was freed already, and its
/// place given back: nothing is lost. The game has few such places (4, if its settings don't say otherwise), so
/// one that is still good must pass. The deleting has a guard of its own right behind this one
/// ([`super::more`]'s first), which it doesn't touch: the two are four bytes apart.
const AIM_LIST_IS: [u8; 15] = [0x48, 0x8B, 0x4E, 0x18, 0x48, 0x85, 0xC9, 0x74, 0x25, 0x48, 0x8B, 1, 0xFF, 0x50, 0x30];
fn aim_list(data: usize, n: usize, game: usize, whole: usize, back: usize, end: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&AIM_LIST_IS[..7]); // mov rcx, [rsi+18h]; test rcx, rcx
    let none = c.hop(0x74);
    c.put(&[0x48, 0xBA]).put(&game.to_le_bytes()).call(whole).put(&[0x84, 0xC0]);
    let bad = c.hop(0x74);
    c.put(&AIM_LIST_IS[..7]);
    let went = c.hop(0x74);
    c.put(&AIM_LIST_IS[9..12]).call_for(&[0xFF, 0x60, 0x30], back); // mov rax, [rcx]; call [rax+30h]
    c.land(bad);
    c.count(data, n).put(&[0xC6, 0x46, 0x37, 0, 0x48, 0xC7, 0x46, 0x18, 0, 0, 0, 0]);
    c.land(none);
    c.land(went);
    c.put(&jump(end));
    c.0
}
extern "win64" fn whole(thing: usize, game: usize) -> bool {
    is_whole(thing, (game + LISTS.0, LISTS.1), (game + TEXT.0, TEXT.1), [game + STOP, game + PURE])
}
fn is_whole(thing: usize, lists: (usize, u32), text: (usize, u32), stops: [usize; 2]) -> bool {
    let word = |at: usize| crate::world::read::<2>(at).map(|[lo, hi]| lo as usize | (hi as usize) << 32);
    let within = |at: usize, (start, long): (usize, u32)| at.wrapping_sub(start) < long as usize;
    if thing % 8 != 0 {
        return false;
    }
    let Some(list) = word(thing).filter(|l| l % 8 == 0 && within(*l, lists)) else { return false };
    [0, 0x30].into_iter().all(|slot| word(list + slot).is_some_and(|f| within(f, text) && !stops.contains(&f)))
}

const AIM_LIST_END_IS: [u8; 17] = [0x48, 0x8B, 0x4E, 0x18, 0x48, 0x85, 0xC9, 0x74, 0x12, 0x48, 0x8B, 1, 0xBA, 1, 0, 0, 0];

const HANDBRAKE_IS: [u8; 17] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x89, 0xD3, 0x48, 0x89, 0xCE, 0xE8, 0xBF, 0x5E, 0xD3, 0xFF];
fn handbrake(data: usize, n: usize, look: usize, back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xC9]); // test rcx, rcx
    let none = c.hop(0x74);
    c.put(&HANDBRAKE_IS[..12]).call_for(&[0xFF, 0x25, 8, 0, 0, 0], back).put(&look.to_le_bytes()); // jmp [look]
    c.land(none);
    c.count(data, n).put(&[0x31, 0xC0, 0xC3]); // xor eax, eax; ret
    c.0
}

const CONTROLS_IS: [u8; 15] = [0x41, 0x56, 0x56, 0x57, 0x53, 0x8B, 0x41, 0x28, 0x49, 0x89, 0xD0, 0x49, 0xC1, 0xE8, 0x20];
const MARKS_IS: [u8; 15] = [0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8D, 0x71, 0x78, 0x48, 0x89, 0xCF];
pub(super) fn nothing(data: usize, n: usize, first: &[u8], back: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&[0x48, 0x85, 0xC9]); // test rcx, rcx
    let none = c.hop(0x74);
    c.put(first).put(&jump(back));
    c.land(none);
    c.count(data, n).put(&[0x31, 0xC0, 0xC3]); // xor eax, eax; ret
    c.0
}

const GROUND_IS: [u8; 21] = [0x0F, 0xB7, 0x5E, 0x1E, 0x66, 0x85, 0xDB, 0x0F, 0x84, 0xA3, 0, 0, 0, 0x80, 0xBC, 0x24, 0xD8, 0, 0, 0, 0];
fn ground(data: usize, n: usize, back: usize, none: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&GROUND_IS[..7]); // movzx ebx, word [rsi+1Eh]; test bx, bx
    let no_number = c.hop(0x74);
    c.put(&[0x48, 0x83, 0x3E, 0]); // cmp qword [rsi], 0
    let no_list = c.hop(0x74);
    c.put(&GROUND_IS[13..]).put(&jump(back)); // cmp byte [rsp+D8h], 0, which the game goes by next
    c.land(no_list);
    c.count(data, n).put(&[0x31, 0xDB]); // xor ebx, ebx
    c.land(no_number);
    c.put(&jump(none));
    c.0
}

const UNLOAD_IS: [u8; 14] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x89, 0xCE, 0xE8, 0x22, 0x5A, 0x75, 4];
fn unload(data: usize, n: usize, there: usize, on: usize) -> (Vec<u8>, usize) {
    let mut c = Code(vec![0x56, 0x48, 0x83, 0xEC, 0x50, 0x48, 0x89, 0xCE]); // push rsi; sub rsp, 50h; mov rsi, rcx
    c.call(there).put(&[0x84, 0xC0]); // test al, al
    let some = c.hop(0x75);
    c.count(data, n).put(&[0x48, 0x83, 0xC4, 0x50, 0x5E, 0xC3]); // add rsp, 50h; pop rsi; ret
    c.land(some);
    c.put(&[0x48, 0x89, 0xF1, 0x48, 0x83, 0xC4, 0x50, 0x5E]); // mov rcx, rsi; add rsp, 50h; pop rsi
    let framed = c.0.len();
    c.put(&UNLOAD_IS[..9]).put(&jump(on));
    (c.0, framed)
}

/// An animation that ends or begins does its list of actions with whoever it is lent for that moment, and doesn't
/// look whether there is anyone. The guard "seating" answers nobody for that, and most actions go by it, but not
/// all: one read through it as the friend was seated right after joining again (game+1b459ac, 2026-12-22, read at
/// 9c). An action has only what all share and that someone, so without anyone it is passed over. Ours, not
/// FasterMP's; why nobody was lent isn't known.
const ACTION_IS: [u8; 14] = [0x48, 0x8B, 1, 0x48, 0x8B, 0x56, 0x20, 0x48, 0x8B, 0x40, 8, 0x4C, 0x39, 0xF8];
fn action(data: usize, n: usize, back: usize, next: usize) -> Vec<u8> {
    let mut c = Code(Vec::new());
    c.put(&ACTION_IS[3..7]).put(&[0x48, 0x85, 0xD2]); // mov rdx, [rsi+20h]; test rdx, rdx
    let nobody = c.hop(0x74);
    c.put(&ACTION_IS[..3]).put(&ACTION_IS[7..]).put(&jump(back));
    c.land(nobody);
    c.count(data, n).put(&jump(next));
    c.0
}

pub(super) fn sites(b: usize, data: usize) -> Vec<Site> {
    let site = |at: usize, expect: &'static [u8], code: &dyn Fn(usize) -> Vec<u8>| Site { at: b + at, expect, code: code(b + at + expect.len()), out: Vec::new(), framed: 0 };
    let (unload, framed) = unload(data, UNLOAD, b + 0x4F6_65E0, b + 0x81_0BC3);
    const TAKE_BACK: &[u8] = &[0x48, 0xC7, 0x81, 0x88, 0, 0, 0, 0, 0, 0, 0, 0xC3];
    vec![
        site(0x62_569D, &MODEL_IS, &|back| model(data, MODEL, back, b + 0x62_55BE, b + 0x62_56D7))
            .out(b + 0x62_568F, &[0x48, 0x89, 0xCB, 0x8B, 0x89, 0x9C, 0, 0, 0, 0xE8, 0xE3, 0x0B, 0x8D, 4])
            .out(b + 0x62_56B1, &[0x48, 0x89, 0xD9, 0x0F, 0x85])
            .out(b + 0x62_55BE, &[0x48, 0x8B, 0x4F, 8, 0x48, 0x89, 0xF2])
            .out(b + 0x62_56D7, &[0x31, 0xDB, 0xE9, 0x56, 0xFE, 0xFF, 0xFF])
            .out(b + 0x62_5534, &[0x89, 0xD8, 0x48, 0x83, 0xC4, 0x20]),
        site(0x24F_53BC, &BODY_IS, &|back| body(data, BODY, back, b + 0x24F_58EE)).out(b + 0x24F_58EE, &[0xC5, 0xF8, 0x28, 0xB4, 0x24, 0xE0, 2, 0, 0]),
        site(0x20_EAF0, &SEAT_IS, &|back| seat(data, SEAT, &SEAT_IS, back)).out(b + 0x20_EAFE, &[0x48, 0x8B, 0x4A, 0x20]),
        site(0x20_EB98, &SEAT_END_IS, &|_| seat_end(data, SEAT_END, &SEAT_END_IS, b + 0x50E_0BD0)).out(b + 0x50E_0BD0, TAKE_BACK),
        site(0x530_2110, &LISTENER_IS, &|back| listener(data, LISTENER, back, b + 0x530_212E))
            .out(b + 0x530_2120, &[0x74, 0x0E, 0x4C, 0x89, 0xC2])
            .out(b + 0x530_212E, &[0x31, 0xF6, 0x89, 0xF0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]),
        site(0x435_D613, &AIMED_AT_IS, &|back| aimed_at(data, AIMED_AT, back, b + 0x435_D7BB))
            .out(b + 0x435_D624, &[0xE8, 0x87, 0x59, 0xCC, 0, 0x84, 0xC0, 0x0F, 0x84])
            .out(b + 0x435_D7BB, &[0x48, 0xC7, 0x44, 0x24, 0x20, 0, 0, 0, 0]),
        site(0x53E_CB44, &LATE_IS, &|_| late(data, LATE, b + 0x53E_CB94, b + 0x53E_CAC1))
            .out(b + 0x53E_CB84, &LATE_ALL[64..])
            .out(b + 0x53E_CB94, &[0x48, 0x89, 0xF9, 0xE8])
            .out(b + 0x53E_CAC1, &[0xC5, 0xF8, 0x28, 0x74, 0x24, 0x20, 0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3]),
        site(0x4EC_E0FF, &LINK_IS, &|back| link(data, LINK, back, b + 0x4EC_E08B))
            .out(b + 0x4EC_E07D, &[0xBF, 4, 0, 0, 0, 0x48, 0x3B, 0x86, 0x60, 8, 0, 0, 0x75, 0x74, 0x8B, 0x8E, 0x34, 2, 0, 0]),
        site(0x531_DB35, &SHORTER_IS, &|back| shorter(data, SHORTER, back, b + 0x531_DA72))
            .out(b + 0x531_DA72, &[0x48, 0x8B, 0x3B, 0x48, 0x85, 0xFF])
            .out(b + 0x531_DB4D, &[0x48, 0x83, 0xC4, 0x28, 0x5B, 0x5D, 0x5F, 0x5E]),
        site(0x9B_2AE1, &AIM_LIST_IS, &|back| aim_list(data, AIM_LIST, b, whole as *const () as usize, back, b + 0x9B_2B0F))
            .out(b + 0x9B_2AF0, &[0xC6, 0x46, 0x37, 0])
            .out(b + 0x9B_2B0F, &[0x48, 0xB8, 1, 1, 1, 1, 1, 1, 1, 1, 0x48, 0x83, 0xC6, 0x78]),
        site(0x529_9B00, &HANDBRAKE_IS, &|back| handbrake(data, HANDBRAKE, b + 0x4FC_F9D0, back)),
        site(0x4EC_2F60, &CONTROLS_IS, &|back| nothing(data, CONTROLS, &CONTROLS_IS, back)),
        site(0x548_F2D0, &MARKS_IS, &|back| nothing(data, MARKS, &MARKS_IS, back)),
        site(0x33A_E923, &GROUND_IS, &|back| ground(data, GROUND, back, b + 0x33A_E9D3)).out(b + 0x33A_E9D3, &[0x66, 0x85, 0xDB, 0x0F, 0x95, 0xC0]),
        Site { at: b + 0x81_0BB0, expect: &UNLOAD_IS, code: unload, out: Vec::new(), framed }.out(b + 0x81_0BBE, &[0x84, 0xC0, 0x75, 1, 0xCC, 0x89, 0xF1]),
        site(0x2D_8960, &TAKEN_IS, &|back| seat(data, TAKEN, &TAKEN_IS, back)).out(b + 0x2D_8970, &[0x48, 0x8D, 0x57, 0x28, 0xE8]),
        site(0x2D_89A1, &TAKEN_END_IS, &|_| seat_end(data, TAKEN_END, &TAKEN_END_IS, b + 0x50E_0BD0)).out(b + 0x50E_0BD0, TAKE_BACK),
        site(0x21_0130, &IN_USE_IS, &|back| seat(data, IN_USE, &IN_USE_IS, back)).out(b + 0x21_013F, &[0x48, 0x89, 0xCF, 0x48, 0x8B, 0x4A, 0x20]),
        site(0x21_022C, &IN_USE_END_IS, &|_| seat_end(data, IN_USE_END, &IN_USE_END_IS, b + 0x50E_0BD0)).out(b + 0x50E_0BD0, TAKE_BACK),
        site(0x350_CCDD, &AIM_LIST_END_IS, &|back| flip(data, AIM_LIST_END, [b + STOP, b + PURE], back, back + 2)).out(b + 0x350_CCEE, &[0xFF, 0x10, 0x48, 0xC7, 0x46, 0x18, 0, 0, 0, 0]),
        site(0x530_2066, &ACTION_IS, &|back| action(data, ACTION, back, b + 0x530_207B))
            .out(b + 0x530_205D, &[0x4A, 0x8B, 0x0C, 0x33, 0x48, 0x85, 0xC9, 0x74, 0x15])
            .out(b + 0x530_2074, &[0x75, 0x13])
            .out(b + 0x530_207B, &[0x49, 0x83, 0xC6, 8, 0x4C, 0x39, 0xF7, 0x75, 0xD9]),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::more::tests::{FLAGS, KEPT, R9, RAX, RCX, RBP, RDI, RDX, RSI, RSP, Rig, WAY, alike, at, called, framed, mark};
    use super::super::tests::{counted, made, thing};
    use super::super::{COUNTS, NAMES};
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst};

    const RBX: usize = 3;
    const R8: usize = 8;
    const ZERO: u64 = 0x40;

    fn both(rig: &Rig, codes: [usize; 2], regs: &[(usize, u64)]) -> [[u64; 19]; 2] {
        let out = codes.map(|c| rig.run(c, regs));
        assert_eq!(out[0][RSP], out[1][RSP], "the stack");
        out
    }
    fn untouched(out: &[u64; 19], regs: &[(usize, u64)], but: &[usize]) {
        for r in (0..16).filter(|r| *r != RSP && !but.contains(r)) {
            assert_eq!(out[r], regs.iter().find(|(i, _)| *i == r).map_or(mark(r), |(_, v)| *v), "register {r}");
        }
    }

    #[test]
    fn nobody_is_asked_about_a_model_without_a_record() {
        let rig = Rig::new();
        let (code, data) = made(|d| model(d, MODEL, rig.way(1), rig.way(2), rig.way(3)));
        let of = |marks: &[(usize, u64)]| thing(marks);
        let plain = of(&[]);
        let [ours, theirs] = both(&rig, [code, rig.games(&MODEL_IS)], &[(RAX, at(&plain))]);
        alike(&ours, &theirs, &[]);
        assert_eq!((ours[WAY], ours[FLAGS] & ZERO), (1, ZERO));
        let second = of(&[(0xA0, 0x20 << 8)]);
        let [ours, theirs] = both(&rig, [code, rig.games(&MODEL_IS)], &[(RAX, at(&second))]);
        alike(&ours, &theirs, &[]);
        assert_eq!((ours[WAY], ours[FLAGS] & ZERO), (1, 0));
        let first = of(&[(0x10, 0x20 << 40)]);
        let regs = [(RAX, at(&first))];
        let ours = rig.run(code, &regs);
        untouched(&ours, &regs, &[RBP]);
        assert_eq!((ours[WAY], ours[RBP] & 0xFF, counted(data, MODEL)), (2, 1, 0));
        let regs = [(RAX, 0), (RBX, 0x77)];
        let ours = rig.run(code, &regs);
        untouched(&ours, &regs, &[]);
        assert_eq!((ours[WAY], counted(data, MODEL)), (3, 1));
    }

    #[test]
    fn a_part_without_a_body_ends_its_update() {
        let rig = Rig::new();
        let (code, data) = made(|d| body(d, BODY, rig.way(1), rig.way(2)));
        let (part, b) = (thing(&[(0x118, 0x30)]), thing(&[(0, 0x1000)]));
        let [ours, theirs] = both(&rig, [code, rig.games(&BODY_IS)], &[(RAX, at(&part)), (RBX, at(&b))]);
        alike(&ours, &theirs, &[FLAGS]);
        assert_eq!((ours[WAY], ours[RAX], ours[RCX], ours[RDX], ours[R8] & 0xFF, counted(data, BODY)), (1, 0x1000, at(&b), 0x30, 1, 0));
        let regs = [(RAX, at(&part)), (RBX, 0)];
        let ours = rig.run(code, &regs);
        untouched(&ours, &regs, &[]);
        assert_eq!((ours[WAY], counted(data, BODY)), (2, 1));
    }

    #[test]
    fn a_seat_without_an_owner_is_left_alone() {
        static TAKEN_BACK: AtomicU64 = AtomicU64::new(0);
        extern "win64" fn take_back(owner: u64) {
            assert_ne!(owner, 0);
            TAKEN_BACK.store(owner, SeqCst);
        }
        let rig = Rig::new();
        let (owned, bare) = (thing(&[(0x20, 5)]), thing(&[]));
        for (n, m, first, last) in [(SEAT, SEAT_END, &SEAT_IS[..], &SEAT_END_IS[..]), (TAKEN, TAKEN_END, &TAKEN_IS, &TAKEN_END_IS), (IN_USE, IN_USE_END, &IN_USE_IS, &IN_USE_END_IS)] {
            let rest = made(|_| [&[0xB8, 77, 0, 0, 0][..], &last[4..last.len() - 5], &[0xC3]].concat()).0;
            let (code, data) = made(|d| seat(d, n, first, rest));
            let go = called(&rig, code);
            for (what, gives, count) in [(&owned, 77, 0), (&bare, mark(RAX), 1)] {
                let regs = [(RCX, 0x99), (RDX, at(what))];
                let out = rig.run(go, &regs);
                untouched(&out, &regs, &[RAX, RCX]);
                assert_eq!((out[WAY], out[RAX], counted(data, n)), (1, gives, count));
            }

            TAKEN_BACK.store(0, SeqCst);
            let (code, data) = made(|d| [first, &[0x48, 0x89, 0xD6], &seat_end(d, m, last, take_back as *const () as usize)].concat());
            let go = called(&rig, code);
            for (what, taken) in [(&bare, 0), (&owned, 5)] {
                let out = rig.run(go, &[(RCX, 0x99), (RDX, at(what))]);
                assert!(KEPT.iter().all(|r| out[*r] == mark(*r)));
                assert_eq!((out[WAY], TAKEN_BACK.load(SeqCst), counted(data, m)), (1, taken, 1));
            }
        }
    }

    #[test]
    fn no_listener_wants_to_hear_of_no_owner() {
        static ASKED: AtomicU64 = AtomicU64::new(0);
        extern "win64" fn ask(wants: u64, owner: u64) -> u64 {
            ASKED.fetch_add(1, SeqCst);
            0xAB00 | u64::from(wants == owner)
        }
        let rig = Rig::new();
        let mut rest = Code(Vec::new());
        let all = rest.hop(0x74);
        rest.put(&[0x4C, 0x89, 0xC2]).call(ask as *const () as usize).put(&[0x84, 0xC0]); // mov rdx, r8; call; test al, al
        let yes = rest.hop(0x75);
        const NO: [u8; 10] = [0x31, 0xF6, 0x89, 0xF0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3];
        rest.put(&NO[..2]);
        rest.land(all);
        rest.land(yes);
        rest.put(&NO[2..]);
        let (rest, no) = (made(|_| rest.0.clone()).0, made(|_| NO.to_vec()).0);
        let (code, data) = made(|d| listener(d, LISTENER, rest, no));
        let go = called(&rig, code);
        for (wants, who, owner, answer, asked, passed) in
            [(7, 1, 7, 1, 1, 0), (7, 1, 8, 0, 2, 0), (0, 1, 8, 1, 2, 0), (0, 1, 0, 1, 2, 0), (7, 0, 7, 0, 2, 0), (0, 0, 0, 0, 2, 0), (7, 1, 0, 0, 2, 1)]
        {
            let out = rig.run(go, &[(RCX, wants), (RDX, who), (R8, owner)]);
            assert!(KEPT.iter().all(|r| out[*r] == mark(*r)));
            assert_eq!((out[WAY], out[RAX] & 0xFF, ASKED.load(SeqCst), counted(data, LISTENER)), (1, answer, asked, passed), "{wants} {who} {owner}");
        }
    }

    #[test]
    fn nobody_is_aimed_at_where_nobody_is() {
        let rig = Rig::new();
        let (code, data) = made(|d| aimed_at(d, AIMED_AT, rig.way(1), rig.way(2)));
        let (whole, bare) = (thing(&[(0x20, 0x500)]), thing(&[]));
        let table = thing(&[(0x10, at(&whole)), (0x18, 0xFFFF_0005), (0x20, at(&bare)), (0x28, 5), (0x38, 5), (0x40, at(&whole)), (0x48, 6)]);
        let regs = |place: u64| [(RAX, at(&table)), (RDX, 0xAB_CDEF_0005_0000 | place)];
        let [ours, theirs] = both(&rig, [code, rig.games(&AIMED_AT_IS)], &regs(1));
        alike(&ours, &theirs, &[R8, FLAGS]);
        assert_eq!((ours[WAY], ours[RBX], ours[RCX], counted(data, AIMED_AT)), (1, 0x500, 0x500, 0));
        for (n, place) in [2, 3, 4].into_iter().enumerate() {
            let ours = rig.run(code, &regs(place));
            untouched(&ours, &regs(place), &[RAX, RBX, RCX, R8]);
            assert_eq!((ours[WAY], counted(data, AIMED_AT)), (2, n as u32 + 1));
        }
    }

    #[test]
    fn an_action_with_nobody_to_act_on_is_passed_over() {
        const R15: usize = 15;
        let rig = Rig::new();
        let (code, data) = made(|d| action(d, ACTION, rig.way(1), rig.way(2)));
        let games = rig.games(&ACTION_IS);
        let does = thing(&[(8, 0x1234)]);
        let act = thing(&[(0, at(&does))]);
        let (lent, nobody) = (thing(&[(0x20, 0x5678)]), thing(&[]));
        let regs = |to: &Vec<u64>, kind: u64| [(RCX, at(&act)), (RSI, at(to)), (R15, kind)];
        for kind in [0x1234, 0x1233, 0x1235] {
            let [ours, theirs] = both(&rig, [code, games], &regs(&lent, kind));
            alike(&ours, &theirs, &[]);
            assert_eq!((ours[WAY], ours[RAX], ours[RDX], ours[FLAGS] & ZERO != 0), (1, 0x1234, 0x5678, kind == 0x1234));
        }
        assert_eq!(counted(data, ACTION), 0);
        let regs = regs(&nobody, 0x1234);
        let ours = rig.run(code, &regs);
        untouched(&ours, &regs, &[RDX]);
        assert_eq!((ours[WAY], counted(data, ACTION)), (2, 1));
    }

    #[test]
    fn an_object_that_went_half_way_ends_its_update() {
        let rig = Rig::new();
        let (code, data) = made(|d| late(d, LATE, rig.way(1), rig.way(2)));
        let games = rig.games(&LATE_ALL);
        let objects = thing(&[]);
        let ages = thing(&[(8, (0x8000_0000 | 5 << 17) << 32)]);
        let page = |objects: u64| thing(&[(0, objects), (8, 0x200), (0x28, at(&ages)), (0x30, 0x8000_0000)]);
        let number = |age: u64, page: u64| age << 22 | page << 17 | 3;
        let regs = |holder: &Vec<u64>, pages: &Vec<u64>| [(RSI, at(holder)), (RBX, at(pages))];
        let (good, hollow) = (page(at(&objects)), page(0));
        let pages = thing(&[(0x10, at(&good)), (0x18, at(&hollow))]);
        let holder = |n: u64| thing(&[(0x18, n)]);
        let h = holder(number(5, 2));
        let [ours, theirs] = both(&rig, [code, games], &regs(&h, &pages));
        alike(&ours, &theirs, &[FLAGS]);
        assert_eq!((ours[WAY], ours[RDX], counted(data, LATE)), (1, at(&objects) + 0x600, 0));
        for (n, no) in [number(6, 2), number(5, 3), number(5, 4), 0xFFFF_FFFF, number(5, 2) | 0x1_FFFF].into_iter().enumerate() {
            let h = holder(no);
            let ours = rig.run(code, &regs(&h, &pages));
            untouched(&ours, &regs(&h, &pages), &[RAX, RCX, RDX, R8, R9, 10]);
            assert_eq!((ours[WAY], counted(data, LATE)), (2, n as u32 + 1), "{no:x}");
        }
    }

    #[test]
    fn someone_linked_to_nothing_is_as_one_whose_link_is_the_same() {
        let rig = Rig::new();
        let (code, data) = made(|d| link(d, LINK, rig.way(1), rig.way(2)));
        for (kind, gives) in [(1u64, 6), (2, 4)] {
            let o = thing(&[(0x150, kind << 48)]);
            let [ours, theirs] = both(&rig, [code, rig.games(&LINK_IS)], &[(RAX, at(&o)), (RDI, 4)]);
            alike(&ours, &theirs, &[]);
            assert_eq!((ours[WAY], ours[RDI], counted(data, LINK)), (1, gives, 0));
        }
        let regs = [(RAX, 0), (RDI, 4)];
        let ours = rig.run(code, &regs);
        untouched(&ours, &regs, &[]);
        assert_eq!((ours[WAY], counted(data, LINK)), (2, 1));
    }

    #[test]
    fn a_walk_stops_at_the_end_of_a_list_that_got_shorter() {
        let rig = Rig::new();
        let (code, data) = made(|d| shorter(d, SHORTER, rig.way(1), rig.way(2)));
        let list = thing(&[(0x18, 5 << 32), (0x20, 0x5000)]);
        for (done, way, count) in [
            (0x5000, 2, 0), (0x5018, 2, 0), (0x5020, 1, 0), // the first, the fourth, the last
            (0x5028, 1, 1), (0x5400, 1, 2),                 // past the end
            (0x4FF0, 1, 3), (0x1000, 1, 4),                 // before the beginning
        ] {
            let regs = [(RSI, at(&list)), (RBX, done)];
            let ours = rig.run(code, &regs);
            untouched(&ours, &regs, &[RAX, RBX]);
            assert_eq!((ours[WAY], ours[RBX], ours[RAX], counted(data, SHORTER)), (way, done + 8, 0x5028, count), "{done:x}");
        }
        let none = thing(&[]);
        assert_eq!((rig.run(code, &[(RSI, at(&none)), (RBX, 0x5000)])[WAY], counted(data, SHORTER)), (1, 5));
    }

    #[test]
    fn only_a_whole_thing_in_the_aim_list_is_told_to_stop() {
        static STOPPED: Mutex<[u64; 2]> = Mutex::new([0; 2]);
        extern "win64" fn stop(thing: u64) {
            let mut s = STOPPED.lock().unwrap();
            *s = [s[0] + 1, thing];
        }
        extern "win64" fn look(thing: *const u64, game: u64) -> bool {
            assert_eq!(game, 0x1234_5678_9ABC);
            // SAFETY: a thing of this test.
            let whole = unsafe { *thing.add(1) } == 1;
            // SAFETY: only registers a function may change.
            unsafe { std::arch::asm!("mov r8, -1", "mov r9, -1", "mov r10, -1", "mov r11, -1", out("r8") _, out("r9") _, out("r10") _, out("r11") _) };
            whole
        }
        let rig = Rig::new();
        let list = thing(&[(0x30, stop as *const () as u64)]);
        let (good, bad) = (thing(&[(0, at(&list)), (8, 1)]), thing(&[(0, 0x41_4141)]));
        let frame = [0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE];
        let ends = |n: u8| made(|_| vec![0xB8, n, 0, 0, 0, 0x48, 0x83, 0xC4, 0x20, 0x5E, 0xC3]).0;
        let (back, end) = (ends(1), ends(2));
        let (code, data) = made(|d| [&frame[..], &aim_list(d, AIM_LIST, 0x1234_5678_9ABC, look as *const () as usize, back, end)].concat());
        let go = called(&rig, code);
        for (held, way, stopped, count) in [(at(&good), 1, 1, 0), (0, 2, 1, 0), (at(&bad), 2, 1, 1)] {
            let buffer = thing(&[(0x10, 7), (0x18, held), (0x30, 0x0101 << 48), (0x38, 9)]);
            let out = rig.run(go, &[(RCX, at(&buffer))]);
            assert!(KEPT.iter().all(|r| out[*r] == mark(*r)));
            assert_eq!((out[WAY], out[RAX], STOPPED.lock().unwrap()[0], counted(data, AIM_LIST)), (1, way, stopped, count));
            // SAFETY: ours, and only the code just run wrote to it.
            let now = [2, 3, 6, 7].map(|i| unsafe { std::ptr::read_volatile(buffer.as_ptr().add(i)) });
            assert_eq!(now, if held == at(&bad) { [7, 0, 0x0001 << 48, 9] } else { [7, held, 0x0101 << 48, 9] });
        }
        assert_eq!(STOPPED.lock().unwrap()[1], at(&good));
    }

    #[test]
    fn a_thing_in_the_aim_list_that_is_gone_is_not_deleted_with_it() {
        let rig = Rig::new();
        let (stop, pure) = (rig.way(8), rig.way(9));
        let (code, data) = made(|d| flip(d, AIM_LIST_END, [stop, pure], rig.way(1), rig.way(2)));
        for (first, way, count) in [(0x1234, 1, 0), (stop, 2, 1), (pure, 2, 2)] {
            let list = thing(&[(0, first as u64)]);
            let o = thing(&[(0, at(&list))]);
            let buffer = thing(&[(0x18, at(&o))]);
            let regs = [(RSI, at(&buffer))];
            let ours = rig.run(code, &regs);
            untouched(&ours, &regs, &[RAX, RCX, RDX, R8]);
            assert_eq!((ours[WAY], counted(data, AIM_LIST_END)), (way, count));
            if way == 1 {
                alike(&ours, &rig.run(rig.games(&AIM_LIST_END_IS), &regs), &[R8, FLAGS]);
            }
        }
        let empty = thing(&[]);
        assert_eq!((rig.run(code, &[(RSI, at(&empty))])[WAY], counted(data, AIM_LIST_END)), (2, 2));
    }

    #[test]
    fn whole_is_only_what_has_functions_of_the_games() {
        let mut game = vec![0u64; 0x100];
        let base = game.as_ptr() as usize;
        let (code, stop, pure) = (base + 0x440, base + 0x500, base + 0x510);
        for (n, (first, last)) in [(code, code), (stop, code), (pure, code), (code, stop), (code, pure), (code, base + 0x100), (0, 0)].into_iter().enumerate() {
            (game[n * 8], game[n * 8 + 6]) = (first as u64, last as u64);
        }
        let game = std::hint::black_box(game);
        let ask = |thing: usize| is_whole(thing, (base, 0x3F0), (base + 0x400, 0x200), [stop, pure]);
        let of = |list: usize| {
            let o = thing(&[(0, list as u64)]);
            ask(o.as_ptr() as usize)
        };
        assert_eq!([0, 1, 2, 3, 4, 5, 6].map(|n| of(base + n * 0x40)), [true, false, false, false, false, false, false]);
        assert_eq!([base + 4, base - 0x40, base + 0x3F0, 0, usize::MAX, 0x4141_4141_4141_4141, 1 << 63].map(of), [false; 7]);
        // Things that aren't there: nowhere, not on a border of eight, and a page that was never put to use.
        // SAFETY: address space of our own, reserved only.
        let unused = unsafe { super::super::VirtualAlloc(std::ptr::null(), 0x1000, super::super::MEM_RESERVE, super::super::PAGE_READWRITE) } as usize;
        assert!(unused != 0);
        assert_eq!([0, 8, unused, base + 1, usize::MAX - 7, 0x4141_4141_4141_4148].map(ask), [false; 6]);
        drop(game);
    }

    #[test]
    fn a_car_without_controls_has_no_handbrake_and_the_call_comes_back_to_the_game() {
        static SEEN: Mutex<[u64; 2]> = Mutex::new([0; 2]);
        extern "win64" fn look(car: u64) -> u64 {
            let mut s = SEEN.lock().unwrap();
            *s = [s[0] + 1, car];
            0x55
        }
        let rig = Rig::new();
        let back = made(|_| vec![0x0F, 0xB6, 0xC0, 0x01, 0xD8, 0x48, 0x01, 0xF0, 0x48, 0x83, 0xC4, 0x40, 0x5B, 0x5F, 0x5E, 0xC3]).0; // movzx eax, al; add eax, ebx; add rax, rsi
        let (code, data) = made(|d| handbrake(d, HANDBRAKE, look as *const () as usize, back));
        let go = called(&rig, code);
        for (car, gives, seen, count) in [(0x7000, 0x7000 + 0x55 + 1, 1, 0), (0, 0, 1, 1)] {
            let out = rig.run(go, &[(RCX, car), (RDX, 1)]);
            assert!(KEPT.iter().all(|r| out[*r] == mark(*r)));
            assert_eq!((out[WAY], out[RAX], SEEN.lock().unwrap()[0], counted(data, HANDBRAKE)), (1, gives, seen, count));
        }
        assert_eq!(SEEN.lock().unwrap()[1], 0x7000);
    }

    #[test]
    fn a_look_up_in_nothing_finds_nothing() {
        let rig = Rig::new();
        for (n, is) in [(CONTROLS, &CONTROLS_IS), (MARKS, &MARKS_IS)] {
            let (code, data) = made(|d| nothing(d, n, is, rig.way(1)));
            let o = thing(&[(0x28, 77)]);
            let [ours, theirs] = both(&rig, [code, rig.games(is)], &[(RCX, at(&o)), (RDX, 5 << 32 | 6)]);
            alike(&ours, &theirs, &[]);
            assert_eq!((ours[WAY], counted(data, n)), (1, 0));
            let regs = [(RCX, 0), (RDX, 5)];
            let out = rig.run(called(&rig, code), &regs);
            untouched(&out, &regs, &[RAX]);
            assert_eq!((out[WAY], out[RAX], counted(data, n)), (1, 0, 1));
        }
    }

    #[test]
    fn ground_without_its_list_is_no_ground() {
        let rig = Rig::new();
        let asks = |asked: u8, code: Vec<u8>| [&[0x48, 0x81, 0xEC, 0, 1, 0, 0, 0xC6, 0x84, 0x24, 0xD8, 0, 0, 0, asked][..], &code].concat(); // sub rsp, 100h; mov byte [rsp+D8h], asked
        let contacts = |number: u64, list: u64| thing(&[(0, list), (0x18, 0xAAAA << 32 | number << 48)]);
        for asked in [0, 1] {
            let (code, data) = made(|d| asks(asked, ground(d, GROUND, rig.way(1), rig.way(2))));
            let to = rig.way(1);
            let games = made(|_| asks(asked, [&GROUND_IS[..], &jump(to)].concat())).0;
            let some = contacts(3, 0x9000);
            let [ours, theirs] = both(&rig, [code, games], &[(RSI, at(&some))]);
            alike(&ours, &theirs, &[]);
            assert_eq!((ours[WAY], ours[RBX], ours[FLAGS] & ZERO == 0, counted(data, GROUND)), (1, 3, asked == 1, 0));
            for (number, list, count) in [(0, 0x9000, 0), (0, 0, 0), (3, 0, 1)] {
                let c = contacts(number, list);
                let regs = [(RSI, at(&c))];
                let ours = rig.run(code, &regs);
                untouched(&ours, &regs, &[RBX]);
                assert_eq!((ours[WAY], ours[RBX], counted(data, GROUND)), (2, 0, count));
            }
        }
    }

    #[test]
    fn what_is_gone_already_is_not_destroyed_again() {
        static ASKED: AtomicU32 = AtomicU32::new(0);
        extern "win64" fn there(number: u32) -> u64 {
            ASKED.fetch_add(1, SeqCst);
            0xFF00 | u64::from(number == 41)
        }
        let rig = Rig::new();
        let on = made(|_| vec![0x89, 0xF0, 0x48, 0x83, 0xC4, 0x30, 0x5B, 0x5F, 0x5E, 0xC3]).0;
        let (code, data) = framed(|d| unload(d, UNLOAD, there as *const () as usize, on));
        let go = called(&rig, code);
        for (number, count) in [(41, 0), (42, 1)] {
            let out = rig.run(go, &[(RCX, 0xABCD_0000_0000 | number)]);
            assert!(KEPT.iter().all(|r| out[*r] == mark(*r)));
            assert_eq!((out[WAY], out[RAX] == 41, counted(data, UNLOAD)), (1, number == 41, count));
        }
        assert_eq!(ASKED.load(SeqCst), 2);
    }

    #[test]
    fn no_two_places_overlap_and_no_way_out_leads_into_the_middle_of_one() {
        let all = super::super::sites(0x1_4000_0000, 0x5000);
        assert!(all.len() == NAMES.len() && all.len() <= 64 * super::super::GUARDS.len(), "one bit each");
        for (n, a) in all.iter().enumerate() {
            assert!((14..=64).contains(&a.expect.len()), "{}: room for the jump, and no longer than what is looked at before the write", NAMES[n]);
            for (m, b) in all.iter().enumerate().filter(|(m, _)| *m != n) {
                assert!(a.at + a.expect.len() <= b.at || b.at + b.expect.len() <= a.at, "{} and {}", NAMES[n], NAMES[m]);
                assert!(a.out.iter().all(|(o, _)| *o <= b.at || *o >= b.at + b.expect.len()), "{} into {}", NAMES[n], NAMES[m]);
            }
        }
        for (n, at, name) in [
            (MODEL, 0x62_569D, "model record"), (BODY, 0x24F_53BC, "part body"), (SEAT, 0x20_EAF0, "torn down seat"), (SEAT_END, 0x20_EB98, "torn down seat's end"),
            (LISTENER, 0x530_2110, "listener's owner"), (AIMED_AT, 0x435_D613, "aimed at"), (LATE, 0x53E_CB44, "late handle"), (LINK, 0x4EC_E0FF, "changed link"),
            (SHORTER, 0x531_DB35, "shorter list"), (AIM_LIST, 0x9B_2AE1, "aim list"), (HANDBRAKE, 0x529_9B00, "handbrake"), (CONTROLS, 0x4EC_2F60, "vehicle controls"),
            (MARKS, 0x548_F2D0, "map marks"), (GROUND, 0x33A_E923, "ground check"), (UNLOAD, 0x81_0BB0, "world unload"),
            (TAKEN, 0x2D_8960, "seat taken"), (TAKEN_END, 0x2D_89A1, "seat taken's end"), (IN_USE, 0x21_0130, "seat in use"), (IN_USE_END, 0x21_022C, "seat in use's end"),
            (AIM_LIST_END, 0x350_CCDD, "aim list taken down"), (ACTION, 0x530_2066, "nobody's action"),
        ] {
            assert_eq!((all[n].at, NAMES[n]), (0x1_4000_0000 + at, name));
            let counts: Vec<&[u8]> = all[n].code.windows(7).filter(|w| w[..3] == [0xF0, 0xFF, 0x81]).map(|w| &w[3..]).collect();
            assert_eq!(counts, [((COUNTS + n * 4) as u32).to_le_bytes()], "{name}");
        }
    }
}
