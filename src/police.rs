use crate::people::Crowd;
use crate::state::{Message, Traffic};

pub const TAG: u8 = 14;
const ON_FOOT: u8 = 0;
const CARS: u8 = 1;

pub enum Police {
    OnFoot(Crowd),
    Cars(Traffic),
}

impl Police {
    pub fn encode(&self) -> Vec<u8> {
        let (kind, inner) = match self {
            Police::OnFoot(c) => (ON_FOOT, c.encode()),
            Police::Cars(t) => (CARS, Message::Traffic(t.clone()).encode()),
        };
        [TAG, kind].into_iter().chain(inner).collect()
    }

    pub fn decode(b: &[u8]) -> Option<Police> {
        match b.get(..2)? {
            [TAG, ON_FOOT] => Crowd::decode(&b[2..]).map(Police::OnFoot),
            [TAG, CARS] => match Message::decode(&b[2..])? {
                Message::Traffic(t) => Some(Police::Cars(t)),
                Message::Player(_) => None,
            },
            _ => None,
        }
    }
}

const ACCOMPLICE_MS: f64 = 1500.0;
const TOGETHER_MS: f64 = 10_000.0;
pub const TOGETHER_M: f32 = 40.0;

#[derive(Default)]
pub struct Wanted {
    since: Option<f64>,
    pub made: u32,
    last: [u8; 2],
    rose: [Option<f64>; 2],
}

impl Wanted {
    pub fn accomplice(&mut self, now: f64, mine: u8, theirs: u8, same_car: bool) -> Option<u8> {
        if !same_car || theirs <= mine {
            self.since = None;
            return None;
        }
        let since = *self.since.get_or_insert(now);
        if now - since < ACCOMPLICE_MS {
            return None;
        }
        self.since = None;
        self.made += 1;
        Some(theirs)
    }

    pub fn together(&mut self, now: f64, mine: u8, theirs: u8, near: bool) -> Option<u8> {
        for (i, n) in [mine, theirs].into_iter().enumerate() {
            if n > self.last[i] && near {
                self.rose[i] = Some(now);
            }
            if n == 0 {
                self.rose[i] = None;
            }
            self.last[i] = n;
        }
        let [Some(a), Some(b)] = self.rose else { return None };
        if (a - b).abs() > TOGETHER_MS {
            return None;
        }
        self.rose = [None; 2];
        (theirs > mine).then(|| {
            self.made += 1;
            theirs
        })
    }
}

const GRACE_MS: f64 = 1500.0;
const AGAIN_MS: f64 = 1000.0;
const ECHO_MS: f64 = 3000.0;
const MOST: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stars {
    Raise(u8),
    Lower(u8),
}

/// One count of stars for both. The host's counts: the friend's follow it up and down. The friend's own
/// go up at the host too. The two games have separate police, so each still loses them by itself: when
/// the host does, both are rid of them. The idea, the grace and the order of things are menyoo's (coop.rs).
#[derive(Default)]
pub struct Shared {
    last: [u8; 2],
    rose: Option<f64>,
    order: Option<(f64, Stars)>,
    had: Vec<(f64, u8)>,
    owed: Option<(f64, u8)>,
}

impl Shared {
    pub fn step(&mut self, now: f64, hosting: bool, mine: u8, theirs: u8) -> Option<Stars> {
        let (mine, theirs) = (mine.min(MOST), theirs.min(MOST));
        let was = std::mem::replace(&mut self.last, [mine, theirs]);
        let want = if hosting { self.host(now, mine, theirs, was[1]) } else { self.friend(now, mine, theirs, was[0]) }?;
        if self.order.is_some_and(|(at, o)| o == want && now - at < AGAIN_MS) {
            return None;
        }
        self.order = Some((now, want));
        Some(want)
    }

    fn host(&mut self, now: f64, mine: u8, theirs: u8, was: u8) -> Option<Stars> {
        self.had.retain(|h| now - h.0 < ECHO_MS);
        if theirs > was && theirs > mine && self.had.iter().all(|h| h.1 < theirs) {
            self.owed = Some((now, theirs));
        }
        self.had.push((now, mine));
        self.owed = self.owed.filter(|o| mine < o.1 && now - o.0 < ECHO_MS);
        self.owed.map(|o| Stars::Raise(o.1))
    }

    fn friend(&mut self, now: f64, mine: u8, theirs: u8, was: u8) -> Option<Stars> {
        let ordered = self.order.filter(|o| now - o.0 < 2.0 * AGAIN_MS).map_or(0, |o| match o.1 {
            Stars::Raise(n) | Stars::Lower(n) => n,
        });
        if mine > was && mine > ordered {
            self.rose = Some(now);
        }
        match mine.cmp(&theirs) {
            std::cmp::Ordering::Less => Some(Stars::Raise(theirs)),
            std::cmp::Ordering::Greater if self.rose.is_none_or(|at| now - at >= GRACE_MS) => Some(Stars::Lower(theirs)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Two {
        now: f64,
        delay: f64,
        stars: [u8; 2],
        sides: [Shared; 2],
        orders: [Vec<(f64, Stars)>; 2],
        line: [std::collections::VecDeque<(f64, u8)>; 2],
        heard: [u8; 2],
        given: u32,
    }

    impl Two {
        fn new(delay: f64) -> Two {
            Two { now: 0.0, delay, stars: [0; 2], sides: Default::default(), orders: Default::default(), line: Default::default(), heard: [0; 2], given: 0 }
        }

        fn run(&mut self, ms: f64) {
            let end = self.now + ms;
            while self.now < end {
                self.now += 50.0;
                for me in 0..2 {
                    let now = self.now;
                    for (_, o) in self.orders[me].extract_if(.., |o| o.0 <= now) {
                        self.stars[me] = match o {
                            Stars::Raise(n) => self.stars[me].max(n),
                            Stars::Lower(n) => n,
                        };
                    }
                    self.line[me].push_back((now + self.delay, self.stars[me]));
                    while let Some((_, n)) = self.line[1 - me].pop_front_if(|l| l.0 <= now) {
                        self.heard[me] = n;
                    }
                    if (now / 50.0) as u32 % 5 == me as u32
                        && let Some(o) = self.sides[me].step(now, me == 0, self.stars[me], self.heard[me])
                    {
                        self.orders[me].push((now + 300.0, o));
                        self.given += 1;
                    }
                }
            }
        }
    }

    #[test]
    fn shared_stars_end_the_same_in_both_games_and_nothing_goes_round_for_ever() {
        for delay in [0.0, 60.0, 150.0, 300.0] {
            let mut t = Two::new(delay);
            t.stars[0] = 2;
            t.run(2000.0);
            assert_eq!(t.stars, [2, 2], "{delay}");
            t.stars[1] = 4;
            t.run(2000.0);
            assert_eq!(t.stars, [4, 4], "{delay}: the friend's rise is the host's too");
            t.stars[0] = 0;
            t.run(3000.0);
            assert_eq!(t.stars, [0, 0], "{delay}");
            t.stars = [3, 3];
            t.run(4000.0);
            t.stars[1] = 0;
            t.run(3000.0);
            assert_eq!(t.stars, [3, 3], "{delay}");
            t.stars[0] = 1;
            t.run(3000.0);
            assert_eq!(t.stars, [1, 1], "{delay}");
            t.stars = [2, 3];
            t.run(4000.0);
            assert_eq!(t.stars, [3, 3], "{delay}");
            let given = t.given;
            t.run(60_000.0);
            assert_eq!((t.stars, t.given), ([3, 3], given), "{delay}: quiet once equal");
        }
    }

    #[test]
    fn whatever_happens_to_their_stars_both_end_equal() {
        let mut x = 7u32;
        let mut roll = |n: u32| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 16) % n
        };
        for round in 0..300 {
            let mut t = Two::new(f64::from(roll(300)));
            for _ in 0..12 {
                t.stars[roll(2) as usize] = roll(7) as u8;
                t.run(f64::from(roll(2500)) + 50.0);
            }
            t.run(8000.0);
            let (stars, given) = (t.stars.map(|s| s.min(5)), t.given);
            assert_eq!(stars[0], stars[1], "round {round}");
            t.run(20_000.0);
            assert_eq!(given, t.given, "round {round}: still at it");
        }
    }

    #[test]
    fn sharing_a_car_with_a_wanted_friend_makes_an_accomplice() {
        let mut w = Wanted::default();
        assert_eq!(w.accomplice(0.0, 0, 3, false), None);
        assert_eq!(w.accomplice(100.0, 0, 3, true), None);
        assert_eq!(w.accomplice(1000.0, 0, 3, true), None);
        assert_eq!(w.accomplice(1700.0, 0, 3, true), Some(3));
        assert_eq!(w.accomplice(2000.0, 3, 3, true), None);
        assert_eq!(w.accomplice(3000.0, 0, 2, true), None);
        assert_eq!(w.accomplice(3500.0, 0, 2, false), None);
        assert_eq!(w.accomplice(5200.0, 0, 2, true), None);
        assert_eq!(w.made, 1);
        assert_eq!(w.accomplice(9000.0, 4, 1, true), None);
    }

    #[test]
    fn wanted_together_side_by_side_is_one_crime() {
        let mut w = Wanted::default();
        assert_eq!(w.together(0.0, 0, 0, true), None);
        assert_eq!(w.together(1000.0, 0, 2, true), None);
        assert_eq!(w.together(4000.0, 1, 2, true), Some(2));
        assert_eq!(w.together(4500.0, 2, 2, true), None);
        let mut w = Wanted::default();
        assert_eq!(w.together(0.0, 0, 3, false), None);
        assert_eq!(w.together(2000.0, 1, 3, false), None);
        let mut w = Wanted::default();
        assert_eq!(w.together(0.0, 0, 3, true), None);
        assert_eq!(w.together(20_000.0, 1, 3, true), None);
        let mut w = Wanted::default();
        assert_eq!(w.together(0.0, 0, 1, true), None);
        assert_eq!(w.together(500.0, 4, 1, true), None);
    }

    #[test]
    fn police_messages_go_both_ways_and_refuse_others() {
        use crate::people::{Act, Someone};
        use crate::state::Car;
        let c = Crowd { time: 7, people: vec![Someone { id: 3, model: 0x5E3E_A502_45DD_7619, pos: [1.0, 2.0, 3.0], vel: [0.0; 2], heading: 0.0, act: Act::Up }] };
        let Some(Police::OnFoot(got)) = Police::decode(&Police::OnFoot(c.clone()).encode()) else { panic!() };
        assert_eq!((got.time, got.people[0].id, got.people[0].model), (7, 3, c.people[0].model));
        let t = Traffic { time: 9, cars: vec![Car { id: 4, model: 77, driver: 5, pos: [10.0, 20.0, 3.0], ..Car::default() }] };
        let Some(Police::Cars(got)) = Police::decode(&Police::Cars(t.clone()).encode()) else { panic!() };
        assert_eq!((got.time, got.cars[0].id, got.cars[0].driver), (9, 4, 5));
        assert!(Police::decode(&c.encode()).is_none() && Police::decode(&[TAG]).is_none() && Police::decode(&[TAG, 9, 1]).is_none());
    }
}
