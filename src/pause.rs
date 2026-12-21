use crate::motion::distance;

pub const REST_MS: f64 = 1500.0;
const JUMP_M: f32 = 35.0;

pub struct Pause {
    away: bool,
    until: f64,
    last: Option<[f32; 3]>,
}

impl Default for Pause {
    fn default() -> Pause {
        Pause { away: true, until: 0.0, last: None }
    }
}

impl Pause {
    pub fn look(&mut self, now: f64, here: Option<[f32; 3]>, switching: bool) -> Option<&'static str> {
        let was = self.on(now);
        let Some(p) = here.filter(|_| !switching) else {
            (self.away, self.until, self.last) = (true, now + REST_MS, None);
            return (!was).then_some(if here.is_some() { "switching character" } else { "loading or a dark screen" });
        };
        self.away = false;
        let jumped = self.last.replace(p).is_some_and(|l| distance(l, p) > JUMP_M);
        if jumped {
            self.until = now + REST_MS;
        }
        (jumped && !was).then_some("somewhere else at once")
    }

    pub fn on(&self, now: f64) -> bool {
        self.away || now < self.until
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Option<[f32; 3]> = Some([100.0, 0.0, 5.0]);

    #[test]
    fn nothing_is_touched_until_a_while_after_loading() {
        let mut p = Pause::default();
        assert!(p.on(1e9), "not before the world was seen");
        p.look(1000.0, None, false);
        assert_eq!(p.look(5000.0, None, false), None, "told once, and the start isn't told");
        p.look(5016.0, HERE, false);
        assert!(p.on(6400.0) && !p.on(6600.0));
        assert_eq!(p.look(9000.0, None, false), Some("loading or a dark screen"));
        assert_eq!(p.look(9016.0, None, false), None);
        assert!(p.on(1e9), "as long as it is dark");
    }

    #[test]
    fn a_jump_and_a_switch_pause_but_driving_does_not() {
        let mut p = Pause::default();
        p.look(0.0, None, false);
        let mut at = [0.0, 0.0, 0.0];
        for i in 0..100 {
            at[0] += 5.0;
            assert_eq!(p.look(f64::from(i) * 50.0, Some(at), false), None);
        }
        assert!(!p.on(5000.0));
        at[1] += 300.0;
        assert_eq!(p.look(5000.0, Some(at), false), Some("somewhere else at once"));
        assert_eq!(p.look(5016.0, Some(at), false), None);
        assert!(p.on(6400.0) && !p.on(6600.0));
        assert_eq!(p.look(7000.0, Some(at), true), Some("switching character"));
        assert_eq!(p.look(7016.0, HERE, false), None);
        assert!(p.on(8400.0) && !p.on(8600.0));
    }
}
