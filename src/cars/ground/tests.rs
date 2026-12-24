use super::*;
use crate::game::pretend::{self, BICYCLE, BIKE, JETSKI, LORRY, QUAD, ROWING, TRAILER, TRAIN, Thing};

fn state(e: Entity) -> Thing {
    pretend::with(|w| w.all[&e].clone())
}
fn put(model: u64, pos: [f32; 3]) -> Entity {
    pretend::add(Thing { car: true, model, pos, ..Thing::default() })
}
fn nothing_odd() {
    pretend::with(|w| assert!(w.odd.is_empty(), "{:#?}", w.odd));
}
fn step() -> f64 {
    pretend::step(16.0);
    game::FRAME.fetch_add(1, Relaxed);
    pretend::time().expect("a game").1
}

#[derive(Default)]
struct Side {
    tow: Tow,
    fleet: Fleet,
    friend: FriendCar,
    bin: Bin,
}

impl Side {
    fn run(&mut self, now: f64, mine: Option<Entity>, lorry: Option<Entity>, keeps: bool) {
        let (me, none) = (game::player().unwrap(), HashSet::new());
        let here = game::position(me);
        self.tow.run(now, me, here, mine, lorry.as_slice(), false, u32::MAX, keeps, &mut self.fleet, &mut [(0, &mut self.friend)], &none, &mut self.bin);
        self.fleet.run(now, me, here, mine, &[], false, u32::MAX, &none, &mut self.bin, None);
        (0..3).for_each(|_| self.bin.empty(now));
        place_wanted();
    }
}

fn message(now: f64, pos: [f32; 3], vel: [f32; 3], cars: usize) -> Vec<u8> {
    let car = |i: usize| Car { id: 1 + i as u16, model: TRAILER, driver: 0, pos: [pos[0], pos[1] + i as f32 * 12.0, pos[2]], rot: [0.0; 3], vel };
    [TAG].into_iter().chain(Message::Traffic(Traffic { time: now as u32, cars: (0..cars).map(car).collect() }).encode()).collect()
}

#[test]
fn trains_and_trams_are_each_games_own_and_never_made_told_of_moved_or_put_away() {
    let _game = pretend::start();
    let now = pretend::time().unwrap().1;
    let train = put(TRAIN, [30.0, 0.0, 0.0]);
    let car = put(5, [40.0, 0.0, 0.0]);
    assert!(stays_put(train) && !stays_put(car));
    let told: Vec<u64> = Sender::default().tell_one(now, [0.0; 3], [0.0; 3], true, &[], &[]).into_iter().flat_map(|t| t.cars).map(|c| c.model).collect();
    assert_eq!(told, [5]);
    let mut f = Fleet::default();
    f.hear(Traffic { time: 1, cars: vec![Car { id: 1, model: TRAIN, ..Car::default() }, Car { id: 2, model: 5, ..Car::default() }] }, now);
    let mut s = Side { fleet: f, ..Side::default() };
    for i in 0..200u32 {
        let now = step();
        s.fleet.hear(Traffic { time: 200 + i * 16, cars: vec![Car { id: 1, model: TRAIN, pos: [30.0, 1.0, 0.0], vel: [0.0, if i < 100 { 9.0 } else { 0.0 }, 0.0], ..Car::default() }] }, now);
        s.run(now, None, None, false);
    }
    assert!(s.fleet.copies().next().is_none());
    let (mut f, now) = (Fleet::default(), step());
    let mut friend = FriendCar::default();
    let ride = Ride { model: TRAIN, pos: [30.0, 0.0, 0.0], seat: 0, ..Ride::default() };
    assert_eq!(friend.run(now, game::player().unwrap(), None, &ride, None, &Bin::default()), None);
    assert!(friend.entity().is_none() && !friend.wheels.busy());
    let mut own = Own::default();
    f.hear(Traffic { time: 500, cars: Vec::new() }, now);
    for _ in 0..600 {
        let now = step();
        (f.sources[0].heard, f.sources[0].received) = (now, 1);
        own.run(now, &Sides::for_test(true, [0.0; 3]), &f, |_| false);
    }
    assert!(!own.away().contains(&train) && own.away().contains(&car));
    nothing_odd();
}

#[test]
fn a_friends_trailer_comes_along_behind_their_lorry_and_stays_where_they_leave_it() {
    let _game = pretend::start();
    let mut s = Side::default();
    let lorry = put(LORRY, [30.0, 0.0, 0.0]);
    let (began, mut now) = (pretend::time().unwrap().1, 0.0);
    let (mut worst, mut sent) = (0.0f32, 0.0);
    let mut spot = [30.0, -9.0, 0.0];
    while now < began + 60_000.0 {
        now = step();
        let v = if now < began + 50_000.0 { 15.0 } else { 0.0 };
        spot[1] += v * 0.016;
        pretend::with(|w| { let t = w.all.get_mut(&lorry).unwrap(); (t.pos, t.vel) = ([30.0, spot[1] + 9.0, 0.0], [0.0, v, 0.0]); let me = w.me; w.all.get_mut(&me).unwrap().pos = [0.0, spot[1], 0.0] });
        if now - sent >= 100.0 {
            sent = now;
            s.tow.hear(now, &message(now, spot, [0.0, v, 0.0], 1));
        }
        s.run(now, None, Some(lorry), true);
        if now > began + 5000.0 {
            let e = s.tow.copies().next().expect("a trailer");
            worst = worst.max(distance(state(e).pos, spot));
        }
    }
    assert!(worst < 4.0, "{worst} m off");
    let e = s.tow.copies().next().unwrap();
    for _ in 0..60 {
        now = step();
        s.tow.hear(now, &message(now, spot, [0.0; 3], 0));
        s.run(now, None, Some(lorry), true);
    }
    assert!(s.tow.copies().next().is_none() && s.friend.knows(e) && game::alive(e));
    for _ in 0..20 {
        now = step();
        s.tow.hear(now, &message(now, spot, [0.0; 3], 1));
        s.run(now, None, Some(lorry), true);
    }
    assert_eq!(s.tow.copies().collect::<Vec<_>>(), [e]);
    assert!(!s.friend.knows(e));
    for _ in 0..600 {
        now = step();
        s.run(now, None, None, true);
    }
    assert!(s.tow.copies().next().is_none() && !game::alive(e));
    assert_eq!(pretend::often("made"), 1);
    nothing_odd();
}

#[test]
fn a_trailer_let_go_of_goes_to_the_other_games_street_and_isnt_made_twice() {
    let _game = pretend::start();
    let mut s = Side::default();
    let spot = [30.0, 0.0, 0.0];
    let mut now;
    for _ in 0..60 {
        now = step();
        s.tow.hear(now, &message(now, spot, [0.0; 3], 1));
        s.run(now, None, None, false);
    }
    let e = s.tow.copies().next().expect("a trailer");
    for i in 0..300u32 {
        now = step();
        s.tow.hear(now, &message(now, spot, [0.0; 3], 0));
        if i > 60 {
            s.fleet.hear(Traffic { time: now as u32, cars: vec![Car { id: 9, model: TRAILER, pos: spot, ..Car::default() }] }, now);
        }
        s.run(now, None, None, false);
    }
    assert_eq!(s.fleet.copies().collect::<Vec<_>>(), [(9, e)]);
    assert_eq!(pretend::often("made"), 1);
    now = step();
    s.tow.hear(now, &message(now, spot, [0.0; 3], 1));
    s.run(now, None, None, false);
    assert!(s.tow.copies().eq([e]) && s.fleet.copies().next().is_none());
    nothing_odd();
}

#[test]
fn a_street_trailer_this_player_hitches_goes_with_them_and_the_other_game_hears_of_it() {
    let _game = pretend::start();
    let me = game::player().unwrap();
    let mut s = Side::default();
    let lorry = put(LORRY, [0.0, 9.0, 0.0]);
    pretend::with(|w| w.all.get_mut(&lorry).unwrap().seats[0] = me);
    let trailer = put(TRAILER, [0.0; 3]);
    let still = Car { id: 4, model: TRAILER, ..Car::default() };
    let mut now = step();
    s.fleet.hear(Traffic { time: now as u32, cars: vec![still.clone()] }, now);
    s.fleet.cars.get_mut(&4).unwrap().wheels = Wheels { entity: Some(trailer), model: TRAILER, ..Wheels::default() };
    assert_eq!(s.tow.look(now, [0.0; 3], Some(lorry), &[]), None);
    pretend::with(|w| { w.all.get_mut(&trailer).unwrap().on = lorry; w.all.get_mut(&lorry).unwrap().vel = [0.0, 20.0, 0.0] });
    let mut heard = Fleet::default();
    for i in 0..1200 {
        now = step();
        let here = state(lorry).pos;
        pretend::with(|w| w.all.get_mut(&me).unwrap().pos = here);
        s.fleet.hear(Traffic { time: now as u32, cars: vec![still.clone()] }, now);
        if let Some(p) = s.tow.look(now, here, Some(lorry), &[]) {
            let Some(Message::Traffic(t)) = Message::decode(&p[1..]) else { panic!() };
            assert_eq!((p[0], t.cars.len(), t.cars[0].model, t.cars[0].driver), (TAG, 1, TRAILER, 0));
            assert!(distance(t.cars[0].pos, state(trailer).pos) < 0.1);
            heard.hear(t, now);
        }
        pretend::with(|w| w.calls.clear());
        s.run(now, Some(lorry), None, false);
        assert!(i < 8 || ["SET_ENTITY_COORDS_NO_OFFSET", "SET_ENTITY_VELOCITY", "SET_ENTITY_ROTATION"].iter().all(|n| pretend::often(n) == 0), "jerked back");
    }
    assert_eq!((heard.cars.len(), s.tow.knows(trailer)), (1, true));
    assert!(distance(heard.cars.values().next().unwrap().car.vel, [0.0, 20.0, 0.0]) < 1.0);
    pretend::with(|w| w.all.get_mut(&trailer).unwrap().on = Entity::default());
    let mut said = 0;
    for _ in 0..300 {
        now = step();
        if let Some(p) = s.tow.look(now, state(lorry).pos, Some(lorry), &[]) {
            let Some(Message::Traffic(t)) = Message::decode(&p[1..]) else { panic!() };
            assert!(t.cars.is_empty());
            said += 1;
        }
    }
    assert_eq!(said, u32::from(LET_GO_TIMES));
    nothing_odd();
}

#[test]
fn a_lorry_with_a_trailer_is_never_put_somewhere_at_once() {
    let _game = pretend::start();
    let was = EXACT.load(Relaxed);
    for exact in [0, 1] {
        EXACT.store(exact, Relaxed);
        let lorry = put(LORRY, [200.0, 0.0, 0.0]);
        let trailer = pretend::add(Thing { car: true, model: TRAILER, pos: [200.0, -9.0, 0.0], on: lorry, ..Thing::default() });
        let me = game::player().unwrap();
        let mut pos = [200.0, 30.0, 0.0];
        for _ in 0..1200 {
            step();
            pos[1] += 10.0 * 0.016;
            drive_from(lorry, pos, [0.0; 3], [0.0, 10.0, 0.0], game::position(me), None);
            place_wanted();
        }
        assert!(distance(state(lorry).pos, pos) < 3.0, "exact {exact}: {} m off", distance(state(lorry).pos, pos));
        nothing_odd();
        [lorry, trailer].into_iter().for_each(pretend::remove);
    }
    EXACT.store(was, Relaxed);
}

#[test]
fn older_games_pass_over_the_word_of_a_trailer_and_nonsense_in_it_makes_nothing() {
    let _game = pretend::start();
    let now = step();
    let whole = message(now, [30.0, 0.0, 0.0], [0.0; 3], 2);
    assert_eq!(Message::decode(&whole), None);
    assert!(!crate::state::kind::for_everyone(&whole) && !crate::state::kind::from_anyone(&whole));
    let mut t = Tow::default();
    assert!(!t.hear(now, &[]) && !t.hear(now, &[2, 0, 0]) && t.hear(now, &[TAG]));
    (1..whole.len()).filter(|n| *n < 19 || (n - 18) % 36 != 0).for_each(|n| assert!(t.hear(now, &whole[..n]) && t.fleet.cars.is_empty(), "{n}"));
    assert!(t.hear(now, &message(now, [30.0, 0.0, 0.0], [0.0; 3], MOST + 1)) && t.fleet.cars.is_empty(), "too many");
    assert!(t.hear(now, &message(now, [f32::NAN, 0.0, 0.0], [0.0; 3], 1)) && t.fleet.cars.is_empty());
    let mut x = 7u32;
    for _ in 0..2000 {
        let mut p = whole.clone();
        for _ in 0..4 {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let i = 1 + (x >> 8) as usize % (p.len() - 1);
            p[i] = (x >> 24) as u8;
        }
        t.hear(now, &p);
    }
    assert!(t.fleet.cars.len() <= MOST_KNOWN);
    assert!(t.hear(now, &whole));
}

#[test]
fn a_friend_on_a_train_is_shown_nowhere_until_the_train_is_away() {
    let _game = pretend::start();
    let mut now = pretend::time().unwrap().1;
    let train = put(TRAIN, [0.0; 3]);
    let mut a = Aboard::default();
    let mut look = |now: &mut f64, vel: f32, mine| { *now += 600.0; pretend::step(600.0); a.look(*now, [3.0, 0.0, 0.0], [vel, 0.0, 0.0], mine) };
    assert!(!look(&mut now, 0.0, None), "on the platform beside it");
    assert!(look(&mut now, 20.0, None), "standing in it, and it goes");
    assert!(look(&mut now, 0.0, None), "at the next station");
    assert!(look(&mut now, 0.0, Some(train)), "sitting in it");
    assert!(look(&mut now, 0.0, None), "up again");
    pretend::with(|w| w.all.get_mut(&train).unwrap().pos = [200.0, 0.0, 0.0]);
    assert!(!look(&mut now, 0.0, None), "it left without them");
    let car = put(5, [3.0, 0.0, 0.0]);
    assert!(!look(&mut now, 40.0, Some(car)) && !look(&mut now, 40.0, None), "thrown out of a car");
    nothing_odd();
}

#[test]
fn a_bike_that_fell_over_is_put_upright_once_and_not_over_and_over() {
    let _game = pretend::start();
    let me = game::player().unwrap();
    for (model, times) in [(BIKE, 1), (BICYCLE, 1), (5, 0)] {
        let e = put(model, [100.0, 0.0, 0.0]);
        let mut put_right = 0;
        for _ in 0..200 {
            step();
            pretend::with(|w| w.all.get_mut(&e).unwrap().rot = [0.0, 1.4, 0.0]);
            pretend::with(|w| w.calls.clear());
            drive_from(e, [100.0, 0.0, 0.0], [0.0, 0.1, 0.0], [0.0; 3], game::position(me), None);
            put_right += pretend::often("SET_ENTITY_ROTATION");
        }
        assert_eq!(put_right, times, "{model}");
        pretend::remove(e);
    }
}

#[test]
fn a_friends_parked_bike_sets_off_with_them_and_a_boat_a_trailer_or_a_train_isnt_pushed() {
    let _game = pretend::start();
    let me = game::player().unwrap();
    let models = [BIKE, BICYCLE, QUAD, LORRY, JETSKI, ROWING, TRAILER, TRAIN];
    let all: Vec<Entity> = models.iter().enumerate().map(|(i, m)| pretend::add(Thing { car: true, model: *m, pos: [100.0 + 50.0 * i as f32, 0.0, 0.0], asleep: true, ..Thing::default() })).collect();
    all.iter().for_each(|e| set_off(*e, [0.0; 3], me));
    std::thread::sleep(std::time::Duration::from_millis(1100));
    all.iter().for_each(|e| set_off(*e, [0.0, 3.0, 0.0], me));
    let went: Vec<bool> = all.iter().map(|e| !state(*e).asleep).collect();
    assert_eq!(went, [true, true, true, true, false, false, false, false]);
    nothing_odd();
}

#[test]
fn a_car_made_a_moment_ago_isnt_taken_over_for_another() {
    let _game = pretend::start();
    let me = game::player().unwrap();
    let e = put(5, [30.0, 0.0, 0.0]);
    assert!(takeable(e, 5, me));
    BORN.may(e);
    assert!(!takeable(e, 5, me));
    pretend::step(REST_MS + 1.0);
    assert!(takeable(e, 5, me));
}

#[test]
fn only_what_has_windows_is_asked_for_them() {
    use crate::damage::World as _;
    let _game = pretend::start();
    for m in [5, BIKE, BICYCLE, QUAD, JETSKI, ROWING, LORRY, TRAILER] {
        let e = put(m, [20.0, 0.0, 0.0]);
        crate::damage::Game { fires: false }.parts(e);
    }
    assert_eq!(pretend::often("IS_VEHICLE_WINDOW_INTACT"), 3 * 6);
    nothing_odd();
}

#[test]
fn two_friends_pull_a_trailer_each() {
    let _game = pretend::start();
    let (me, none) = (game::player().unwrap(), HashSet::new());
    let lorries = [put(LORRY, [30.0, 0.0, 0.0]), put(LORRY, [-30.0, 0.0, 0.0])];
    let (mut tow, mut fleet, mut bin) = (Tow::default(), Fleet::default(), Bin::default());
    let mut friends = [FriendCar::default(), FriendCar::default()];
    let spots = [[30.0, -9.0, 0.0], [-30.0, -9.0, 0.0]];
    let mut trailers = Vec::new();
    for i in 0..900u32 {
        let now = step();
        for (n, spot) in spots.iter().enumerate() {
            let id = n as Id + 1;
            let car = Car { id: u16::from(id) << 13 | 1, model: TRAILER, pos: *spot, ..Car::default() };
            let cars = if n == 1 && i > 450 { Vec::new() } else { vec![car] };
            let p: Vec<u8> = [TAG].into_iter().chain(Message::Traffic(Traffic { time: now as u32 + n as u32 * 3_600_000, cars }).encode()).collect();
            if i % 6 == 0 { assert!(tow.hear_from(id, now, &p)); }
        }
        let [a, b] = &mut friends;
        tow.run(now, me, [0.0; 3], None, &lorries, false, u32::MAX, true, &mut fleet, &mut [(1, a), (2, b)], &none, &mut bin);
        bin.empty(now);
        place_wanted();
        if i == 440 { trailers = tow.copies().collect(); }
    }
    assert_eq!(trailers.len(), 2);
    let still: Vec<Entity> = tow.copies().collect();
    assert!(still.len() == 1 && distance(state(still[0]).pos, spots[0]) < 3.0);
    let left = *trailers.iter().find(|e| **e != still[0]).unwrap();
    assert!(friends[1].knows(left) && !friends[0].knows(left) && game::alive(left), "it is the second's");
    nothing_odd();
}
