use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Mutex;

use crate::game::{self, Entity};
use crate::link::Log;

pub const TAG: u8 = 20;
const LOOK: u8 = 1;
const HELD: u8 = 2;

pub const MINE: u16 = 0;
const MOST_ITEMS: usize = 200;
const MOST_LOOKS: usize = 160;
const READ: usize = 512;

const FIT: u64 = 0xF8D9_720A_B963_3C40;
const REMOVE: u64 = 0xBAF4_5734_DD93_7C4E;
const SLOT_OF: &str = "_0xAC7E989CA0303B7A";

const NOT_LOOKS: [u32; 3] = [0x8C57_0222, 0x02C7_19AD, 0xF225_A922];
const PAINTS: [u32; 4] = [0xFDB5_08CB, 0x9685_3611, 0x5A3D_8325, 0x32A8_7BF6];

const REST_MS: f64 = 1500.0;
const ROUND_MS: f64 = 1200.0;
const ROUNDS: u8 = 5;
const CALLS: usize = 24;
const READS: usize = 4;

static FAILED: Mutex<Option<&str>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
struct Look {
    model: u64,
    items: Vec<u32>,
}

impl Look {
    fn sum(&self) -> u32 {
        let all = [self.model as u32, (self.model >> 32) as u32].into_iter().chain(self.items.iter().copied());
        all.flat_map(u32::to_le_bytes).fold(0x811C_9DC5, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
    }

    fn encode(&self, key: u16) -> Vec<u8> {
        let mut b = vec![TAG, LOOK];
        b.extend(key.to_le_bytes());
        b.extend(self.model.to_le_bytes());
        self.items.iter().for_each(|i| b.extend(i.to_le_bytes()));
        b
    }

    fn decode(b: &[u8]) -> Option<(u16, Look)> {
        let (key, b) = b.split_first_chunk()?;
        let (model, b) = b.split_first_chunk()?;
        let (items, odd) = b.as_chunks::<4>();
        if !odd.is_empty() || !(1..=MOST_ITEMS).contains(&items.len()) {
            return None;
        }
        let look = Look { model: u64::from_le_bytes(*model), items: items.iter().map(|i| u32::from_le_bytes(*i)).collect() };
        let fine = look.model != 0 && look.items[0] != 0 && look.items.is_sorted_by(|a, b| a < b);
        fine.then_some((u16::from_le_bytes(*key), look))
    }
}

fn held(looks: &BTreeMap<u16, Theirs>) -> Vec<u8> {
    let mut b = vec![TAG, HELD];
    for (key, t) in looks.iter().take(MOST_LOOKS) {
        b.extend(key.to_le_bytes());
        b.extend(t.look.sum().to_le_bytes());
    }
    b
}

fn read_held(b: &[u8]) -> Option<HashMap<u16, u32>> {
    let (all, odd) = b.as_chunks::<6>();
    (odd.is_empty() && all.len() <= MOST_LOOKS)
        .then(|| all.iter().map(|p| (u16::from_le_bytes([p[0], p[1]]), u32::from_le_bytes([p[2], p[3], p[4], p[5]]))).collect())
}

type Doubt = &'static str;

trait Shop {
    fn fitted(&self, car: Entity) -> Result<Option<Vec<(u32, u32)>>, Doubt>;
    fn slot(&self, item: u32) -> u32;
    fn change(&self, car: Entity, item: u32, remove: bool) -> Result<bool, Doubt>;
    fn model(&self, car: Entity) -> Option<u64>;
}

#[cfg(target_env = "msvc")]
unsafe extern "C" {
    fn paint_check(base: usize) -> i32;
    fn paint_read(base: usize, who: &Entity, pairs: *mut u32, capacity: u32) -> i32;
    fn paint_change(base: usize, who: &Entity, commands: &game::ClothingCommands, item: u32, remove: i32) -> i32;
}

#[cfg_attr(not(target_env = "msvc"), allow(dead_code))]
struct Real {
    base: usize,
    commands: game::ClothingCommands,
}

impl Real {
    #[cfg(target_env = "msvc")]
    fn open() -> Option<Real> {
        let (base, 0x0B06_D000) = crate::boot::game()? else { return None };
        // SAFETY: boot checked the build and that it is mapped; this compares the bytes of what is used.
        if unsafe { paint_check(base as usize) } != 1 || !game::exists(SLOT_OF) {
            return None;
        }
        Some(Real { base: base as usize, commands: game::commands(FIT, REMOVE)? })
    }
    #[cfg(not(target_env = "msvc"))]
    fn open() -> Option<Real> {
        None
    }
}

impl Shop for Real {
    #[cfg(target_env = "msvc")]
    fn fitted(&self, car: Entity) -> Result<Option<Vec<(u32, u32)>>, Doubt> {
        let mut pairs = [[0u32; 2]; READ];
        // SAFETY: the C side keeps to this many pairs and keeps no pointer.
        let n = unsafe { paint_read(self.base, &car, pairs.as_mut_ptr().cast(), READ as u32) };
        match n {
            0 => Ok(None),
            1.. => Ok(Some(pairs[..n as usize].iter().map(|p| (p[0], p[1])).collect())),
            _ => Err("a car's parts could not be read"),
        }
    }
    #[cfg(target_env = "msvc")]
    fn change(&self, car: Entity, item: u32, remove: bool) -> Result<bool, Doubt> {
        *game::LAST.lock().unwrap_or_else(|e| e.into_inner()) = ("car part", true);
        // SAFETY: on the script thread, for a car this mod made that still exists.
        let r = unsafe { paint_change(self.base, &car, &self.commands, item, remove.into()) };
        game::LAST.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
        if r < 0 { Err("fitting a part to a car failed") } else { Ok(r > 0) }
    }
    #[cfg(not(target_env = "msvc"))]
    fn fitted(&self, _: Entity) -> Result<Option<Vec<(u32, u32)>>, Doubt> {
        Ok(None)
    }
    #[cfg(not(target_env = "msvc"))]
    fn change(&self, _: Entity, _: u32, _: bool) -> Result<bool, Doubt> {
        Err("not built for this")
    }
    fn slot(&self, item: u32) -> u32 {
        let slot = game::call(SLOT_OF, &[item.into()])[0] as u32;
        if slot == u32::MAX || slot == item { 0 } else { slot }
    }
    fn model(&self, car: Entity) -> Option<u64> {
        game::alive(car).then(|| game::model(car))
    }
}

struct Ours {
    car: Entity,
    seen: Option<(Look, f64)>,
    look: Option<Look>,
    read_at: f64,
    sent_at: f64,
}

struct Theirs {
    look: Look,
    used: f64,
}

struct Fit {
    sum: u32,
    due: f64,
    rounds: u8,
    orders: VecDeque<(u32, bool)>,
    matched: bool,
    gave_up: bool,
}

impl Fit {
    fn new(sum: u32, due: f64) -> Fit {
        Fit { sum, due, rounds: 0, orders: VecDeque::new(), matched: false, gave_up: false }
    }
}

#[derive(Default)]
pub struct Paint {
    shop: Option<Real>,
    ours: BTreeMap<u16, Ours>,
    held: Option<(HashMap<u16, u32>, f64)>,
    theirs: BTreeMap<u16, Theirs>,
    fits: HashMap<Entity, Fit>,
    born: HashMap<Entity, f64>,
    slots: HashMap<u32, u32>,
    read_at: f64,
    send_at: f64,
    say_at: f64,
}

fn orders(want: &[u32], have: &[(u32, u32)], slot: &mut impl FnMut(u32) -> u32) -> VecDeque<(u32, bool)> {
    let looks = |s: u32| s != 0 && !NOT_LOOKS.contains(&s);
    let wanted: Vec<(u32, u32)> = want.iter().map(|i| (slot(*i), *i)).collect();
    let (there, full): (HashSet<u32>, HashSet<u32>) = (have.iter().map(|h| h.1).collect(), wanted.iter().map(|w| w.0).collect());
    let mut list: Vec<(u32, u32)> = wanted.into_iter().filter(|w| looks(w.0) && !there.contains(&w.1)).collect();
    list.sort_by_key(|w| !PAINTS.contains(&w.0));
    let mut all: VecDeque<_> = list.into_iter().map(|w| (w.1, false)).collect();
    if !full.contains(&0) {
        all.extend(have.iter().filter(|h| looks(h.0) && !full.contains(&h.0)).map(|h| (h.1, true)));
    }
    all
}

impl Paint {
    pub fn hear(&mut self, now: f64, p: &[u8]) {
        match p {
            [TAG, LOOK, rest @ ..] => {
                let Some((key, look)) = Look::decode(rest) else { return };
                self.theirs.insert(key, Theirs { look, used: now });
                if self.theirs.len() > MOST_LOOKS
                    && let Some(old) = self.theirs.iter().min_by(|a, b| a.1.used.total_cmp(&b.1.used)).map(|t| *t.0)
                {
                    self.theirs.remove(&old);
                }
            }
            [TAG, HELD, rest @ ..] => {
                if let Some(h) = read_held(rest) {
                    self.held = Some((h, now));
                }
            }
            _ => {}
        }
    }

    pub fn run(&mut self, now: f64, cars: &[(u16, Entity)], copies: &[(u16, Entity)], log: &Log) -> Vec<Vec<u8>> {
        if FAILED.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            return Vec::new();
        }
        let shop = match self.shop.take() {
            Some(s) => Ok(s),
            None => Real::open().ok_or("this is not the game version it was made for"),
        };
        match shop.and_then(|s| self.step(now, &s, cars, copies, log).map(|p| (s, p))) {
            Ok((s, packets)) => {
                self.shop = Some(s);
                packets
            }
            Err(why) => {
                log(&format!("car colours: off until the game is started again: {why}"));
                *FAILED.lock().unwrap_or_else(|e| e.into_inner()) = Some(why);
                Vec::new()
            }
        }
    }

    fn step(&mut self, now: f64, shop: &impl Shop, cars: &[(u16, Entity)], copies: &[(u16, Entity)], log: &Log) -> Result<Vec<Vec<u8>>, Doubt> {
        self.read(now, shop, cars)?;
        self.fit(now, shop, copies, log)?;
        Ok(self.outgoing(now))
    }

    fn read(&mut self, now: f64, shop: &impl Shop, cars: &[(u16, Entity)]) -> Result<(), Doubt> {
        if now < self.read_at {
            return Ok(());
        }
        self.read_at = now + 25.0;
        let keys: HashSet<u16> = cars.iter().map(|c| c.0).collect();
        self.ours.retain(|k, _| *k == MINE || keys.contains(k));
        for (key, car) in cars {
            let o = self.ours.entry(*key).or_insert(Ours { car: *car, seen: None, look: None, read_at: 0.0, sent_at: f64::MIN });
            if o.car != *car {
                (o.car, o.seen, o.read_at) = (*car, None, 0.0);
            }
        }
        let mut due: Vec<(u16, f64)> = cars.iter().map(|c| (c.0, self.ours[&c.0].read_at)).filter(|c| now >= c.1).collect();
        due.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (key, _) in due.into_iter().take(READS) {
            let Some(o) = self.ours.get_mut(&key) else { continue };
            o.read_at = now + if o.look.is_some() { 1000.0 } else { 500.0 };
            let Some(model) = shop.model(o.car) else { continue };
            let Some(fitted) = shop.fitted(o.car)? else { continue };
            let mut items: Vec<u32> = fitted.iter().filter(|f| f.1 != 0 && !NOT_LOOKS.contains(&f.0)).map(|f| f.1).collect();
            items.sort_unstable();
            items.dedup();
            if items.is_empty() || items.len() > MOST_ITEMS || model == 0 {
                continue;
            }
            let look = Look { model, items };
            match &o.seen {
                Some((was, since)) if *was == look => {
                    if now - since >= 400.0 && o.look.as_ref() != Some(&look) {
                        (o.look, o.sent_at) = (Some(look), f64::MIN);
                    }
                }
                _ => o.seen = Some((look, now)),
            }
        }
        Ok(())
    }

    fn outgoing(&mut self, now: f64) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        if now >= self.say_at {
            self.say_at = now + 1000.0;
            out.push(held(&self.theirs));
        }
        let Some((has, _)) = self.held.as_ref().filter(|h| now - h.1 < 5000.0) else { return out };
        if now >= self.send_at {
            let next = self.ours.iter_mut().filter(|(_, o)| now - o.sent_at > 2000.0)
                .filter(|(k, o)| o.look.as_ref().is_some_and(|l| has.get(k) != Some(&l.sum())))
                .min_by(|a, b| a.1.sent_at.total_cmp(&b.1.sent_at));
            if let Some((key, o)) = next {
                (o.sent_at, self.send_at) = (now, now + 30.0);
                out.extend(o.look.as_ref().map(|l| l.encode(*key)));
            }
        }
        out
    }

    fn fit(&mut self, now: f64, shop: &impl Shop, copies: &[(u16, Entity)], log: &Log) -> Result<(), Doubt> {
        let here: HashSet<Entity> = copies.iter().map(|c| c.1).collect();
        self.born.retain(|e, _| here.contains(e));
        self.fits.retain(|e, _| here.contains(e));
        let (mut calls, mut reads) = (CALLS, READS);
        for (key, car) in copies {
            let born = *self.born.entry(*car).or_insert(now);
            let Some(t) = self.theirs.get_mut(key) else { continue };
            t.used = now;
            let sum = t.look.sum();
            let f = self.fits.entry(*car).or_insert_with(|| Fit::new(sum, born + REST_MS));
            if f.sum != sum {
                *f = Fit::new(sum, born + REST_MS);
            }
            if f.gave_up || now < f.due || calls == 0 || f.orders.is_empty() && reads == 0 || shop.model(*car) != Some(t.look.model) {
                continue;
            }
            if f.orders.is_empty() {
                reads -= 1;
                let Some(have) = shop.fitted(*car)? else {
                    f.due = now + 1000.0;
                    continue;
                };
                let slots = &mut self.slots;
                slots.extend(have.iter().map(|h| (h.1, h.0)));
                f.orders = orders(&t.look.items, &have, &mut |i| *slots.entry(i).or_insert_with(|| shop.slot(i)));
                if f.orders.is_empty() {
                    if !f.matched && *key == MINE {
                        log(&format!("car colours: the friend's car is like theirs, {} parts", t.look.items.len()));
                    }
                    (f.matched, f.due) = (true, now + 5000.0);
                    continue;
                }
                f.matched = false;
                if f.rounds >= ROUNDS {
                    f.gave_up = true;
                    let some: Vec<String> = f.orders.iter().take(6)
                        .map(|(i, off)| format!("{}{i:08X} in {:08X}", if *off { "-" } else { "+" }, slots.get(i).copied().unwrap_or(0))).collect();
                    log(&format!("car colours: car {key} model {:016X} still differs in {} of {} parts: {}", t.look.model, f.orders.len(),
                        t.look.items.len(), some.join(", ")));
                    f.orders.clear();
                    continue;
                }
                f.rounds += 1;
            }
            while calls > 0 && let Some((item, remove)) = f.orders.pop_front() {
                calls -= 1;
                if !shop.change(*car, item, remove)? {
                    f.orders.clear();
                }
            }
            if f.orders.is_empty() {
                f.due = now + ROUND_MS;
            }
        }
        Ok(())
    }

    pub fn line(&self) -> String {
        let on = match *FAILED.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(why) => return format!("car colours: off, {why}"),
            None if self.shop.is_some() => "on",
            None => "not running",
        };
        let count = |what: fn(&Fit) -> bool| self.fits.values().filter(|f| what(f)).count();
        format!("car colours: {on}  read {} of {}  friend holds {}  heard {}  copies alike {} of {}  given up {}",
            self.ours.values().filter(|o| o.look.is_some()).count(), self.ours.len(), self.held.as_ref().map_or(0, |h| h.0.len()),
            self.theirs.len(), count(|f| f.matched), self.fits.len(), count(|f| f.gave_up))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::sync::Arc;

    fn e(n: u64) -> Entity {
        Entity { lo: n, hi: 1 }
    }
    fn quiet() -> Log {
        Arc::new(|_| {})
    }

    const SLOTS: u32 = 150;

    #[derive(Default)]
    struct Garage {
        cars: RefCell<HashMap<Entity, BTreeMap<u32, u32>>>,
        refuses: Vec<u32>,
        calls: Cell<usize>,
        breaks: bool,
    }
    impl Garage {
        fn car(&self, n: u64, kind: u32) {
            self.cars.borrow_mut().insert(e(n), (1..=SLOTS).map(|s| (s, s * 1000 + kind)).collect());
        }
        fn set(&self, n: u64, slot: u32, item: u32) {
            self.cars.borrow_mut().get_mut(&e(n)).unwrap().insert(slot, item);
        }
        fn same(&self, a: u64, b: u64) -> bool {
            self.cars.borrow()[&e(a)] == self.cars.borrow()[&e(b)]
        }
    }
    impl Shop for Garage {
        fn fitted(&self, car: Entity) -> Result<Option<Vec<(u32, u32)>>, Doubt> {
            if self.breaks {
                return Err("broken");
            }
            Ok(self.cars.borrow().get(&car).map(|c| c.iter().map(|(s, i)| (*s, *i)).collect()))
        }
        fn slot(&self, item: u32) -> u32 {
            item / 1000
        }
        fn change(&self, car: Entity, item: u32, remove: bool) -> Result<bool, Doubt> {
            self.calls.set(self.calls.get() + 1);
            let mut cars = self.cars.borrow_mut();
            let c = cars.get_mut(&car).unwrap();
            if remove {
                assert_eq!(c.remove(&self.slot(item)), Some(item), "only what is fitted comes off");
            } else if !self.refuses.contains(&item) {
                c.insert(self.slot(item), item);
            }
            Ok(true)
        }
        fn model(&self, car: Entity) -> Option<u64> {
            self.cars.borrow().contains_key(&car).then_some(7)
        }
    }

    fn play(a: &mut Paint, b: &mut Paint, g: &Garage, ms: std::ops::Range<u32>, cars: &[(u16, Entity)], copies: &[(u16, Entity)], mut keep: impl FnMut() -> bool) {
        for t in ms.step_by(16) {
            let (now, before) = (f64::from(t), g.calls.get());
            for p in a.step(now, g, cars, &[], &quiet()).unwrap() {
                assert!(p.len() < 1000);
                if keep() {
                    b.hear(now, &p);
                }
            }
            for p in b.step(now, g, &[], copies, &quiet()).unwrap() {
                assert!(p.len() < 1000);
                if keep() {
                    a.hear(now, &p);
                }
            }
            assert!(g.calls.get() - before <= CALLS);
        }
    }

    #[test]
    fn a_street_of_cars_ends_up_the_same_though_packets_are_lost() {
        let g = Garage::default();
        let (mut cars, mut copies) = (Vec::new(), Vec::new());
        for n in 0..60u64 {
            g.car(n, n as u32 % 9);
            g.car(1000 + n, 20);
            g.set(1000 + n, 151, 151_001);
            cars.push((n as u16, e(n)));
            copies.push((n as u16, e(1000 + n)));
        }
        let mut x = 1u32;
        let (mut a, mut b) = (Paint::default(), Paint::default());
        play(&mut a, &mut b, &g, 0..30_000, &cars, &copies, || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 16) % 5 < 3
        });
        assert!((0..60).all(|n| g.same(n, 1000 + n)));
        let calls = g.calls.get();
        g.set(5, 3, 3008);
        play(&mut a, &mut b, &g, 30_000..45_000, &cars, &copies, || true);
        assert!(g.same(5, 1005));
        assert_eq!(g.calls.get(), calls + 1);
        g.set(1005, 3, 3001);
        play(&mut a, &mut b, &g, 45_000..55_000, &cars, &copies, || true);
        assert!(g.same(5, 1005));
    }

    #[test]
    fn refused_parts_leave_the_cars_own_and_it_stops_trying() {
        let g = Garage { refuses: vec![1001], ..Garage::default() };
        g.car(1, 1);
        g.car(2, 2);
        let (mut a, mut b) = (Paint::default(), Paint::default());
        play(&mut a, &mut b, &g, 0..20_000, &[(MINE, e(1))], &[(MINE, e(2))], || true);
        let calls = g.calls.get();
        assert_eq!(calls, SLOTS as usize + usize::from(ROUNDS) - 1);
        assert_eq!(g.cars.borrow()[&e(2)][&1], 1002, "its own body stays");
        play(&mut a, &mut b, &g, 20_000..30_000, &[(MINE, e(1))], &[(MINE, e(2))], || true);
        assert_eq!(g.calls.get(), calls);
        g.set(2, 1, 1001);
        assert!(g.same(1, 2), "all else is right");
    }

    #[test]
    fn colours_first_and_what_is_not_looks_is_left_alone() {
        let mut slot = |i: u32| match i {
            1 => 5,
            2 => PAINTS[0],
            3 => NOT_LOOKS[0],
            9 => 0,
            i => i,
        };
        let have = [(5, 50), (PAINTS[0], 51), (NOT_LOOKS[1], 52), (77, 53)];
        assert_eq!(orders(&[1, 2, 3], &have, &mut slot), [(2, false), (1, false), (53, true)]);
        assert_eq!(orders(&[1, 2, 9], &have, &mut slot), [(2, false), (1, false)], "nothing comes off on a guess");
    }

    #[test]
    fn a_friend_who_has_it_off_gets_no_lists_and_one_who_starts_again_gets_them_again() {
        let g = Garage::default();
        g.car(1, 1);
        let mut a = Paint::default();
        for t in 0..1000 {
            let sent = a.step(f64::from(t) * 16.0, &g, &[(MINE, e(1))], &[], &quiet()).unwrap();
            assert!(sent.iter().all(|p| p[1] == HELD));
        }
        for round in 1..3 {
            let mut b = Paint::default();
            g.car(2, 2);
            play(&mut a, &mut b, &g, round * 20_000..round * 20_000 + 10_000, &[(MINE, e(1))], &[(MINE, e(2))], || true);
            assert!(g.same(1, 2));
        }
    }

    #[test]
    fn another_kind_of_car_is_left_alone_and_a_doubt_ends_it() {
        let g = Garage::default();
        g.car(2, 2);
        let mut p = Paint::default();
        p.hear(0.0, &Look { model: 8, items: vec![1001] }.encode(MINE));
        for t in 0..1000 {
            p.step(f64::from(t) * 16.0, &g, &[], &[(MINE, e(2))], &quiet()).unwrap();
        }
        assert_eq!(g.calls.get(), 0);
        assert!(p.step(20_000.0, &Garage { breaks: true, ..g }, &[(1, e(2))], &[], &quiet()).is_err());
    }

    #[test]
    fn only_whole_and_bounded_messages_are_taken() {
        let look = |n: u32| Look { model: 7, items: (1..=n).collect() };
        let full = look(MOST_ITEMS as u32).encode(9);
        assert!(full.len() < 1000);
        assert_eq!(Look::decode(&full[2..]), Some((9, look(200))));
        for cut in 2..full.len() {
            assert!(Look::decode(&full[2..cut]).is_none_or(|l| l.1.items.len() < 200));
        }
        let with = |items: &[u32]| Look { model: 7, items: items.to_vec() };
        for bad in [look(0), look(201), Look { model: 0, ..look(1) }, with(&[2, 2]), with(&[0, 1]), with(&[3, 1])] {
            assert_eq!(Look::decode(&bad.encode(1)[2..]), None);
        }
        let mut p = Paint::default();
        for key in 0..2000 {
            p.hear(f64::from(key), &look(1).encode(key));
        }
        assert!(p.theirs.len() == MOST_LOOKS && p.theirs.contains_key(&1999) && !p.theirs.contains_key(&0));
        let said = held(&p.theirs);
        assert!(said.len() < 1000 && read_held(&said[2..]).unwrap().len() == MOST_LOOKS);
        assert!(read_held(&vec![0; 6 * (MOST_LOOKS + 1)]).is_none() && read_held(&[0; 5]).is_none());
        for junk in [&[][..], &[TAG], &[TAG, LOOK], &[TAG, 9, 1], &[TAG, HELD, 1]] {
            p.hear(0.0, junk);
        }
        assert!(crate::state::Message::decode(&full).is_none() && crate::moves::Moves::decode(&full).is_none());
    }

    #[cfg(target_env = "msvc")]
    #[test]
    fn another_game_file_is_refused_before_anything_is_called() {
        let other = vec![0u8; 0x4E6_8150 + 64];
        // SAFETY: the buffer is as long as the furthest place looked at.
        assert_eq!(unsafe { paint_check(other.as_ptr() as usize) }, 0);
    }
}
