use std::collections::BTreeSet;

const PARTS: [(f64, &str); 3] =
    [(0.0, "Cover check: stand still, not in cover"), (4000.0, "Cover check: take cover now and stay there"), (12_000.0, "Cover check: leave cover and stand still")];
const END: f64 = 18_000.0;
const SETTLE: f64 = 4000.0;
const LOOK_MS: f64 = 400.0;

#[derive(Debug, PartialEq)]
pub enum Say {
    Nothing,
    Tell(&'static str),
    Done(Vec<u16>),
}

pub struct Check {
    began: f64,
    looked: f64,
    told: usize,
    out: BTreeSet<u16>,
    inside: Option<BTreeSet<u16>>,
}

impl Check {
    pub fn new(now: f64) -> Check {
        Check { began: now, looked: 0.0, told: 0, out: BTreeSet::new(), inside: None }
    }

    pub fn step(&mut self, now: f64, tasks: impl FnOnce() -> Vec<u16>) -> Say {
        let t = now - self.began;
        if t >= END {
            let inside = self.inside.take().unwrap_or_default();
            return Say::Done(inside.difference(&self.out).copied().collect());
        }
        let part = PARTS.iter().rposition(|p| t >= p.0).unwrap_or(0);
        if part >= self.told {
            self.told = part + 1;
            return Say::Tell(PARTS[part].1);
        }
        let wait = if part == 0 { 1000.0 } else { SETTLE };
        if t - PARTS[part].0 >= wait && now - self.looked >= LOOK_MS {
            self.looked = now;
            let on: BTreeSet<u16> = tasks().into_iter().collect();
            if part == 1 {
                self.inside = Some(self.inside.take().map_or_else(|| on.clone(), |was| &was & &on));
            } else {
                self.out.extend(on);
            }
        }
        Say::Nothing
    }
}

pub fn parse(text: &str) -> Vec<u16> {
    let all: Option<Vec<u16>> = text.split(',').map(|n| n.trim().parse().ok().filter(|n| *n < 512)).collect();
    all.unwrap_or_default()
}

pub fn write(tasks: &[u16]) -> String {
    tasks.iter().map(u16::to_string).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(tasks: impl Fn(f64) -> Vec<u16>) -> (Vec<&'static str>, Vec<u16>, usize) {
        let (mut c, mut told, mut asked) = (Check::new(1000.0), vec![], 0);
        for frame in 0.. {
            let t = f64::from(frame) * 1000.0 / 60.0;
            match c.step(1000.0 + t, || {
                asked += 1;
                tasks(t)
            }) {
                Say::Nothing => {}
                Say::Tell(s) => told.push(s),
                Say::Done(n) => return (told, n, asked),
            }
        }
        unreachable!()
    }

    #[test]
    fn only_what_runs_all_the_time_in_cover_and_never_out_of_it_counts() {
        let (told, found, asked) = run(|t| match t as u32 {
            6500..14_000 => [&[16, 267, 157, 300][..], if t < 10_000.0 { &[280] } else { &[] }].concat(),
            _ => vec![14, 16, 19, 267],
        });
        assert_eq!((told.len(), found), (3, vec![157, 300]));
        assert!(asked < 40, "{asked}");
    }

    #[test]
    fn someone_who_never_takes_cover_finds_nothing() {
        assert!(run(|_| vec![14, 16, 19, 267]).1.is_empty());
        assert!(run(|_| vec![]).1.is_empty());
    }

    #[test]
    fn the_kept_numbers_come_back_and_nonsense_is_nothing() {
        assert_eq!(parse(&write(&[157, 300])), [157, 300]);
        for bad in ["", "x", "5,", "5,-1", "900", "70000"] {
            assert!(parse(bad).is_empty(), "{bad}");
        }
        assert_eq!(write(&[]), "");
    }
}
