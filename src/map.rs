use crate::game::{self, hash};

pub const TAG: u8 = 9;
const SET_WAYPOINT: &str = "_0x43D5F41AED047FF0";
const SEND_MS: f64 = 400.0;
const BLIP_MS: f64 = 100.0;
const SETTLE_MS: f64 = 700.0;

type Mark = Option<[f32; 3]>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Agreed {
    count: u32,
    mark: Mark,
}

fn apart(a: Mark, b: Mark) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a[0] - b[0]).hypot(a[1] - b[1]) > 5.0,
        (a, b) => a.is_some() != b.is_some(),
    }
}

impl Agreed {
    fn begin(mark: Mark) -> Self {
        Agreed { count: mark.is_some().into(), mark }
    }

    fn seen(&mut self, mark: Mark) {
        if apart(mark, self.mark) {
            *self = Agreed { count: self.count + 1, mark };
        }
    }

    fn hear(&mut self, other: Agreed, hosting: bool) -> bool {
        let newer = other.count > self.count || other.count == self.count && !hosting && apart(other.mark, self.mark);
        if newer {
            *self = other;
        }
        newer
    }

    fn encode(&self) -> Vec<u8> {
        let mut b = vec![TAG];
        b.extend(self.count.to_le_bytes());
        self.mark.iter().flatten().for_each(|v| b.extend(v.to_le_bytes()));
        b
    }

    fn decode(p: &[u8]) -> Option<Agreed> {
        let (count, rest) = p.strip_prefix(&[TAG])?.split_first_chunk::<4>()?;
        let count = u32::from_le_bytes(*count);
        let mark = match rest.len() {
            0 => None,
            12 => {
                let v: [f32; 3] = std::array::from_fn(|i| f32::from_le_bytes(std::array::from_fn(|j| rest[i * 4 + j])));
                if !v.iter().all(|v| v.abs() <= 50_000.0) {
                    return None;
                }
                Some(v)
            }
            _ => return None,
        };
        (count < 1_000_000).then_some(Agreed { count, mark })
    }
}

#[derive(Default)]
pub struct Map {
    blip: Option<i32>,
    blip_at: f64,
    refused: bool,
    agreed: Option<Agreed>,
    heard: Option<Agreed>,
    sent_at: f64,
    settled_at: f64,
    packed: bool,
    checked: bool,
}

impl Map {
    pub fn hear(&mut self, p: &[u8]) -> bool {
        if p.first() != Some(&TAG) {
            return false;
        }
        self.heard = Agreed::decode(p).or(self.heard);
        true
    }

    pub fn waypoint(&mut self, now: f64, together: bool, hosting: bool) -> (Option<Vec<u8>>, bool) {
        if !together || !["IS_WAYPOINT_ACTIVE", "_GET_WAYPOINT_COORDS", "SET_WAYPOINT_OFF", SET_WAYPOINT].iter().all(|n| game::exists(n)) {
            (self.agreed, self.heard) = (None, None);
            return (None, false);
        }
        let here = read();
        let a = self.agreed.get_or_insert_with(|| Agreed::begin(here));
        if now < self.settled_at {
        } else if let Some(want) = a.mark.filter(|_| !self.checked && self.settled_at > 0.0) {
            self.checked = true;
            if apart(here, Some(want)) {
                self.packed = true;
                set(want, true);
                self.settled_at = now + SETTLE_MS;
            }
        } else {
            a.seen(here);
        }
        let news = self.heard.take().is_some_and(|h| a.hear(h, hosting));
        if news {
            match a.mark {
                Some(m) => set(m, self.packed),
                None => {
                    game::call("SET_WAYPOINT_OFF", &[]);
                }
            }
            self.settled_at = now + SETTLE_MS;
        }
        let send = now - self.sent_at >= SEND_MS;
        if send {
            self.sent_at = now;
        }
        (send.then(|| a.encode()), news)
    }

    pub fn blip(&mut self, now: f64, friend: Option<[f32; 3]>, ready: bool) {
        let Some(p) = friend else {
            if let Some(b) = self.blip {
                if game::remove_blip(b) {
                    self.blip = None;
                }
            }
            return;
        };
        if self.refused || now < self.blip_at || !["BLIP_ADD_FOR_COORDS", "SET_BLIP_COORDS", "REMOVE_BLIP", "DOES_BLIP_EXIST"].iter().all(|n| game::exists(n)) {
            return;
        }
        self.blip = self.blip.filter(|b| game::yes(game::call("DOES_BLIP_EXIST", &[*b as u64])));
        if let Some(b) = self.blip {
            self.blip_at = now + BLIP_MS;
            game::call("SET_BLIP_COORDS", &[b as u64, game::xy(p), game::f(p[2])]);
        } else if ready && game::owns_things() {
            self.blip_at = now + 1000.0;
            let b = game::call("BLIP_ADD_FOR_COORDS", &[low("BLIP_STYLE_OBJECTIVE"), game::xy(p), game::f(p[2])])[0];
            self.blip = handle(b);
            self.refused = self.blip.is_none();
        }
    }

    pub fn status(&self) -> String {
        let way = match self.agreed {
            None => "not shared".into(),
            Some(a) => format!("{} change {}", a.mark.map_or("none".into(), |m| format!("{:.0} {:.0}", m[0], m[1])), a.count),
        };
        format!("blip {}  waypoint {way}{}", if self.refused { "refused".into() } else { self.blip.unwrap_or(0).to_string() }, if self.packed { " packed" } else { "" })
    }
}

fn handle(answer: u64) -> Option<i32> {
    Some(answer as i32).filter(|b| !matches!(b, 0 | -1))
}

fn low(name: &str) -> u64 {
    hash(name) & 0xFFFF_FFFF
}

pub fn read() -> Mark {
    if !game::yes(game::call("IS_WAYPOINT_ACTIVE", &[])) {
        return None;
    }
    let r = game::call("_GET_WAYPOINT_COORDS", &[]);
    Some([game::unf(r[0]), game::unf(r[0] >> 32), game::unf(r[1])])
}

fn set(p: [f32; 3], packed: bool) {
    if packed {
        game::call(SET_WAYPOINT, &[game::xy(p), game::f(p[2]), 0, 0]);
    } else {
        game::call(SET_WAYPOINT, &[game::f(p[0]), game::f(p[1]), game::f(p[2]), 0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Mark = Some([100.0, 200.0, 5.0]);
    const B: Mark = Some([-900.0, 40.0, 0.0]);

    fn talk(host: &mut Agreed, guest: &mut Agreed) {
        for _ in 0..3 {
            guest.hear(Agreed::decode(&host.encode()).unwrap(), false);
            host.hear(Agreed::decode(&guest.encode()).unwrap(), true);
        }
    }

    #[test]
    fn either_can_set_move_and_clear_it_and_both_agree() {
        let (mut host, mut guest) = (Agreed::begin(None), Agreed::begin(A));
        talk(&mut host, &mut guest);
        assert_eq!((host.mark, guest.mark), (A, A));
        host.seen(B);
        talk(&mut host, &mut guest);
        assert_eq!((host.mark, guest.mark), (B, B));
        guest.seen(None);
        talk(&mut host, &mut guest);
        assert_eq!((host.mark, guest.mark), (None, None));
    }

    #[test]
    fn two_at_once_end_up_with_the_hosts_and_reading_back_is_not_a_change() {
        let (mut host, mut guest) = (Agreed::begin(A), Agreed::begin(B));
        talk(&mut host, &mut guest);
        assert_eq!((host.mark, guest.mark), (A, A));
        let was = guest;
        guest.seen(Some([101.0, 199.0, 60.0]));
        assert_eq!(guest, was);
    }

    #[test]
    fn the_blips_style_is_the_one_scripts_pass_and_no_answer_is_no_blip() {
        assert_eq!(low("BLIP_STYLE_OBJECTIVE"), 0x1857_A152);
        assert_eq!([0, 0xFFFF_FFFF, u64::MAX, 0x2_0000_0007].map(handle), [None, None, None, Some(7)]);
    }

    #[test]
    fn bad_packets_are_refused() {
        let good = Agreed { count: 3, mark: A }.encode();
        assert_eq!(Agreed::decode(&good), Some(Agreed { count: 3, mark: A }));
        assert!((0..good.len()).filter(|n| *n != 5).all(|n| Agreed::decode(&good[..n]).is_none()));
        assert!(Agreed::decode(&Agreed { count: 1, mark: Some([f32::NAN, 0.0, 0.0]) }.encode()).is_none());
        assert!(Agreed::decode(&Agreed { count: u32::MAX, mark: None }.encode()).is_none());
    }
}
