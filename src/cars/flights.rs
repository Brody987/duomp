use super::*;
use crate::body::Body;
use crate::damage::{Order, World as _};
use crate::game::pretend::{self, HELI, PLANE, Thing};
use crate::motion::Track;
use crate::state::{self, State};

const FRAME: f64 = 16.0;

fn thing(e: Entity) -> Thing {
    pretend::with(|w| w.all[&e].clone())
}
fn change(e: Entity, f: impl FnOnce(&mut Thing)) {
    pretend::with(|w| f(w.all.get_mut(&e).expect("there")));
}
fn pretend_ms() -> f64 {
    pretend::time().expect("a game").1
}
fn odd() -> Vec<String> {
    pretend::with(|w| w.odd.keys().cloned().collect())
}

struct Leg {
    until: f64,
    speed: [f32; 3],
    rot: [f32; 3],
}
const fn leg(until: f64, speed: [f32; 3], rot: [f32; 3]) -> Leg {
    Leg { until, speed, rot }
}

struct Flight {
    began: f64,
    model: u64,
    pos: [f32; 3],
    vel: [f32; 3],
    rot: [f32; 3],
    engine: bool,
    silent: (f64, f64),
    rides: bool,
    track: Track,
    car: FriendCar,
    bin: Bin,
    me: Entity,
    sent: u32,
}

impl Flight {
    fn new(model: u64, pos: [f32; 3]) -> Flight {
        EXACT.store(1, Relaxed);
        let (me, began) = pretend::with(|w| (w.me, w.ms));
        Flight { began, model, pos, vel: [0.0; 3], rot: [0.0; 3], engine: false, silent: (0.0, 0.0), rides: true, track: Track::default(), car: FriendCar::default(), bin: Bin::default(), me, sent: 0 }
    }

    fn t(&self) -> f64 {
        (pretend::time().expect("a game").1 - self.began) / 1000.0
    }

    fn frame(&mut self, speed: [f32; 3], rot: [f32; 3]) -> Option<Entity> {
        pretend::step(FRAME);
        game::FRAME.fetch_add(1, Relaxed);
        let (now, s) = (pretend::time().expect("a game").1, FRAME as f32 / 1000.0);
        for i in 0..3 {
            self.vel[i] += (speed[i] - self.vel[i]).clamp(-10.0 * s, 10.0 * s);
            self.rot[i] = crate::motion::wrap(self.rot[i] + crate::motion::wrap(rot[i] - self.rot[i]).clamp(-1.2 * s, 1.2 * s));
            self.pos[i] += self.vel[i] * s;
        }
        if self.pos[2] <= 0.0 {
            (self.pos[2], self.vel[2]) = (0.0, self.vel[2].max(0.0));
        }
        let t = self.t();
        if (t * 20.0) as u32 != self.sent && !(self.silent.0..self.silent.1).contains(&t) {
            self.sent = (t * 20.0) as u32;
            let ride = self.rides.then(|| Ride { model: self.model, pos: self.pos, rot: self.rot, vel: self.vel, seat: -1, yours: false, id: 0 });
            let flags = if self.rides { state::IN_VEHICLE } else { 0 };
            self.track.add(State { time: (now - self.began) as u32 + 5000, pos: self.pos, vel: self.vel, model: 1000, flags, ride, ..State::default() }, now);
        }
        let mut e = None;
        if let Some(r) = self.track.now(now).and_then(|s| s.ride) {
            e = self.car.run(now, self.me, None, &r, None, &self.bin).map(|s| s.0);
            if let Some(e) = e && thing(e).engine != self.engine {
                game::call("SET_VEHICLE_ENGINE_ON", &[e.lo, e.hi, self.engine.into(), 1, (!self.engine).into()]);
            }
        }
        self.car.tidy(now, self.me, None, false, &mut self.bin);
        after(now, &self.car.entity().filter(|_| self.rides).map(|e| (e, DRIVER)).into_iter().collect::<Vec<_>>(), None);
        self.bin.empty(now);
        place_wanted();
        e
    }

    fn off(&self, e: Entity) -> f32 {
        distance(thing(e).pos, self.pos)
    }
}

fn whole_flight(model: u64) -> (Vec<f32>, u32, Entity, Flight) {
    let legs = [
        leg(4.0, [0.0; 3], [0.0; 3]), leg(10.0, [0.0; 3], [0.0; 3]), leg(16.0, [0.0, 0.0, 6.0], [0.0; 3]), leg(26.0, [0.0; 3], [0.1, 0.0, 0.5]),
        leg(40.0, [-30.0, 55.0, 2.0], [-0.4, 0.0, 0.5]), leg(48.0, [40.0, -20.0, 0.0], [-0.2, 1.2, -2.0]), leg(60.0, [0.0; 3], [0.2, 0.0, -2.0]),
        leg(100.0, [0.0, 0.0, -3.0], [0.0, 0.0, -2.0]), leg(125.0, [0.0; 3], [0.0, 0.0, -2.0]),
    ];
    let mut f = Flight::new(model, [40.0, 0.0, 0.0]);
    let (mut worst, mut copy) = (vec![0.0f32; legs.len()], None);
    pretend::asked();
    for (i, l) in legs.iter().enumerate() {
        let from = f.t();
        while f.t() < l.until {
            f.engine = (4.0..102.0).contains(&f.t());
            let e = f.frame(l.speed, l.rot);
            copy = e.or(copy);
            if f.t() > from + 1.0 {
                let e = e.expect("seen all the time");
                worst[i] = worst[i].max(f.off(e));
                let blades = thing(e).blades;
                assert!(!(11.0..100.0).contains(&f.t()) || blades > 0.8, "blades {blades} at {:.0} s", f.t());
            }
        }
    }
    let put = pretend::often("SET_ENTITY_COORDS_NO_OFFSET") + pretend::often("SET_ENTITY_ROTATION");
    (worst, put, copy.expect("one was made"), f)
}

#[test]
fn a_whole_flight_is_seen_from_the_engine_starting_to_the_blades_standing_still() {
    for model in [HELI, PLANE] {
        let _game = pretend::start();
        let (worst, put, e, f) = whole_flight(model);
        println!("off at most, by leg: {worst:.2?}; put or turned at once {put} times");
        assert!(worst.iter().all(|w| *w < 3.0) && worst[3] < 0.15, "{worst:?}");
        assert!(put <= 2, "{put}");
        let t = thing(e);
        assert!(!t.dead && t.asleep && t.blades == 0.0 && !t.engine && f.off(e) < 0.5, "{} {} {}", t.asleep, t.blades, t.pos[2]);
        assert!(odd().is_empty(), "{:?}", odd());
        assert_eq!(pretend::often("made"), 1, "never made again");
        assert_eq!(pretend::with(|w| w.all.values().filter(|t| t.model == model).count()), 1);
        assert_eq!(pretend::often("SET_VEHICLE_STEER_BIAS"), 0);
    }
}

#[test]
fn a_helicopter_whose_line_stalls_hangs_in_the_air_and_catches_up_after() {
    let _game = pretend::start();
    let mut f = Flight::new(HELI, [60.0, 0.0, 40.0]);
    f.engine = true;
    f.silent = (12.0, 17.0);
    let mut lowest = f32::MAX;
    let mut slowest = f32::MAX;
    let mut put = 0;
    while f.t() < 30.0 {
        let e = f.frame([0.0, 30.0, 0.0], [-0.2, 0.0, 0.0]);
        if f.t() > 5.0 {
            let t = thing(e.expect("there"));
            lowest = lowest.min(t.pos[2]);
            slowest = if (13.0..17.0).contains(&f.t()) { slowest.min(t.vel[1]) } else { slowest };
        } else {
            put = pretend::often("SET_ENTITY_COORDS_NO_OFFSET");
        }
    }
    let e = f.car.entity().unwrap();
    assert!(lowest > 39.9, "it sank to {lowest}");
    assert!(slowest.abs() < 0.5, "it stops and waits, {slowest}");
    assert!(f.off(e) < 2.0, "{}", f.off(e));
    assert_eq!(pretend::often("SET_ENTITY_COORDS_NO_OFFSET") - put, 1);
    assert!(odd().is_empty() && !thing(e).dead, "{:?}", odd());
}

#[test]
fn a_pilot_who_jumps_out_is_let_fall_and_the_helicopter_comes_down_before_it_can_be_hurt() {
    let _game = pretend::start();
    let mut f = Flight::new(HELI, [60.0, 0.0, 90.0]);
    f.engine = true;
    let pilot = pretend::add(Thing { pos: [60.0, 0.0, 90.0], model: 1000, ..Thing::default() });
    let mut body = Body::default();
    body.entity = Some(pilot);
    while f.t() < 6.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    let e = f.car.entity().unwrap();
    change(e, |t| t.seats[0] = pilot);
    let sits = State { model: 1000, pos: f.pos, flags: state::IN_VEHICLE, ..State::default() };
    let drive = |b: &mut Body, s: &State, seat| b.drive(pretend::time().unwrap().1, pretend::with(|w| w.me), Some(s), seat, false, &Default::default(), None);
    for _ in 0..20 {
        f.frame([0.0; 3], [0.0; 3]);
        drive(&mut body, &sits, Some((e, DRIVER)));
    }
    assert_eq!(body.doing, "in a car");
    pretend::asked();
    f.rides = false;
    let (from, mut at, mut down_at, mut given_back, mut landed) = (f.t(), f.pos, None, None, None);
    let (mut orders, mut body_at) = (0, f.pos);
    while f.t() < from + 60.0 {
        let gone = f.t() - from;
        let sinks = if gone < 3.0 { -9.81 * gone as f32 } else if at[2] > 0.0 { -3.0 } else { 0.0 };
        at[2] = (at[2] + sinks * FRAME as f32 / 1000.0).max(0.0);
        let hurt = pretend::often("SET_ENTITY_CAN_BE_DAMAGED");
        f.frame([0.0; 3], [0.0; 3]);
        body_at[2] = (body_at[2] - 9.81 * (gone as f32).min(5.0) * FRAME as f32 / 1000.0).max(0.0);
        if body_at[2] == 0.0 && landed.is_none() {
            landed = Some(gone);
            let until = pretend_ms() + 2000.0;
            change(pilot, |t| t.limp = until);
        }
        let before: u32 = pretend::with(|w| w.calls.iter().filter(|c| c.0.starts_with("TASK_") || c.0.starts_with("SET_PED_DESIRED")).map(|c| c.1).sum());
        change(pilot, |t| t.pos = body_at);
        drive(&mut body, &State { model: 1000, pos: at, vel: [0.0, 0.0, sinks], ..State::default() }, None);
        let after: u32 = pretend::with(|w| w.calls.iter().filter(|c| c.0.starts_with("TASK_") || c.0.starts_with("SET_PED_DESIRED")).map(|c| c.1).sum());
        if gone > 0.5 && at[2] > 0.0 {
            orders += after - before;
        }
        assert!(!body.lost || at[2] == 0.0, "made again {gone:.1} s after the jump, {} m up", at[2]);
        let t = thing(e);
        if t.pos[2] == 0.0 {
            down_at.get_or_insert(gone);
        }
        if pretend::often("SET_ENTITY_CAN_BE_DAMAGED") > hurt {
            given_back.get_or_insert(gone);
        }
    }
    let t = thing(e);
    println!("down after {down_at:?} s, can be hurt after {given_back:?} s, {orders} orders in the air");
    assert_eq!(orders, 0, "nothing is ordered of someone who falls");
    assert!(down_at.unwrap() > 3.0 && given_back.unwrap() > down_at.unwrap());
    assert!(!t.engine && t.blades == 0.0 && t.seats[0] == Entity::default());
    assert!(odd().is_empty(), "{:?}", odd());
}

#[test]
fn blades_that_turn_go_through_the_player_on_foot_and_no_longer_once_they_stand() {
    let _game = pretend::start();
    let mut f = Flight::new(HELI, [8.0, 0.0, 0.0]);
    f.engine = true;
    while f.t() < 6.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    let e = f.car.entity().unwrap();
    assert_eq!(thing(e).through, Some(f.me));
    f.engine = false;
    while f.t() < 20.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    assert!(thing(e).through.is_none() && thing(e).blades == 0.0);
    f.engine = true;
    while f.t() < 25.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    assert_eq!(thing(e).through, Some(f.me));
    f.rides = false;
    while f.t() < 45.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    assert!(thing(e).through.is_none() && !thing(e).engine);
}

#[test]
fn no_pieces_are_broken_off_a_copy_that_flies() {
    let _game = pretend::start();
    let new = |model| pretend::add(Thing { car: true, model, ..Thing::default() });
    let (heli, car) = (new(HELI), new(5));
    for (e, times) in [(heli, 0), (car, 1)] {
        pretend::asked();
        for o in [Order::Door(0), Order::Tyre(1), Order::Window(2)] {
            crate::damage::Game { fires: false }.obey(e, o);
        }
        let asked = ["SET_VEHICLE_DOOR_BROKEN", "SET_VEHICLE_TYRE_BURST", "REMOVE_VEHICLE_WINDOW"].map(pretend::often);
        assert_eq!(asked, [times; 3]);
    }
}

#[test]
fn one_that_is_a_wreck_here_while_its_owner_flies_on_is_made_again() {
    let _game = pretend::start();
    let mut f = Flight::new(HELI, [60.0, 0.0, 40.0]);
    f.engine = true;
    while f.t() < 8.0 {
        f.frame([0.0, 10.0, 0.0], [0.0; 3]);
    }
    let first = f.car.entity().unwrap();
    change(first, |t| t.dead = true);
    while f.t() < 20.0 {
        f.frame([0.0, 10.0, 0.0], [0.0; 3]);
    }
    let second = f.car.entity().unwrap();
    assert!(second != first && !thing(second).dead && f.off(second) < 2.0);
    change(second, |t| t.dead = true);
    while f.t() < 60.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    assert_eq!(f.car.entity(), Some(second));
    assert!(odd().is_empty(), "{:?}", odd());
}

#[test]
fn a_parked_plane_that_is_a_wreck_only_here_is_made_again() {
    let _game = pretend::start();
    let mut f = Flight::new(PLANE, [60.0, 0.0, 0.0]);
    f.car.whole = true;
    while f.t() < 5.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    let first = f.car.entity().unwrap();
    change(first, |t| t.dead = true);
    while f.t() < 12.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    let second = f.car.entity().unwrap();
    assert!(second != first && game::seatable(second, 0));
    f.car.whole = false;
    change(second, |t| t.dead = true);
    while f.t() < 60.0 {
        f.frame([0.0; 3], [0.0; 3]);
    }
    assert_eq!(f.car.entity(), Some(second));
    assert!(odd().is_empty(), "{:?}", odd());
}

#[test]
fn an_older_friend_who_shares_his_helicopters_is_seen_in_one_and_the_street_gets_none() {
    let _game = pretend::start();
    let car = |id, model, x| Car { id, model, pos: [x, 30.0, 0.0], ..Car::default() };
    let told = Traffic { time: 1000, cars: vec![car(7, HELI, 50.0), car(8, 5, 70.0), car(9, PLANE, 90.0)] };
    let mut fleet = Fleet::default();
    fleet.hear(air::left_out(told), pretend::time().unwrap().1);
    assert_eq!(fleet.cars.keys().copied().collect::<Vec<_>>(), [8]);
    let (me, mut car, mut bin) = (pretend::with(|w| w.me), FriendCar::default(), Bin::default());
    let mut r = Ride { model: HELI, pos: [50.0, 30.0, 0.0], rot: [0.0; 3], vel: [0.0; 3], seat: -1, yours: false, id: 7 };
    for i in 0..500 {
        pretend::step(FRAME);
        let now = pretend::time().unwrap().1;
        if i > 200 {
            (r.vel, r.pos[2]) = ([0.0, 0.0, 5.0], r.pos[2] + 0.08);
        }
        assert!(!fleet.making(r.id) && fleet.take(r.id, &mut bin).is_none());
        car.run(now, me, None, &r, None, &bin);
    }
    assert_eq!(pretend::with(|w| w.all.values().filter(|t| t.model == HELI).count()), 1);
    assert!(distance(thing(car.entity().unwrap()).pos, r.pos) < 1.0 && odd().is_empty(), "{:?}", odd());
}

#[test]
fn what_flies_without_a_player_is_each_games_own() {
    let _game = pretend::start();
    let pilot = pretend::add(Thing::default());
    let mut flown = Thing { car: true, model: HELI, pos: [0.0, 50.0, 60.0], ..Thing::default() };
    flown.seats[0] = pilot;
    let flown = pretend::add(flown);
    let parked = pretend::add(Thing { car: true, model: PLANE, pos: [30.0, 0.0, 0.0], ..Thing::default() });
    let road = pretend::add(Thing { car: true, model: 5, pos: [40.0, 0.0, 0.0], ..Thing::default() });
    assert!(moored(flown) && moored(parked) && !moored(road));
    let told = Sender::default().tell_one(pretend::time().unwrap().1, [0.0; 3], [0.0; 3], true, &[], &[]);
    let models: Vec<u64> = told.iter().flat_map(|t| &t.cars).map(|c| c.model).collect();
    assert_eq!(models, [5]);
    game::let_go(flown, Some(pilot), 20.0);
    assert_eq!(pretend::often("TASK_VEHICLE_DRIVE_WANDER"), 0);
}

#[test]
fn what_a_player_used_is_told_of_wherever_it_stands() {
    let _game = pretend::start();
    let boat = pretend::add(Thing { car: true, model: pretend::BOAT, pos: [120.0, 0.0, 0.0], ..Thing::default() });
    let heli = pretend::add(Thing { car: true, model: HELI, pos: [30.0, 0.0, 0.0], ..Thing::default() });
    pretend::add(Thing { car: true, model: 5, pos: [40.0, 0.0, 0.0], ..Thing::default() });
    let told = |s: &mut Sender, off: f32| {
        let now = pretend::time().unwrap().1;
        pretend::step(100.0);
        let mut m: Vec<u64> = s.tell_one(now, [off, 0.0, 0.0], [off, 0.0, 0.0], true, &[], &[]).iter().flat_map(|t| &t.cars).map(|c| c.model).collect();
        m.sort_unstable();
        m
    };
    let mut s = Sender { used: vec![boat, heli], ..Sender::default() };
    let mut all = vec![5, HELI, pretend::BOAT];
    all.sort_unstable();
    assert_eq!(told(&mut s, 0.0), all);
    s.only_used = true;
    all.retain(|m| *m != 5);
    assert_eq!(told(&mut s, 0.0), all);
    assert!(told(&mut s, 900.0).is_empty(), "far off nobody sees it");
}

#[test]
fn police_in_the_air_are_told_of_and_others_are_not() {
    let _game = pretend::start();
    let up = |group: &str, x: f32| {
        let pilot = pretend::add(Thing { group: game::hash(group) & 0xFFFF_FFFF, ..Thing::default() });
        let mut t = Thing { car: true, model: HELI, pos: [x, 0.0, 40.0], air: true, ..Thing::default() };
        t.seats[0] = pilot;
        pretend::add(t)
    };
    let (police, other) = (up("COP", 30.0), up("CIVMALE", 60.0));
    assert!(air::flown_by_police(police) && !air::flown_by_police(other));
    let mut s = Sender { police_only: true, ..Sender::default() };
    let told = s.tell_one(pretend_ms(), [0.0; 3], [0.0; 3], true, &[], &[]);
    let cars: Vec<_> = told.iter().flat_map(|t| &t.cars).collect();
    assert!(cars.len() == 1 && cars[0].pos[0] == 30.0, "{}", cars.len());
    let (street, craft) = air::apart(told.into_iter().next().unwrap());
    assert!(street.cars.is_empty() && craft.is_some_and(|c| c.cars.len() == 1));
}

#[test]
fn a_player_on_the_friends_boat_stays_on_their_feet() {
    let _game = pretend::start();
    let me = pretend::with(|w| w.me);
    let boat = pretend::add(Thing { car: true, model: pretend::BOAT, ..Thing::default() });
    let mut d = aboard::Deck::default();
    let go = |d: &mut aboard::Deck, ms: f64, boat: Option<Entity>| {
        for _ in 0..(ms / 16.0) as u32 {
            pretend::step(16.0);
            d.look(pretend_ms(), me, boat.as_slice());
        }
        (thing(me).firm, d.holds())
    };
    assert_eq!(go(&mut d, 100.0, Some(boat)), (false, false));
    change(me, |t| t.deck = boat);
    assert_eq!(go(&mut d, 100.0, Some(boat)), (true, true));
    change(me, |t| t.deck = Entity::default());
    assert_eq!(go(&mut d, 500.0, Some(boat)), (true, true));
    assert_eq!(go(&mut d, 1000.0, Some(boat)), (false, false));
    let until = pretend_ms() + 1000.0;
    change(me, |t| (t.deck, t.limp) = (boat, until));
    assert_eq!(go(&mut d, 500.0, Some(boat)), (false, false));
    assert_eq!(go(&mut d, 1000.0, Some(boat)), (true, true));
    assert_eq!(go(&mut d, 100.0, None), (false, false));
}
