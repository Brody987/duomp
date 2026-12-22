use crate::exact::{Exact, Snap};
use crate::game::{self, Created, Creating, Entity};
use crate::moves::{Control, Moves, Player};
use crate::motion::{CATCH_UP, LOST, Move, Route, decide_ahead, distance, stride, wrap};
use crate::state::{self, State};

const NEAR: f32 = 250.0;
const SEAT_NEAR: f32 = 120.0;
const REST_MS: f64 = 300.0;

#[derive(Default)]
pub struct Body {
    pub feedback: crate::exact::Feedback,
    pub entity: Option<Entity>,
    pub doing: &'static str,
    pub tries: u32,
    pub jumps: u32,
    last_at: f64,
    creating: Option<Creating>,
    making_for: crate::cars::Wait,
    retry_at: f64,
    hidden: bool,
    walking: bool,
    settled: bool,
    route: Route,
    jumped_at: f64,
    sat: Option<(Entity, i32)>,
    out_until: f64,
    rest_until: f64,
    boarding: (Option<(Entity, i32)>, u32, f64),
    evict_at: f64,
    holding_on: bool,
    behind: Option<(f64, f32)>,
    pub lost: bool,
    over: bool,
    moved_at: f64,
    pub exact: Option<Exact>,
    snap: Snap,
    pub snaps: u32,
    pub nudges: u32,
    nudged: Option<[f32; 3]>,
    pub drift: (f32, u32),
    pub feet: crate::motion::Footwork,
    mirror: (f64, f32, f32),
    go: Option<(f64, [f32; 3], f32, u8)>,
    turning_since: f64,
    turn_asked: f64,
    far: bool,
    stuck: Stuck,
    pub missed: [u32; 3],
    pub moves: Player,
}

static REMADE_FOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Body {
    pub fn drive(&mut self, now: f64, me: Entity, friend: Option<&State>, seat: Option<(Entity, i32)>, down: bool, m: &Moves, newest: Option<&State>) {
        if self.entity.is_some_and(|e| !game::alive(e)) {
            crate::exact::unwant();
            *self = Body { doing: "lost it, making it again", jumps: self.jumps, snaps: self.snaps, exact: self.exact.take(), ..Body::default() };
        }
        if let Some(c) = self.creating.take() {
            match c.poll() {
                Created::Waiting if self.making_for.over(now) => {
                    crate::cars::too_late(c, 0);
                    (self.doing, self.retry_at) = ("it never came, trying again", now + 5000.0);
                }
                Created::Waiting => self.creating = Some(c),
                Created::Failed => (self.doing, self.retry_at) = ("the game said no", now + 1000.0),
                Created::Done(e) => {
                    game::tame(e, me);
                    (self.entity, self.hidden, self.settled, self.doing) = (Some(e), false, false, "created");
                    self.rest_until = now + REST_MS;
                }
            }
            return;
        }
        let dt = ((now - self.last_at) / 1000.0) as f32;
        self.last_at = now;
        let Some(f) = friend else {
            if let Some(e) = self.entity.filter(|_| !self.hidden) {
                self.sat = None;
                self.let_go(e);
                self.moves.rest(e);
                if game::in_vehicle(e) {
                    if now >= self.moved_at + 1000.0 {
                        self.moved_at = now;
                        game::get_out_now(e);
                    }
                    self.doing = "no friend, getting out";
                    return;
                }
                game::stand(e);
                unseen(e, true);
                (self.hidden, self.walking, self.settled) = (true, false, false);
            }
            self.doing = "no friend";
            return;
        };
        if now < self.rest_until {
            return;
        }
        let range = distance(f.pos, game::position(me));
        let near = range < NEAR;
        match self.entity {
            Some(e) if f.model != 0 && !self.hidden && !down && f.flags & state::IN_VEHICLE == 0 && !game::in_vehicle(e)
                && game::model(e) != f.model && game::person_model(f.model) && REMADE_FOR.swap(f.model, std::sync::atomic::Ordering::Relaxed) != f.model =>
            {
                game::note(&format!("body: friend's look is now {:016X}, making it again", f.model));
                (self.lost, self.doing) = (true, "new look, making it again");
            }
            Some(e) => {
                if down && !self.hidden && near {
                    (self.walking, self.settled, self.doing) = (false, false, "down");
                } else if !self.ride(now, e, me, f, seat, m) {
                    game::pass_through(e, me);
                    self.follow(now, dt, e, f, range, m, newest.unwrap_or(f));
                }
            }
            None if near && now >= self.retry_at => self.create(now, f),
            None => {}
        }
    }

    pub fn busy(&self) -> bool {
        self.creating.is_some()
    }

    pub fn drop_making(&mut self) {
        if let Some(c) = self.creating.take() {
            crate::cars::no_longer_wanted(c);
        }
    }

    pub fn shown(&self) -> bool {
        self.entity.is_some() && !self.hidden
    }

    pub fn stray(&self, friend: Option<&State>) -> bool {
        let Some(f) = friend.filter(|f| f.flags & state::IN_VEHICLE == 0) else { return false };
        self.hidden && self.entity.is_some_and(|e| game::alive(e) && distance(game::position(e), f.pos) > SEAT_NEAR)
    }

    fn create(&mut self, now: f64, f: &State) {
        let model = if game::person_model(f.model) { f.model } else {
            crate::arms::told("friend's look isn't in this game", &format!("{:016X}", f.model));
            game::JASON
        };
        game::load_model(model);
        self.making_for = Default::default();
        self.tries += 1;
        self.retry_at = now + if self.tries < 100 { 100.0 } else { 2000.0 };
        self.creating = game::create(model, f.pos, f.heading);
        self.doing = "creating";
    }

    fn let_go(&mut self, e: Entity) {
        if std::mem::take(&mut self.holding_on) {
            game::holds_on(e, false);
        }
    }

    fn ride(&mut self, now: f64, e: Entity, me: Entity, f: &State, seat: Option<(Entity, i32)>, m: &Moves) -> bool {
        if let Some((car, n)) = seat.filter(|_| f.flags & state::IN_VEHICLE != 0) {
            if self.sat != seat || game::in_seat(car, n) != Some(e) {
                if now < self.moved_at + 250.0 {
                    return self.sat == seat;
                }
                let far = distance(game::position(car), game::position(me));
                if far > SEAT_NEAR {
                    return false;
                }
                if let Some(p) = game::in_seat(car, n).filter(|p| *p != e) {
                    if p != me && now >= self.evict_at && far < 40.0 {
                        game::get_out(p, car);
                        self.evict_at = now + 3000.0;
                    }
                    return false;
                }
                if self.boarding.0 != seat && !game::in_vehicle(e) && game::down(e) {
                    return true;
                }
                if self.boarding.0 != seat {
                    self.boarding = (seat, 0, now + REST_MS);
                    self.moves.rest(e);
                    if !game::in_vehicle(e) {
                        game::finish(e);
                    }
                }
                if now < self.boarding.2 || !game::steady(e) {
                    return true;
                }
                if self.hidden {
                    unseen(e, false);
                    self.hidden = false;
                }
                game::sit(e, car, n);
                self.boarding.1 += 1;
                self.boarding.2 = now + if self.boarding.1 < 5 { 500.0 } else { 5000.0 };
                (self.sat, self.moved_at) = (seat, now);
            }
            (self.walking, self.settled, self.doing) = (false, false, "in a car");
            if game::in_seat(car, n) == Some(e) {
                self.boarding.1 = 0;
                if !std::mem::replace(&mut self.holding_on, true) {
                    game::holds_on(e, true);
                }
                self.moves.ride(now, e, f, m);
            }
            return true;
        }
        self.boarding = (None, 0, 0.0);
        self.let_go(e);
        if let Some((car, _)) = self.sat.take().filter(|s| game::alive(s.0) && game::in_vehicle(e)) {
            game::get_out(e, car);
            (self.out_until, self.doing) = (now + 2000.0, "getting out");
        }
        if !game::in_vehicle(e) {
            return false;
        }
        if now < self.out_until {
            return true;
        }
        game::get_out_now(e);
        self.out_until = now + 1000.0;
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn follow(&mut self, now: f64, dt: f32, e: Entity, f: &State, range: f32, m: &Moves, newest: &State) {
        let near = range < if self.exact.is_some() { NEAR } else { SEAT_NEAR } - if self.hidden { 20.0 } else { 0.0 };
        let hide = f.flags & state::IN_VEHICLE != 0 || !near;
        if hide != self.hidden {
            if hide && !game::in_vehicle(e) {
                self.moves.rest(e);
            }
            if !hide && distance(game::position(e), f.pos) > 1.5 {
                (self.lost, self.doing) = (true, "back, making it again");
                return;
            }
            unseen(e, hide);
            (self.hidden, self.walking, self.settled, self.behind) = (hide, false, false, None);
        }
        if hide {
            crate::exact::unwant();
            self.doing = if near { "hidden: in a vehicle" } else { "hidden: far away" };
            return;
        }
        let here = game::position(e);
        let off = distance(here, f.pos);
        // Never one that lies: moved then, the game takes the limp body's memory from under its own workers
        // (FasterMP, limp_guard.rs). It gets up by itself.
        if off > LOST && !game::down(e) {
            let (since, least) = self.behind.get_or_insert((now, off));
            if off < *least - 0.5 {
                (*since, *least) = (now, off);
            }
            let (wait, since) = if off > CATCH_UP { (250.0, *since) } else { (3000.0, *since) };
            if now - since > wait && !self.put(e, f.pos) {
                (self.lost, self.doing) = (true, "left behind, making it again");
                return;
            }
        } else {
            self.behind = None;
        }
        if range >= SEAT_NEAR && self.exact.is_some() {
            if !std::mem::replace(&mut self.far, true) {
                self.moves.rest(e);
            }
            if game::down(e) { crate::exact::unwant() } else if let Some(x) = self.exact.as_ref() { x.want(e, f.pos, f.vel, here, &mut self.feedback) }
            (self.walking, self.settled, self.doing, self.go) = (false, false, "far away, only moved", None);
            return;
        }
        self.far = false;
        let control = self.moves.apply(now, dt, e, f, m);
        if crate::exact::Exact::broken() && self.exact.take().is_some() {
            game::note("exact friend position: the game refused a move, switched off");
        }
        if self.exact.is_some() {
            return self.mirrored(now, dt, e, here, f, control, range < SEAT_NEAR);
        } else {
            self.feet.stop();
        }
        match control {
            Control::Free => {}
            _ => {
                (self.walking, self.settled, self.doing) = (false, false, self.moves.doing);
                return;
            }
        }
        if let Some(was) = self.nudged.take() {
            self.drift = (self.drift.0 + distance(here, was), self.drift.1 + 1);
        }
        let calm = f.flags & state::JUMPING == 0 && now - self.jumped_at > 900.0 && f.vel[2].abs() < 1.5;
        let here = if calm && self.exact.is_some() && self.snap.due(now, off, f.vel[0].hypot(f.vel[1])) && self.put(e, f.pos) {
            self.snaps += 1;
            (self.walking, self.settled, self.behind) = (false, false, None);
            f.pos
        } else if let Some(to) = crate::motion::nudge(here, f.pos, f.vel, dt).filter(|_| calm && self.exact.is_some() && self.walking)
            && (game::still(e) || {
                self.missed[2] += u32::from(off > 1.0);
                false
            })
            && self.put(e, to)
        {
            self.nudges += 1;
            self.nudged = Some(to);
            to
        } else {
            if off > 1.0 && f.vel[0].hypot(f.vel[1]) > 1.0 {
                self.missed[usize::from(self.walking)] += u32::from(!self.walking || !calm);
            }
            here
        };
        if f.flags & state::JUMPING != 0 && now - self.jumped_at > 900.0 {
            game::jump(e);
            (self.jumped_at, self.walking, self.settled, self.doing) = (now, false, false, "jumping");
        }
        let what = decide_ahead(here, f, newest, if self.over { 0.3 } else { 0.5 });
        self.over = matches!(what, Move::Walk { .. }) && newest.vel[0].hypot(newest.vel[1]) <= 0.4;
        if now - self.jumped_at < 500.0 {
            return;
        }
        match what {
            Move::Jump => (self.walking, self.settled, self.doing) = (false, false, "far behind"),
            Move::Walk { .. } => {
                if !self.walking {
                    self.route.stop();
                }
                let step = self.route.follow(now, here, f, newest);
                if step.order && !game::walk(e, step.to, step.pace) {
                    self.route.stop();
                    return;
                }
                game::steer(e, step.heading, step.pace, stride(here, f, newest, step.pace));
                (self.walking, self.settled, self.doing) = (true, false, "walking");
            }
            Move::Stand { heading } => {
                if !self.settled {
                    game::steer(e, heading, 0.0, 1.0);
                    game::stand(e);
                }
                if wrap(game::heading(e) - heading).abs() > 0.35 {
                    game::face(e, heading);
                }
                (self.walking, self.settled, self.doing) = (false, true, "standing");
            }
        }
    }
}

impl Body {
    /// FasterMP's way (walk.rs, GPL-3.0-or-later; chosen 2026-12-21): the game runs the legs with a
    /// walk straight at a point 40 m ahead, never reached, so it never slows down or turns round as the
    /// old walk orders did; the gait is the one the other game says; the gap is closed a little each
    /// frame while the legs move, so the feet don't slide; put there at once only when far off.
    #[allow(clippy::too_many_arguments)]
    fn mirrored(&mut self, now: f64, dt: f32, e: Entity, here: [f32; 3], f: &State, control: Control, _close: bool) {
        let place = |b: &mut Body, to: [f32; 3], vel: [f32; 3]| {
            if let Some(x) = b.exact.as_ref() {
                x.want(e, to, vel, here, &mut b.feedback);
            }
        };
        if game::down(e) {
            crate::exact::unwant();
            (self.walking, self.settled, self.doing, self.go) = (false, false, "knocked over here", None);
            return;
        }
        if control != Control::Free {
            if self.moves.hands_off { crate::exact::unwant() } else { place(self, f.pos, f.vel) }
            (self.walking, self.settled, self.doing, self.go) = (false, false, self.moves.doing, None);
            return;
        }
        if f.flags & state::JUMPING != 0 && now - self.jumped_at > 900.0 {
            game::jump(e);
            (self.jumped_at, self.walking, self.settled, self.go) = (now, false, false, None);
        }
        if now - self.jumped_at < 500.0 {
            place(self, f.pos, f.vel);
            self.doing = "jumping";
            return;
        }
        let v = f.vel;
        let speed = v[0].hypot(v[1]);
        let said = state::gait_of(f.flags);
        let moving = said > 0 || speed > if self.walking { 0.3 } else { 0.5 };
        let off = distance(here, f.pos);
        let stuck = self.stuck.due(now, off);
        if stuck {
            self.snaps += 1;
            game::note(&format!("body: held up {off:.1} m away, put with them"));
        }
        let at_once = stuck || off > 6.0 + speed;
        if at_once {
            place(self, f.pos, f.vel);
            self.go = None;
        }
        if moving {
            let gait = if said > 0 { said } else { crate::motion::gait(speed, if self.walking { self.mirror.2 } else { 0.0 }).round().clamp(1.0, 3.0) as u8 };
            let travel = if speed > 0.2 { (-v[0]).atan2(v[1]) } else { f.heading };
            let dir = [-travel.sin(), travel.cos()];
            let lead = 0.12 + 0.025 * speed;
            let from = [f.pos[0] + v[0] * lead, f.pos[1] + v[1] * lead, f.pos[2]];
            let renew = match self.go {
                None => true,
                Some((at, start, was_dir, was_gait)) => {
                    let side = ((here[0] - start[0]) * was_dir.cos() + (here[1] - start[1]) * was_dir.sin()).abs();
                    let gone = distance(here, start);
                    now - at > 133.0 && (gait != was_gait || wrap(travel - was_dir).abs() > 0.175 || side > 1.5 || gone > 20.0)
                }
            };
            if renew {
                let to = [from[0] + dir[0] * 40.0, from[1] + dir[1] * 40.0, from[2]];
                if game::go_straight(e, to, f32::from(gait)) {
                    if self.go.is_none_or(|g| g.3 != gait) {
                        game::note(&format!("body: walking straight, gait {gait} at {speed:.1} m/s"));
                    }
                    self.go = Some((now, from, travel, gait));
                }
            }
            let blend = if speed < 1.5 { speed / 1.5 } else if speed < 5.0 { 1.0 + (speed - 1.5) / 3.5 } else { (2.0 + (speed - 5.0) / 2.0).min(3.0) };
            let behind = (f.pos[0] - here[0]) * dir[0] + (f.pos[1] - here[1]) * dir[1];
            let rate = if gait == 3 && behind > 0.8 { 1.15 } else { 1.0 };
            let heading = if wrap(f.heading - travel).abs() < 1.05 { f.heading } else { travel };
            game::steer(e, heading, blend.max(1.0), rate);
            let turn = wrap(heading - game::heading(e));
            if turn.abs() > 0.05 {
                let most = 12.57 * dt.clamp(0.0, 0.1).max(0.1);
                game::face(e, game::heading(e) + turn.clamp(-most, most));
            }
            if !at_once && off > 0.18 && game::still(e) {
                let step = (off * 0.14 * (dt * 60.0).clamp(0.25, 2.0)).min(8.0 * dt.clamp(0.0, 0.1));
                let to = [here[0] + (f.pos[0] - here[0]) / off * step, here[1] + (f.pos[1] - here[1]) / off * step, f.pos[2]];
                place(self, to, [0.0; 3]);
            } else if !at_once {
                crate::exact::unwant();
            }
            self.mirror = (now, heading, f32::from(gait));
            (self.walking, self.settled, self.doing) = (true, false, "walking straight, mirrored");
        } else {
            if !self.settled {
                game::note("body mirrored: standing");
                game::steer(e, f.heading, 0.0, 1.0);
                game::stand(e);
                self.turning_since = now;
                self.go = None;
            }
            place(self, f.pos, [0.0; 3]);
            // Turning on the spot as FasterMP does: the wanted heading first, the game's own turn after a
            // moment, and set outright only if that hasn't done it.
            let off_by = wrap(f.heading - game::heading(e)).abs();
            if off_by > 0.35 {
                let waited = now - self.turning_since;
                game::steer(e, f.heading, 0.0, 1.0);
                if waited > 400.0 {
                    game::face(e, f.heading);
                } else if waited > 170.0 && self.turn_asked < self.turning_since {
                    game::achieve_heading(e, f.heading);
                    self.turn_asked = now;
                }
            } else {
                self.turning_since = now;
            }
            (self.walking, self.settled, self.doing) = (false, true, "standing, mirrored");
        }
    }

    fn put(&mut self, e: Entity, pos: [f32; 3]) -> bool {
        if !game::still(e) || game::down(e) {
            return false;
        }
        match self.exact.as_ref().map(|x| x.place(e, pos)) {
            Some(Ok(true)) => true,
            Some(Err(())) => {
                self.exact = None;
                game::note("exact friend position: the game refused a move, switched off");
                false
            }
            _ => false,
        }
    }
}

#[derive(Default)]
struct Stuck(Option<(f64, f32)>);

impl Stuck {
    const FAR: f32 = 1.5;
    const WAIT_MS: f64 = 700.0;

    fn due(&mut self, now: f64, off: f32) -> bool {
        if off <= Self::FAR {
            self.0 = None;
            return false;
        }
        let (since, least) = self.0.get_or_insert((now, off));
        if off < *least - 0.3 {
            (*since, *least) = (now, off);
        }
        let due = now - *since > Self::WAIT_MS;
        if due {
            self.0 = None;
        }
        due
    }
}

fn unseen(e: Entity, on: bool) {
    game::show(e, !on);
    if game::exists("FREEZE_ENTITY_POSITION") {
        game::call("FREEZE_ENTITY_POSITION", &[e.lo, e.hi, on.into()]);
    }
}

#[cfg(test)]
mod tests {
    use super::Stuck;

    #[test]
    fn only_a_body_that_gets_no_closer_is_put_there() {
        let run = |off: &dyn Fn(f64) -> f32| {
            let mut s = Stuck::default();
            (0..200).map(|i| f64::from(i) * 16.0).find(|t| s.due(*t, off(*t)))
        };
        assert!(run(&|_| 3.0).is_some_and(|t| t < 800.0), "against a wall");
        assert!(run(&|t| 2.0 + t as f32 * 0.004).is_some(), "left behind");
        assert!(run(&|t| (6.0 - t as f32 * 0.002).max(0.2)).is_none(), "catching up");
        assert!(run(&|_| 1.4).is_none(), "near enough");
    }
}
