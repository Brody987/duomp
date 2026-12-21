use crate::cars::Wheels;
use crate::game::{self, Align, DRIVER, Entity};

pub const TAG: u8 = 21;
pub const LAPS: u8 = 3;
/// The oval of Gellhorn Raceway, start line first, about 1.2 km round (the user wanted one set loop,
/// 2026-12-21). The points are FasterMP's, driven there by them (apps/sixm-server/resources/race/
/// races.luau, GPL-3.0-or-later): of its long route, the six on the raceway itself.
const OVAL: [[f32; 3]; 6] = [
    [-6720.85, 2212.74, 17.94],
    [-6818.67, 2097.52, 17.92],
    [-6937.61, 2080.54, 17.92],
    [-6910.36, 2238.68, 17.92],
    [-6687.36, 2504.31, 17.92],
    [-6574.38, 2390.24, 17.92],
];
const HIT: f32 = 22.0;
const LEAD_MS: f64 = 30_000.0;
const LATE_MOST_MS: f64 = 60_000.0;
const SEND_MS: f64 = 300.0;
const RESULTS_MS: f64 = 12_000.0;
const WAIT_MOST_MS: f64 = 180_000.0;
const GONE_MS: f64 = 15_000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: u32,
    pub model: u64,
    pub laps: u8,
    pub points: Vec<[f32; 3]>,
}

impl Track {
    fn total(&self) -> u16 {
        u16::from(self.laps) * self.points.len() as u16
    }
    fn next(&self, passed: u16) -> [f32; 3] {
        self.points[(passed as usize + 1) % self.points.len()]
    }
    fn grid(&self, slot: u8) -> ([f32; 3], f32) {
        let (a, b) = (self.points[0], self.points[1]);
        let heading = heading_to(a, b);
        let (fx, fy) = (-heading.sin(), heading.cos());
        let side = if slot % 2 == 0 { -2.6 } else { 2.6 };
        let back = 8.0 + 7.0 * f32::from(slot / 2);
        ([a[0] - fx * back + fy * side, a[1] - fy * back - fx * side, a[2] + 0.5], heading)
    }
}

fn heading_to(a: [f32; 3], b: [f32; 3]) -> f32 {
    (-(b[0] - a[0])).atan2(b[1] - a[1])
}

fn distance2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Progress {
    passed: u16,
    done: Option<u32>,
}

enum Heard {
    Track(Track, u32),
    Progress(u32, Progress),
    Stop(u32),
}

fn encode_track(t: &Track, left_ms: u32) -> Vec<u8> {
    let mut b = vec![TAG, 1];
    b.extend(t.id.to_le_bytes());
    b.extend(t.model.to_le_bytes());
    b.push(t.laps);
    b.extend(left_ms.to_le_bytes());
    b.push(t.points.len() as u8);
    t.points.iter().flatten().for_each(|v| b.extend(v.to_le_bytes()));
    b
}

fn encode_progress(id: u32, p: Progress) -> Vec<u8> {
    let mut b = vec![TAG, 2];
    b.extend(id.to_le_bytes());
    b.extend(p.passed.to_le_bytes());
    b.extend(p.done.unwrap_or(0).to_le_bytes());
    b
}

fn encode_stop(id: u32) -> Vec<u8> {
    let mut b = vec![TAG, 3];
    b.extend(id.to_le_bytes());
    b
}

fn decode(p: &[u8]) -> Option<Heard> {
    let mut r = p.strip_prefix(&[TAG])?;
    let mut take = |n: usize| -> Option<&[u8]> {
        let (a, b) = r.split_at_checked(n)?;
        r = b;
        Some(a)
    };
    let u32_ = |b: &[u8]| u32::from_le_bytes(b.try_into().unwrap_or_default());
    match take(1)?[0] {
        1 => {
            let id = u32_(take(4)?);
            let model = u64::from_le_bytes(take(8)?.try_into().ok()?);
            let laps = take(1)?[0];
            let left = u32_(take(4)?);
            let n = take(1)?[0] as usize;
            if !(2..=32).contains(&n) || !(1..=9).contains(&laps) || left > 60_000 {
                return None;
            }
            let mut points = Vec::with_capacity(n);
            for _ in 0..n {
                let raw = take(12)?;
                let v: [f32; 3] = std::array::from_fn(|i| f32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap_or_default()));
                if !v.iter().all(|c| c.abs() <= 50_000.0) {
                    return None;
                }
                points.push(v);
            }
            Some(Heard::Track(Track { id, model, laps, points }, left))
        }
        2 => {
            let id = u32_(take(4)?);
            let passed = u16::from_le_bytes(take(2)?.try_into().ok()?);
            let done = u32_(take(4)?);
            Some(Heard::Progress(id, Progress { passed, done: (done > 0).then_some(done) }))
        }
        3 => Some(Heard::Stop(u32_(take(4)?))),
        _ => None,
    }
}

fn standings(all: &mut [(String, Progress)]) {
    all.sort_by(|a, b| match (a.1.done, b.1.done) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.1.passed.cmp(&a.1.passed),
    });
}

fn clock(ms: u32) -> String {
    format!("{}:{:02}.{:02}", ms / 60_000, ms / 1000 % 60, ms % 1000 / 10)
}

#[derive(Default)]
pub struct Race {
    pub start_asked: bool,
    pub stop_asked: bool,
    track: Option<Track>,
    starter: bool,
    slot: u8,
    go_at: f64,
    wheels: Wheels,
    car: Option<Entity>,
    going: Option<f64>,
    there: Option<f64>,
    ground_at: f64,
    seated: f64,
    held: bool,
    off: bool,
    mine: Progress,
    finished_at: f64,
    theirs: Option<(Progress, f64)>,
    over_at: Option<f64>,
    blip: Option<(i32, u16)>,
    sent_at: f64,
    ended: Vec<u32>,
    inbox: Vec<Heard>,
    old_blips: Vec<i32>,
    beam: Option<(Option<i32>, u16)>,
    old_beams: Vec<i32>,
}

impl Race {
    pub fn on(&self) -> bool {
        self.track.is_some()
    }

    pub fn hear(&mut self, p: &[u8]) -> bool {
        if p.first() != Some(&TAG) {
            return false;
        }
        if let Some(h) = decode(p).filter(|_| self.inbox.len() < 32) {
            self.inbox.push(h);
        }
        true
    }

    pub fn run(&mut self, now: f64, me: Entity, friend_here: bool) -> (Vec<Vec<u8>>, Option<String>) {
        let mut out = Vec::new();
        let mut say = None;
        self.old_blips.retain(|b| !game::remove_blip(*b));
        self.old_beams.retain(|b| !game::remove_checkpoint(*b));
        for h in std::mem::take(&mut self.inbox) {
            match h {
                Heard::Track(t, left) if self.track.is_none() && !self.ended.contains(&t.id) => {
                    game::note(&format!("race: joined race {:08x}, {} checkpoints, car {:016X}, green in {left} ms", t.id, t.points.len(), t.model));
                    say = Some("Your friend started a race: 3 laps at Gellhorn Raceway".into());
                    self.begin(t, false, 1, now + f64::from(left));
                }
                Heard::Track(..) => {}
                Heard::Progress(id, p) if self.track.as_ref().is_some_and(|t| t.id == id) => self.theirs = Some((p, now)),
                Heard::Progress(..) => {}
                Heard::Stop(id) if self.track.as_ref().is_some_and(|t| t.id == id) => {
                    say = Some("Your friend stopped the race".into());
                    self.end("stopped by the other player");
                }
                Heard::Stop(_) => {}
            }
        }
        if std::mem::take(&mut self.stop_asked) {
            if let Some(t) = &self.track {
                out.push(encode_stop(t.id));
                say = Some("Race stopped".into());
                self.end("stopped from the menu");
            }
        }
        if std::mem::take(&mut self.start_asked) && self.track.is_none() {
            match make_track(me) {
                Ok(t) => {
                    game::note(&format!("race: started race {:08x}: {} checkpoints, car {:016X}", t.id, t.points.len(), t.model));
                    say = Some("Race at Gellhorn Raceway in 30 seconds: 3 laps".into());
                    self.begin(t, true, 0, now + LEAD_MS);
                }
                Err(why) => {
                    game::note(&format!("race: not started: {why}"));
                    say = Some(why.into());
                }
            }
        }
        let Some(t) = self.track.clone() else { return (out, say) };
        let here = game::position(me);
        if !self.off {
            self.prepare(now, me, here, &t);
            if now >= self.go_at && self.held {
                self.off = true;
                game::note(&format!("race: green light, {:.1} s after it was due", (now - self.go_at) / 1000.0));
            } else if now > self.go_at + LATE_MOST_MS {
                self.end("never got into the race car");
                return (out, Some("Couldn't get you to the race, sorry".into()));
            }
        } else if self.mine.done.is_none() && self.mine.passed < t.total() && distance2(here, t.next(self.mine.passed)) < HIT {
            self.mine.passed += 1;
            let k = t.points.len() as u16;
            game::note(&format!("race: checkpoint {} of {}", self.mine.passed, t.total()));
            if self.mine.passed == t.total() {
                let ms = (now - self.go_at) as u32;
                self.mine.done = Some(ms);
                self.finished_at = now;
                game::note(&format!("race: finished in {}", clock(ms)));
                say = Some(format!("Finished! {}", clock(ms)));
            } else if self.mine.passed % k == 0 {
                say = Some(format!("Lap {} of {}", self.mine.passed / k + 1, t.laps));
            }
        }
        self.mark(&t);
        let theirs = self.theirs.filter(|(_, at)| friend_here && now - at < GONE_MS).map(|(p, _)| p);
        if self.over_at.is_none() && self.mine.done.is_some() && (theirs.is_none_or(|p| p.done.is_some()) || now - self.finished_at > WAIT_MOST_MS) {
            self.over_at = Some(now);
            say = Some("Race over".into());
            game::note("race: over");
        }
        if self.over_at.is_some_and(|at| now - at > RESULTS_MS) {
            self.end("results shown");
            return (out, say);
        }
        if now - self.sent_at >= SEND_MS {
            self.sent_at = now;
            out.push(encode_progress(t.id, self.mine));
            if self.starter && now < self.go_at {
                out.push(encode_track(&t, (self.go_at - now) as u32));
            }
        }
        (out, say)
    }

    fn begin(&mut self, t: Track, starter: bool, slot: u8, go_at: f64) {
        self.end("");
        (self.track, self.starter, self.slot, self.go_at) = (Some(t), starter, slot, go_at);
    }

    pub fn world_gone(&mut self) {
        (self.blip, self.beam) = (None, None);
        self.old_blips.clear();
        self.old_beams.clear();
        if self.on() {
            self.end("the game loaded");
        }
    }

    pub fn leave(&mut self) {
        if self.on() {
            self.end("left the game");
        }
    }

    fn end(&mut self, why: &str) {
        if let Some((b, _)) = self.blip.take() {
            self.old_blips.push(b);
        }
        if let Some(t) = self.track.take() {
            self.ended.push(t.id);
            game::note(&format!("race: ended ({why})"));
        }
        if let Some((Some(b), _)) = self.beam.take() {
            self.old_beams.push(b);
        }
        let (ended, old_blips, old_beams) = (std::mem::take(&mut self.ended), std::mem::take(&mut self.old_blips), std::mem::take(&mut self.old_beams));
        *self = Race { ended, old_blips, old_beams, ..Race::default() };
    }

    fn prepare(&mut self, now: f64, me: Entity, here: [f32; 3], t: &Track) {
        let (spot, heading) = t.grid(self.slot);
        let riding = game::ride(me).map(|r| r.0);
        if riding.is_some() && riding == self.car {
            game::push(riding.unwrap_or_default(), [0.0; 3]);
            self.held = true;
            return;
        }
        self.held = false;
        let out = if self.slot % 2 == 0 { -4.0 } else { 4.0 };
        let by = [spot[0] + heading.cos() * out, spot[1] + heading.sin() * out, spot[2] + 0.5];
        if now - self.ground_at > 300.0 {
            self.ground_at = now;
            game::load_ground(by);
        }
        let Some(there) = self.there else {
            if distance2(here, by) < 30.0 {
                self.there = Some(now);
                game::note("race: at the grid");
            } else if self.going.is_none_or(|at| now - at > 2500.0) && game::steady(me) {
                self.going = Some(now);
                if riding.is_some() { game::get_out_now(me) } else { game::place(me, by) }
            }
            return;
        };
        if riding.is_none() && here[2] < by[2] - 2.5 && game::steady(me) {
            game::place(me, by);
            return;
        }
        match self.car.filter(|c| game::alive(*c)) {
            None if now - there > 1500.0 && game::road_there(me) => {
                self.wheels.make(now, t.model, spot, heading);
                if let Some(c) = self.wheels.entity {
                    game::note(&format!("race: car made at {:.0} {:.0}", spot[0], spot[1]));
                    game::face(c, heading);
                    (self.car, self.seated) = (Some(c), now - 1000.0);
                }
            }
            Some(c) if now - self.seated > 2000.0 && game::steady(me) => {
                self.seated = now;
                game::sit(me, c, DRIVER);
            }
            _ => {}
        }
    }

    fn light(&mut self, t: &Track, want: Option<u16>) {
        if self.beam.map(|b| b.1) == want {
            return;
        }
        if let Some((Some(b), _)) = self.beam.take() {
            self.old_beams.push(b);
        }
        if let Some(passed) = want.filter(|_| game::owns_things()) {
            let last = passed + 1 == t.total();
            let made = game::add_checkpoint(t.next(passed), last);
            game::note(&format!("race: beam {} of {}{}: {}", passed + 1, t.total(), if last { ", the finish" } else { "" }, made.map_or("refused by the game".into(), |m| format!("number {m}"))));
            self.beam = Some((made, passed));
        }
    }

    fn mark(&mut self, t: &Track) {
        let want = (self.mine.done.is_none()).then_some(self.mine.passed);
        self.light(t, want);
        if self.blip.map(|b| b.1) == want {
            return;
        }
        if let Some((b, _)) = self.blip.take() {
            self.old_blips.push(b);
        }
        if let Some(passed) = want {
            if !game::owns_things() || !game::exists("BLIP_ADD_FOR_COORDS") {
                return;
            }
            let p = t.next(passed);
            let b = game::call("BLIP_ADD_FOR_COORDS", &[game::hash("BLIP_STYLE_OBJECTIVE") & 0xFFFF_FFFF, game::xy(p), game::f(p[2])])[0] as i32;
            if !matches!(b, 0 | -1) {
                self.blip = Some((b, passed));
            }
        }
    }

    pub fn draw(&self, now: f64, me: &str, friend: Option<&str>, menu_open: bool) {
        let Some(t) = &self.track else { return };
        if now < self.go_at {
            let left = ((self.go_at - now) / 1000.0).ceil() as u32;
            if left <= 3 {
                game::text(&left.to_string(), 0.5, 0.3, 0.9, 0xFFD2_3CFF, Align::Centre);
            } else {
                game::text(&format!("Race starts in {left}"), 0.5, 0.12, 0.5, 0xFFFF_FFFF, Align::Centre);
            }
        } else if !self.off {
            game::text("Getting you to the race...", 0.5, 0.12, 0.5, 0xFFFF_FFFF, Align::Centre);
        } else if now - self.go_at < 1200.0 {
            game::text("GO!", 0.5, 0.3, 0.9, 0x5AFF_5AFF, Align::Centre);
        }
        if menu_open {
            return;
        }
        let k = t.points.len() as u16;
        let lap = |p: Progress| (p.passed / k + 1).min(u16::from(t.laps));
        let mut all = vec![(me.to_string(), self.mine)];
        if let (Some(name), Some((p, _))) = (friend, self.theirs) {
            all.push((name.to_string(), p));
        }
        standings(&mut all);
        let mut lines = vec![if self.over_at.is_some() {
            "RACE OVER".to_string()
        } else if self.mine.done.is_some() {
            "Finished: waiting for the others".to_string()
        } else {
            format!("Lap {}/{}   checkpoint {}/{}", lap(self.mine), t.laps, self.mine.passed % k + 1, k)
        }];
        for (i, (name, p)) in all.iter().enumerate() {
            let how = p.done.map_or(format!("lap {}/{}", lap(*p), t.laps), clock);
            lines.push(format!("{}. {}   {how}", i + 1, name));
        }
        let (x, y, row) = (0.015, 0.30, 0.027);
        game::rect(x, y, 0.2, 0.012 + row * lines.len() as f32, 0x0000_00A0);
        for (i, l) in lines.iter().enumerate() {
            let colour = if i == 0 { 0xFFD2_3CFF } else { 0xFFFF_FFFF };
            game::text(l, x + 0.006, y + 0.004 + row * i as f32, 0.34, colour, Align::Left);
        }
    }
}

fn make_track(me: Entity) -> Result<Track, &'static str> {
    let here = game::position(me);
    let model = match game::ride(me) {
        Some((c, _)) => game::model(c),
        None => game::vehicles().into_iter().filter(|c| game::alive(*c)).min_by(|a, b| {
            distance2(game::position(*a), here).total_cmp(&distance2(game::position(*b), here))
        }).map_or(0, game::model),
    };
    if model == 0 || !game::vehicle_model(model) {
        return Err("Race: get in a car first, everyone gets that car");
    }
    let id = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis()) as u32) | 1;
    Ok(Track { id, model, laps: LAPS, points: OVAL.to_vec() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oval_is_one_loop_all_turning_one_way() {
        let n = OVAL.len();
        let way = |i: usize| heading_to(OVAL[i % n], OVAL[(i + 1) % n]);
        let turns: Vec<f32> = (0..n).map(|i| crate::motion::wrap(way(i + 1) - way(i))).collect();
        assert!(turns.iter().all(|t| *t < 0.0), "{turns:?}");
        assert!((turns.iter().sum::<f32>() + std::f32::consts::TAU).abs() < 0.01, "{turns:?}");
        (0..n).for_each(|i| assert!(distance2(OVAL[i], OVAL[(i + 1) % n]) > HIT * 4.0));
    }

    #[test]
    fn messages_round_trip_and_junk_is_refused() {
        let t = Track { id: 7, model: 0x1234_5678_9ABC_DEF0, laps: 3, points: vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]] };
        match decode(&encode_track(&t, 9000)) {
            Some(Heard::Track(u, 9000)) => assert_eq!(u, t),
            _ => panic!("track"),
        }
        match decode(&encode_progress(7, Progress { passed: 5, done: Some(61_000) })) {
            Some(Heard::Progress(7, p)) => assert_eq!(p, Progress { passed: 5, done: Some(61_000) }),
            _ => panic!("progress"),
        }
        assert!(matches!(decode(&encode_stop(7)), Some(Heard::Stop(7))));
        assert!(decode(&[TAG, 1, 0, 0]).is_none());
        let mut bad = encode_track(&t, 9000);
        bad.truncate(bad.len() - 2);
        assert!(decode(&bad).is_none());
    }

    #[test]
    fn grid_spots_are_behind_the_line_side_by_side() {
        let t = Track { id: 1, model: 1, laps: 3, points: vec![[0.0, 0.0, 0.0], [0.0, 100.0, 0.0], [100.0, 100.0, 0.0]] };
        let (a, h) = t.grid(0);
        let (b, _) = t.grid(1);
        assert!(a[1] < -5.0 && b[1] < -5.0, "behind: {a:?} {b:?}");
        assert!((distance2(a, b) - 5.2).abs() < 0.01);
        assert!(crate::motion::wrap(h - heading_to([0.0; 3], [0.0, 100.0, 0.0])).abs() < 1e-4);
    }

    #[test]
    fn checkpoints_go_round_and_finish_on_the_line() {
        let t = Track { id: 1, model: 1, laps: 3, points: vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]] };
        assert_eq!(t.total(), 12);
        assert_eq!(t.next(0), [1.0, 0.0, 0.0]);
        assert_eq!(t.next(3), [0.0; 3]);
        assert_eq!(t.next(11), [0.0; 3]);
    }

    #[test]
    fn standings_put_the_finished_first_by_time() {
        let mut all = vec![
            ("a".to_string(), Progress { passed: 10, done: None }),
            ("b".to_string(), Progress { passed: 24, done: Some(90_000) }),
            ("c".to_string(), Progress { passed: 24, done: Some(80_000) }),
            ("d".to_string(), Progress { passed: 12, done: None }),
        ];
        standings(&mut all);
        assert_eq!(all.iter().map(|a| a.0.as_str()).collect::<String>(), "cbda");
        assert_eq!(clock(83_456), "1:23.45");
    }
}
