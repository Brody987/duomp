use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

#[derive(Clone, Copy)]
pub enum Part {
    Cars,
    People,
    Others,
    Doors,
    Rest,
}
const NAMES: [&str; 5] = ["cars", "people", "others", "doors", "rest"];

struct Spent {
    part: Part,
    since: Option<Instant>,
    frame: [f32; 5],
    mean: [f32; 5],
    most: f32,
}
static SPENT: Mutex<Spent> = Mutex::new(Spent { part: Part::Rest, since: None, frame: [0.0; 5], mean: [0.0; 5], most: 0.0 });

fn spent() -> MutexGuard<'static, Spent> {
    SPENT.lock().unwrap_or_else(|e| e.into_inner())
}

impl Spent {
    fn on(&mut self, part: Part, now: Instant) {
        if let Some(since) = self.since.replace(now) {
            self.frame[self.part as usize] += now.saturating_duration_since(since).as_secs_f32() * 1e6;
        }
        self.part = part;
    }

    fn end(&mut self, now: Instant) {
        self.on(Part::Rest, now);
        self.since = None;
    }

    fn next(&mut self) {
        let frame = std::mem::take(&mut self.frame);
        self.most = self.most.max(frame.iter().sum());
        for (m, f) in self.mean.iter_mut().zip(frame) {
            *m += (f - *m) * 0.05;
        }
    }

    fn line(&self) -> String {
        let parts: Vec<String> = NAMES.iter().zip(self.mean).map(|(n, m)| format!("{n} {m:.0}")).collect();
        format!("{:.0} us a frame ({}), most {:.0}", self.mean.iter().sum::<f32>(), parts.join(", "), self.most)
    }
}

pub fn on(part: Part) {
    spent().on(part, Instant::now());
}
pub fn end() {
    spent().end(Instant::now());
}
pub fn next() {
    spent().next();
}
pub fn line() -> String {
    spent().line()
}
pub fn told() {
    spent().most = 0.0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn every_round_of_a_frame_counts_and_the_game_between_them_doesnt() {
        let began = Instant::now();
        let at = |us: u64| began + Duration::from_micros(us);
        let mut s = Spent { part: Part::Rest, since: None, frame: [0.0; 5], mean: [0.0; 5], most: 0.0 };
        s.on(Part::Rest, at(0));
        s.on(Part::Cars, at(100));
        s.on(Part::People, at(400));
        s.end(at(450));
        s.on(Part::Rest, at(1450));
        s.on(Part::Cars, at(1460));
        s.end(at(1500));
        assert_eq!(s.frame.map(f32::round), [340.0, 50.0, 0.0, 0.0, 110.0]);
        s.next();
        assert_eq!((s.most.round(), s.mean[0].round(), s.frame), (500.0, 17.0, [0.0; 5]));
        assert!(s.line().contains("cars 17, people 2") && s.line().ends_with("most 500"), "{}", s.line());
    }
}
