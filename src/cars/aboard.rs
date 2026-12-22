use crate::game::{self, DRIVER, Entity};

const TOLD: std::ops::Range<i32> = DRIVER..8;
const EMPTY_MS: f64 = 300.0;
const AGAIN_MS: f64 = 1000.0;
const LOW: f32 = 2.5;

pub fn airborne(car: Entity) -> bool {
    game::in_air(car) && !game::floats(car) && game::above_ground(car).is_none_or(|h| h > LOW)
}

pub fn told(car: Entity, seat: i32) -> i32 {
    if TOLD.contains(&seat) { seat } else { (0..TOLD.end).rev().find(|s| game::seat_free(car, *s)).unwrap_or(TOLD.end - 1) }
}

#[derive(Default)]
pub struct Carried {
    car: Option<Entity>,
    empty: Option<f64>,
    given: f64,
    held: Option<Entity>,
}

impl Carried {
    pub fn look(&mut self, me: Entity, mine: Option<(Entity, i32)>, theirs: Option<(Entity, i32)>) {
        let by_them = mine.filter(|m| m.1 != DRIVER && theirs == Some((m.0, DRIVER)));
        self.car = by_them.map(|m| m.0).or(self.car.filter(|c| mine.is_some_and(|m| m.0 == *c)));
        let hold = by_them.map(|_| me);
        if hold == self.held {
            return;
        }
        if let Some(e) = self.held.take().filter(|e| game::can_undo(*e)) {
            game::holds_on(e, false);
        }
        if let Some(e) = hold {
            game::holds_on(e, true);
        }
        self.held = hold;
    }

    pub fn deserted(&self, mine: Option<(Entity, i32)>, heard: bool) -> bool {
        !heard && mine.is_some_and(|m| self.car == Some(m.0) && (m.1 == DRIVER || airborne(m.0)))
    }

    pub fn takes_over(&mut self, now: f64, me: Entity, mine: Option<(Entity, i32)>, pilot: bool) -> bool {
        let empty = !pilot && mine.is_some_and(|m| m.1 != DRIVER && self.car == Some(m.0) && game::alive(m.0)
            && game::in_seat(m.0, DRIVER).is_none() && airborne(m.0));
        if !empty {
            self.empty = None;
            return false;
        }
        if now - *self.empty.get_or_insert(now) < EMPTY_MS || now - self.given < AGAIN_MS && self.given > 0.0 || !game::steady(me) {
            return false;
        }
        self.given = now;
        true
    }
}
