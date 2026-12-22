use crate::game::Entity;

pub struct Exact {
    base: usize,
}

#[cfg(target_env = "msvc")]
unsafe extern "C" {
    fn exact_check(base: usize) -> i32;
    fn exact_place(base: usize, who: &Entity, x: f32, y: f32, z: f32, warp: i32) -> i32;
}

// Adapted from ReVIved-MP v0.1.122, Borrowed::observe (GPL-3.0-or-later).
// Sample against the last successful placement, never the next network target.
// Use the position Body already read. Idle characters need no repeated writes.
#[derive(Default)]
pub struct Feedback {
    last: Option<(Entity, [f32; 3])>,
    checks: u64,
    putbacks: u64,
    peak: f32,
    skipped: u64,
}

impl Feedback {
    pub fn needs_write(&mut self, who: Entity, here: [f32; 3], target: [f32; 3], velocity: [f32; 3]) -> bool {
        let idle = crate::motion::distance(velocity, [0.0; 3]) < 0.03;
        if let Some((_, previous)) = self.last.take().filter(|(e, _)| *e == who) {
            self.checks += 1;
            let d = crate::motion::distance(here, previous);
            if d > 0.25 {
                self.putbacks += 1;
                self.peak = self.peak.max(d);
            }
        }
        if idle && crate::motion::distance(here, target) < 0.02 {
            self.skipped += 1;
            return false;
        }
        true
    }

    pub fn line(&self) -> String {
        format!("mirror: drift over 25 cm {}/{} peak {:.2} m, idle writes saved {}", self.putbacks, self.checks, self.peak, self.skipped)
    }
}

impl Exact {
    #[cfg(target_env = "msvc")]
    pub fn open() -> Option<Exact> {
        let (base, 0x0B06D000) = crate::boot::game()? else { return None };
        // SAFETY: boot checked the game's version and where it is loaded; the bytes are compared first.
        (unsafe { exact_check(base as usize) } == 1).then_some(Exact { base: base as usize })
    }
    #[cfg(not(target_env = "msvc"))]
    pub fn open() -> Option<Exact> {
        None
    }

    #[cfg(target_env = "msvc")]
    pub fn place(&self, e: Entity, p: [f32; 3], warp: bool) -> Result<bool, ()> {
        if !p.iter().all(|v| v.is_finite()) {
            return Ok(false);
        }
        let turn = crate::patch::step::turn();
        if !turn.clear {
            return Ok(false);
        }
        // SAFETY: `open` checked the functions; the C side looks the character up and catches faults.
        let r = crate::game::watched("exact place", || unsafe { exact_place(self.base, &e, p[0], p[1], p[2], warp.into()) }, |r| *r >= 0);
        r.filter(|r| *r >= 0).map(|r| r == 1).ok_or(())
    }
    #[cfg(not(target_env = "msvc"))]
    pub fn place(&self, _: Entity, _: [f32; 3], _: bool) -> Result<bool, ()> {
        let _ = self.base;
        Err(())
    }
}

struct Want {
    base: usize,
    who: Entity,
    pos: [f32; 3],
    vel: [f32; 3],
    at: std::time::Instant,
    done: bool,
    warp: bool,
    placed: Option<[f32; 3]>,
}

static WANT: std::sync::Mutex<Option<Want>> = std::sync::Mutex::new(None);
static BROKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static PLACED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static MISSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Exact {
    pub fn want(&self, who: Entity, pos: [f32; 3], vel: [f32; 3], here: [f32; 3], feedback: &mut Feedback) {
        let mut w = WANT.lock().unwrap_or_else(|e| e.into_inner());
        if w.as_ref().is_some_and(|w| !w.done) {
            MISSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        feedback.last = w.as_ref().and_then(|v| v.placed.map(|p| (v.who, p)));
        if !feedback.needs_write(who, here, pos, vel) {
            *w = None;
            return;
        }
        *w = Some(Want { base: self.base, who, pos, vel, at: std::time::Instant::now(), done: false, warp: crate::motion::distance(here, pos) > 1.0, placed: None });
        drop(w);
        place_wanted();
    }

    pub fn broken() -> bool {
        BROKEN.load(std::sync::atomic::Ordering::Relaxed)
    }
}

pub fn place_wanted() {
    let mut w = WANT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(want) = w.as_mut().filter(|w| !w.done && !BROKEN.load(std::sync::atomic::Ordering::Relaxed)) else { return };
    if want.at.elapsed().as_millis() > 100 || !crate::game::alive(want.who) {
        *w = None;
        return;
    }
    if !crate::game::still(want.who) || crate::game::down(want.who) {
        return;
    }
    want.done = true;
    let t = want.at.elapsed().as_secs_f32().min(0.1);
    let p: [f32; 3] = std::array::from_fn(|i| want.pos[i] + want.vel[i] * t);
    let x = Exact { base: want.base };
    match x.place(want.who, p, want.warp) {
        Ok(true) => {
            want.placed = Some(p);
            PLACED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(false) => {}
        Err(()) => BROKEN.store(true, std::sync::atomic::Ordering::Relaxed),
    }
}

pub fn unwant() {
    *WANT.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[derive(Default)]
pub struct Snap {
    since: Option<f64>,
    last: f64,
}

impl Snap {
    pub fn due(&mut self, now: f64, off: f32, speed: f32) -> bool {
        let (over, wait, every) = if speed < 0.3 {
            (0.7, if off > 1.4 { 100.0 } else { 600.0 }, 1500.0)
        } else {
            (2.5, if off > 6.0 { 100.0 } else { 300.0 }, 700.0)
        };
        if off <= over {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if now - since < wait || now - self.last < every {
            return false;
        }
        (self.since, self.last) = (None, now);
        true
    }
}

#[derive(Default)]
pub struct Gap {
    from: f64,
    sum: f32,
    most: f32,
    n: u32,
    told: (f32, f32, u32),
}

impl Gap {
    pub fn add(&mut self, now: f64, off: f32) {
        self.roll(now);
        (self.sum, self.most, self.n) = (self.sum + off, self.most.max(off), self.n + 1);
    }

    pub fn roll(&mut self, now: f64) {
        if now - self.from >= 5000.0 {
            let told = (self.sum / self.n.max(1) as f32, self.most, self.n);
            *self = Gap { from: now, told, ..Gap::default() };
        }
    }

    pub fn line(&self) -> String {
        match self.told {
            (_, _, 0) => "-".into(),
            (mean, most, n) => format!("{mean:.2}/{most:.2} ({n})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lasting_gaps_are_closed_and_passing_ones_left() {
        let count = |off: &dyn Fn(u32) -> f32, speed| {
            let mut s = Snap::default();
            (0..200).filter(|i| s.due(f64::from(*i) * 10.0, off(*i), speed)).count()
        };
        assert_eq!(count(&|_| 0.3, 0.0), 0);
        assert_eq!(count(&|_| 1.2, 1.5), 0);
        assert_eq!(count(&|i| if i % 30 < 20 { 1.0 } else { 0.1 }, 0.0), 0);
        assert_eq!(count(&|_| 0.6, 0.0), 0);
        assert!((1..=2).contains(&count(&|_| 1.0, 0.0)));
        assert!((2..=3).contains(&count(&|_| 50.0, 7.0)));
        assert_eq!(count(&|_| 2.0, 7.0), 0);
    }

    #[test]
    fn gaps_tell_the_last_five_seconds() {
        let mut g = Gap::default();
        for (t, off) in [(0.0, 1.0), (1000.0, 3.0)] {
            g.add(t, off);
        }
        assert_eq!(g.line(), "-");
        g.roll(5000.0);
        assert_eq!(g.line(), "2.00/3.00 (2)");
        g.roll(10_000.0);
        assert_eq!(g.line(), "-");
    }

    #[cfg(target_env = "msvc")]
    #[test]
    fn other_programs_are_refused() {
        let other = vec![0u8; 0x52AE200];
        // SAFETY: only reads inside the buffer.
        assert_eq!(unsafe { exact_check(other.as_ptr() as usize) }, 0);
    }
}

#[test]
fn feedback_skips_only_settled_targets_and_ignores_replaced_entities() {
    let e = Entity { lo: 5, hi: 0 };
    let mut f = Feedback::default();
    let origin = [0.0; 3];
    assert!(!f.needs_write(e, origin, origin, origin));
    assert!(f.needs_write(e, origin, origin, [1.0; 3]));
    f.last = Some((e, origin));
    assert!(f.needs_write(e, [0.5, 0.0, 0.0], origin, origin));
    assert_eq!((f.checks, f.putbacks, f.peak, f.skipped), (1, 1, 0.5, 1));
    f.last = Some((Entity::default(), origin));
    assert!(f.needs_write(e, [1.0; 3], origin, origin));
    assert_eq!(f.checks, 1);
}
