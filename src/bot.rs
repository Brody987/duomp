use std::time::{Duration, Instant};

use duomp::link::{Link, Role};
use duomp::state::{self, Car, Message, State, Traffic};

const SHOW: [&str; 10] = ["weapons on the back", "pistol in hand, 1 star", "aiming, 3 stars", "aiming, gun light on", "shooting, then a reload",
    "aiming a rifle", "crouching, no stars", "hands up", "phone", "nothing"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["record", code, file] => return record(Role::Join { code: code.into() }, file),
        ["replay", identity, file] => return replay(Role::Host { identity: identity.into() }, file),
        ["record-host", identity, file] => return record(Role::Host { identity: identity.into() }, file),
        ["replay-join", code, file] => return replay(Role::Join { code: code.into() }, file),
        ["punch", code, file] => return punch(code, file),
        ["ride", code] => return ride(code),
        ["chaos", identity, file] => return chaos(Role::Host { identity: identity.into() }, Some(file)),
        ["chaos-join", code] => return chaos(Role::Join { code: code.into() }, None),
        _ => {}
    }
    let (args, folder) = match args[..] {
        [a, b, folder] => (vec![a, b], Some(std::path::PathBuf::from(folder))),
        _ => (args, None),
    };
    let (role, hosting) = match args[..] {
        ["host", file] => (Role::Host { identity: file.into() }, true),
        ["join", code] => (Role::Join { code: code.into() }, false),
        _ => return eprintln!("use: duomp-bot join CODE | duomp-bot host IDENTITY-FILE  (BOT_NAME=name; several joins make a lobby of up to six)"),
    };
    let link = Link::start_with(role, std::sync::Arc::new(|l| println!("{l}")), folder);
    let (start, mut shown, mut heard, mut cars, mut told) = (Instant::now(), false, 0u32, 0u32, 0);
    let mut police = [0u32; 2];
    let mut players = std::collections::BTreeMap::<u8, (u32, String)>::new();
    let (mut angle, mut last) = (0.0f32, 0.0f32);
    let (mut showing, mut shots) = (usize::MAX, 0u8);
    let mut stand = None::<([f32; 3], f32)>;
    let mut near = State { clock: [12, 0, 0], ..State::default() };
    while !link.status().failed {
        let t = start.elapsed().as_secs_f32();
        if let Some(code) = link.status().code.filter(|_| !shown) {
            println!("CODE {code}");
            shown = true;
        }
        while let Some((from, m)) = link.receive_from() {
            match duomp::police::Police::decode(&m) {
                Some(duomp::police::Police::OnFoot(c)) => police[0] += c.people.len() as u32,
                Some(duomp::police::Police::Cars(t)) => police[1] += t.cars.len() as u32,
                None => {}
            }
            match Message::decode(&m) {
                Some(Message::Player(s)) => {
                    heard += 1;
                    let e = players.entry(from).or_insert((0, String::new()));
                    (e.0, e.1) = (e.0 + 1, s.name.clone());
                    if from == duomp::link::HOST_ID || players.len() == 1 || near.name == s.name { near = s }
                }
                Some(Message::Traffic(t)) => cars += t.cars.len() as u32,
                None => {}
            }
        }
        if hosting && std::env::var("BOT_CARS").is_ok() {
            let car = |i: u16| Car { id: i, model: 1, pos: [near.pos[0] + f32::from(i) * 6.0, near.pos[1], near.pos[2]], ..Car::default() };
            link.send(Message::Traffic(Traffic { time: start.elapsed().as_millis() as u32, cars: (1..=24).map(car).collect() }).encode());
        }
        let sprint = std::env::var("BOT_SPRINT").is_ok();
        let (radius, turn) = match (sprint, (t / 10.0) as u32 % 2) {
            (false, _) => (4.0, 0.4),
            (true, 0) => (8.0, 0.2),
            (true, _) => (8.0, 0.8),
        };
        angle += turn * (t - last);
        last = t;
        let (sin, cos) = angle.sin_cos();
        let me = State {
            time: start.elapsed().as_millis() as u32,
            flags: if hosting { state::HOST } else { 0 },
            pos: [near.pos[0] + radius * cos, near.pos[1] + radius * sin, near.pos[2]],
            vel: [-radius * turn * sin, radius * turn * cos, 0.0],
            heading: (angle + std::f32::consts::FRAC_PI_2) % std::f32::consts::TAU,
            summon: 0,
            wanted: std::env::var("BOT_WANTED").ok().and_then(|w| w.parse().ok()).unwrap_or(0),
            name: std::env::var("BOT_NAME").unwrap_or_else(|_| format!("Bot {}", link.status().me)),
            ..near.clone()
        };
        if let Some(gun) = std::env::var("BOT_GUN").ok().and_then(|g| u32::from_str_radix(&g, 16).ok()) {
            let aim = [me.pos[0] + me.vel[0] * 8.0, me.pos[1] + me.vel[1] * 8.0, me.pos[2] + 1.0];
            let moves = duomp::moves::Moves { time: me.time, action: duomp::moves::Action::Aim, weapon: gun, aim, ..Default::default() };
            link.send(moves.encode());
        }
        let mut me = me;
        if std::env::var("BOT_AHEAD").is_ok() {
            if near.pos[0] != 0.0 {
                stand.get_or_insert((near.pos, near.heading));
            }
            let at = stand.unwrap_or((near.pos, near.heading));
            let (s, c) = at.1.sin_cos();
            (me.pos, me.vel, me.heading) = ([at.0[0] - s * 2.5 + c * 0.9, at.0[1] + c * 2.5 + s * 0.9, at.0[2]], [0.0; 3], at.1);
        }
        if let Ok(order) = std::env::var("BOT_SHOW") {
            use duomp::moves::{Action as A, Moves};
            const PISTOL: u32 = 0x362C_337E;
            const RIFLE: u32 = 0x5DD5_E66D;
            let order: Vec<usize> = order.split(',').filter_map(|n| n.parse().ok()).filter(|n| order.contains(',') && *n < SHOW.len()).collect();
            let turn = (t / 6.0) as usize;
            let step = if order.is_empty() { turn % SHOW.len() } else { order[turn % order.len()] };
            if step != showing {
                showing = step;
                println!("SHOW {}", SHOW[step]);
            }
            let (gun, action) = match step {
                0 => (0, A::None),
                1 => (PISTOL, A::None),
                2..=4 => (PISTOL, A::Aim),
                5 => (RIFLE, A::Aim),
                6 => (0, A::Crouch),
                7 => (0, A::HandsUp),
                8 => (0, A::Phone),
                _ => (0, A::None),
            };
            let into = t % 6.0;
            shots = if step == 4 { (into * 3.0) as u8 } else { shots };
            me.wanted = match step { 1 => 1, 2 | 3 => 3, _ => 0 };
            let aim = [near.pos[0] - 8.0 * cos, near.pos[1] - 8.0 * sin, near.pos[2] + 0.8];
            let m = Moves { time: me.time, action, weapon: gun, aim, shots, reloads: u8::from(step >= 4 && (step > 4 || into > 4.0)), ..Default::default() };
            link.send(m.encode());
            if (t * 60.0) as u32 % 30 == 0 {
                for p in duomp::arms::pretend(gun, step == 3, &[PISTOL, RIFLE]) {
                    link.send(p);
                }
            }
        }
        link.send(Message::Player(me).encode());
        if t as u32 / 5 > told {
            told = t as u32 / 5;
            let s = link.status();
            println!("{t:4.0}s connected {} {} ping {:?} ms, heard {heard} and {cars} cars, police {police:?} (on foot, cars) from {:?} at {} stars", s.connected, s.route, s.ping_ms, near.name, near.wanted);
            println!("LOBBY me {} players {:?} first friend {:?} passed on {} refused {} heard {players:?}", s.me, s.players.iter().map(|p| p.id).collect::<Vec<_>>(), s.primary, s.relayed, s.refused);
        }
        std::thread::sleep(Duration::from_millis(16));
    }
}

fn start(role: Role) -> Link {
    Link::start_with(role, std::sync::Arc::new(|l| println!("{l}")), None)
}

fn record(role: Role, file: &str) {
    use std::io::Write;
    let hosting = matches!(role, Role::Host { .. });
    let link = start(role);
    let mut shown = false;
    let mut out = std::io::BufWriter::new(std::fs::File::create(file).expect("the file"));
    let (began, mut near, mut packets) = (Instant::now(), None::<State>, 0u32);
    let mut told = 0;
    while !link.status().failed {
        let ms = began.elapsed().as_millis() as u32;
        if let Some(code) = link.status().code.filter(|_| !shown) {
            println!("CODE {code}");
            shown = true;
        }
        while let Some(m) = link.receive() {
            out.write_all(&ms.to_le_bytes()).and_then(|()| out.write_all(&(m.len() as u32).to_le_bytes())).and_then(|()| out.write_all(&m)).expect("writing");
            packets += 1;
            if let Some(Message::Player(s)) = Message::decode(&m) {
                near = Some(s);
            }
        }
        if let Some(n) = &near {
            let ride = n.ride.clone().map(|r| state::Ride { seat: 0, yours: true, id: 0, ..r });
            let beside = [n.pos[0] + 1.5 * n.heading.cos(), n.pos[1] + 1.5 * n.heading.sin(), n.pos[2]];
            let flags = if ride.is_some() { state::IN_VEHICLE } else { 0 } | if hosting { state::HOST } else { 0 };
            let me = State { time: ms, flags, ride, pos: beside, summon: 0, name: "Bot".into(), ..n.clone() };
            link.send(Message::Player(me).encode());
        }
        if ms / 5000 > told {
            told = ms / 5000;
            let _ = out.flush();
            println!("{} s, {packets} packets, connected {}", ms / 1000, link.status().connected);
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn punch(code: &str, file: &str) {
    use std::io::Write;
    use duomp::people::{Crowd, Hit, Hits};
    let link = start(Role::Join { code: code.into() });
    let mut out = std::io::BufWriter::new(std::fs::File::create(file).expect("the file"));
    let began = Instant::now();
    let (mut host, mut target, mut lost, mut next, mut told) = (None::<State>, None::<(u16, [f32; 3])>, 0u16, 30_000u32, 0);
    while !link.status().failed {
        let ms = began.elapsed().as_millis() as u32;
        while let Some(m) = link.receive() {
            out.write_all(&ms.to_le_bytes()).and_then(|()| out.write_all(&(m.len() as u32).to_le_bytes())).and_then(|()| out.write_all(&m)).expect("writing");
            if let Some(Message::Player(s)) = Message::decode(&m) {
                host = Some(s);
            } else if let (Some(c), Some(h)) = (Crowd::decode(&m), &host) {
                let d = |p: [f32; 3]| (p[0] - h.pos[0]).hypot(p[1] - h.pos[1]);
                match target {
                    Some((id, _)) => {
                        if let Some(p) = c.people.iter().find(|p| p.id == id) {
                            target = Some((id, p.pos));
                        }
                    }
                    None if ms > 25_000 => {
                        target = c.people.iter().filter(|p| d(p.pos) > 2.0).min_by(|a, b| d(a.pos).total_cmp(&d(b.pos))).map(|p| (p.id, p.pos));
                        if let Some(t) = target {
                            println!("{} s: target {} at {:.1} m from the host", ms / 1000, t.0, d(t.1));
                        }
                    }
                    None => {}
                }
            }
        }
        if let Some(h) = &host {
            let at = target.map_or([h.pos[0] + 1.5, h.pos[1], h.pos[2]], |t| [t.1[0] + 0.9, t.1[1], t.1[2]]);
            let me = State { time: ms, flags: 0, ride: None, pos: at, vel: [0.0; 3], summon: 0, name: "Bot".into(), wanted: 0, ..h.clone() };
            link.send(Message::Player(me).encode());
        }
        if let Some((id, _)) = target.filter(|_| ms >= next && lost < 120) {
            lost += 20;
            next = ms + 3500;
            link.send(Hits(vec![Hit { id, lost, dead: false }]).encode());
            println!("{} s: hit {id}, lost {lost} in all", ms / 1000);
        }
        if ms / 5000 > told {
            told = ms / 5000;
            let _ = out.flush();
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

fn ride(code: &str) {
    let link = start(Role::Join { code: code.into() });
    let (mut host, mut parked) = (None::<State>, std::collections::HashMap::<u16, state::Car>::new());
    let (mut taken, mut used, mut at) = (None::<(state::Car, Instant)>, Vec::new(), None::<[f32; 3]>);
    let (began, mut free, mut cops) = (Instant::now(), Instant::now(), Instant::now());
    let gap = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[1] - b[1]);
    while !link.status().failed {
        while let Some(m) = link.receive() {
            match Message::decode(&m) {
                Some(Message::Player(s)) => host = Some(s),
                Some(Message::Traffic(t)) => t.cars.into_iter().for_each(|c| {
                    if c.driver == 0 && c.vel[0].hypot(c.vel[1]) < 0.1 { parked.insert(c.id, c) } else { parked.remove(&c.id) };
                }),
                None => {}
            }
        }
        let Some(h) = &host else { std::thread::sleep(Duration::from_millis(10)); continue };
        if taken.is_none() && free.elapsed().as_secs() >= 8 {
            let near = parked.values().filter(|c| !used.contains(&c.id) && gap(c.pos, h.pos) > 6.0);
            if let Some(c) = near.min_by(|a, b| gap(a.pos, h.pos).total_cmp(&gap(b.pos, h.pos))) {
                println!("{:.0} s: gets into {} at {:.0} m", began.elapsed().as_secs_f32(), c.id, gap(c.pos, h.pos));
                used.push(c.id);
                taken = Some((c.clone(), Instant::now()));
            }
        }
        let mut me = State { time: began.elapsed().as_millis() as u32, flags: 0, ride: None, vel: [0.0; 3], summon: 0, wanted: 0, name: "Bot".into(), ..h.clone() };
        me.pos = at.unwrap_or([h.pos[0] + 1.5, h.pos[1], h.pos[2]]);
        if let Some((c, since)) = &taken {
            let t = since.elapsed().as_secs_f32() - 2.0;
            let (way, speed) = match t {
                t if t < 0.0 => (0.0, 0.0),
                t if t < 2.0 => (2.0 * t * t, 4.0 * t),
                t if t < 7.0 => (8.0 + 8.0 * (t - 2.0), 8.0),
                _ => (48.0, 0.0),
            };
            let ahead = [-c.rot[2].sin(), c.rot[2].cos()];
            let pos = [c.pos[0] + ahead[0] * way, c.pos[1] + ahead[1] * way, c.pos[2]];
            let vel = [ahead[0] * speed, ahead[1] * speed, 0.0];
            if t > 10.0 {
                println!("{:.0} s: gets out", began.elapsed().as_secs_f32());
                at = Some([pos[0] - 1.6 * ahead[1], pos[1] + 1.6 * ahead[0], pos[2]]);
                (taken, free) = (None, Instant::now());
            } else {
                me.flags = state::IN_VEHICLE;
                (me.pos, me.vel, me.heading) = (pos, vel, c.rot[2]);
                me.ride = Some(state::Ride { model: c.model, pos, rot: c.rot, vel, seat: -1, yours: false, id: c.id });
            }
        }
        link.send(Message::Player(me).encode());
        let secs = began.elapsed().as_secs();
        if (14..34).contains(&secs) && cops.elapsed().as_millis() > 150
            && let Some(c) = parked.values().next()
        {
            use duomp::{people::{Act, Crowd, Someone}, police::Police};
            cops = Instant::now();
            let (time, at) = (began.elapsed().as_millis() as u32, |x: f32| [h.pos[0] + x, h.pos[1] + 5.0, h.pos[2]]);
            let people = [1u16, 2].map(|id| Someone { id, model: h.model, pos: at(f32::from(id) * 2.0), vel: [0.0; 2], heading: 0.0, act: Act::Up });
            link.send(Police::OnFoot(Crowd { time, people: people.to_vec() }).encode());
            let car = state::Car { id: 1, driver: h.model, pos: [h.pos[0] - 12.0, h.pos[1], h.pos[2]], ..c.clone() };
            link.send(Police::Cars(state::Traffic { time, cars: vec![car] }).encode());
        }
        std::thread::sleep(Duration::from_millis(33));
    }
}

fn replay(role: Role, file: &str) {
    let all = std::fs::read(file).expect("the file");
    let (mut rest, mut packets) = (&all[..], Vec::new());
    while let Some((head, tail)) = rest.split_first_chunk::<8>() {
        let (ms, n) = (u32::from_le_bytes([head[0], head[1], head[2], head[3]]), u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize);
        let Some((m, tail)) = tail.split_at_checked(n) else { break };
        packets.push((ms, m));
        rest = tail;
    }
    let link = start(role);
    let mut shown = false;
    while !link.status().connected {
        if let Some(code) = link.status().code.filter(|_| !shown) {
            println!("CODE {code}");
            shown = true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("playing {} packets", packets.len());
    let (began, first) = (Instant::now(), packets.first().map_or(0, |p| p.0));
    for (ms, m) in packets {
        while began.elapsed().as_millis() < u128::from(ms - first) {
            while link.receive().is_some() {}
            std::thread::sleep(Duration::from_millis(2));
        }
        if !link.status().connected {
            return println!("they left");
        }
        link.send(m.to_vec());
    }
    println!("played to the end");
    std::thread::sleep(Duration::from_secs(2));
}

const CHAOS: [(&str, u32); 15] = [("pass", 30), ("meet", 26), ("fall", 12), ("cover", 10), ("shoot", 14), ("looks", 14), ("cars", 24), ("die", 14), ("away", 10),
    ("silent", 8), ("poses", 16), ("jump", 8), ("flicker", 12), ("melee", 8), ("walk", 8)];

fn chaos(role: Role, file: Option<&str>) {
    use duomp::{moves::{Action as A, Moves}, people::Crowd};
    const PISTOL: u32 = 0x362C_337E;
    const RIFLE: u32 = 0x5DD5_E66D;
    const JASON: u64 = 0xFBF1_DAE4_1545_B75D;
    const LUCIA: u64 = 0x6B13_B6B4_3F95_9856;
    let hosting = matches!(role, Role::Host { .. });
    let mut packets = Vec::new();
    if let Some(file) = file {
        let all = std::fs::read(file).expect("the file");
        let mut rest = &all[..];
        while let Some((head, tail)) = rest.split_first_chunk::<8>() {
            let (ms, n) = (u32::from_le_bytes([head[0], head[1], head[2], head[3]]), u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize);
            let Some((m, tail)) = tail.split_at_checked(n) else { break };
            packets.push((ms, m.to_vec()));
            rest = tail;
        }
    }
    let picked = std::env::var("CHAOS").unwrap_or_default();
    let plan: Vec<(&str, u32)> = match picked.is_empty() {
        true => CHAOS.to_vec(),
        false => picked.split(',').filter_map(|n| CHAOS.iter().find(|c| c.0 == n).copied()).collect(),
    };
    let whole: u32 = plan.iter().map(|p| p.1).sum::<u32>() * 1000;
    let link = start(role);
    let (began, mut shown, mut doing) = (Instant::now(), false, "");
    let (mut me, mut cars, mut at, mut lap) = (None::<State>, Vec::<Car>::new(), 0usize, 0u32);
    let (mut stand, mut shots, mut told) = ([0.0f32; 3], 0u8, 0);
    let (first, last) = (packets.first().map_or(0, |p| p.0), packets.last().map_or(1, |p| p.0));
    while !link.status().failed {
        let ms = began.elapsed().as_millis() as u32;
        if let Some(code) = link.status().code.filter(|_| !shown) {
            println!("CODE {code}");
            shown = true;
        }
        while let Some(m) = link.receive() {
            match Message::decode(&m) {
                Some(Message::Player(s)) => me = Some(s),
                Some(Message::Traffic(t)) if !hosting => cars = t.cars,
                _ => {}
            }
        }
        let Some(p) = &me else { std::thread::sleep(Duration::from_millis(15)); continue };
        let mut into = ms % whole;
        let (what, long) = plan.iter().copied().find(|c| { let here = into < c.1 * 1000; if !here { into -= c.1 * 1000 } here }).expect("in the plan");
        let t = into as f32 / 1000.0;
        if what != doing {
            println!("{:.0} s: {what}", ms / 1000);
            (doing, stand) = (what, [p.pos[0] + 3.0, p.pos[1] + 2.0, p.pos[2]]);
        }
        while let Some((at_ms, m)) = packets.get(at) {
            if at_ms - first + lap * (last - first + 50) > ms { break }
            at += 1;
            if what == "silent" { continue }
            if let Some(Message::Traffic(mut t)) = Message::decode(m) {
                (t.time, cars) = (ms, t.cars.clone());
                link.send(Message::Traffic(t).encode());
            } else if let Some(mut c) = Crowd::decode(m) {
                c.time = ms;
                link.send(c.encode());
            }
        }
        if at >= packets.len() && !packets.is_empty() { (at, lap) = (0, lap + 1) }
        if what == "silent" { std::thread::sleep(Duration::from_millis(33)); continue }
        let mut m = Moves { time: ms, action: A::None, shots, ..Default::default() };
        let mut s = State { time: ms, flags: 0, pos: stand, vel: [0.0; 3], summon: 0, wanted: 0, ride: None, model: JASON, health: 170, name: "Chaos".into(), ..p.clone() };
        let half = (t * 2.0) as u32;
        match what {
            "meet" => {
                let far = if t < 10.0 { 420.0 } else { (420.0 - (t - 10.0) * 35.0).max(4.0) };
                s.pos[0] = p.pos[0] + far;
                if far > 5.0 && t >= 10.0 { s.vel = [-35.0, 0.0, 0.0] }
                if t >= 10.0 && far > 5.0 && let Some(c) = cars.first() {
                    s.flags |= state::IN_VEHICLE;
                    s.ride = Some(state::Ride { model: c.model, pos: s.pos, rot: [0.0, 0.0, 1.57], vel: s.vel, seat: -1, yours: false, id: 0 });
                }
            }
            "pass" => {
                let a = t * 0.35;
                let far = 197.0 + 48.0 * a.cos();
                s.pos = [p.pos[0] + far, p.pos[1] + 20.0 * a.sin(), p.pos[2]];
                s.vel = [-16.8 * a.sin(), 7.0 * a.cos(), 0.0];
                s.flags |= (1 + half as u8 / 4 % 3) << state::GAIT_SHIFT;
                m.weapon = if half % 12 < 6 { PISTOL } else { 0 };
                if half % 2 == 0 && into % 200 < 34 {
                    for p in duomp::arms::pretend(m.weapon, false, &[PISTOL, RIFLE]) { link.send(p); }
                }
            }
            "fall" => if (t as u32) % 4 < 2 { m.action = A::Ragdoll; s.pos[2] -= 0.0 },
            "cover" => if (t as u32) % 5 < 4 { m.action = A::Cover; m.scenario = 1 },
            "shoot" => {
                (m.weapon, m.action) = (if half % 8 < 4 { PISTOL } else { RIFLE }, A::Aim);
                m.aim = [p.pos[0] + 5.0, p.pos[1], p.pos[2] + 1.0];
                shots = (t * 6.0) as u8;
                (m.shots, m.reloads) = (shots, (t / 3.0) as u8);
                s.wanted = 3;
            }
            "looks" => s.model = [LUCIA, JASON, 0x1234, cars.first().map_or(1, |c| c.model), LUCIA, 0, JASON][(t / 2.0) as usize % 7],
            "cars" => if let Some(c) = cars.get((t / 4.0) as usize % cars.len().max(1)) {
                let drive = t % 4.0;
                if drive < 3.2 {
                    let ahead = [-c.rot[2].sin(), c.rot[2].cos()];
                    let v = 14.0 * drive;
                    s.flags |= state::IN_VEHICLE;
                    s.pos = [p.pos[0] + 6.0 + ahead[0] * v * drive / 2.0, p.pos[1] + 6.0 + ahead[1] * v * drive / 2.0, p.pos[2]];
                    s.vel = [ahead[0] * v, ahead[1] * v, 0.0];
                    let seat = [-1, 0, 1, 7][(t / 4.0) as usize % 4];
                    s.ride = Some(state::Ride { model: c.model, pos: s.pos, rot: c.rot, vel: s.vel, seat, yours: false, id: c.id });
                }
            },
            "die" => if t % 7.0 < 5.0 { s.flags |= state::DEAD; s.health = 0 },
            "away" => s.pos = if half % 6 < 3 { [p.pos[0] + 3000.0, p.pos[1] + 900.0, p.pos[2] + 40.0] } else { stand },
            "poses" => m.action = [A::HandsUp, A::Climb, A::Swim, A::Ladder, A::SkyDive, A::Parachute, A::Fall, A::Crouch][half as usize / 4 % 8],
            "jump" => if half % 3 == 0 { s.flags |= state::JUMPING; s.vel[2] = 3.0 },
            "flicker" => {
                m.action = [A::Ragdoll, A::Aim, A::Cover, A::Melee, A::None, A::Crouch, A::Ragdoll, A::Cover][(t * 3.0) as usize % 8];
                m.weapon = if half % 2 == 0 { PISTOL } else { 0 };
                m.aim = [p.pos[0], p.pos[1] + 9.0, p.pos[2]];
                if (t * 3.0) as u32 % 5 == 0 { s.flags |= state::JUMPING }
            }
            "melee" => m.action = A::Melee,
            _ => {
                let a = t * 0.6;
                s.pos = [p.pos[0] + 5.0 * a.cos(), p.pos[1] + 5.0 * a.sin(), p.pos[2]];
                (s.vel, s.heading) = ([-3.0 * a.sin(), 3.0 * a.cos(), 0.0], a);
            }
        }
        let _ = long;
        if hosting {
            s.flags |= state::HOST;
            if (s.pos[0] - p.pos[0]).hypot(s.pos[1] - p.pos[1]) < 250.0 { s.flags |= state::SHARED }
        }
        link.send(Message::Player(s).encode());
        link.send(m.encode());
        if ms / 5000 > told {
            told = ms / 5000;
            println!("{} s connected {} {what}", ms / 1000, link.status().connected);
        }
        std::thread::sleep(Duration::from_millis(33));
    }
}
