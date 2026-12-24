use super::*;
use crate::game::pretend::{self, Thing};

struct Dice(u32);
impl Dice {
    fn of(&mut self, from: f32, to: f32) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        from + (to - from) * ((self.0 >> 8) as f32 / 16_777_216.0)
    }
}

fn car(pos: [f32; 3], vel: [f32; 3]) -> Thing {
    Thing { pos, vel, car: true, model: 5, ..Thing::default() }
}

fn street(d: &mut Dice, cars: usize, people: usize) -> Vec<Entity> {
    let spot = |d: &mut Dice| {
        let (way, far) = (d.of(0.0, 6.28), d.of(20.0, 250.0));
        [way.cos() * far, way.sin() * far, 0.0]
    };
    (0..people).for_each(|_| { let p = spot(d); pretend::add(Thing { pos: p, ..Thing::default() }); });
    (0..cars).map(|i| {
        let v = if i % 2 == 0 { [d.of(-15.0, 15.0), d.of(-15.0, 15.0), 0.0] } else { [0.0; 3] };
        pretend::add(car(spot(d), v))
    }).collect()
}

fn frames(n: usize, ms: f64, mut one: impl FnMut(usize)) -> (f32, u32) {
    let all: Vec<u32> = (0..n).map(|i| {
        pretend::step(ms);
        pretend::asked();
        one(i);
        pretend::asked()
    }).skip(5).collect();
    (all.iter().sum::<u32>() as f32 / all.len() as f32, *all.iter().max().unwrap())
}

fn state(e: Entity) -> Thing {
    pretend::with(|w| w.all[&e].clone())
}

fn guard_cost() -> (f32, u32) {
    let _game = pretend::start();
    let all = street(&mut Dice(1), 400, 0);
    let moving: Vec<Entity> = all.into_iter().step_by(2).take(40).collect();
    frames(200, 5.0, |_| {
        for e in &moving {
            let t = state(*e);
            WANTED.lock().unwrap_or_else(|e| e.into_inner()).insert((e.lo, e.hi), Wanted { e: *e, pos: t.pos, rot: t.rot, vel: t.vel, at: std::time::Instant::now() });
        }
        place_wanted();
    })
}

fn fleet(d: &mut Dice, moving: usize, standing: usize) -> Fleet {
    let mut f = Fleet::default();
    for i in 0..moving + standing {
        let v = if i < moving { [d.of(5.0, 15.0), 0.0, 0.0] } else { [0.0; 3] };
        let (way, far) = (d.of(0.0, 6.28), d.of(40.0, 200.0));
        let pos = [way.cos() * far, way.sin() * far, 0.0];
        let id = i as u16 + 1;
        f.hear(Traffic { time: 1, cars: vec![Car { id, model: 5, pos, vel: v, ..Car::default() }] }, 0.0);
        f.sources[0].received = 0;
        f.cars.get_mut(&id).unwrap().wheels = Wheels { entity: Some(pretend::add(car(pos, v))), model: 5, ..Wheels::default() };
    }
    f.sources[0].received = 1;
    f
}

fn hear_again(f: &mut Fleet, now: f64) {
    for s in f.cars.values_mut() {
        let t = state(s.wheels.entity.unwrap());
        (s.heard, s.car.pos) = (now, t.pos);
    }
    f.sources[0].heard = now;
}

fn run(f: &mut Fleet, now: f64) {
    let (me, none) = (game::player().unwrap(), HashSet::new());
    f.run(now, me, [0.0; 3], None, &[], true, u32::MAX, &none, &mut Bin::default(), None);
}

fn copies_cost() -> [(f32, u32); 2] {
    let _game = pretend::start();
    let mut f = fleet(&mut Dice(2), 40, 60);
    let runs = frames(200, 5.0, |_| {
        let now = pretend::time().unwrap().1;
        hear_again(&mut f, now);
        run(&mut f, now);
    });
    let gaps = frames(10, 5.0, |_| {
        let now = pretend::time().unwrap().1;
        run(&mut f, now);
        pretend::asked();
        f.gaps(now);
    });
    [runs, gaps]
}

fn swap_cost() -> (f32, u32, u32) {
    let _game = pretend::start();
    let d = &mut Dice(3);
    let own = street(d, 400, 150);
    for e in &own {
        let who = pretend::add(Thing { pos: state(*e).pos, ..Thing::default() });
        pretend::with(|w| w.all.get_mut(e).unwrap().seats[0] = who);
    }
    let (mut f, mut o) = (fleet(d, 1, 0), Own::default());
    let (mean, most) = frames(400, 5.0, |_| {
        let now = pretend::time().unwrap().1;
        hear_again(&mut f, now);
        let copies: Vec<Entity> = f.copies().map(|c| c.1).collect();
        o.run(now, &Sides::for_test(true, [0.0; 3]), &f, |e| copies.contains(&e));
    });
    (mean, most, o.away.len() as u32)
}

#[test]
fn a_street_costs_little() {
    EXACT.store(1, Relaxed);
    let (guard, [copies, gaps], swap) = (guard_cost(), copies_cost(), swap_cost());
    println!("guard {guard:?}  copies {copies:?}  gaps {gaps:?}  swap {swap:?}");
    assert!(guard.0 < 640.0 && guard.1 < 700, "{guard:?}");
    assert!(copies.0 < 250.0 && copies.1 < 330, "{copies:?}");
    assert!(gaps.1 < 80, "{gaps:?}");
    assert!(swap.0 < 150.0 && swap.1 < 1000 && swap.2 >= 6, "{swap:?}");
}

fn all_near(cars: bool, spots: &[[f32; 3]], reach: f32) -> Vec<Entity> {
    pretend::with(|w| w.order.iter().copied().filter(|e| w.all[e].car == cars && spots.iter().any(|s| distance(w.all[e].pos, *s) < reach)).collect())
}

#[test]
fn the_shared_list_says_what_asking_everyone_would() {
    let _game = pretend::start();
    let d = &mut Dice(7);
    let mut cars = Vec::new();
    let fast = |d: &mut Dice, car: bool| {
        let (way, v) = (d.of(0.0, 6.28), if d.of(0.0, 1.0) < 0.5 { 149.0 } else { d.of(0.0, 60.0) });
        Thing { pos: [d.of(-80.0, 80.0), d.of(-80.0, 80.0), 0.0], vel: [way.cos() * v, way.sin() * v, 0.0], car, model: 5, ..Thing::default() }
    };
    for i in 0..160 {
        let t = fast(d, i % 2 == 0);
        let e = pretend::add(t);
        if i % 2 == 0 { cars.push(e) }
    }
    let (mut met, mut asked) = (0, 0);
    for i in 0..3000 {
        let ms = match i % 97 { 0 => 180.0, 1..20 => d.of(10.0, 45.0), _ => 5.0 };
        pretend::step(ms as f64);
        pretend::with(|w| w.all.values_mut().for_each(|t| (0..2).for_each(|k| if t.pos[k].abs() > 90.0 { t.vel[k] = -t.pos[k].signum() * t.vel[k].abs() })));
        let one = (d.of(0.0, 80.0) as usize).min(79);
        match i % 11 {
            0 => {
                pretend::remove(cars[one]);
                let t = fast(d, true);
                cars[one] = pretend::add(t);
            }
            1 => {
                let to = [d.of(-80.0, 80.0), d.of(-80.0, 80.0), 0.0];
                let from = state(cars[one]).pos;
                let with = cars[(one + 1) % 80];
                pretend::with(|w| w.all.get_mut(&with).unwrap().pos = [from[0] + 9.0, from[1], 0.0]);
                places::moved(with);
                pretend::with(|w| w.all.get_mut(&with).unwrap().pos = to);
                game::call("SET_ENTITY_COORDS_NO_OFFSET", &[cars[one].lo, cars[one].hi, game::xy(to), 0]);
            }
            _ => {}
        }
        pretend::asked();
        if d.of(0.0, 1.0) < 0.8 {
            places::look();
            for _ in 0..3 {
                let spots = [[d.of(-80.0, 80.0), d.of(-80.0, 80.0), 0.0], [d.of(-80.0, 80.0), d.of(-80.0, 80.0), 0.0]];
                let e = cars[one];
                let all: Vec<Entity> = all_near(true, &spots, CONTACT).into_iter().filter(|o| *o != e).collect();
                assert_eq!(places::crowded(e, &spots, CONTACT), !all.is_empty(), "frame {i}");
                assert_eq!(places::near(&spots, 8.0).into_iter().map(|n| n.0).collect::<Vec<_>>(), all_near(true, &spots, 8.0), "frame {i}");
                met += all.len();
            }
        }
        asked += pretend::asked();
        if i % 7 == 0 {
            let spot = [d.of(-80.0, 80.0), d.of(-80.0, 80.0), 0.0];
            assert_eq!(places::cars_near(spot, HOLD_AROUND), all_near(true, &[spot], HOLD_AROUND), "frame {i}");
            assert_eq!(places::people_near(spot, HOLD_AROUND).len(), all_near(false, &[spot], HOLD_AROUND).len(), "frame {i}");
        }
    }
    assert!(met > 200, "{met}");
    println!("met {met}, asked {asked}");
}

#[test]
fn a_car_that_drives_up_is_seen_however_long_the_list_is_kept() {
    let _game = pretend::start();
    let me = pretend::add(car([0.0; 3], [0.0; 3]));
    pretend::add(car([-30.0, 0.0, 0.0], [149.0, 0.0, 0.0]));
    for _ in 0..80 {
        pretend::step(5.0);
        places::look();
        assert_eq!(places::crowded(me, &[[0.0; 3]], CONTACT), all_near(true, &[[0.0; 3]], CONTACT).len() > 1);
    }
}

#[test]
fn a_copy_that_stands_is_let_be_but_moves_at_once_when_the_other_ones_does() {
    let _game = pretend::start();
    let mut f = fleet(&mut Dice(5), 0, 1);
    let e = f.cars[&1].wheels.entity.unwrap();
    let at = [60.0, 0.0, 0.0];
    f.cars.get_mut(&1).unwrap().car.pos = at;
    pretend::with(|w| w.all.get_mut(&e).unwrap().pos = at);
    let frame = |f: &mut Fleet, to: Option<Car>| {
        pretend::step(5.0);
        let now = pretend::time().unwrap().1;
        let s = f.cars.get_mut(&1).unwrap();
        (s.heard, s.car) = (now, to.unwrap_or(s.car.clone()));
        f.sources[0].heard = now;
        pretend::asked();
        run(f, now);
        (pretend::often("GET_ENTITY_COORDS"), pretend::often("DOES_ENTITY_EXIST"), pretend::often("SET_ENTITY_VELOCITY"))
    };
    let looks: Vec<_> = (0..100).map(|_| frame(&mut f, None)).collect();
    let looked = looks.iter().filter(|l| l.0 > 1).count();
    assert!((4..=8).contains(&looked), "{looked} looks in half a second");
    assert!(looks.iter().all(|l| l.1 >= 1 && l.2 == 0));
    let car = f.cars[&1].car.clone();
    assert!(frame(&mut f, Some(Car { pos: [60.4, 0.0, 0.0], ..car.clone() })).2 == 1);
    pretend::with(|w| w.all.get_mut(&e).unwrap().vel = [0.0; 3]);
    f.cars.get_mut(&1).unwrap().car = car.clone();
    pretend::with(|w| w.all.get_mut(&e).unwrap().pos = at);
    (0..3).for_each(|_| { frame(&mut f, None); });
    assert!(frame(&mut f, Some(Car { rot: [0.0, 0.0, 0.5], ..car.clone() })).0 > 1);
    f.cars.get_mut(&1).unwrap().car = car.clone();
    (0..3).for_each(|_| { frame(&mut f, None); });
    pretend::with(|w| { let me = w.me; w.all.get_mut(&me).unwrap().pos = [35.0, 0.0, 0.0] });
    assert!((0..20).all(|_| frame(&mut f, None).0 > 1));
}

#[test]
fn all_own_cars_are_looked_at_in_every_round_as_before() {
    for (ms, all) in [(5.0, 400), (7.0, 440), (16.7, 400), (16.7, 150), (33.0, 400), (50.0, 90)] {
        let before = (all as f64 / 48.0).ceil() * ms;
        let (mut left, mut took) = (all, 0.0);
        while left > 0 {
            left -= share_of(all, ms).min(left);
            took += ms;
        }
        assert!(took <= before.max(100.0), "{ms} {all}: {took} {before}");
    }
    assert!(share_of(400, 5.0) <= 25 && share_of(0, 5.0) == 1 && share_of(400, f64::MAX) == 48 && share_of(400, 0.0) == 1);
}

fn boat_trip() -> (u32, f32) {
    let _game = pretend::start();
    EXACT.store(1, Relaxed);
    let e = pretend::add(Thing { pos: [300.0, 0.0, 0.0], model: pretend::BOAT, car: true, anchored: true, ..Thing::default() });
    let (me, vel, mut worst) = (game::player().unwrap(), [0.0, 20.0, 0.0], 0.0f32);
    pretend::asked();
    for i in 0..12_000u32 {
        pretend::step(5.0);
        let pos = [300.0, i as f32 * 0.1, 0.0];
        drive_from(e, pos, [0.0; 3], vel, game::position(me), None);
        place_wanted();
        if i > 400 { worst = worst.max(distance(state(e).pos, pos)); }
    }
    (pretend::often("SET_ENTITY_COORDS_NO_OFFSET"), worst)
}
#[test]
fn a_friends_boat_comes_along_and_is_not_put_there_over_and_over() {
    let (put, worst) = boat_trip();
    println!("put there {put} times in a minute, {worst:.1} m off at most");
    assert!(put <= 3 && worst < 3.0, "put there {put} times, {worst} m off");
}

#[test]
fn moored_boats_are_each_games_own() {
    let _game = pretend::start();
    let boat = |sits: Option<Entity>| {
        let mut t = Thing { pos: [30.0, 0.0, 0.0], model: pretend::BOAT, car: true, ..Thing::default() };
        t.seats[0] = sits.unwrap_or_default();
        pretend::add(t)
    };
    let (empty, sailor) = (boat(None), pretend::add(Thing::default()));
    let (sails, parked) = (boat(Some(sailor)), pretend::add(car([40.0, 0.0, 0.0], [0.0; 3])));
    assert!(moored(empty) && !moored(sails) && !moored(parked));
}
