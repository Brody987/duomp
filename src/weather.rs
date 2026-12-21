use crate::game;

const TAG: [u8; 2] = [4, 2];
const SEND_MS: f64 = 1000.0;
const STEP_MS: f64 = 100.0;
const SILENCE_MS: f64 = 20_000.0;
const PACE: f32 = 0.1;
const END: f32 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sky {
    from: u32,
    to: u32,
    blend: f32,
}

impl Sky {
    fn good(&self) -> bool {
        self.from != 0 && self.to != 0 && (0.0..=1.0).contains(&self.blend)
    }

    fn single(&self) -> Option<u32> {
        if self.from == self.to || self.blend <= END {
            Some(self.from)
        } else {
            (self.blend >= 1.0 - END).then_some(self.to)
        }
    }

    fn encode(&self) -> Vec<u8> {
        [&TAG[..], &self.from.to_le_bytes(), &self.to.to_le_bytes(), &self.blend.to_le_bytes()].concat()
    }

    fn decode(b: &[u8]) -> Option<Sky> {
        let b: &[u8; 14] = b.try_into().ok()?;
        let at = |i: usize| [b[i], b[i + 1], b[i + 2], b[i + 3]];
        let s = Sky { from: u32::from_le_bytes(at(2)), to: u32::from_le_bytes(at(6)), blend: f32::from_le_bytes(at(10)) };
        (b[..2] == TAG && s.good()).then_some(s)
    }
}

fn step(shown: Sky, want: Sky, most: f32) -> Sky {
    let mut s = shown;
    if s.from != s.to && (s.from, s.to) == (want.to, want.from) {
        s = Sky { from: want.from, to: want.to, blend: 1.0 - s.blend };
    }
    if (s.from, s.to) != (want.from, want.to)
        && let Some(now) = s.single()
    {
        s = if now == want.from {
            Sky { blend: 0.0, ..want }
        } else if now == want.to {
            Sky { blend: 1.0, ..want }
        } else {
            Sky { from: now, to: if want.blend < 0.5 { want.from } else { want.to }, blend: 0.0 }
        };
    }
    let ours = |w: u32| w == want.from || w == want.to;
    let goal = if (s.from, s.to) == (want.from, want.to) {
        want.blend
    } else if ours(s.to) || (!ours(s.from) && s.blend >= 0.5) {
        1.0
    } else {
        0.0
    };
    s.blend = (s.blend + (goal - s.blend).clamp(-most, most)).clamp(0.0, 1.0);
    s
}

fn able() -> bool {
    game::exists("GET_CURR_WEATHER_STATE") && game::exists("SET_CURR_WEATHER_STATE")
}

fn read() -> Option<Sky> {
    let mut out = [0u64; 3];
    let at = out.each_mut().map(|v| v as *mut u64 as u64);
    game::call("GET_CURR_WEATHER_STATE", &at);
    let s = Sky { from: out[0] as u32, to: out[1] as u32, blend: game::unf(out[2]) };
    s.good().then_some(s)
}

fn set(s: Sky) {
    game::call("SET_CURR_WEATHER_STATE", &[s.from.into(), s.to.into(), game::f(s.blend), 1]);
}

#[derive(Default)]
pub struct Weather {
    sent_at: Option<f64>,
    heard: Option<(f64, Sky)>,
    shown: Option<Sky>,
    stepped_at: f64,
    read_at: f64,
    holding: bool,
}

impl Weather {
    pub fn outgoing(&mut self, now: f64) -> Option<Vec<u8>> {
        if self.sent_at.is_some_and(|t| now - t < SEND_MS) || !able() {
            return None;
        }
        self.sent_at = Some(now);
        read().map(|s| s.encode())
    }

    pub fn hear(&mut self, now: f64, packet: &[u8]) -> bool {
        if !packet.starts_with(&TAG) {
            return false;
        }
        if let Some(s) = Sky::decode(packet) {
            self.heard = Some((now, s));
        }
        true
    }

    fn wanted(&self, now: f64, follow: bool) -> Option<Sky> {
        self.heard.filter(|(at, _)| follow && now - at < SILENCE_MS).map(|(_, s)| s)
    }

    pub fn run(&mut self, now: f64, follow: bool) {
        let Some(want) = self.wanted(now, follow) else { return self.give_back() };
        let since = now - self.stepped_at;
        if since < STEP_MS || !able() {
            return;
        }
        self.stepped_at = now;
        if self.shown.is_none() || now - self.read_at > 1000.0 {
            self.read_at = now;
            self.shown = read();
        }
        let Some(shown) = self.shown else { return };
        let next = step(shown, want, PACE * (since.min(500.0) / 1000.0) as f32);
        if next != shown {
            set(next);
            (self.shown, self.holding) = (Some(next), true);
        }
    }

    fn give_back(&mut self) {
        self.shown = None;
        if std::mem::take(&mut self.holding) {
            for n in ["CLEAR_OVERRIDE_WEATHER", "CLEAR_WEATHER_TYPE_PERSIST"] {
                if game::exists(n) {
                    game::call(n, &[]);
                }
            }
        }
    }

    pub fn stop(&mut self) {
        self.give_back();
        *self = Weather::default();
    }

    pub fn status(&self) -> String {
        let show = |s: Option<Sky>| s.map_or("-".into(), |s| format!("{:08X}>{:08X} {:.2}", s.from, s.to, s.blend));
        format!("weather: here {}  host {}", show(self.shown), show(self.heard.map(|h| h.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sky(from: u32, to: u32, blend: f32) -> Sky {
        Sky { from, to, blend }
    }

    fn look(s: Sky) -> [f32; 5] {
        let mut l = [0.0; 5];
        l[s.from as usize] += 1.0 - s.blend;
        l[s.to as usize] += s.blend;
        l
    }

    #[test]
    fn any_weather_becomes_any_other_without_a_visible_jump() {
        let mut all = Vec::new();
        for (a, b) in (1..5).flat_map(|a| (1..5).map(move |b| (a, b))) {
            all.extend([0.0, 0.3, 0.5, 0.8, 1.0].map(|x| sky(a, b, x)));
        }
        for &start in &all {
            for &want in &all {
                let (mut s, mut steps) = (start, 0);
                while s != want {
                    let next = step(s, want, 0.01);
                    let moved: f32 = look(s).iter().zip(look(next)).map(|(a, b)| (a - b).abs()).sum();
                    assert!(moved < 0.025, "{s:?} to {next:?} for {want:?}");
                    assert!(next.good());
                    (s, steps) = (next, steps + 1);
                    assert!(steps < 400, "{start:?} never became {want:?}, stuck at {s:?}");
                }
            }
        }
    }

    #[test]
    fn the_same_weather_is_left_alone() {
        assert_eq!(step(sky(1, 2, 0.4), sky(1, 2, 0.4), 0.01), sky(1, 2, 0.4));
        assert_eq!(step(sky(1, 2, 1.0), sky(2, 3, 0.0), 0.01), sky(2, 3, 0.0));
    }

    #[test]
    fn weather_survives_the_trip_and_bad_weather_is_refused() {
        let s = sky(0x57F5_3C65, 0x5EBC_0DF0, 0.25);
        let sent = s.encode();
        assert_eq!(Sky::decode(&sent), Some(s));
        for bad in [sky(0, 2, 0.0), sky(1, 0, 0.0), sky(1, 2, f32::NAN), sky(1, 2, f32::INFINITY), sky(1, 2, -0.1), sky(1, 2, 1.1)] {
            assert_eq!(Sky::decode(&bad.encode()), None, "{bad:?}");
        }
        for cut in 0..sent.len() {
            assert_eq!(Sky::decode(&sent[..cut]), None);
        }
        assert_eq!(Sky::decode(&[sent.clone(), vec![0]].concat()), None);
    }

    #[test]
    fn it_follows_only_a_host_that_still_speaks_and_only_when_asked() {
        let mut w = Weather::default();
        let s = sky(1, 2, 0.5);
        assert_eq!(w.wanted(0.0, true), None);
        assert!(w.hear(1000.0, &s.encode()));
        assert_eq!(w.wanted(1500.0, true), Some(s));
        assert_eq!(w.wanted(1500.0, false), None);
        assert_eq!(w.wanted(1000.0 + SILENCE_MS, true), None);
        assert!(w.hear(1600.0, &[4, 2, 9]));
        assert_eq!(w.wanted(1700.0, true), Some(s));
        assert!(!w.hear(1600.0, &[4, 1]) && !w.hear(1600.0, &[]));
    }
}
