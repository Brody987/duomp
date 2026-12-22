use std::collections::BTreeMap;

use crate::body::Body;
use crate::cars::Bin;
use crate::emotes;
use crate::game::{self, Entity};
use crate::link::{Id, Seat};
use crate::map::Map;
use crate::motion::Track;
use crate::moves::{Feed, Moves};
use crate::state::{self, Message, State};

#[derive(Default)]
pub struct Other {
    pub serial: u16,
    track: Track,
    feed: Feed,
    body: Body,
    map: Map,
    pub name: Option<String>,
    heard_at: f64,
    again_at: f64,
}

#[derive(Default)]
pub struct Others {
    players: BTreeMap<Id, Other>,
    pub heard: u64,
    pub remade: u32,
    pub news: Vec<String>,
}

impl Others {
    pub fn sync(&mut self, seats: &[Seat], me: Id, friend: Option<Id>, bin: &mut Bin, log: &dyn Fn(&str)) {
        let wanted: Vec<Seat> = seats.iter().copied().filter(|s| s.id != me && Some(s.id) != friend).collect();
        let stale: Vec<Id> = self.players.iter().filter(|(id, o)| !wanted.iter().any(|s| s.id == **id && s.serial == o.serial)).map(|p| *p.0).collect();
        for id in stale {
            let mut o = self.players.remove(&id).expect("listed");
            o.body.drop_making();
            log(&format!("others: player {id} ({}) taken away{}", o.name.as_deref().unwrap_or("no name yet"), if Some(id) == friend { ": the friend now" } else { "" }));
            o.body.entity.into_iter().for_each(|e| bin.add(e, false));
        }
        for s in wanted {
            self.players.entry(s.id).or_insert_with(|| {
                log(&format!("others: player {} (serial {}) is shown here", s.id, s.serial));
                Other { serial: s.serial, ..Other::default() }
            });
        }
    }

    pub fn clear(&mut self, bin: &mut Bin) {
        for (_, mut o) in std::mem::take(&mut self.players) {
            o.body.drop_making();
            o.body.entity.into_iter().for_each(|e| bin.add(e, false));
        }
        crate::patch::others(&[]);
    }

    pub fn hear(&mut self, id: Id, p: &[u8], now: f64, extras: bool) -> Option<State> {
        let o = self.players.get_mut(&id)?;
        if let Some(m) = Moves::decode(p) {
            o.feed.add(emotes::heard(m, extras));
            self.heard += 1;
            return None;
        }
        let Some(Message::Player(s)) = Message::decode(p) else { return None };
        if o.name.is_none() {
            self.news.push(s.name.clone());
        }
        o.name = Some(s.name.clone());
        if o.track.add(s.clone(), now) {
            o.heard_at = now;
            self.heard += 1;
            return Some(s);
        }
        None
    }

    pub fn name_of(&self, id: Id) -> Option<String> {
        self.players.get(&id).and_then(|o| o.name.clone())
    }

    pub fn entities(&self) -> Vec<Entity> {
        self.players.values().filter_map(|o| o.body.entity).collect()
    }

    pub fn busy(&self) -> bool {
        self.players.values().any(|o| o.body.busy())
    }

    pub fn run(&mut self, now: f64, me: Entity, still: bool, bin: &mut Bin, log: &dyn Fn(&str)) {
        if still {
            return;
        }
        let mut on_foot = Vec::new();
        for (id, o) in &mut self.players {
            let them = o.track.now(now).filter(|_| now - o.heard_at < 4000.0);
            if (o.body.stray(them.as_ref()) || o.body.lost) && now >= o.again_at {
                o.again_at = now + 3000.0;
                log(&format!("others: player {id}'s character made again (lost {})", o.body.lost));
                let mut old = std::mem::take(&mut o.body);
                old.drop_making();
                o.body.jumps = old.jumps + u32::from(old.lost);
                old.entity.into_iter().for_each(|e| bin.add(e, false));
                self.remade += 1;
            }
            let stale = o.track.stale(now);
            let m = them.as_ref().filter(|_| !stale).map_or_else(Moves::default, |f| o.feed.at(f.time));
            let down = them.as_ref().is_some_and(|f| f.flags & state::DEAD != 0);
            o.body.drive(now, me, them.as_ref(), None, down, &m, o.track.latest().filter(|_| !stale));
            if let Some(e) = o.body.entity.filter(|e| o.body.shown() && !game::in_vehicle(*e)) {
                on_foot.extend(crate::world::place_of(e));
            }
        }
        crate::patch::others(&on_foot);
    }

    pub fn shown(&self, now: f64) -> Vec<State> {
        self.players.values().filter(|o| now - o.heard_at < 4000.0).filter_map(|o| o.track.now(now)).collect()
    }

    pub fn blips(&mut self, now: f64, on: bool, ready: bool) {
        for o in self.players.values_mut() {
            let at = o.track.at(now).filter(|_| on && now - o.heard_at < 4000.0).map(|f| f.pos);
            o.map.blip(now, at, ready);
        }
    }

    pub fn line(&self) -> String {
        let each: Vec<String> = self.players.iter().map(|(id, o)| format!("{id}:{}:{}", o.name.as_deref().unwrap_or("?"), o.body.doing)).collect();
        format!("others {} [{}] heard {} remade {}", self.players.len(), each.join(", "), self.heard, self.remade)
    }
}
