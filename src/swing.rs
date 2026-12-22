//! The friend's punches and kicks, seen here: their character swings at whoever they swing at. Off until two players
//! have tried it (`share_swings`).
//!
//! The blow itself is told and done elsewhere (vitals.rs, people.rs). The swing here is the game's own melee for one of
//! its characters, and must not hurt anyone a second time: while it runs, blows by characters the game leads do no
//! damage. That is one number for all of them (0x6DD58B8, read where a blow's damage is worked out, 0x3BA551B), so it
//! is put back as soon as the swing is over, whatever ended it.
//!
//! After FasterMP (combat.rs and world.rs, `melee` and `ai_melee_damage`; GPL-3.0-or-later), where it runs in this
//! build of the game: the block of TASK_MELEE, the number, and that a swing begins when the game says so.
use crate::game::{self, Entity, call, exists};
use crate::motion::distance;
use crate::people;

pub const KIND: u8 = 2;
const PERFORMS: &str = "IS_PED_PERFORMING_MELEE_ACTION";
const TARGET: &str = "GET_MELEE_TARGET_FOR_PED";
const SWING: &str = "TASK_MELEE";
const NO_HARM: &str = "SET_AI_MELEE_WEAPON_DAMAGE_MODIFIER";
const HARM: &str = "RESET_AI_MELEE_WEAPON_DAMAGE_MODIFIER";

const FRESH_MS: f64 = 600.0;
const APART_MS: f64 = 1200.0;
const MOST_MS: f64 = 1000.0;
const BEGIN_MS: f64 = 300.0;
const STUCK_MS: f64 = 3000.0;
const REACH: f32 = 2.5;
const HIT_MS: f64 = 1200.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    You,
    Person(u16),
}

fn pack(count: u8, at: At) -> Vec<u8> {
    let (who, id) = match at {
        At::You => (1, 0),
        At::Person(id) => (2, id),
    };
    [&[people::TAG, KIND, count, who][..], &id.to_le_bytes()].concat()
}
fn unpack(b: &[u8]) -> Option<(u8, At)> {
    match *b {
        [people::TAG, KIND, count, 1, 0, 0] => Some((count, At::You)),
        [people::TAG, KIND, count, 2, a, b] => Some((count, At::Person(u16::from_le_bytes([a, b])))),
        _ => None,
    }
}

fn swings(e: Entity) -> bool {
    game::yes(call(PERFORMS, &[e.lo, e.hi, -1i64 as u64, 0]))
}
fn fights(e: Entity) -> bool {
    swings(e) || game::yes(call("IS_PED_IN_MELEE_COMBAT", &[e.lo, e.hi]))
}
fn works() -> bool {
    [PERFORMS, TARGET, SWING, NO_HARM, HARM, "IS_PED_IN_MELEE_COMBAT"].into_iter().all(|n| exists(n) && !game::is_broken(n))
}

fn swing(e: Entity, other: Entity) {
    #[repr(C, align(16))]
    struct Block([u64; 10]);
    let mut block = Block([0; 10]);
    block.0[..4].copy_from_slice(&[e.lo, e.hi, other.lo, other.hi]);
    game::ordered(e);
    call(SWING, &[&raw mut block.0 as u64]);
}

#[derive(Default)]
struct Mine {
    was: bool,
    health: u16,
    hit_at: Option<f64>,
    count: u8,
    again: Option<(f64, At)>,
}

impl Mine {
    fn look(&mut self, now: f64, me: Entity, who: impl Fn(Entity) -> Option<At>) -> Option<Vec<u8>> {
        let health = game::health(me);
        if health < std::mem::replace(&mut self.health, health) {
            self.hit_at = Some(now);
        }
        let is = swings(me);
        let begins = !std::mem::replace(&mut self.was, is) && is;
        if begins && self.hit_at.is_none_or(|t| now - t > HIT_MS) {
            let r = call(TARGET, &[me.lo, me.hi]);
            if let Some(at) = (Entity { lo: r[0], hi: r[1] }).some().and_then(who) {
                self.count = self.count.wrapping_add(1);
                self.again = Some((now + 100.0, at));
                return Some(pack(self.count, at));
            }
        }
        let (_, at) = self.again.take_if(|a| now >= a.0)?;
        Some(pack(self.count, at))
    }
}

struct Going {
    who: Entity,
    since: f64,
    ended: Option<(f64, f64)>,
}

#[derive(Default)]
pub struct Swings {
    mine: Mine,
    heard: Option<u8>,
    next: Option<(At, f64)>,
    going: Option<Going>,
    last: Option<f64>,
}

impl Swings {
    pub fn look(&mut self, now: f64, me: Entity, who: impl Fn(Entity) -> Option<At>) -> Option<Vec<u8>> {
        works().then(|| self.mine.look(now, me, who)).flatten()
    }

    pub fn hear(&mut self, p: &[u8], now: f64) {
        if let Some((count, at)) = unpack(p)
            && self.heard.replace(count) != Some(count)
        {
            self.next = Some((at, now));
        }
    }

    pub fn run(&mut self, now: f64, body: Option<Entity>, find: impl Fn(At) -> Option<Entity>) -> bool {
        if let Some(g) = &mut self.going {
            let there = game::alive(g.who);
            let over = body != Some(g.who) || now - g.since > MOST_MS || now - g.since > BEGIN_MS && !swings(g.who);
            if !there || over && !fights(g.who) {
                self.stop();
                return false;
            }
            if over && g.ended.is_none_or(|e| now - e.1 > 500.0) {
                g.ended = Some((g.ended.map_or(now, |e| e.0), now));
                quit(g.who);
            }
            return body == Some(g.who);
        }
        let Some((at, _)) = self.next.filter(|n| now - n.1 < FRESH_MS) else {
            self.next = None;
            return false;
        };
        let Some(e) = body.filter(|e| works() && self.last.is_none_or(|t| now - t >= APART_MS) && free(*e)) else { return false };
        let Some(other) = find(at).filter(|o| *o != e && game::alive(*o) && !game::dead(*o) && !game::in_vehicle(*o)) else { return false };
        if !(distance(game::position(e), game::position(other)) < REACH) {
            return false;
        }
        (self.next, self.last) = (None, Some(now));
        call(NO_HARM, &[0]);
        self.going = Some(Going { who: e, since: now, ended: None });
        swing(e, other);
        crate::arms::told("swing shown", &format!("{at:?}"));
        true
    }

    pub fn stuck(&self, now: f64) -> Option<Entity> {
        self.going.as_ref().filter(|g| g.ended.is_some_and(|e| now - e.0 > STUCK_MS)).map(|g| g.who)
    }

    pub fn stop(&mut self) {
        self.next = None;
        if let Some(g) = self.going.take() {
            quit(g.who);
            call(HARM, &[]);
        }
    }
}

fn free(e: Entity) -> bool {
    game::alive(e) && game::steady(e) && !game::down(e) && !game::falling(e) && !game::in_vehicle(e) && game::entering(e).is_none() && game::still(e)
}

fn quit(e: Entity) {
    if game::alive(e) && !game::dead(e) && !game::down(e) && !game::in_vehicle(e) && fights(e) {
        game::finish(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::pretend::{self, Thing};

    fn at(x: f32) -> Thing {
        Thing { pos: [x, 0.0, 0.0], hp: 100, most: 100, ..Thing::default() }
    }
    fn change(e: Entity, f: impl FnOnce(&mut Thing)) {
        pretend::with(|w| f(w.all.get_mut(&e).unwrap()));
    }
    fn fists() -> f32 {
        pretend::with(|w| w.fists)
    }
    fn seen(s: &mut Swings, count: u8, ms: f64, e: Entity, other: Entity) -> (u32, f64) {
        let was = pretend::often(SWING);
        let mut now = pretend::time().unwrap().1;
        s.hear(&pack(count, At::You), now);
        let (end, mut harmless) = (now + ms, 0.0);
        while now < end {
            pretend::step(16.0);
            now += 16.0;
            s.run(now, Some(e), |_| Some(other));
            assert!(pretend::with(|w| w.all[&e].melee) <= now || fists() == 0.0, "a swing that hurts");
            harmless += if fists() == 0.0 { 16.0 } else { 0.0 };
        }
        (pretend::often(SWING) - was, harmless)
    }

    #[test]
    fn a_swing_survives_the_trip_and_bad_ones_and_old_versions_do_nothing() {
        for a in [At::You, At::Person(0), At::Person(900), At::Person(u16::MAX)] {
            let p = pack(9, a);
            assert_eq!(unpack(&p), Some((9, a)));
            assert!((0..p.len()).all(|n| unpack(&p[..n]).is_none()) && unpack(&[&p[..], &[0]].concat()).is_none());
            assert!(people::Crowd::decode(&p).is_none() && people::Hits::decode(&p).is_none());
        }
        assert!([0, 3, 255].iter().all(|k| unpack(&[people::TAG, KIND, 1, *k, 0, 0]).is_none()));
    }

    #[test]
    fn a_punch_is_seen_at_once_hurts_nobody_and_ends_by_itself() {
        let _game = pretend::start();
        let (e, me) = (pretend::add(at(0.0)), pretend::add(at(1.0)));
        let mut s = Swings::default();
        let (n, harmless) = seen(&mut s, 1, 48.0, e, me);
        assert_eq!((n, harmless > 0.0), (1, true));
        let (n, harmless) = seen(&mut s, 1, 3000.0, e, me);
        assert!(n == 0 && harmless < 1000.0 && fists() == 1.0 && s.going.is_none(), "{harmless}");
        assert_eq!(pretend::often(HARM), 1);
    }

    #[test]
    fn swings_are_paced_and_a_late_one_is_left_out() {
        let _game = pretend::start();
        let (e, me) = (pretend::add(at(0.0)), pretend::add(at(1.0)));
        let mut s = Swings::default();
        let n: u32 = (1..=60).map(|i| seen(&mut s, i, 100.0, e, me).0).sum();
        assert!((4..=6).contains(&n), "{n} in nearly seven seconds");
        change(e, |t| t.limp = f64::MAX);
        seen(&mut s, 70, 1500.0, e, me);
        change(e, |t| t.limp = 0.0);
        assert_eq!(seen(&mut s, 70, 1500.0, e, me).0, 0);
    }

    #[test]
    fn nobody_swings_who_lies_is_dead_sits_in_a_car_or_is_too_far_off() {
        type Change = fn(&mut Thing);
        let cases: [(&str, bool, Change); 5] = [
            ("lying", true, |t| t.limp = f64::MAX), ("dead", true, |t| t.dead = true), ("fighting already", true, |t| t.melee = f64::MAX),
            ("too far off", false, |t| t.pos = [9.0, 0.0, 0.0]), ("at a dead one", false, |t| t.dead = true),
        ];
        for (what, theirs, how) in cases {
            let _game = pretend::start();
            let (e, me) = (pretend::add(at(0.0)), pretend::add(at(1.0)));
            change(if theirs { e } else { me }, how);
            let mut s = Swings::default();
            assert_eq!((pretend::often(SWING), fists()), (0, 1.0));
            s.hear(&pack(1, At::You), pretend::time().unwrap().1);
            assert!(!s.run(pretend::time().unwrap().1, Some(e), |_| Some(me)), "{what}");
            assert_eq!((pretend::often(SWING), fists()), (0, 1.0), "{what}");
        }
        let _game = pretend::start();
        let (e, me) = (pretend::add(at(0.0)), pretend::add(at(1.0)));
        let car = pretend::add(Thing { car: true, ..Thing::default() });
        change(car, |t| t.seats[0] = e);
        assert_eq!(seen(&mut Swings::default(), 1, 500.0, e, me).0, 0);
    }

    #[test]
    fn whatever_ends_a_swing_blows_do_harm_again() {
        type End = fn(&mut Swings, Entity);
        let ends: [(&str, End); 4] = [
            ("the friend left", |s, _| s.stop()), ("deleted", |_, e| pretend::remove(e)),
            ("died", |_, e| change(e, |t| (t.dead, t.melee) = (true, 0.0))), ("knocked over", |_, e| change(e, |t| (t.limp, t.melee) = (f64::MAX, 0.0))),
        ];
        for (what, end) in ends {
            let _game = pretend::start();
            let (e, me) = (pretend::add(at(0.0)), pretend::add(at(1.0)));
            let mut s = Swings::default();
            seen(&mut s, 1, 100.0, e, me);
            assert_eq!(fists(), 0.0, "{what}");
            end(&mut s, e);
            for _ in 0..30 {
                pretend::step(16.0);
                s.run(pretend::time().unwrap().1, None, |_| None);
            }
            assert_eq!((fists(), s.going.is_none()), (1.0, true), "{what}");
        }
    }

    #[test]
    fn one_who_fights_on_does_no_harm_and_is_made_again() {
        let _game = pretend::start();
        let (e, me) = (pretend::add(at(0.0)), pretend::add(at(1.0)));
        let mut s = Swings::default();
        seen(&mut s, 1, 100.0, e, me);
        for _ in 0..300 {
            change(e, |t| t.melee = f64::MAX);
            pretend::step(16.0);
            s.run(pretend::time().unwrap().1, Some(e), |_| Some(me));
            assert_eq!(fists(), 0.0);
        }
        assert!(s.stuck(pretend::time().unwrap().1) == Some(e) && pretend::often("CLEAR_PED_TASKS") <= 9);
    }

    #[test]
    fn a_swing_is_told_as_it_begins_and_once_more_but_not_being_hit() {
        let _game = pretend::start();
        let (me, other) = (pretend::add(at(0.0)), pretend::add(at(1.0)));
        let mut m = Swings::default();
        let mut look = |ms: f64| {
            pretend::step(ms);
            m.look(pretend::time().unwrap().1, me, |e| (e == other).then_some(At::Person(5)))
        };
        assert_eq!(look(16.0), None);
        change(me, |t| (t.melee, t.target) = (f64::MAX, other));
        assert_eq!(look(16.0), Some(pack(1, At::Person(5))));
        assert_eq!([look(50.0), look(60.0), look(16.0), look(500.0)], [None, Some(pack(1, At::Person(5))), None, None]);
        for n in 2..5 {
            change(me, |t| t.melee = 0.0);
            assert_eq!(look(400.0), None);
            change(me, |t| t.melee = f64::MAX);
            assert_eq!([look(16.0), look(110.0)], [Some(pack(n, At::Person(5))), Some(pack(n, At::Person(5)))]);
        }
        change(me, |t| t.melee = 0.0);
        look(2000.0);
        change(me, |t| (t.melee, t.hp) = (f64::MAX, 80));
        assert_eq!([look(16.0), look(200.0)], [None, None]);
        change(me, |t| t.melee = 0.0);
        look(2000.0);
        change(me, |t| (t.melee, t.target) = (f64::MAX, Entity::default()));
        assert_eq!(look(16.0), None);
    }
}
