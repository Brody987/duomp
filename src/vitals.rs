use std::collections::VecDeque;
use std::hash::{BuildHasher, Hasher, RandomState};

use crate::game::{self, Entity, call, exists};
use crate::motion::distance;
use crate::state::{self, State};

const TAG: [u8; 2] = [4, 1];
const MOST_A_HIT: u16 = 150;
const MOST_A_SECOND: u16 = 300;
const MOST_HITS: usize = 16;
const DEEP: u16 = 5000;
const OURS_MS: f64 = 1500.0;
const OWED_MS: f64 = 1000.0;
const CLOSE: f32 = 60.0;
const CIVILIANS: u32 = 0x02B8_FA80;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Life {
    pvp: bool,
    life: u16,
    health: u16,
    max: u16,
}

impl Life {
    fn share(&self) -> Option<f32> {
        (self.max > 0).then(|| (f32::from(self.health) / f32::from(self.max)).min(1.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit {
    seq: u32,
    life: u16,
    damage: u16,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Packet {
    from: u32,
    to: u32,
    n: u32,
    got: u32,
    life: Life,
    hits: Vec<Hit>,
}

fn take<const N: usize>(b: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = b.split_first_chunk::<N>()?;
    *b = rest;
    Some(*head)
}

impl Packet {
    fn encode(&self) -> Vec<u8> {
        let mut b = TAG.to_vec();
        [self.from, self.to, self.n, self.got].iter().for_each(|v| b.extend(v.to_le_bytes()));
        b.push(self.life.pvp.into());
        [self.life.life, self.life.health, self.life.max].iter().for_each(|v| b.extend(v.to_le_bytes()));
        for h in &self.hits {
            b.extend(h.seq.to_le_bytes());
            b.extend(h.life.to_le_bytes());
            b.extend(h.damage.to_le_bytes());
        }
        b
    }

    fn decode(mut b: &[u8]) -> Option<Packet> {
        let b = &mut b;
        if take(b)? != TAG {
            return None;
        }
        let mut long = || take(b).map(u32::from_le_bytes);
        let (from, to, n, got) = (long()?, long()?, long()?, long()?);
        let pvp = match take(b)? {
            [0] => false,
            [1] => true,
            _ => return None,
        };
        let mut short = || take(b).map(u16::from_le_bytes);
        let life = Life { pvp, life: short()?, health: short()?, max: short()? };
        let mut hits: Vec<Hit> = Vec::new();
        while !b.is_empty() {
            let h = Hit { seq: u32::from_le_bytes(take(b)?), life: u16::from_le_bytes(take(b)?), damage: u16::from_le_bytes(take(b)?) };
            let last = hits.last().map_or(0, |h| h.seq);
            if h.seq <= last || !(1..=MOST_A_HIT).contains(&h.damage) || hits.len() == MOST_HITS {
                return None;
            }
            hits.push(h);
        }
        (from != 0).then_some(Packet { from, to, n, got, life, hits })
    }
}

struct Exchange {
    me: u32,
    n: u32,
    made: u32,
    open: VecDeque<Hit>,
    them: u32,
    gone: VecDeque<u32>,
    heard: u32,
    got: u32,
    theirs: Life,
    taken: VecDeque<(f64, u16)>,
}

impl Exchange {
    fn new(me: u32) -> Self {
        Exchange {
            me: me.max(1), n: 0, made: 0, open: VecDeque::new(), them: 0, gone: VecDeque::new(), heard: 0, got: 0,
            theirs: Life::default(), taken: VecDeque::new(),
        }
    }

    fn hit(&mut self, damage: u16) {
        if damage > 0 && self.open.len() < 4 * MOST_HITS {
            self.made += 1;
            self.open.push_back(Hit { seq: self.made, life: self.theirs.life, damage: damage.min(MOST_A_HIT) });
        }
    }

    fn packet(&mut self, mine: Life) -> Packet {
        self.n += 1;
        let hits = self.open.iter().take(MOST_HITS).copied().collect();
        Packet { from: self.me, to: self.them, n: self.n, got: self.got, life: mine, hits }
    }

    fn hear(&mut self, now: f64, p: &Packet, mine: Life) -> u16 {
        if p.from == self.me || self.gone.contains(&p.from) {
            return 0;
        }
        if p.from != self.them {
            if self.them != 0 {
                self.gone.push_back(self.them);
                if self.gone.len() > 64 {
                    self.gone.pop_front();
                }
            }
            (self.them, self.heard, self.got) = (p.from, 0, 0);
            self.open.clear();
        }
        if p.n > self.heard {
            (self.heard, self.theirs) = (p.n, p.life);
        }
        if p.to != self.me {
            return 0;
        }
        if p.got <= self.made {
            self.open.retain(|h| h.seq > p.got);
        }
        let mut damage = 0;
        for h in &p.hits {
            if h.seq > self.got {
                self.got = h.seq;
                if mine.pvp && p.life.pvp && h.life == mine.life && mine.health > 0 {
                    damage += self.allow(now, h.damage);
                }
            }
        }
        damage
    }

    fn allow(&mut self, now: f64, damage: u16) -> u16 {
        self.taken.retain(|(at, _)| now - at < 1000.0);
        let sum: u16 = self.taken.iter().map(|t| t.1).sum();
        let damage = damage.min(MOST_A_HIT).min(MOST_A_SECOND - sum);
        if damage > 0 {
            self.taken.push_back((now, damage));
        }
        damage
    }
}

#[derive(Debug, PartialEq)]
enum Fate {
    Fine,
    Kill,
    Raise,
}

fn fate(friend_dead: bool, down: bool) -> Fate {
    match (friend_dead, down) {
        (true, false) => Fate::Kill,
        (false, true) => Fate::Raise,
        _ => Fate::Fine,
    }
}

#[derive(Default)]
struct Hurt {
    was: Option<(u64, u16)>,
    at: f64,
}

impl Hurt {
    fn see(&mut self, now: f64, model: u64, health: u16) -> bool {
        let was = self.was.replace((model, health));
        let hurt = health > 0 && was.is_some_and(|(m, h)| m == model && h > health) && now - self.at >= 400.0;
        if hurt {
            self.at = now;
        }
        hurt
    }
}

#[derive(Default)]
struct Stand {
    entity: Option<Entity>,
    open: Option<bool>,
    set_at: f64,
    full: u16,
    max: u16,
    changed: Option<u64>,
    braced: bool,
    loose: bool,
    down: bool,
    raising: bool,
    tried_at: f64,
    tries: u32,
}

impl Stand {
    fn expose(&mut self, me: Entity, e: Entity, first: bool) {
        let group = group_of(me);
        self.changed = Some(group);
        if group != 0 {
            join(e, CIVILIANS.into());
            if group_of(e) != u64::from(CIVILIANS) {
                join(e, group);
            }
            if exists("SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP") {
                call("SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP", &[e.lo, e.hi, 1, group]);
            }
        }
        if !self.braced && !self.loose && !game::limp(e) {
            switch(e, "SET_PED_CAN_RAGDOLL", false);
            self.braced = true;
        }
        switch(e, "SET_ENTITY_CAN_BE_DAMAGED", true);
        switch(e, "SET_ENTITY_ONLY_DAMAGED_BY_PLAYER", true);
        if first {
            call("SET_PED_MAX_HEALTH", &[e.lo, e.hi, DEEP.into()]);
            set_health(e, DEEP);
            forget_damage(e);
            self.full = game::health(e);
        }
        switch(e, "SET_ENTITY_INVINCIBLE", false);
    }

    fn unbrace(&mut self, e: Entity) {
        if std::mem::take(&mut self.braced) {
            switch(e, "SET_PED_CAN_RAGDOLL", true);
        }
    }

    fn protect(&mut self, e: Entity) {
        switch(e, "SET_ENTITY_INVINCIBLE", true);
        let Some(group) = self.changed.take() else { return };
        switch(e, "SET_ENTITY_ONLY_DAMAGED_BY_PLAYER", false);
        self.unbrace(e);
        if group != 0 {
            join(e, group);
        }
        if close(e) {
            call("SET_PED_MAX_HEALTH", &[e.lo, e.hi, self.max.into()]);
            set_health(e, self.max);
        }
    }
}

pub struct Vitals {
    talk: Exchange,
    mine: Life,
    dead: bool,
    sent: Option<(f64, Life)>,
    owed: (f64, u16),
    attacked_at: f64,
    stand: Stand,
    hurting: Hurt,
    started: u32,
    pub testing: bool,
    dealt: u32,
    hurt: u32,
    ignored: u32,
}

impl Default for Vitals {
    fn default() -> Self {
        Vitals {
            talk: Exchange::new(RandomState::new().build_hasher().finish() as u32), mine: Life::default(), dead: false, sent: None,
            owed: (0.0, 0), attacked_at: f64::MIN, stand: Stand::default(), hurting: Hurt::default(), started: 0, testing: false, dealt: 0, hurt: 0, ignored: 0,
        }
    }
}

impl Vitals {
    pub fn outgoing(&mut self, now: f64, me: Option<Entity>, pvp: bool) -> Option<Vec<u8>> {
        self.mine.pvp = pvp;
        if let Some(me) = me {
            self.see_me(game::dead(me), game::health(me), max_health(me));
        }
        if self.testing {
            self.talk.theirs = self.mine;
            return None;
        }
        if !self.due(now) {
            return None;
        }
        self.sent = Some((now, self.mine));
        Some(self.talk.packet(self.mine).encode())
    }

    fn see_me(&mut self, dead: bool, health: u16, max: u16) {
        if self.dead && !dead {
            self.mine.life = self.mine.life.wrapping_add(1);
        }
        self.dead = dead;
        (self.mine.health, self.mine.max) = (if dead { 0 } else { health }, max);
    }

    fn due(&self, now: f64) -> bool {
        let Some((at, was)) = self.sent else { return true };
        let wait = if !self.talk.open.is_empty() || was != self.mine { 50.0 } else { 500.0 };
        now - at >= wait
    }

    pub fn hear(&mut self, now: f64, packet: &[u8]) -> bool {
        if !packet.starts_with(&TAG) {
            return false;
        }
        if let Some(p) = Packet::decode(packet).filter(|_| !self.testing) {
            let damage = self.talk.hear(now, &p, self.mine);
            if damage > 0 {
                self.owed = (now, self.owed_at(now).saturating_add(damage));
            }
        }
        true
    }

    fn owed_at(&self, now: f64) -> u16 {
        if now - self.owed.0 < OWED_MS { self.owed.1 } else { 0 }
    }

    pub fn pvp_on(&self) -> bool {
        self.mine.pvp && self.talk.theirs.pvp
    }

    pub fn run(&mut self, now: f64, me: Entity, character: Option<Entity>, friend: Option<&State>, shown: bool) {
        self.take_damage(now, me);
        if self.pvp_on() && attacking(me) {
            self.attacked_at = now;
        }
        let Some(e) = character.filter(|e| game::alive(*e)) else {
            self.stand = Stand::default();
            return;
        };
        if self.stand.entity != Some(e) {
            self.stand = Stand { entity: Some(e), ..Stand::default() };
        }
        let Some(f) = friend else { return self.guard(now, me, e, false) };
        let gone = f.flags & state::DEAD != 0;
        let near = close(e);
        let shown = shown && near;
        let down = fallen(e);
        if self.stand.open == Some(true) && !gone {
            self.read_damage(now, me, e, down);
        }
        match fate(gone && shown, down && !gone && near) {
            Fate::Fine if gone && down => {}
            Fate::Fine => {
                self.stand.tries = 0;
                let open = self.pvp_on() && shown && !gone;
                self.guard(now, me, e, open);
            }
            what => self.bring_about(now, e, what),
        }
        self.stand.down = down || (gone && shown);
    }

    /// Their character starts when the friend is hurt, by anyone: the game's own reaction to a blow, set off
    /// with one point of damage from nobody (FasterMP's way, combat.rs), and its health put back at once.
    /// What this player does to it the game shows by itself.
    pub fn flinch(&mut self, now: f64, character: Option<Entity>, friend: Option<&State>, shown: bool) {
        let Some(f) = friend else { return self.hurting = Hurt::default() };
        let hurt = self.hurting.see(now, f.model, f.health);
        let Some(e) = character.filter(|e| hurt && shown && game::alive(*e)) else { return };
        if self.stand.down || f.flags & (state::DEAD | state::IN_VEHICLE) != 0 || now - self.attacked_at < OURS_MS || !close(e) {
            return;
        }
        let health = game::health(e);
        if health < 20 || max_health(e) == 0 || !exists("SET_ENTITY_HEALTH") || game::limp(e) || fallen(e) {
            return;
        }
        switch(e, "SET_ENTITY_INVINCIBLE", false);
        game::hurt(e, 1);
        set_health(e, health);
        if self.stand.open == Some(true) {
            self.stand.full = game::health(e);
        } else {
            switch(e, "SET_ENTITY_INVINCIBLE", true);
        }
        forget_damage(e);
        self.started += 1;
    }

    pub fn loosen(&mut self, on: bool) {
        self.stand.loose = on;
        if on && let Some(e) = self.stand.entity.filter(|e| game::alive(*e)) {
            self.stand.unbrace(e);
        }
    }

    pub fn is_down(&self) -> bool {
        self.stand.down
    }

    pub fn needs_new_body(&self) -> bool {
        self.stand.down && self.stand.raising && self.stand.tries >= 5
    }

    fn take_damage(&mut self, now: f64, me: Entity) {
        let damage = self.owed_at(now);
        self.owed.1 = 0;
        if damage == 0 {
            return;
        }
        let health = game::health(me);
        if health > 0 && !game::dead(me) {
            set_health(me, health.saturating_sub(damage));
            self.hurt += u32::from(damage);
        }
    }

    fn read_damage(&mut self, now: f64, me: Entity, e: Entity, down: bool) {
        let left = if down { 0 } else { game::health(e) };
        let lost = self.stand.full.saturating_sub(left);
        self.stand.full = self.stand.full.max(left);
        if lost == 0 {
            return;
        }
        if now - self.attacked_at < OURS_MS || driving(me) {
            self.dealt += u32::from(lost.min(MOST_A_HIT));
            if !self.testing {
                self.talk.hit(lost);
            }
        } else {
            self.ignored += u32::from(lost);
        }
        if down {
            self.stand.open = None;
        } else {
            set_health(e, DEEP);
            self.stand.full = game::health(e);
        }
        forget_damage(e);
    }

    fn bring_about(&mut self, now: f64, e: Entity, what: Fate) {
        let raise = what == Fate::Raise;
        if self.stand.raising != raise {
            (self.stand.raising, self.stand.tries) = (raise, 0);
        }
        if self.stand.tries > 0 && now - self.stand.tried_at < 1000.0 {
            return;
        }
        (self.stand.tried_at, self.stand.open) = (now, None);
        self.stand.tries += 1;
        let max = if self.stand.max > 0 { self.stand.max } else { max_health(e) };
        if raise {
            if let Some(n) = ["RESURRECT_PED", "REVIVE_INJURED_PED"].into_iter().find(|n| exists(n)) {
                call(n, &[e.lo, e.hi]);
            }
            set_health(e, max);
            drop_tasks(e);
            return;
        }
        switch(e, "SET_ENTITY_INVINCIBLE", false);
        switch(e, "SET_ENTITY_ONLY_DAMAGED_BY_PLAYER", false);
        switch(e, "SET_ENTITY_CAN_BE_DAMAGED", true);
        self.stand.unbrace(e);
        if self.stand.tries > 1 {
            set_health(e, max);
            drop_tasks(e);
        }
        set_health(e, 0);
    }

    fn guard(&mut self, now: f64, me: Entity, e: Entity, open: bool) {
        let s = &mut self.stand;
        if s.open == Some(open) && now - s.set_at < 1000.0 {
            return;
        }
        if s.max == 0 {
            s.max = max_health(e);
        }
        let open = open && s.max > 0 && ["SET_ENTITY_HEALTH", "SET_PED_MAX_HEALTH"].iter().all(|n| exists(n));
        let was = s.open.replace(open);
        s.set_at = now;
        if open { s.expose(me, e, was != Some(true)) } else { s.protect(e) }
    }

    pub fn draw_bar(&self, at: [f32; 3]) {
        let Some(share) = self.talk.theirs.share() else { return };
        let Some((x, y)) = game::on_screen([at[0], at[1], at[2] + 1.15]) else { return };
        let (w, h, y) = (0.05, 0.005, y + 0.028);
        game::rect(x - w / 2.0 - 0.001, y - 0.0015, w + 0.002, h + 0.003, 0x0000_00B0);
        let colour = if share > 0.5 { 0x6FD0_6FFF } else if share > 0.25 { 0xE8B8_48FF } else { 0xE050_48FF };
        if share > 0.0 {
            game::rect(x - w / 2.0, y, w * share, h, colour);
        }
    }

    pub fn stop(&mut self) {
        if let Some(e) = self.stand.entity.filter(|e| game::alive(*e)) {
            self.stand.protect(e);
        }
        *self = Vitals { mine: self.mine, dead: self.dead, ..Vitals::default() };
    }

    pub fn status(&self) -> String {
        let (m, t) = (self.mine, self.talk.theirs);
        format!(
            "health {}/{}  friend {}/{}  pvp me {} friend {}  dealt {} taken {} undone {} waiting {}  character {}/{}  started {}",
            m.health, m.max, t.health, t.max, m.pvp as u8, t.pvp as u8, self.dealt, self.hurt, self.ignored, self.talk.open.len(),
            self.stand.full, self.stand.max, self.started
        )
    }
}

fn max_health(e: Entity) -> u16 {
    if !exists("GET_ENTITY_MAX_HEALTH") {
        return 0;
    }
    (call("GET_ENTITY_MAX_HEALTH", &[e.lo, e.hi, 0])[0] as i32).clamp(0, 65535) as u16
}

fn set_health(e: Entity, health: u16) {
    if exists("SET_ENTITY_HEALTH") && max_health(e) > 0 {
        call("SET_ENTITY_HEALTH", &[e.lo, e.hi, health.into(), 0, 0, 0, 0]);
    }
}

fn drop_tasks(e: Entity) {
    if exists("CLEAR_PED_TASKS") {
        call("CLEAR_PED_TASKS", &[e.lo, e.hi, 0, 0]);
    }
}

fn fallen(e: Entity) -> bool {
    game::dead(e) || (exists("IS_PED_DEAD_OR_DYING") && game::yes(call("IS_PED_DEAD_OR_DYING", &[e.lo, e.hi, 1])))
}

fn attacking(me: Entity) -> bool {
    ["IS_PED_SHOOTING", "IS_PED_IN_MELEE_COMBAT"].iter().any(|n| exists(n) && game::yes(call(n, &[me.lo, me.hi])))
}

fn driving(me: Entity) -> bool {
    game::ride(me).is_some_and(|(_, seat)| seat == game::DRIVER)
}

fn close(e: Entity) -> bool {
    game::player().is_some_and(|me| distance(game::position(e), game::position(me)) < CLOSE)
}

fn forget_damage(e: Entity) {
    if exists("CLEAR_ENTITY_LAST_DAMAGE_ENTITY") {
        call("CLEAR_ENTITY_LAST_DAMAGE_ENTITY", &[e.lo, e.hi]);
    }
}

fn switch(e: Entity, name: &'static str, on: bool) {
    if exists(name) {
        call(name, &[e.lo, e.hi, on.into()]);
    }
}

fn group_of(e: Entity) -> u64 {
    call("GET_PED_RELATIONSHIP_GROUP_HASH", &[e.lo, e.hi])[0] & 0xFFFF_FFFF
}

fn join(e: Entity, group: u64) {
    call("SET_PED_RELATIONSHIP_GROUP_HASH", &[e.lo, e.hi, group]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: Life = Life { pvp: true, life: 0, health: 130, max: 130 };

    fn pair() -> (Exchange, Exchange) {
        let (mut a, mut b) = (Exchange::new(1), Exchange::new(2));
        let p = a.packet(UP);
        b.hear(0.0, &p, UP);
        let p = b.packet(UP);
        a.hear(0.0, &p, UP);
        (a, b)
    }

    #[test]
    fn being_hurt_shows_once_for_a_burst_and_not_for_a_change_of_character() {
        let mut h = Hurt::default();
        assert!(!h.see(1000.0, 1, 130), "nothing to compare with yet");
        assert!(h.see(1016.0, 1, 120));
        assert!(!h.see(1100.0, 1, 110) && !h.see(1500.0, 1, 110));
        assert!(h.see(1600.0, 1, 100));
        assert!(!h.see(3000.0, 1, 130), "healed");
        assert!(!h.see(4000.0, 2, 90), "another character");
        assert!(!h.see(5000.0, 2, 0), "dying is shown elsewhere");
    }

    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % sides
        }
    }

    #[test]
    fn damage_lands_exactly_once_on_a_bad_line() {
        for seed in 0..200 {
            let (mut a, mut b) = pair();
            let (mut dice, mut air) = (Dice(seed), Vec::new());
            let (mut dealt, mut taken) = (0u32, 0u32);
            for round in 0..600 {
                let now = round as f64 * 200.0;
                if round < 400 && dice.roll(2) == 0 {
                    let damage = dice.roll(20) as u16 + 1;
                    dealt += u32::from(damage);
                    a.hit(damage);
                }
                for (to_b, p) in [(true, a.packet(UP)), (false, b.packet(UP))] {
                    for _ in 0..dice.roll(3) {
                        air.push((to_b, p.encode()));
                    }
                }
                while air.len() > 8 || (round >= 400 && !air.is_empty()) {
                    let (to_b, p) = air.swap_remove(dice.roll(air.len() as u64) as usize);
                    let p = Packet::decode(&p).unwrap();
                    if to_b {
                        taken += u32::from(b.hear(now, &p, UP));
                    } else {
                        assert_eq!(a.hear(now, &p, UP), 0);
                    }
                }
            }
            assert_eq!(dealt, taken, "seed {seed}");
            assert!(a.open.is_empty());
        }
    }

    #[test]
    fn a_restart_on_either_side_repeats_nothing() {
        let (mut a, mut b) = pair();
        a.hit(10);
        let first = a.packet(UP);
        assert_eq!(b.hear(0.0, &first, UP), 10);
        let mut a = Exchange::new(3);
        let hello = a.packet(UP);
        assert_eq!(b.hear(0.0, &hello, UP), 0);
        let p = b.packet(UP);
        a.hear(0.0, &p, UP);
        a.hit(20);
        let second = a.packet(UP);
        assert_eq!(b.hear(0.0, &second, UP), 20);
        for old in [&first, &second, &hello] {
            assert_eq!(b.hear(0.0, old, UP), 0);
        }
        a.hit(30);
        let mut b = Exchange::new(4);
        assert_eq!(b.hear(0.0, &a.packet(UP), UP), 0);
        a.hear(0.0, &b.packet(UP), UP);
        assert!(a.open.is_empty());
        a.hit(40);
        assert_eq!(b.hear(0.0, &a.packet(UP), UP), 40);
    }

    #[test]
    fn only_so_much_damage_a_hit_and_a_second() {
        let (mut a, mut b) = pair();
        a.hit(5000);
        assert_eq!(b.hear(0.0, &a.packet(UP), UP), MOST_A_HIT);
        (0..10).for_each(|_| a.hit(100));
        assert_eq!(b.hear(100.0, &a.packet(UP), UP), MOST_A_SECOND - MOST_A_HIT);
        // What was over the limit is gone, not saved up.
        assert_eq!(b.hear(5000.0, &a.packet(UP), UP), 0);
        a.hit(7);
        assert_eq!(b.hear(5000.0, &a.packet(UP), UP), 7);
        // Restarting doesn't lift the limit.
        let mut sum = 0;
        for me in 10..30 {
            let p = Packet { from: me, to: 2, n: 1, life: UP, hits: vec![Hit { seq: 1, life: 0, damage: 150 }], ..Packet::default() };
            sum += b.hear(5100.0, &p, UP);
        }
        assert_eq!(sum, MOST_A_SECOND - 7);
    }

    #[test]
    fn both_must_want_pvp_and_only_the_living_are_hurt() {
        let off = Life { pvp: false, ..UP };
        let dead = Life { health: 0, ..UP };
        let next = Life { life: 1, ..UP };
        for (mine, theirs, hurts) in [(UP, UP, 9), (off, UP, 0), (UP, off, 0), (off, off, 0), (dead, UP, 0), (next, UP, 0)] {
            let (mut a, mut b) = pair();
            a.hit(9);
            assert_eq!(b.hear(0.0, &a.packet(theirs), mine), hurts, "{mine:?} {theirs:?}");
            a.hear(0.0, &b.packet(mine), theirs);
            assert!(a.open.is_empty());
            assert_eq!(b.hear(0.0, &a.packet(UP), UP), 0);
        }
        let mut v = Vitals::default();
        for (mine, theirs) in [(false, false), (true, false), (false, true), (true, true)] {
            (v.mine.pvp, v.talk.theirs.pvp) = (mine, theirs);
            assert_eq!(v.pvp_on(), mine && theirs);
        }
    }

    #[test]
    fn bad_packets_are_refused() {
        let good = Packet { from: 1, to: 2, n: 3, got: 4, life: UP, hits: vec![Hit { seq: 5, life: 0, damage: 20 }, Hit { seq: 7, life: 0, damage: 1 }] };
        let sent = good.encode();
        assert_eq!(Packet::decode(&sent), Some(good.clone()));
        for cut in 0..sent.len() {
            assert_eq!(Packet::decode(&sent[..cut]).is_some(), cut == sent.len() - 8 || cut == sent.len() - 16, "{cut}");
        }
        let hits = |h: &[(u32, u16)]| Packet { hits: h.iter().map(|h| Hit { seq: h.0, life: 0, damage: h.1 }).collect(), ..good.clone() };
        let many: Vec<_> = (1..=17).map(|i| (i, 1)).collect();
        for bad in [hits(&[(1, MOST_A_HIT + 1)]), hits(&[(1, u16::MAX)]), hits(&[(1, 0)]), hits(&[(0, 5)]), hits(&[(2, 5), (2, 5)]),
            hits(&[(3, 5), (2, 5)]), hits(&many), Packet { from: 0, ..good.clone() }] {
            assert_eq!(Packet::decode(&bad.encode()), None, "{bad:?}");
        }
        let (mut dice, mut v) = (Dice(1), Vitals::default());
        for _ in 0..50_000 {
            let mut b: Vec<u8> = (0..dice.roll(80)).map(|_| dice.roll(256) as u8).collect();
            if dice.roll(2) == 0 {
                b.splice(0..b.len().min(2), TAG);
            }
            v.hear(dice.roll(10_000) as f64, &b);
        }
        let (mut a, _) = pair();
        a.hit(5);
        a.hear(0.0, &Packet { from: 2, to: 1, n: 9, got: 99, life: UP, hits: vec![] }, UP);
        assert_eq!(a.open.len(), 1);
    }

    #[test]
    fn late_packets_do_not_bring_back_old_health() {
        let (mut a, mut b) = pair();
        let old = a.packet(UP);
        let hurt = Life { health: 65, ..UP };
        b.hear(0.0, &a.packet(hurt), UP);
        b.hear(0.0, &old, UP);
        assert_eq!(b.theirs.share(), Some(0.5));
        assert_eq!(Life { health: 200, max: 130, ..UP }.share(), Some(1.0));
        assert_eq!(Life::default().share(), None);
    }

    #[test]
    fn the_character_dies_and_rises_only_with_its_player() {
        assert_eq!(fate(false, false), Fate::Fine);
        assert_eq!(fate(true, false), Fate::Kill);
        assert_eq!(fate(true, true), Fate::Fine);
        assert_eq!(fate(false, true), Fate::Raise);
    }

    #[test]
    fn a_new_life_starts_at_the_respawn_and_old_damage_is_forgotten() {
        let (mut v, mut them) = (Vitals::default(), Exchange::new(1));
        v.see_me(false, 130, 130);
        let hello = v.outgoing(0.0, None, true).unwrap();
        them.hear(0.0, &Packet::decode(&hello).unwrap(), UP);
        assert!(v.outgoing(100.0, None, true).is_none());
        them.hit(50);
        assert!(v.hear(100.0, &them.packet(UP).encode()));
        assert_eq!((v.owed_at(100.0), v.owed_at(100.0 + OWED_MS)), (50, 0));
        v.see_me(true, 0, 130);
        assert!(v.outgoing(120.0, None, true).is_some());
        v.see_me(false, 130, 130);
        assert_eq!(v.mine.life, 1);
        them.hit(60);
        v.hear(5000.0, &them.packet(UP).encode());
        assert_eq!(v.owed_at(5000.0), 0);
        assert!(!v.hear(0.0, &[4, 2, 0]) && !v.hear(0.0, &[1]));
    }
}
