//! When the stand-in begins a scene of the game's (a seat, a wall to lean on, a smoke, the phone, a dance),
//! and how it gets out of it again. No game calls in here, so all of it can be tested; `Player::scene` makes them.
//!
//! What froze: on 2026-12-20, while such things were still shown, the stand-in was also put where the friend
//! was with SET_ENTITY_COORDS_NO_OFFSET, up to every frame, had its pose forced, and had its orders ended
//! without looking whether the game was at its animation. The game holds whoever is in a scene to its spot, so
//! the two pulled at one body: six runs of six hung or crashed within 16 seconds of such a move. So here:
//! - from a little before a scene until it is seen to be over, body.rs and plugin.rs do nothing at all to it;
//! - there are two orders only, begin and end, each given only while the game isn't at its body;
//! - what doesn't end in time is not fought: a new stand-in is made, and that scene isn't tried again.
//!
//! The idea of a copy that yields to its scene, with limits on starting one, is FasterMP's (sit_copy.rs,
//! GPL-3.0-or-later).
use crate::motion::distance;

const CLOSE: f32 = 1.5;
const BEGIN_WITHIN: f32 = 90.0;
const END_BEYOND: f32 = 100.0;
const REACH: f32 = 120.0;
const REST_MS: f64 = 300.0;
const SETTLED_MS: f64 = 300.0;
const SETTLE_MOST_MS: f64 = 2000.0;
const READY_MOST_MS: f64 = 4000.0;
const BEGIN_MS: f64 = 3000.0;
const WALK_UP_MS: f64 = 2000.0;
const AGAIN_MS: f64 = 4000.0;
const TRIES: u8 = 3;
const A_MINUTE: usize = 6;
const GAP_MS: f64 = 700.0;
const GONE_MS: f64 = 500.0;
const FREE_MS: f64 = 400.0;
const ENDS: u8 = 2;
const END_AGAIN_MS: f64 = 4000.0;
const END_MOST_MS: f64 = 12_000.0;
const LYING_MOST_MS: f64 = 30_000.0;
const FORGET_MS: f64 = 20_000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Want {
    pub kind: u32,
    pub at: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Seen {
    pub still: bool,
    pub active: bool,
    pub free: bool,
    pub down: bool,
    pub dead: bool,
    pub fit: bool,
    pub off: f32,
    pub range: f32,
    pub hurry: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    None,
    Begin { kind: u32, spot: bool },
    End,
    Replace,
}

#[derive(Default)]
pub struct Bad(Vec<(u32, u8)>);

const MOST_BAD: usize = 24;

impl Bad {
    pub const fn new() -> Self {
        Bad(Vec::new())
    }

    fn is(&self, kind: u32) -> bool {
        self.0.iter().filter(|b| b.1 >= TRIES).count() >= MOST_BAD || self.0.iter().any(|b| b.0 == kind && b.1 >= TRIES)
    }

    fn add(&mut self, kind: u32, n: u8) {
        match self.0.iter_mut().find(|b| b.0 == kind) {
            Some(b) => b.1 = b.1.saturating_add(n),
            None => self.0.push((kind, n)),
        }
    }

    fn good(&mut self, kind: u32) {
        self.0.retain(|b| b.0 != kind || b.1 >= TRIES);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Idle,
    Ready,
    Beginning,
    Playing,
    Ending,
    Stuck,
}

struct Tried {
    what: Want,
    times: u8,
    last: f64,
}

#[derive(Default)]
pub struct Scene {
    stage: Stage,
    since: f64,
    /// A clock of its own, which stands still while the mod does: a loading screen is no scene that won't end.
    /// Between scenes all time counts: nobody calls in here then, and it is what the limits per minute go by.
    clock: f64,
    last: f64,
    what: Option<Want>,
    moved: f64,
    wanted: f64,
    active: f64,
    calm: u8,
    free: Option<f64>,
    lay: Option<f64>,
    begun: bool,
    spot: bool,
    ends: u8,
    end_at: f64,
    next: f64,
    tried: Vec<Tried>,
    begins: Vec<f64>,
    pub said: Option<String>,
}

fn same(a: &Want, b: &Want) -> bool {
    a.kind == b.kind && distance(a.at, b.at) <= CLOSE
}

impl Scene {
    pub fn idle(&self) -> bool {
        self.stage == Stage::Idle
    }

    pub fn ready(&self) -> bool {
        self.stage == Stage::Ready
    }

    pub fn stuck(&self) -> bool {
        self.stage == Stage::Stuck
    }

    fn go(&mut self, stage: Stage) {
        (self.stage, self.since, self.calm, self.free, self.lay) = (stage, self.clock, 0, None, None);
    }

    fn release(&mut self, wait: f64) {
        self.next = self.next.max(self.clock + wait);
        self.go(Stage::Idle);
    }

    fn end(&mut self, why: &str) {
        self.said = Some(format!("scene ends: {why}"));
        (self.ends, self.end_at) = (0, self.clock);
        self.go(Stage::Ending);
    }

    fn replace(&mut self, why: &str) -> (Order, bool) {
        self.said = Some(format!("scene given up: {why}, making the character again"));
        self.go(Stage::Stuck);
        (Order::Replace, true)
    }

    pub fn step(&mut self, now: f64, want: Option<Want>, s: &Seen, bad: &mut Bad) -> (Order, bool) {
        let by = (now - self.last).max(0.0);
        self.clock += if self.idle() { by } else { by.min(250.0) };
        self.last = now;
        let t = self.clock;
        self.tried.retain(|x| t - x.last < FORGET_MS);
        for x in self.tried.iter_mut().filter(|x| want.is_some_and(|w| same(&w, &x.what))) {
            x.last = t;
        }
        if s.dead && !matches!(self.stage, Stage::Idle | Stage::Stuck) {
            self.said = Some("scene over: the character died".into());
            self.release(AGAIN_MS);
            return (Order::None, true);
        }
        self.calm = if s.still { self.calm.saturating_add(1) } else { 0 };
        let goes_on = want.zip(self.what).is_some_and(|(w, was)| same(&w, &was));
        if goes_on {
            self.wanted = t;
        }
        let left = !goes_on && (s.hurry || t - self.wanted > GAP_MS);
        let held = |t: f64, since: f64, ms: f64| t - since >= ms;
        match self.stage {
            Stage::Idle => {
                self.begins.retain(|b| t - b < 60_000.0);
                let Some(w) = want else { return (Order::None, false) };
                let tries = self.tried.iter().find(|x| same(&w, &x.what)).map_or(0, |x| x.times);
                if !s.fit || s.off > CLOSE || s.range > BEGIN_WITHIN || t < self.next || tries >= TRIES || self.begins.len() >= A_MINUTE || bad.is(w.kind) {
                    return (Order::None, false);
                }
                (self.what, self.moved, self.wanted) = (Some(w), t, t);
                self.go(Stage::Ready);
                (Order::None, true)
            }
            Stage::Ready => {
                let Some(w) = want.filter(|_| goes_on && s.fit && s.off <= CLOSE && s.range <= END_BEYOND) else {
                    self.release(1000.0);
                    return (Order::None, false);
                };
                if self.what.is_some_and(|was| distance(was.at, w.at) > 0.1) {
                    (self.what, self.moved) = (Some(w), t);
                }
                let settled = held(t, self.moved, SETTLED_MS) || held(t, self.since, SETTLE_MOST_MS);
                if settled && held(t, self.since, REST_MS) && self.calm >= 3 {
                    return (self.begin(w), true);
                }
                if held(t, self.since, READY_MOST_MS) {
                    self.release(AGAIN_MS);
                    return (Order::None, false);
                }
                (Order::None, true)
            }
            Stage::Beginning => {
                if left {
                    self.end("they stopped before it began");
                } else if s.down {
                    self.end("knocked over");
                } else if s.active {
                    if let Some(w) = self.what {
                        bad.good(w.kind);
                    }
                    self.active = t;
                    self.said = Some(format!("scene began after {:.1} s", (t - self.since) / 1000.0));
                    self.go(Stage::Playing);
                } else if held(t, self.since, BEGIN_MS + if self.spot { WALK_UP_MS } else { 0.0 }) {
                    if let Some(w) = self.what {
                        bad.add(w.kind, 1);
                    }
                    self.end("it never began");
                }
                (Order::None, true)
            }
            Stage::Playing => {
                if s.active {
                    self.active = t;
                }
                if left {
                    if let Some(w) = self.what {
                        self.tried.retain(|x| !same(&w, &x.what));
                    }
                    self.end(if s.hurry { "they are off" } else { "they stopped" });
                } else if s.down {
                    self.end("knocked over");
                } else if s.range > END_BEYOND {
                    self.end("too far from the player");
                } else if held(t, self.active, GONE_MS) {
                    self.begun = false;
                    self.end("the game ended it");
                }
                (Order::None, true)
            }
            Stage::Ending => self.ending(t, s, bad),
            Stage::Stuck => (Order::None, true),
        }
    }

    fn begin(&mut self, w: Want) -> Order {
        let t = self.clock;
        let at = self.tried.iter().position(|x| same(&w, &x.what)).unwrap_or_else(|| {
            self.tried.push(Tried { what: w, times: 0, last: t });
            self.tried.len() - 1
        });
        self.tried[at].times += 1;
        let n = self.tried[at].times;
        self.spot = n == 2;
        (self.begun, self.next, self.what) = (true, t + AGAIN_MS, Some(w));
        self.begins.push(t);
        self.said = Some(format!("scene start: {:08X}, try {n}{}", w.kind, if self.spot { " at its spot" } else { "" }));
        self.go(Stage::Beginning);
        Order::Begin { kind: w.kind, spot: self.spot }
    }

    fn ending(&mut self, t: f64, s: &Seen, bad: &mut Bad) -> (Order, bool) {
        let kind = self.what.map_or(0, |w| w.kind);
        if (self.begun || s.active) && self.calm >= 2 && !s.down && s.range < REACH && self.ends < ENDS && t >= self.end_at {
            (self.begun, self.free) = (false, None);
            (self.ends, self.end_at) = (self.ends + 1, t + END_AGAIN_MS);
            return (Order::End, true);
        }
        if s.active || !s.free || self.begun {
            self.free = None;
        } else if t - *self.free.get_or_insert(t) >= FREE_MS && self.calm >= 4 {
            self.said = Some(format!("scene over, free after {:.1} s", (t - self.since) / 1000.0));
            self.release(1000.0);
            return (Order::None, false);
        }
        // Getting up has its full time from when it stops lying, and lying has its own limit.
        if s.down {
            (self.lay, self.since) = (self.lay.or(Some(t)), t);
        }
        let lay = self.lay.map_or(0.0, |l| t - l);
        let took = t - self.since;
        if s.range >= REACH && took.max(lay) > 1000.0 {
            return self.replace("too far off to be told anything");
        }
        if took > END_MOST_MS || s.down && lay > LYING_MOST_MS {
            bad.add(kind, TRIES);
            return self.replace(&format!("{kind:08X} didn't end"));
        }
        (Order::None, true)
    }
}

/// Which scene the player here is in, when the game's own word for its spot isn't one of the known scenes:
/// asked one after the other, a few at a time (FasterMP, sit_watch.rs).
#[derive(Default)]
pub struct Probe {
    of: Option<u32>,
    found: u32,
    asked: usize,
    next: f64,
}

impl Probe {
    pub fn step(&mut self, now: f64, active: bool, spot: u32, uses: impl Fn(u32) -> bool) -> u32 {
        if !active {
            *self = Probe::default();
            return 0;
        }
        if known(spot) {
            return spot;
        }
        if self.of != Some(spot) {
            *self = Probe { of: Some(spot), ..Probe::default() };
        }
        if self.found == 0 && self.asked < LIST.len() && now >= self.next {
            self.next = now + 100.0;
            let some = &LIST[self.asked..(self.asked + 32).min(LIST.len())];
            self.asked += some.len();
            self.found = some.iter().copied().find(|k| uses(*k)).unwrap_or(0);
        }
        if self.found != 0 { self.found } else { spot }
    }
}

use super::known::LIST;

pub fn known(kind: u32) -> bool {
    LIST.binary_search(&kind).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIT: Want = Want { kind: 0xA1D7_7BBF, at: [10.0, 20.0, 5.0] };
    const SMOKE: Want = Want { kind: 0x9C6D_D335, at: [10.0, 20.0, 5.0] };

    struct Game {
        scene: Scene,
        bad: Bad,
        now: f64,
        active: bool,
        change: Option<(f64, bool)>,
        begins: bool,
        ends: bool,
        still: bool,
        down: bool,
        dead: bool,
        hurry: bool,
        off: f32,
        range: f32,
        orders: Vec<(f64, Order)>,
        held: bool,
        frame_ms: f64,
        busy: u32,
        dice: u32,
    }

    impl Game {
        fn new() -> Game {
            Game {
                scene: Scene::default(), bad: Bad::default(), now: 0.0, active: false, change: None, begins: true, ends: true, still: true, down: false,
                dead: false, hurry: false, off: 0.2, range: 10.0, orders: vec![], held: false, frame_ms: 16.0, busy: 0, dice: 1,
            }
        }

        fn frame(&mut self, want: Option<Want>) {
            self.now += self.frame_ms;
            if self.busy > 0 {
                self.dice = self.dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                self.still = (self.dice >> 16) % 100 >= self.busy;
            }
            if let Some((_, on)) = self.change.filter(|c| self.now >= c.0) {
                (self.active, self.change) = (on, None);
            }
            let free = !self.active && !self.down && !self.dead;
            let seen = Seen { still: self.still, active: self.active, free, down: self.down, dead: self.dead, fit: free, off: self.off, range: self.range, hurry: self.hurry };
            let was = self.held;
            let (order, held) = self.scene.step(self.now, want, &seen, &mut self.bad);
            self.held = held;
            if order == Order::None {
                assert!(!was || held || self.dead || free && (seen.still || self.scene.ready() || self.orders.is_empty() || !self.scene.begun), "given back in the middle of something");
                assert!(held || !self.active || self.dead, "in a scene and anyone may touch it");
                return;
            }
            assert!(held, "an order to one that others move too");
            if order != Order::Replace {
                assert!(self.still && !self.down && !self.dead && self.range < REACH, "{order:?} at a bad moment");
            }
            self.orders.push((self.now, order));
            match order {
                Order::Begin { .. } if self.begins => self.change = Some((self.now + 400.0, true)),
                Order::End if self.ends => self.change = Some((self.now + if self.active { 900.0 } else { 0.0 }, false)),
                _ => {}
            }
        }

        fn run(&mut self, ms: f64, want: Option<Want>) {
            let until = self.now + ms;
            while self.now < until {
                self.frame(want);
            }
        }

        fn begun(&self) -> usize {
            self.orders.iter().filter(|o| matches!(o.1, Order::Begin { .. })).count()
        }
        fn ended(&self) -> usize {
            self.orders.iter().filter(|o| o.1 == Order::End).count()
        }
        fn replaced(&self) -> usize {
            self.orders.iter().filter(|o| o.1 == Order::Replace).count()
        }
    }

    fn sitting() -> Game {
        let mut g = Game::new();
        g.run(3000.0, Some(SIT));
        assert!(g.active && g.held && g.begun() == 1);
        g
    }

    #[test]
    fn a_seat_is_taken_once_kept_and_left_again() {
        let mut g = Game::new();
        g.run(250.0, Some(SIT));
        assert!(g.held && g.orders.is_empty());
        g.run(600_000.0, Some(SIT));
        assert_eq!(g.orders.iter().map(|o| o.1).collect::<Vec<_>>(), [Order::Begin { kind: SIT.kind, spot: false }]);
        g.run(4000.0, None);
        assert_eq!((g.ended(), g.active, g.held, g.scene.idle()), (1, false, false, true));
        g.run(60_000.0, None);
        assert_eq!(g.orders.len(), 2);
        for _ in 0..6 {
            g.run(12_000.0, Some(SIT));
            assert!(g.active);
            g.run(12_000.0, None);
            assert!(!g.held);
        }
    }

    #[test]
    fn flicker_between_poses_never_begins_more_than_one_in_four_seconds() {
        for step in [16.0, 100.0, 500.0, 900.0, 2500.0, 6000.0] {
            for other in [None, Some(SMOKE)] {
                let mut g = Game::new();
                for i in 0..(120_000.0 / step) as u32 {
                    g.run(step, if i % 2 == 0 { Some(SIT) } else { other });
                }
                let begins: Vec<f64> = g.orders.iter().filter(|o| matches!(o.1, Order::Begin { .. })).map(|o| o.0).collect();
                assert!(begins.windows(2).all(|w| w[1] - w[0] >= AGAIN_MS), "{step}");
                assert!(begins.windows(A_MINUTE + 1).all(|w| w[A_MINUTE] - w[0] >= 60_000.0), "{step}");
                assert_eq!(g.replaced(), 0);
                g.run(10_000.0, None);
                assert!(!g.held && !g.active);
            }
        }
    }

    #[test]
    fn lost_packets_are_passed_over_and_a_silence_ends_it() {
        let mut g = sitting();
        for _ in 0..50 {
            g.run(600.0, None);
            g.run(200.0, Some(SIT));
        }
        assert_eq!(g.orders.len(), 1);
        g.run(5000.0, None);
        assert!(!g.held && g.ended() == 1);
    }

    #[test]
    fn a_friend_who_dies_drives_off_or_walks_away_ends_it() {
        let mut g = sitting();
        g.hurry = true;
        g.run(50.0, None);
        assert_eq!(g.ended(), 1);
        assert!(g.held, "not before it has stood up");
        g.run(3000.0, None);
        assert!(!g.held);
        let mut g = sitting();
        g.off = 6.0;
        g.run(3000.0, Some(Want { at: [16.0, 20.0, 5.0], ..SIT }));
        assert!(!g.held && g.ended() == 1);
        g.run(20_000.0, Some(SIT));
        assert_eq!(g.begun(), 1);
    }

    #[test]
    fn leaving_right_after_the_order_still_ends_it() {
        for after in [16.0, 100.0, 390.0, 420.0] {
            let mut g = Game::new();
            while g.orders.is_empty() {
                g.frame(Some(SIT));
            }
            g.run(after, None);
            g.run(6000.0, None);
            assert_eq!((g.ended(), g.active, g.held), (1, false, false), "{after}");
        }
    }

    #[test]
    fn one_knocked_over_or_dead_gets_no_order() {
        let mut g = sitting();
        (g.active, g.down) = (false, true);
        g.run(5000.0, Some(SIT));
        assert!(g.held && g.ended() == 0);
        g.down = false;
        g.run(1500.0, None);
        assert!(!g.held);
        let mut g = sitting();
        (g.active, g.dead) = (false, true);
        g.frame(Some(SIT));
        assert!(g.held, "nobody steers it in the frame it died in");
        g.frame(Some(SIT));
        assert!(!g.held, "getting it up is another part's");
        g.run(10_000.0, Some(SIT));
        assert_eq!(g.orders.len(), 1);
        let mut g = sitting();
        (g.active, g.down) = (false, true);
        g.run(29_000.0, None);
        assert_eq!(g.replaced(), 0);
        g.run(3000.0, None);
        assert_eq!(g.replaced(), 1);
    }

    #[test]
    fn one_that_lay_for_long_has_time_to_get_up() {
        for lay in [13_000.0, 20_000.0, 29_000.0] {
            let mut g = sitting();
            (g.active, g.down) = (false, true);
            g.run(lay, None);
            g.down = false;
            g.run(2000.0, None);
            assert_eq!((g.held, g.replaced(), g.bad.is(SIT.kind)), (false, 0, false), "{lay}");
        }
        let mut g = sitting();
        g.active = false;
        for i in 0..200 {
            g.down = i % 2 == 0;
            g.run(300.0, None);
        }
        assert_eq!((g.held, g.replaced()), (true, 1));
        let mut g = sitting();
        (g.active, g.down, g.range) = (false, true, 500.0);
        g.run(1500.0, None);
        assert_eq!((g.replaced(), g.bad.is(SIT.kind)), (1, false));
    }

    #[test]
    fn a_game_at_its_body_now_and_then_gets_it_free_in_time_at_any_frame_rate() {
        for fps in [30.0, 60.0, 144.0, 200.0] {
            let mut g = Game::new();
            (g.frame_ms, g.busy) = (1000.0 / fps, 8);
            for i in 1..=60 {
                g.run(8000.0, Some(SIT));
                assert!(g.active && g.begun() == i, "{fps}: {i}");
                g.run(100.0, None);
                let mut took = 0.0;
                while g.held {
                    g.frame(None);
                    took += g.frame_ms;
                    assert!(took < 4000.0, "{fps}: not free after {took} ms");
                }
                g.run(8000.0, None);
            }
            assert_eq!((g.ended(), g.replaced(), g.bad.is(SIT.kind)), (60, 0, false), "{fps}");
        }
    }

    #[test]
    fn the_time_between_scenes_counts_though_nobody_asks() {
        let mut g = Game::new();
        for _ in 0..A_MINUTE {
            g.run(5000.0, Some(SIT));
            g.run(4000.0, None);
        }
        assert_eq!(g.begun(), A_MINUTE);
        g.now += 60_000.0;
        g.run(1500.0, Some(SIT));
        assert_eq!(g.begun(), A_MINUTE + 1);
        let mut g = Game::new();
        g.scene.tried.push(Tried { what: SIT, times: TRIES, last: 0.0 });
        g.run(5000.0, Some(SIT));
        assert_eq!(g.begun(), 0);
        g.now += 30_000.0;
        g.run(1500.0, Some(SIT));
        assert_eq!(g.begun(), 1);
    }

    #[test]
    fn a_scene_that_never_begins_is_tried_three_times_in_all() {
        let mut g = Game::new();
        g.begins = false;
        g.run(300_000.0, Some(SIT));
        assert_eq!(g.orders.iter().filter_map(|o| if let Order::Begin { spot, .. } = o.1 { Some(spot) } else { None }).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!((g.ended(), g.replaced(), g.held), (3, 0, false));
        g.scene = Scene::default();
        g.run(60_000.0, None);
        g.run(60_000.0, Some(Want { at: [90.0; 3], ..SIT }));
        assert_eq!(g.begun(), 3);
        g.begins = true;
        g.run(3000.0, Some(SMOKE));
        assert!(g.active);
    }

    #[test]
    fn a_scene_that_never_ends_is_given_up_for_the_session() {
        let mut g = sitting();
        g.ends = false;
        g.run(11_500.0, None);
        assert_eq!((g.ended(), g.replaced(), g.held), (2, 0, true));
        g.run(3000.0, None);
        assert_eq!((g.ended(), g.replaced()), (2, 1));
        g.run(600_000.0, Some(SIT));
        assert!(g.held && g.scene.stuck() && g.orders.len() == 4);
        (g.scene, g.active, g.held, g.ends) = (Scene::default(), false, false, true);
        g.run(60_000.0, Some(SIT));
        assert_eq!((g.begun(), g.held), (1, false));
    }

    #[test]
    fn a_game_always_at_its_body_gets_no_order() {
        let mut g = Game::new();
        g.still = false;
        g.run(60_000.0, Some(SIT));
        assert!(g.orders.is_empty());
        let mut g = sitting();
        g.still = false;
        g.run(20_000.0, None);
        assert_eq!((g.ended(), g.replaced(), g.held), (0, 1, true));
        let mut g = Game::new();
        for i in 0..2000 {
            g.still = i % 2 == 0;
            g.frame(Some(SIT));
        }
        assert!(g.orders.is_empty());
    }

    #[test]
    fn what_the_game_ends_by_itself_is_tried_three_times() {
        let mut g = Game::new();
        for _ in 0..12_000 {
            g.frame(Some(SIT));
            if g.active && g.scene.stage == Stage::Playing {
                g.active = false;
            }
        }
        assert_eq!((g.begun(), g.ended(), g.replaced(), g.held), (3, 0, 0, false));
    }

    #[test]
    fn far_from_the_player_it_ends_in_time_and_nothing_is_asked_further_off() {
        let mut g = Game::new();
        g.range = 95.0;
        g.run(5000.0, Some(SIT));
        assert!(!g.held);
        let mut g = sitting();
        g.range = 105.0;
        g.run(5000.0, Some(SIT));
        assert_eq!((g.ended(), g.held), (1, false));
        let mut g = sitting();
        g.range = 2000.0;
        g.run(5000.0, Some(SIT));
        assert_eq!((g.ended(), g.replaced(), g.bad.is(SIT.kind)), (0, 1, false));
    }

    #[test]
    fn a_loading_screen_is_no_scene_that_wont_end() {
        let mut g = sitting();
        g.run(1000.0, None);
        assert!(g.scene.stage == Stage::Ending);
        g.now += 60_000.0;
        g.change = g.change.map(|c| (c.0 + 60_000.0, c.1));
        g.run(3000.0, None);
        assert_eq!((g.replaced(), g.held), (0, false));
    }

    #[test]
    fn many_wrong_ones_end_it_all_and_only_known_ones_count() {
        let mut bad = Bad::default();
        for k in LIST.iter().take(MOST_BAD) {
            assert!(!bad.is(SIT.kind));
            bad.add(*k, TRIES);
        }
        assert!(bad.is(SIT.kind));
        let mut bad = Bad::default();
        bad.add(7, 1);
        bad.good(7);
        bad.add(7, 2);
        assert!(!bad.is(7));
        bad.add(7, 1);
        bad.good(7);
        assert!(bad.is(7));
        assert!(LIST.windows(2).all(|w| w[0] < w[1]));
        assert!(!known(0) && !known(0x6C85_55B7) && !known(u32::MAX));
        assert!(![0x3A3D_EBC6, 0x889397D6, 0xD764_A948, 0xC5B2_C76A, 0x8236_B885, 0x9543_A08E].into_iter().any(known));
        for name in ["stand_smoke_gangvibe", "rsp_sit_ground", "stand_dance_hiphop_low", "stand_cheer", "stand_cellphone"] {
            assert!(known(super::super::name(name)), "{name}");
        }
    }

    #[test]
    fn an_unknown_spot_is_looked_up_once_a_few_at_a_time() {
        let (last, asked) = (LIST[LIST.len() - 1], std::cell::Cell::new(0));
        let uses = |right: u32| {
            let asked = &asked;
            move |k: u32| {
                asked.set(asked.get() + 1);
                k == right
            }
        };
        let mut p = Probe::default();
        assert_eq!((p.step(0.0, true, SIT.kind, uses(0)), asked.get()), (SIT.kind, 0));
        for i in 0..400 {
            let before = asked.get();
            p.step(f64::from(i) * 16.0, true, 5, uses(last));
            assert!(asked.get() - before <= 32);
        }
        assert_eq!((p.step(9000.0, true, 5, uses(0)), asked.get()), (last, LIST.len()));
        let mut p = Probe::default();
        asked.set(0);
        (0..4000).for_each(|i| assert_eq!(p.step(f64::from(i) * 16.0, true, 5, uses(0)), 5));
        assert_eq!(asked.get(), LIST.len());
        assert_eq!(p.step(99_000.0, false, 0, uses(0)), 0);
    }
}
