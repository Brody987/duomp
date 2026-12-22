use std::{fs, path::{Path, PathBuf}, sync::{Arc, Mutex, mpsc as std_mpsc}, time::{Duration, Instant}};

use anyhow::{Context, Result, bail, ensure};
use data_encoding::BASE32_NOPAD;
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey, endpoint::{Connection, ConnectionError, QuicTransportConfig, VarInt, presets}};
use tokio::{sync::{Notify, mpsc}, time::{sleep, timeout}};

use crate::{handover::Desk, state::VERSION};

const ALPN: &[u8] = b"duomp/1";
pub type Secret = [u8; 8];

const SILENT_DIRECT: u32 = 10;
const SILENT_RELAY: u32 = 20;
const ALIVE: Duration = Duration::from_secs(3);

fn patience() -> QuicTransportConfig {
    QuicTransportConfig::builder().max_idle_timeout(Some(VarInt::from_u32(SILENT_RELAY * 1000).into()))
        .keep_alive_interval(ALIVE).default_path_keep_alive_interval(ALIVE).build()
}

#[derive(Default)]
struct Quiet { seen: u64, looks: u32 }

impl Quiet {
    fn gone(&mut self, came: u64, direct: bool) -> bool {
        self.looks = if came == self.seen { self.looks + 1 } else { 0 };
        self.seen = came;
        self.looks >= if direct { SILENT_DIRECT } else { SILENT_RELAY }
    }
}

async fn silence(conn: &Connection) {
    let mut quiet = Quiet::default();
    loop {
        sleep(Duration::from_secs(1)).await;
        let direct = conn.paths().iter().any(|p| p.is_selected() && p.is_ip());
        if quiet.gone(conn.stats().udp_rx.datagrams, direct) { return }
    }
}

pub fn code(id: EndpointId, secret: &Secret) -> String {
    let mut raw = id.as_bytes().to_vec();
    raw.extend(secret);
    BASE32_NOPAD.encode(&raw)
}

pub fn parse_code(text: &str) -> Result<(EndpointId, Secret)> {
    let clean: String = text.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_uppercase();
    let raw = BASE32_NOPAD.decode(clean.as_bytes()).ok().filter(|r| r.len() == 40)
        .context("that join code isn't complete: copy all of it")?;
    let id = EndpointId::from_bytes(raw[..32].try_into()?).context("that join code has a wrong letter in it")?;
    Ok((id, raw[32..].try_into()?))
}

fn keep(file: &Path, key: &SecretKey, secret: &Secret) -> Result<()> {
    let new = file.with_extension("new");
    fs::write(&new, [&key.to_bytes()[..], secret].concat())?;
    fs::rename(&new, file)?;
    Ok(())
}

fn fresh_secret() -> Secret {
    SecretKey::generate().to_bytes()[..8].try_into().expect("eight")
}

fn identity(file: &Path) -> Result<(SecretKey, Secret)> {
    if !file.exists() {
        let mut raw = SecretKey::generate().to_bytes().to_vec();
        raw.extend(&SecretKey::generate().to_bytes()[..8]);
        fs::write(file, raw).context("can't save the join code")?;
    }
    let raw = fs::read(file)?;
    ensure!(raw.len() == 40, "{} is damaged: delete it to get a new code", file.display());
    Ok((SecretKey::from_bytes(raw[..32].try_into()?), raw[32..].try_into()?))
}

pub enum Role { Host { identity: PathBuf }, Join { code: String } }

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub text: String,
    pub code: Option<String>,
    pub connected: bool,
    pub route: &'static str,
    pub ping_ms: Option<u32>,
    pub failed: bool,
    pub me: Id,
    pub players: Vec<Seat>,
    pub primary: Option<Id>,
    pub relayed: u64,
    pub refused: u64,
    pub moved: Option<String>,
}

pub type Log = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone)]
struct Shared { status: Arc<Mutex<Status>>, log: Log }

impl Shared {
    fn say(&self, text: &str) {
        (self.log)(&format!("link: {text}"));
        self.status.lock().unwrap().text = text.into();
    }
}

pub const MOST_PLAYERS: usize = 6;
pub type Id = u8;
pub const HOST_ID: Id = 0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seat { pub id: Id, pub serial: u16 }

#[derive(Clone, Copy)]
struct Sitting { serial: u16, who: u64, turn: u32 }

const TURN_KEPT: Duration = Duration::from_secs(60);
const TURN_AGAIN: Duration = Duration::from_secs(300);
const CODE_KEPT: Duration = Duration::from_secs(180);
const MOST_AWAY: usize = 16;

#[derive(Default)]
pub struct Lobby {
    seats: [Option<Sitting>; MOST_PLAYERS],
    serial: u16,
    turn: u32,
    away: Vec<(Sitting, Instant)>,
    given: Vec<(u64, Instant)>,
}

impl Lobby {
    pub fn take(&mut self, who: u64) -> Option<(Seat, Option<Seat>)> { self.take_at(who, Instant::now()) }

    fn take_at(&mut self, who: u64, now: Instant) -> Option<(Seat, Option<Seat>)> {
        let old = (1..MOST_PLAYERS).find(|&i| self.seats[i].is_some_and(|s| s.who == who));
        let was = old.map(|i| (i, self.seats[i].take().expect("found")));
        let Some(id) = (1..MOST_PLAYERS).find(|&i| self.seats[i].is_none()) else { return None };
        self.given.retain(|g| now - g.1 < TURN_AGAIN);
        let turn = was.map(|w| w.1.turn).or_else(|| {
            let turn = self.away.iter().find(|a| a.0.who == who && now - a.1 < TURN_KEPT)?.0.turn;
            if self.given.iter().any(|g| g.0 == who) { return None }
            if self.given.len() == MOST_AWAY { self.given.remove(0); }
            self.given.push((who, now));
            Some(turn)
        });
        self.away.retain(|a| a.0.who != who);
        let turn = turn.unwrap_or_else(|| { self.turn += 1; self.turn });
        self.serial = self.serial.wrapping_add(1).max(1);
        self.seats[id] = Some(Sitting { serial: self.serial, who, turn });
        Some((Seat { id: id as Id, serial: self.serial }, was.map(|(i, s)| Seat { id: i as Id, serial: s.serial })))
    }

    pub fn leave(&mut self, seat: Seat) -> bool { self.free(seat).is_some() }

    fn free(&mut self, seat: Seat) -> Option<Sitting> {
        self.seats.get_mut(usize::from(seat.id)).filter(|_| seat.id != HOST_ID)?.take_if(|s| s.serial == seat.serial)
    }

    fn lose(&mut self, seat: Seat, now: Instant) -> bool {
        let Some(s) = self.free(seat) else { return false };
        self.away.retain(|a| now - a.1 < CODE_KEPT);
        if self.away.len() == MOST_AWAY { self.away.remove(0); }
        self.away.push((s, now));
        true
    }

    fn throw_out(&mut self, seat: Seat) -> bool {
        let away = self.away.len();
        self.away.retain(|a| a.0.serial != seat.serial);
        self.leave(seat) || self.away.len() < away
    }

    fn forget_away(&mut self) { self.away.clear(); }

    fn knows(&self, who: u64, now: Instant) -> bool {
        self.seats.iter().flatten().any(|s| s.who == who) || self.away.iter().any(|a| a.0.who == who && now - a.1 < CODE_KEPT)
    }

    pub fn holds(&self, seat: Seat) -> bool {
        self.seats.get(usize::from(seat.id)).is_some_and(|s| s.is_some_and(|s| s.serial == seat.serial))
    }

    pub fn seats(&self) -> Vec<Seat> {
        let others = self.seats.iter().enumerate().filter_map(|(i, s)| s.map(|s| Seat { id: i as Id, serial: s.serial }));
        std::iter::once(Seat::default()).chain(others).collect()
    }

    pub fn primary(&self) -> Option<Id> {
        (1..MOST_PLAYERS).filter_map(|i| self.seats[i].map(|s| (s.turn, i as Id))).min().map(|s| s.1)
    }

    pub fn relay_to(&self, from: Id, packet: &[u8]) -> Vec<Id> {
        if !crate::state::kind::relayed(packet) { return Vec::new() }
        self.seats().into_iter().map(|s| s.id).filter(|&id| id != from && id != HOST_ID).collect()
    }
}

pub fn stamp(from: Id, packet: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(packet.len() + 1);
    b.push(from);
    b.extend_from_slice(packet);
    b
}

pub fn from_client(seat: Id, datagram: &[u8]) -> Option<&[u8]> {
    let (&from, rest) = datagram.split_first()?;
    (from == seat && !rest.is_empty()).then_some(rest)
}

pub fn from_host(me: Id, datagram: &[u8]) -> Option<(Id, &[u8])> {
    let (&from, rest) = datagram.split_first()?;
    let fine = usize::from(from) < MOST_PLAYERS && from != me && !rest.is_empty()
        && (from == HOST_ID || crate::state::kind::relayed(rest));
    fine.then_some((from, rest))
}

pub fn roster(seats: &[Seat], primary: Option<Id>) -> Vec<u8> {
    let mut b = vec![crate::state::kind::LOBBY, primary.unwrap_or(HOST_ID)];
    for s in seats {
        b.push(s.id);
        b.extend(s.serial.to_le_bytes());
    }
    b
}

pub fn read_roster(p: &[u8]) -> Option<(Vec<Seat>, Option<Id>)> {
    let (&[tag, primary], rest) = p.split_first_chunk::<2>()?;
    if tag != crate::state::kind::LOBBY || rest.len() % 3 != 0 || rest.len() / 3 > MOST_PLAYERS || usize::from(primary) >= MOST_PLAYERS {
        return None;
    }
    let seats: Vec<Seat> = rest.chunks(3).map(|c| Seat { id: c[0], serial: u16::from_le_bytes([c[1], c[2]]) }).collect();
    let fine = seats.iter().all(|s| usize::from(s.id) < MOST_PLAYERS) && seats.iter().enumerate().all(|(i, s)| seats[..i].iter().all(|o| o.id != s.id));
    fine.then(|| (seats, Some(primary).filter(|&p| p != HOST_ID)))
}

#[derive(Clone, Copy, Debug)]
pub enum Order {
    NewCode,
    Kick(Seat),
}

pub struct Link { orders: mpsc::UnboundedSender<Order>, pub desk: Arc<Desk>, shared: Shared, out: mpsc::Sender<Vec<u8>>, inbox: std_mpsc::Receiver<(Id, Vec<u8>)>, stop: Arc<Notify> }

impl Link {
    pub fn start(role: Role, log: Log) -> Link { Link::start_with(role, log, None) }

    pub fn start_with(role: Role, log: Log, folder: Option<PathBuf>) -> Link {
        let shared = Shared { status: Arc::default(), log };
        let (out, outbox) = mpsc::channel(64);
        let (orders, told) = mpsc::unbounded_channel();
        let (inlet, inbox) = std_mpsc::sync_channel(512);
        let stop = Arc::new(Notify::new());
        let desk = Arc::new(Desk::new(folder));
        let parcels = desk.clone();
        let (s, halt) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            let run = async {
                let pipe = Pipe { orders: told, outbox, inlet, shared: s.clone(), desk: parcels, token: game_token() };
                go(role, pipe, &halt).await
            };
            let done = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()
                .context("no network thread").and_then(|rt| {
                    let r = rt.block_on(run);
                    rt.shutdown_timeout(Duration::from_secs(1));
                    r
                });
            let mut status = s.status.lock().unwrap();
            status.connected = false;
            if let Err(e) = done {
                status.failed = true;
                status.text = format!("{e:#}");
                (s.log)(&format!("link: stopped: {e:#}"));
            }
        });
        Link { orders, desk, shared, out, inbox, stop }
    }

    pub fn status(&self) -> Status { self.shared.status.lock().unwrap().clone() }
    pub fn order(&self, what: Order) { let _ = self.orders.send(what); }
    pub fn send(&self, packet: Vec<u8>) { let _ = self.out.try_send(packet); }
    pub fn receive(&self) -> Option<Vec<u8>> { self.receive_from().map(|p| p.1) }
    pub fn receive_from(&self) -> Option<(Id, Vec<u8>)> { self.inbox.try_recv().ok() }
}

impl Drop for Link { fn drop(&mut self) { self.stop.notify_one() } }

struct Pipe { orders: mpsc::UnboundedReceiver<Order>, outbox: mpsc::Receiver<Vec<u8>>, inlet: std_mpsc::SyncSender<(Id, Vec<u8>)>, shared: Shared, desk: Arc<Desk>, token: u64 }

fn route(conn: &Connection, shared: &Shared) {
    let paths = conn.paths();
    let path = paths.iter().find(|p| p.is_selected());
    let mut s = shared.status.lock().unwrap();
    let route = path.as_ref().map_or("", |p| if p.is_ip() { "direct" } else { "through a relay" });
    if route != s.route { (shared.log)(&format!("link: route {route}")); s.route = route; }
    s.ping_ms = path.map(|p| p.rtt().as_millis() as u32);
}

impl Pipe {
    async fn carry(&mut self, conn: &Connection, me: Id, code: &mut (EndpointId, Secret)) -> bool {
        let _bye = Bye(conn.clone());
        while self.outbox.try_recv().is_ok() {}
        {
            let mut s = self.shared.status.lock().unwrap();
            (s.connected, s.me, s.players, s.primary) = (true, me, vec![Seat::default()], None);
        }
        self.shared.say("Connected");
        (self.shared.log)(&format!("lobby: in as player {me}"));
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let saves = self.desk.clone().serve(conn.clone(), false, self.shared.log.clone());
        tokio::pin!(saves);
        let quiet = silence(conn);
        tokio::pin!(quiet);
        let (mut primary, mut dropped) = (false, 0u32);
        loop {
            tokio::select! {
                () = &mut quiet => {
                    conn.close(0u32.into(), SILENT);
                    break;
                }
                () = &mut saves => {}
                Some(packet) = self.outbox.recv() => {
                    if primary || crate::state::kind::from_anyone(&packet) {
                        let _ = conn.send_datagram(stamp(me, &packet).into());
                    }
                }
                got = conn.read_datagram() => match got {
                    Ok(d) => match from_host(me, &d) {
                        Some((HOST_ID, p)) if p.first() == Some(&crate::state::kind::LOBBY) => {
                            if let Some((players, first)) = read_roster(p) {
                                primary = first == Some(me);
                                let mut s = self.shared.status.lock().unwrap();
                                if s.players != players || s.primary != first {
                                    (self.shared.log)(&format!("lobby: {} in, first friend {:?}, me {me}", players.len(), first));
                                }
                                (s.players, s.primary) = (players, first);
                            }
                        }
                        Some((HOST_ID, p)) if p.first() == Some(&crate::state::kind::SECRET) => {
                            if let Ok(new) = Secret::try_from(&p[1..]) && new != code.1 {
                                code.1 = new;
                                (self.shared.log)("lobby: the host has another join code now");
                                self.shared.status.lock().unwrap().moved = Some(self::code(code.0, &new));
                            }
                        }
                        Some((from, p)) => { let _ = self.inlet.try_send((from, p.to_vec())); }
                        None => {
                            dropped += 1;
                            if dropped.is_power_of_two() { (self.shared.log)(&format!("lobby: refused {dropped} packets with a wrong number")) }
                        }
                    },
                    Err(_) => break,
                },
                _ = tick.tick() => route(conn, &self.shared),
            }
        }
        let why = conn.closed().await;
        (self.shared.log)(&format!("link: ended: {why}"));
        let mut s = self.shared.status.lock().unwrap();
        (s.connected, s.ping_ms, s.route, s.players, s.primary) = (false, None, "", Vec::new(), None);
        matches!(why, ConnectionError::ApplicationClosed(c) if c.error_code == KICKED.into())
    }
}

pub fn game_token() -> u64 {
    use std::hash::{BuildHasher, RandomState};
    static TOKEN: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *TOKEN.get_or_init(|| RandomState::new().hash_one(std::time::Instant::now()))
}

const SILENT: &[u8] = b"silent";

struct Bye(Connection);
impl Drop for Bye { fn drop(&mut self) { self.0.close(0u32.into(), b"bye") } }

async fn stay(ep: Endpoint, halt: &Notify, work: impl Future<Output = Result<()>>) -> Result<()> {
    let r = tokio::select! { r = work => r, () = halt.notified() => Ok(()) };
    let _ = timeout(Duration::from_secs(1), ep.close()).await;
    r
}

async fn go(role: Role, pipe: Pipe, halt: &Notify) -> Result<()> {
    pipe.shared.say("Going online...");
    match role {
        Role::Host { identity: file } => {
            let (key, secret) = identity(&file)?;
            let ep = Endpoint::builder(presets::N0).secret_key(key.clone()).alpns(vec![ALPN.to_vec()]).transport_config(patience()).bind().await?;
            stay(ep.clone(), halt, async move {
                pipe.shared.status.lock().unwrap().code = Some(code(ep.id(), &secret));
                if timeout(Duration::from_secs(20), ep.online()).await.is_err() {
                    pipe.shared.say("No relay answered: check this PC's internet");
                }
                host_kept(ep, secret, Some((file, key)), pipe).await
            }).await
        }
        Role::Join { code } => {
            let (id, secret) = parse_code(&code)?;
            let ep = Endpoint::builder(presets::N0).transport_config(patience()).bind().await?;
            stay(ep.clone(), halt, join(ep, id.into(), secret, pipe)).await
        }
    }
}

const OK: u8 = 1;
const WRONG_CODE: u8 = 0;
const WRONG_VERSION: u8 = 2;
const FULL: u8 = 3;
const KICKED: u32 = 2;

async fn let_in(conn: &Connection, hub: &Mutex<Hub>) -> Result<Seat> {
    let (mut send, mut recv) = conn.accept_bi().await?;
    let mut got = [0; 10];
    recv.read_exact(&mut got).await?;
    let is = |secret: &Secret| got[2..10].iter().zip(secret).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
    let same = |h: &Hub| is(&h.secret);
    let old = |h: &Hub| h.old.iter().any(is);
    let right_version = got[..2] == VERSION.to_le_bytes();
    let mut answer = {
        let h = hub.lock().unwrap();
        if same(&h) { if right_version { OK } else { WRONG_VERSION } } else if right_version && old(&h) { OK } else { WRONG_CODE }
    };
    let mut token = [0; 8];
    if answer == OK {
        recv.read_exact(&mut token).await?;
    }
    let mut seat = None;
    if answer == OK {
        let mut h = hub.lock().unwrap();
        let token = u64::from_le_bytes(token);
        match if same(&h) || (old(&h) && h.lobby.knows(token, Instant::now())) { h.lobby.take(token) } else { answer = WRONG_CODE; None } {
            Some((s, old)) => {
                if let Some(old) = old.and_then(|o| h.players.remove(&o.id)) {
                    old.1.close(1u32.into(), b"joined again");
                }
                seat = Some(s);
            }
            None if answer == OK => answer = FULL,
            None => {}
        }
    }
    send.write_all(&[answer, seat.map_or(0, |s| s.id)]).await?;
    send.finish()?;
    if let Some(s) = seat { return Ok(s) }
    let _ = timeout(Duration::from_secs(2), conn.closed()).await;
    bail!(match answer { WRONG_CODE => "wrong code", FULL => "the lobby is full (6 players)", _ => "a different Duomp version" })
}

const MOST_OLD: usize = 8;

#[derive(Default)]
struct Hub {
    secret: Secret,
    old: Vec<Secret>,
    moved: bool,
    lobby: Lobby,
    players: std::collections::BTreeMap<Id, (u16, Connection)>,
    desk: Option<Seat>,
    relayed: u64,
    refused: u64,
}

impl Hub {
    fn publish(&self, shared: &Shared) {
        let mut s = shared.status.lock().unwrap();
        (s.connected, s.me, s.players, s.primary) = (!self.players.is_empty(), HOST_ID, self.lobby.seats(), self.lobby.primary());
        (s.relayed, s.refused) = (self.relayed, self.refused);
    }
    fn tell_all(&self) {
        let r = roster(&self.lobby.seats(), self.lobby.primary());
        let new = [&[crate::state::kind::SECRET][..], &self.secret].concat();
        for (_, c) in self.players.values() {
            let _ = c.send_datagram(stamp(HOST_ID, &r).into());
            if self.moved { let _ = c.send_datagram(stamp(HOST_ID, &new).into()); }
        }
    }
}

#[cfg(test)]
async fn host(ep: Endpoint, secret: Secret, pipe: Pipe) -> Result<()> {
    host_kept(ep, secret, None, pipe).await
}

async fn host_kept(ep: Endpoint, secret: Secret, kept: Option<(PathBuf, SecretKey)>, mut pipe: Pipe) -> Result<()> {
    let hub = Arc::new(Mutex::new(Hub { secret, ..Hub::default() }));
    let mut orders = std::mem::replace(&mut pipe.orders, mpsc::unbounded_channel().1);
    let id = ep.id();
    let Pipe { mut outbox, inlet, shared, desk, .. } = pipe;
    shared.say("Waiting for your friends");
    let door = ep.clone();
    let (h, s) = (hub.clone(), shared.clone());
    let accepting = async move {
        while let Some(incoming) = door.accept().await {
            let (hub, shared, inlet, desk) = (h.clone(), s.clone(), inlet.clone(), desk.clone());
            tokio::spawn(async move {
                let log = shared.log.clone();
                let joined = timeout(Duration::from_secs(15), async {
                    let conn = incoming.await?;
                    let seat = let_in(&conn, &hub).await?;
                    anyhow::Ok((conn, seat))
                }).await;
                match joined {
                    Ok(Ok((conn, seat))) => serve(conn, seat, hub, shared, inlet, desk).await,
                    Ok(Err(e)) => log(&format!("lobby: turned someone away: {e:#}")),
                    Err(_) => log("lobby: turned someone away: too slow"),
                }
            });
        }
    };
    let sending = async {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                Some(packet) = outbox.recv() => {
                    let h = hub.lock().unwrap();
                    let first = h.lobby.primary();
                    let everyone = crate::state::kind::for_everyone(&packet);
                    let d = stamp(HOST_ID, &packet);
                    for (&id, (_, c)) in &h.players {
                        if everyone || Some(id) == first { let _ = c.send_datagram(d.clone().into()); }
                    }
                }
                Some(order) = orders.recv() => {
                    let mut h = hub.lock().unwrap();
                    if let Order::Kick(seat) = order {
                        if !h.lobby.throw_out(seat) { continue }
                        if h.players.get(&seat.id).is_some_and(|p| p.0 == seat.serial) && let Some((_, c)) = h.players.remove(&seat.id) { c.close(KICKED.into(), b"kicked") }
                        if h.desk == Some(seat) { h.desk = None }
                        (shared.log)(&format!("lobby: player {} was thrown out", seat.id));
                    } else {
                        h.lobby.forget_away();
                        h.old.clear();
                    }
                    let was = std::mem::replace(&mut h.secret, fresh_secret());
                    if h.old.len() == MOST_OLD { h.old.remove(0); }
                    h.old.push(was);
                    h.moved = true;
                    let saved = kept.as_ref().map_or(Ok(()), |(file, key)| keep(file, key, &h.secret));
                    (shared.log)(&format!("lobby: another join code from now on, written down {}", saved.is_ok()));
                    shared.status.lock().unwrap().code = Some(code(id, &h.secret));
                    h.tell_all();
                    h.publish(&shared);
                    drop(h);
                    if saved.is_err() { shared.say("The new code only lasts until you stop hosting: it couldn't be saved") }
                }
                _ = tick.tick() => {
                    let h = hub.lock().unwrap();
                    h.tell_all();
                    h.publish(&shared);
                    if let Some((_, c)) = h.lobby.primary().and_then(|p| h.players.get(&p)) { route(c, &shared) }
                }
            }
        }
    };
    tokio::select! { _ = accepting => {}, _ = sending => {} }
    Ok(())
}

async fn serve(conn: Connection, seat: Seat, hub: Arc<Mutex<Hub>>, shared: Shared, inlet: std_mpsc::SyncSender<(Id, Vec<u8>)>, desk: Arc<Desk>) {
    let log = shared.log.clone();
    let has_desk = {
        let mut h = hub.lock().unwrap();
        if !h.lobby.holds(seat) { return conn.close(1u32.into(), b"not in") }
        h.players.insert(seat.id, (seat.serial, conn.clone()));
        let free = h.desk.is_none_or(|d| !h.lobby.holds(d));
        if free { h.desk = Some(seat) }
        log(&format!("lobby: player {} joined (serial {}), {} in now, first friend {:?}{}", seat.id, seat.serial, h.players.len() + 1,
            h.lobby.primary(), if free { ", saves and logs go to them" } else { "" }));
        h.tell_all();
        h.publish(&shared);
        free
    };
    if has_desk {
        shared.say("Connected");
    }
    let extras = async {
        if !has_desk { return std::future::pending().await }
        desk.clone().serve(conn.clone(), true, log.clone()).await;
    };
    tokio::pin!(extras);
    let reading = async {
        while let Ok(d) = conn.read_datagram().await {
            let mut h = hub.lock().unwrap();
            if !h.lobby.holds(seat) { break }
            let Some(p) = from_client(seat.id, &d) else {
                h.refused += 1;
                if h.refused.is_power_of_two() { log(&format!("lobby: refused {} packets with a wrong number (last from player {})", h.refused, seat.id)) }
                continue;
            };
            let first = h.lobby.primary() == Some(seat.id);
            if first || crate::state::kind::from_anyone(p) {
                let _ = inlet.try_send((seat.id, p.to_vec()));
            }
            let to = h.lobby.relay_to(seat.id, p);
            if !to.is_empty() {
                for id in to {
                    if let Some((_, c)) = h.players.get(&id) { let _ = c.send_datagram(d.clone()); h.relayed += 1; }
                }
                if h.relayed % 10_000 < 5 { log(&format!("lobby: {} packets passed on so far", h.relayed)) }
            }
        }
    };
    tokio::select! { () = reading => {}, () = &mut extras => {}, () = silence(&conn) => {} }
    let goodbye = matches!(conn.close_reason(), Some(ConnectionError::ApplicationClosed(c)) if c.reason[..] != *SILENT);
    conn.close(0u32.into(), SILENT);
    let why = conn.closed().await;
    let mut h = hub.lock().unwrap();
    if if goodbye { h.lobby.leave(seat) } else { h.lobby.lose(seat, Instant::now()) } {
        h.players.remove(&seat.id);
    }
    if h.desk == Some(seat) { h.desk = None }
    log(&format!("lobby: player {} left ({why}), {} in now, first friend {:?}", seat.id, h.players.len() + 1, h.lobby.primary()));
    h.tell_all();
    h.publish(&shared);
    if h.players.is_empty() { shared.say("Waiting for your friends") }
}

async fn join(ep: Endpoint, to: EndpointAddr, secret: Secret, mut pipe: Pipe) -> Result<()> {
    let mut code = (to.id, secret);
    loop {
        pipe.shared.say("Looking for the host...");
        let linked = timeout(Duration::from_secs(20), async {
            let conn = ep.connect(to.clone(), ALPN).await?;
            let (mut send, mut recv) = conn.open_bi().await?;
            send.write_all(&VERSION.to_le_bytes()).await?;
            send.write_all(&code.1).await?;
            send.write_all(&pipe.token.to_le_bytes()).await?;
            send.finish()?;
            let mut answer = [0];
            recv.read_exact(&mut answer).await?;
            let mut id = [0];
            if answer[0] == OK { recv.read_exact(&mut id).await?; }
            anyhow::Ok((conn, answer[0], id[0]))
        }).await;
        match linked {
            Ok(Ok((conn, OK, me))) if (1..MOST_PLAYERS as u8).contains(&me) => {
                if pipe.carry(&conn, me, &mut code).await { bail!("The host removed you from the game") }
            }
            Ok(Ok((conn, answer, _))) => {
                conn.close(0u32.into(), b"refused");
                (pipe.shared.log)(&format!("lobby: the host said no ({answer})"));
                bail!(match answer {
                    WRONG_CODE => "That code is wrong: ask for it again",
                    FULL => "That game is full: six are playing",
                    _ => "You have different Duomp versions",
                });
            }
            Ok(Err(e)) => pipe.shared.say(&format!("Can't reach the host yet ({e:#})")),
            Err(_) => pipe.shared.say("Can't reach the host yet (no answer)"),
        }
        sleep(Duration::from_secs(2)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lobby_hands_out_numbers_up_to_six_and_frees_them() {
        let who = |n: u8| u64::from(n);
        let mut l = Lobby::default();
        assert_eq!((l.seats(), l.primary()), (vec![Seat::default()], None));
        let seats: Vec<Seat> = (1..=5).map(|n| l.take(who(n)).unwrap().0).collect();
        assert_eq!(seats.iter().map(|s| s.id).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        assert!(seats.windows(2).all(|w| w[0].serial != w[1].serial));
        assert_eq!(l.primary(), Some(1));
        assert!(l.take(who(6)).is_none());
        assert_eq!(l.seats().len(), MOST_PLAYERS);
        assert!(l.leave(seats[2]));
        assert!(!l.leave(seats[2]), "only once");
        let (s, old) = l.take(who(6)).unwrap();
        assert_eq!((s.id, old), (3, None));
        assert_ne!(s.serial, seats[2].serial);
        assert!(!l.leave(seats[2]) && l.holds(s));
        let (again, old) = l.take(who(2)).unwrap();
        assert_eq!(old, Some(seats[1]));
        assert_eq!(again.id, 2);
        assert_ne!(again.serial, seats[1].serial);
        assert!(!l.holds(seats[1]) && l.holds(again));
        assert!(l.leave(seats[0]));
        assert_eq!(l.primary(), Some(2));
        assert!(l.leave(again));
        assert_eq!(l.primary(), Some(4), "the one longest in, not the lowest number");
        let (back, _) = l.take(who(1)).unwrap();
        assert_eq!((back.id, l.primary()), (1, Some(4)));
        assert!(l.leave(back));
        assert!(!l.leave(Seat::default()) && !l.leave(Seat { id: 9, serial: 1 }));
    }

    #[test]
    fn whose_line_broke_has_their_turn_back_but_not_who_left_or_was_thrown_out() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let mut l = Lobby::default();
        let seats: Vec<Seat> = (1..=3).map(|n| l.take_at(n, t).unwrap().0).collect();
        assert!(l.lose(seats[0], at(0)) && !l.lose(seats[0], at(0)));
        assert_eq!(l.primary(), Some(2));
        assert_eq!(l.take_at(4, at(5)).unwrap().0.id, 1);
        assert!(l.knows(1, at(20)) && !l.knows(9, at(20)));
        let (back, old) = l.take_at(1, at(20)).unwrap();
        assert_eq!((back.id, old, l.primary()), (4, None, Some(4)));
        assert_ne!(back.serial, seats[0].serial);
        assert!(l.lose(back, at(30)));
        assert!(l.knows(1, at(200)) && !l.knows(1, at(211)));
        let (back, _) = l.take_at(1, at(100)).unwrap();
        assert_eq!((back.id, l.primary()), (4, Some(2)));
        assert!(l.leave(back) && !l.knows(1, at(101)));
        assert!(l.throw_out(seats[1]) && !l.knows(2, at(101)));
        assert!(l.lose(seats[2], at(101)) && l.knows(3, at(102)));
        assert!(l.throw_out(seats[2]) && !l.knows(3, at(102)));
        assert!(!l.throw_out(seats[2]) && !l.throw_out(Seat::default()));
        let (six, _) = l.take_at(6, at(103)).unwrap();
        let (seven, _) = l.take_at(7, at(103)).unwrap();
        assert!(l.lose(six, at(104)));
        l.forget_away();
        assert!(!l.knows(6, at(104)) && l.knows(7, at(104)) && l.leave(seven));
        let (five, _) = l.take_at(5, at(110)).unwrap();
        assert!(!l.throw_out(Seat { id: five.id, serial: seats[1].serial }) && l.holds(five));
        for n in 100..200 {
            let s = l.take_at(n, at(120)).unwrap().0;
            assert!(l.lose(s, at(120)));
        }
        assert_eq!(l.away.len(), MOST_AWAY);
    }

    #[test]
    fn a_bad_line_gives_the_first_place_back_once_and_not_to_and_fro() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let mut l = Lobby::default();
        let mut one = l.take_at(1, t).unwrap().0;
        let two = l.take_at(2, t).unwrap().0;
        let mut first = vec![l.primary()];
        for n in 0..9 {
            assert!(l.lose(one, at(n * 30)));
            first.push(l.primary());
            one = l.take_at(1, at(n * 30 + 10)).unwrap().0;
            first.push(l.primary());
        }
        first.dedup();
        assert_eq!(first, [Some(1), Some(2), Some(1), Some(2)], "back once, and then it stays");
        assert!(l.lose(two, at(1000)) && l.primary() == Some(1));
        l.take_at(2, at(1010)).unwrap();
        assert_eq!(l.primary(), Some(2));
        assert_eq!(l.given.len(), 1, "old ones are forgotten");
    }

    #[test]
    fn a_relay_has_twice_the_time_of_a_direct_line() {
        let run = |direct: bool, came: &dyn Fn(u64) -> u64| {
            let mut q = Quiet::default();
            (1..100).find(|&second| q.gone(came(second), direct))
        };
        assert_eq!((run(true, &|s| s.min(30)), run(false, &|s| s.min(30))), (Some(40), Some(50)));
        let gap = |long: u64| move |s: u64| if s < 30 { s } else { s.max(30 + long) - long };
        assert_eq!((run(false, &gap(12)), run(true, &gap(8))), (None, None));
        assert!(run(true, &gap(12)).is_some());
    }

    #[test]
    fn nothing_is_passed_back_to_its_sender_and_wrong_numbers_are_refused() {
        let mut l = Lobby::default();
        for n in 1..=4 { l.take(n); }
        let player = [crate::state::kind::PLAYER, 1, 2, 3];
        assert_eq!(l.relay_to(2, &player), [1, 3, 4]);
        assert_eq!(l.relay_to(1, &player), [2, 3, 4]);
        assert!(l.relay_to(2, &[2, 0, 0]).is_empty());
        assert_eq!(l.relay_to(2, &[crate::state::kind::DOORS, 1]), [1, 3, 4]);
        assert_eq!(from_client(2, &stamp(2, &player)), Some(&player[..]));
        for forged in [stamp(1, &player), stamp(0, &player), stamp(9, &player), vec![2], vec![]] {
            assert_eq!(from_client(2, &forged), None, "{forged:?}");
        }
        assert_eq!(from_host(3, &stamp(0, &[2, 5])), Some((0, &[2u8, 5][..])));
        assert_eq!(from_host(3, &stamp(1, &player)), Some((1, &player[..])));
        for wrong in [stamp(3, &player), stamp(6, &player), stamp(200, &player), stamp(1, &[2, 5]), vec![0], vec![]] {
            assert_eq!(from_host(3, &wrong), None, "{wrong:?}");
        }
        let r = roster(&l.seats(), l.primary());
        assert_eq!(read_roster(&r), Some((l.seats(), Some(1))));
        assert_eq!(read_roster(&roster(&[Seat::default()], None)), Some((vec![Seat::default()], None)));
        let mut twice = r.clone();
        twice.extend([1, 0, 0]);
        let mut far = r.clone();
        far[2] = 7;
        for bad in [r[..r.len() - 1].to_vec(), twice, far, vec![crate::state::kind::LOBBY, 8], vec![]] {
            assert!(read_roster(&bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn codes_survive_spaces_and_case_and_reject_mistakes() {
        let id = SecretKey::generate().public();
        let text = code(id, &[7; 8]);
        assert_eq!(parse_code(&format!(" {}\n", text.to_lowercase())).unwrap(), (id, [7; 8]));
        assert!(parse_code(&text[1..]).is_err());
        assert!(parse_code("").is_err());
    }

    async fn local() -> Endpoint {
        Endpoint::builder(presets::Minimal).alpns(vec![ALPN.to_vec()]).transport_config(patience()).bind().await.unwrap()
    }

    async fn released() -> Endpoint {
        Endpoint::builder(presets::Minimal).alpns(vec![ALPN.to_vec()]).bind().await.unwrap()
    }

    struct Freezer { say: mpsc::UnboundedSender<Duration>, out: mpsc::Sender<Vec<u8>>, state: Shared }

    impl Freezer {
        fn start(to: EndpointAddr, old: bool) -> Freezer {
            let (say, mut told) = mpsc::unbounded_channel::<Duration>();
            let (p, out, inbox, state) = pipe();
            std::thread::spawn(move || {
                let _inbox = inbox;
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
                rt.block_on(async {
                    let ep = if old { released().await } else { local().await };
                    tokio::spawn(join(ep, to, [3; 8], p));
                    while let Some(time) = told.recv().await { std::thread::sleep(time) }
                });
            });
            Freezer { say, out, state }
        }
        fn freeze(&self, seconds: u64) { self.say.send(Duration::from_secs(seconds)).unwrap() }
        async fn seat(&self) -> Seat {
            until(|| {
                let s = self.state.status.lock().unwrap();
                s.players.iter().copied().find(|p| s.connected && p.id == s.me && p.id != HOST_ID)
            }).await
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_short_freeze_keeps_the_place_and_one_gone_without_a_word_is_out_in_twelve_seconds() {
        let h = local().await;
        let to = loopback(&h);
        let (p, _h_out, h_in, h_state) = pipe();
        tokio::spawn(host(h, [3; 8], p));
        let first = Freezer::start(to.clone(), false);
        let one = first.seat().await;
        let second = Freezer::start(to.clone(), true);
        let two = second.seat().await;
        let (p, _out, _in, third) = pipe();
        tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| (third.status.lock().unwrap().me == 3).then_some(())).await;
        let seats = || h_state.status.lock().unwrap().players.clone();
        until(|| (seats().len() == 4).then_some(())).await;
        assert_eq!((one.id, two.id, h_state.status.lock().unwrap().primary), (1, 2, Some(1)));

        first.freeze(3);
        second.freeze(3);
        for _ in 0..60 {
            sleep(Duration::from_millis(100)).await;
            assert!(seats().contains(&one) && seats().contains(&two));
        }
        until_heard(&first.out, &h_in, b"back").await;
        assert!((seats().contains(&one), first.seat().await == one, second.seat().await == two) == (true, true, true));

        first.freeze(40);
        second.freeze(40);
        let began = std::time::Instant::now();
        until(|| (!seats().contains(&one) && !seats().contains(&two)).then_some(())).await;
        let took = began.elapsed();
        assert!(took > Duration::from_secs(8) && took < Duration::from_secs(13), "{took:?}");
        until(|| (third.status.lock().unwrap().primary == Some(3)).then_some(())).await;
        assert!(third.status.lock().unwrap().connected);
        let (p, _o, _i, new) = pipe();
        tokio::spawn(join(local().await, to, [3; 8], p));
        until(|| (new.status.lock().unwrap().me == 1).then_some(())).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_old_code_lets_back_in_whose_line_broke_and_never_who_was_thrown_out() {
        let h = local().await;
        let to = loopback(&h);
        let (mut p, _h_out, _h_in, h_state) = pipe();
        let (tell, orders) = mpsc::unbounded_channel();
        p.orders = orders;
        tokio::spawn(host(h, [3; 8], p));
        let first = Freezer::start(to.clone(), false);
        let one = first.seat().await;
        let second = Freezer::start(to.clone(), false);
        let two = second.seat().await;
        let kicked = async |token: u64| {
            let mut p = pipe().0;
            p.token = token;
            timeout(Duration::from_secs(15), join(local().await, to.clone(), [3; 8], p)).await.unwrap().unwrap_err().to_string()
        };
        let (mut p, _out, _in, third) = pipe();
        p.token = 33;
        tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| (third.status.lock().unwrap().me == 3).then_some(())).await;
        let seats = || h_state.status.lock().unwrap().players.clone();
        let three = until(|| seats().into_iter().find(|s| s.id == 3)).await;

        first.freeze(14);
        second.freeze(14);
        sleep(Duration::from_secs(1)).await;
        tell.send(Order::Kick(three)).unwrap();
        until(|| (!seats().contains(&three)).then_some(())).await;
        assert!(kicked(33).await.contains("code is wrong"), "the one thrown out, with the old code");
        assert!(kicked(44).await.contains("code is wrong"), "a new game, with the old code");
        until(|| (seats().len() == 1).then_some(())).await;
        tell.send(Order::Kick(two)).unwrap();

        let back = until(|| seats().into_iter().find(|s| s.id != HOST_ID)).await;
        until(|| { let s = first.state.status.lock().unwrap(); (s.connected && s.moved == h_state.status.lock().unwrap().code).then_some(()) }).await;
        assert!(back.serial != one.serial && h_state.status.lock().unwrap().primary == Some(back.id));
        sleep(Duration::from_secs(4)).await;
        assert_eq!(seats(), [Seat::default(), back], "the second stays out");
        assert!(kicked(33).await.contains("code is wrong"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_code_shuts_out_who_is_away_and_keeps_who_is_in() {
        let h = local().await;
        let to = loopback(&h);
        let (mut p, _h_out, _h_in, h_state) = pipe();
        let (tell, orders) = mpsc::unbounded_channel();
        p.orders = orders;
        tokio::spawn(host(h, [3; 8], p));
        let (away, short) = (Freezer::start(to.clone(), false), Freezer::start(to.clone(), false));
        let (gone, stays) = (away.seat().await, short.seat().await);
        let (p, _out, _in, third) = pipe();
        tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| (third.status.lock().unwrap().me == 3).then_some(())).await;
        let seats = || h_state.status.lock().unwrap().players.clone();
        until(|| (seats().len() == 4).then_some(())).await;
        away.freeze(14);
        until(|| (!seats().contains(&gone)).then_some(())).await;
        short.freeze(13);
        sleep(Duration::from_secs(1)).await;
        assert!(seats().contains(&stays));
        tell.send(Order::NewCode).unwrap();
        until(|| (third.status.lock().unwrap().moved.is_some() && third.status.lock().unwrap().moved == h_state.status.lock().unwrap().code).then_some(())).await;
        assert!(third.status.lock().unwrap().connected && seats().contains(&stays));
        until(|| (!seats().contains(&stays)).then_some(())).await;
        until(|| (seats().len() == 3).then_some(())).await;
        until(|| { let s = short.state.status.lock().unwrap(); (s.connected && s.moved == h_state.status.lock().unwrap().code).then_some(()) }).await;
        assert!(!away.state.status.lock().unwrap().connected && third.status.lock().unwrap().connected);
        sleep(Duration::from_secs(3)).await;
        assert_eq!(seats().len(), 3);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_released_game_at_either_end_stays_in_and_leaving_is_known_at_once() {
        let one = async |h: Endpoint, f: Endpoint| {
            let to = loopback(&h);
            let (p, h_out, h_in, h_state) = pipe();
            tokio::spawn(host(h, [3; 8], p));
            let (p, f_out, f_in, f_state) = pipe();
            let halt = Arc::new(Notify::new());
            let stop = halt.clone();
            tokio::spawn(async move { stay(f.clone(), &stop, join(f, to, [3; 8], p)).await });
            until_heard(&f_out, &h_in, b"hello").await;
            let seats = || h_state.status.lock().unwrap().players.clone();
            let was = seats();
            sleep(Duration::from_secs(15)).await;
            assert!(was.len() == 2 && seats() == was && f_state.status.lock().unwrap().connected);
            until_heard(&h_out, &f_in, b"still here").await;
            halt.notify_one();
            let began = std::time::Instant::now();
            until(|| (seats().len() == 1).then_some(())).await;
            assert!(began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
        };
        tokio::join!(one(local().await, released().await), one(released().await, local().await), one(local().await, local().await));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn signs_of_life_keep_a_silent_line() {
        let one = async |a: Endpoint, b: Endpoint| {
            let to = loopback(&a);
            let door = tokio::spawn(async move { (a.accept().await.unwrap().await.unwrap(), a) });
            let there = b.connect(to, ALPN).await.unwrap();
            let (here, _a) = door.await.unwrap();
            sleep(Duration::from_secs(u64::from(SILENT_RELAY) + 3)).await;
            assert!(there.close_reason().is_none() && here.close_reason().is_none());
        };
        tokio::join!(one(local().await, local().await), one(local().await, released().await), one(released().await, local().await));
    }

    type Inbox = std_mpsc::Receiver<(Id, Vec<u8>)>;

    fn pipe() -> (Pipe, mpsc::Sender<Vec<u8>>, Inbox, Shared) { pipe_for(false, None) }

    fn pipe_for(_hosting: bool, folder: Option<PathBuf>) -> (Pipe, mpsc::Sender<Vec<u8>>, Inbox, Shared) {
        let shared = Shared { status: Arc::default(), log: Arc::new(|_| {}) };
        let (out, outbox) = mpsc::channel(4);
        let (tell, orders) = mpsc::unbounded_channel();
        std::mem::forget(tell);
        let (inlet, inbox) = std_mpsc::sync_channel(512);
        let token = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 1);
        (Pipe { orders, outbox, inlet, shared: shared.clone(), desk: Arc::new(Desk::new(folder)), token }, out, inbox, shared)
    }

    async fn until_heard(out: &mpsc::Sender<Vec<u8>>, inbox: &Inbox, what: &[u8]) {
        for _ in 0..200 {
            let _ = out.try_send(what.to_vec());
            sleep(Duration::from_millis(50)).await;
            if inbox.try_iter().any(|p| p.1 == what) { return }
        }
        panic!("{what:?} never arrived");
    }

    fn loopback(endpoint: &Endpoint) -> EndpointAddr {
        let port = endpoint.bound_sockets().into_iter().find(|a| a.is_ipv4()).unwrap().port();
        EndpointAddr::new(endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_right_code_gets_in_the_wrong_one_does_not_and_rejoining_works() {
        let h = local().await;
        let to = loopback(&h);
        let (p, h_out, h_in, h_state) = pipe();
        tokio::spawn(host(h, [3; 8], p));
        let wrong = timeout(Duration::from_secs(15), join(local().await, to.clone(), [4; 8], pipe().0)).await.unwrap();
        assert!(wrong.unwrap_err().to_string().contains("code is wrong"));
        assert!(!h_state.status.lock().unwrap().connected);
        for round in [b"one", b"two"] {
            let (p, f_out, f_in, _) = pipe();
            let friend = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
            until_heard(&f_out, &h_in, round).await;
            until_heard(&h_out, &f_in, round).await;
            #[cfg(windows)]
            {
                let outfit = crate::outfits::test_packet();
                until_heard(&f_out, &h_in, &outfit).await;
                until_heard(&h_out, &f_in, &outfit).await;
            }
            friend.abort();
            until(|| (!h_state.status.lock().unwrap().connected).then_some(())).await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn six_play_together_and_a_seventh_is_turned_away() {
        use crate::state::kind;
        let h = local().await;
        let to = loopback(&h);
        let (p, h_out, h_in, h_state) = pipe();
        tokio::spawn(host(h, [3; 8], p));
        let mut players = Vec::new();
        for n in 1..=5u8 {
            let (p, out, inbox, state) = pipe();
            let task = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
            until(|| { let s = state.status.lock().unwrap(); (s.connected && s.me == n).then_some(()) }).await;
            players.push((out, inbox, state, task));
        }
        until(|| (h_state.status.lock().unwrap().players.len() == 6).then_some(())).await;
        until(|| players.iter().all(|p| p.2.status.lock().unwrap().players.len() == 6).then_some(())).await;
        assert!(players.iter().all(|p| p.2.status.lock().unwrap().primary == Some(1)));
        let full = timeout(Duration::from_secs(15), join(local().await, to.clone(), [3; 8], pipe().0)).await.unwrap();
        assert!(full.unwrap_err().to_string().contains("full"));
        assert_eq!(h_state.status.lock().unwrap().players.len(), 6);

        let walk = [kind::PLAYER, 33, 33];
        for _ in 0..40 {
            let _ = players[2].0.try_send(walk.to_vec());
            sleep(Duration::from_millis(50)).await;
        }
        let heard = |inbox: &Inbox| inbox.try_iter().filter(|p| p.1 == walk).map(|p| p.0).collect::<Vec<_>>();
        let host_heard = heard(&h_in);
        assert!(!host_heard.is_empty() && host_heard.iter().all(|&f| f == 3), "{host_heard:?}");
        for (i, p) in players.iter().enumerate() {
            let got = heard(&p.1);
            if i == 2 { assert!(got.is_empty(), "never back to the sender") } else { assert!(!got.is_empty() && got.iter().all(|&f| f == 3), "player {}: {got:?}", i + 1) }
        }
        let cars = [2u8, 7, 7];
        for _ in 0..20 {
            let _ = players[2].0.try_send(cars.to_vec());
            sleep(Duration::from_millis(20)).await;
        }
        assert!(h_in.try_iter().all(|p| p.1 != cars));
        until_heard(&players[0].0, &h_in, &cars).await;
        until_heard(&h_out, &players[0].1, &cars).await;
        assert!(players[1].1.try_iter().all(|p| p.1 != cars));
        until_heard(&h_out, &players[4].1, &walk).await;

        let gone = players.remove(1);
        gone.3.abort();
        until(|| (h_state.status.lock().unwrap().players.len() == 5).then_some(())).await;
        until(|| players.iter().all(|p| p.2.status.lock().unwrap().players.iter().all(|s| s.id != 2)).then_some(())).await;
        let (p, _, _, state) = pipe();
        let _again = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| { let s = state.status.lock().unwrap(); (s.connected && s.me == 2).then_some(()) }).await;
        players.remove(0).3.abort();
        until(|| (h_state.status.lock().unwrap().primary == Some(3)).then_some(())).await;
        until(|| (state.status.lock().unwrap().primary == Some(3)).then_some(())).await;
        assert!(h_state.status.lock().unwrap().refused == 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_code_keeps_who_is_in_and_a_kicked_one_out() {
        let dir = crate::saves::tests::Temp::new();
        let file = dir.0.join("host-identity.bin");
        let h = local().await;
        let (to, key) = (loopback(&h), h.secret_key().clone());
        keep(&file, &key, &[3; 8]).unwrap();
        let (mut p, _h_out, _h_in, h_state) = pipe();
        let (tell, orders) = mpsc::unbounded_channel();
        p.orders = orders;
        tokio::spawn(host_kept(h, [3; 8], Some((file.clone(), key)), p));
        let mut players = Vec::new();
        for n in 1..=3u8 {
            let (p, out, _inbox, state) = pipe();
            let task = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
            until(|| { let s = state.status.lock().unwrap(); (s.connected && s.me == n).then_some(()) }).await;
            players.push((out, state, task));
        }
        let now = |file: &Path| identity(file).unwrap().1;
        let seat = |n: u8| h_state.status.lock().unwrap().players.iter().copied().find(|s| s.id == n);
        until(|| seat(3)).await;

        tell.send(Order::NewCode).unwrap();
        until(|| (now(&file) != [3; 8]).then_some(())).await;
        let second = now(&file);
        until(|| (h_state.status.lock().unwrap().code == Some(code(to.id, &second))).then_some(())).await;
        until(|| players.iter().all(|p| p.1.status.lock().unwrap().moved == Some(code(to.id, &second))).then_some(())).await;
        assert!(players.iter().all(|p| p.1.status.lock().unwrap().connected));
        let old = timeout(Duration::from_secs(15), join(local().await, to.clone(), [3; 8], pipe().0)).await.unwrap();
        assert!(old.unwrap_err().to_string().contains("code is wrong"));

        let gone = seat(2).unwrap();
        tell.send(Order::Kick(gone)).unwrap();
        let (_, state, task) = players.remove(1);
        assert!(timeout(Duration::from_secs(15), task).await.unwrap().unwrap().unwrap_err().to_string().contains("removed you"));
        until(|| (now(&file) != second).then_some(())).await;
        let third = now(&file);
        assert!(state.status.lock().unwrap().moved == Some(code(to.id, &second)), "never told the newest one");
        assert!(timeout(Duration::from_secs(15), join(local().await, to.clone(), second, pipe().0)).await.unwrap().is_err());
        until(|| players.iter().all(|p| { let s = p.1.status.lock().unwrap(); s.connected && s.moved == Some(code(to.id, &third)) && s.players.iter().all(|s| s.id != 2) }).then_some(())).await;

        let (p, _o, _i, state) = pipe();
        let _new = tokio::spawn(join(local().await, to.clone(), third, p));
        until(|| { let s = state.status.lock().unwrap(); (s.connected && s.me == 2).then_some(()) }).await;
        tell.send(Order::Kick(gone)).unwrap();
        tell.send(Order::Kick(Seat::default())).unwrap();
        sleep(Duration::from_millis(1500)).await;
        assert!(state.status.lock().unwrap().connected && now(&file) == third && players.iter().all(|p| p.1.status.lock().unwrap().connected));
    }

    #[track_caller]
    fn until<T>(mut what: impl FnMut() -> Option<T>) -> impl Future<Output = T> {
        let line = std::panic::Location::caller().line();
        async move {
            for _ in 0..2000 {
                if let Some(t) = what() { return t }
                sleep(Duration::from_millis(25)).await;
            }
            panic!("line {line}: it never happened");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_save_goes_over_only_after_the_friends_yes_and_beside_the_log() {
        use crate::saves::{self, tests::{Temp, put, save}};
        let (theirs, f_mod, h_mod) = (Temp::new(), Temp::new(), Temp::new());
        put(&theirs.0, 1, &save("SARC0015", "the friend's own"));
        let big = save("SARC0015", &"the host's story ".repeat(20_000));
        let packed = big.pack().unwrap();

        let h = local().await;
        let to = loopback(&h);
        let (p, _h_out, _h_in, _) = pipe_for(true, Some(h_mod.0.clone()));
        let host_desk = p.desk.clone();
        tokio::spawn(host(h, [3; 8], p));
        let (p, _f_out, _f_in, f_state) = pipe_for(false, Some(f_mod.0.clone()));
        let desk = p.desk.clone();
        let friend = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| f_state.status.lock().unwrap().connected.then_some(())).await;

        host_desk.give(packed.clone(), "one".into());
        until(|| desk.offer().filter(|o| o == "one")).await;
        host_desk.cancel();
        until(|| desk.news().filter(|n| n.contains("took the offer"))).await;
        assert!(desk.offer().is_none() && host_desk.doing().is_none());
        host_desk.give(packed.clone(), "two".into());
        until(|| desk.offer().filter(|o| o == "two")).await;
        desk.answer(false);
        until(|| host_desk.news().filter(|n| n.contains("didn't take"))).await;
        let mut bad = packed.clone();
        bad[5000] ^= 1;
        host_desk.give(bad, "three".into());
        until(|| desk.offer().filter(|o| o == "three")).await;
        desk.answer(true);
        until(|| desk.news().filter(|n| n.contains("damaged"))).await;
        until(|| host_desk.news().filter(|n| n.contains("couldn't keep"))).await;
        assert!(!saves::planned(&f_mod.0));

        host_desk.give(packed.clone(), "SARC0015".into());
        until(|| desk.offer()).await;
        sleep(Duration::from_millis(300)).await;
        assert!(!saves::planned(&f_mod.0) && host_desk.doing().is_some());
        desk.answer(true);
        until(|| host_desk.news().filter(|n| n.contains("has your save"))).await;
        until(|| desk.news().filter(|n| n.contains("Got the save"))).await;
        assert!(saves::planned(&f_mod.0) && !saves::planned(&h_mod.0));
        saves::at_start(&f_mod.0, Ok(theirs.0.clone()), &|| false);
        assert_eq!(saves::newest(&theirs.0).unwrap().0, big);

        desk.give(packed.clone(), "mine".into());
        sleep(Duration::from_millis(300)).await;
        assert!(host_desk.offer().is_none());
        desk.cancel();
        host_desk.give(packed, "last".into());
        until(|| desk.offer().filter(|o| o == "last")).await;
        friend.abort();
        until(|| host_desk.news().filter(|n| n.contains("connection ended") || n.contains("didn't go over"))).await;
        assert!(host_desk.doing().is_none() && desk.offer().is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_hosts_save_comes_as_the_friend_joins_goes_on_where_it_stopped_and_only_once() {
        use crate::joinsave::{self, Assembly, PIECE, Step};
        use crate::saves::{self, tests::{Temp, put, save}};
        let (theirs, f_mod, h_mod) = (Temp::new(), Temp::new(), Temp::new());
        put(&theirs.0, 1, &save("SARC0015", "the friend's own"));
        let own = saves::newest(&theirs.0).unwrap().0;
        let story = save("SARC0015", &"the host's story ".repeat(20_000));
        let packed = story.pack().unwrap();
        let hash = joinsave::hash(&packed);

        let h = local().await;
        let to = loopback(&h);
        let (p, _h_out, _h_in, _) = pipe_for(true, Some(h_mod.0.clone()));
        let host_desk = p.desk.clone();
        host_desk.share(Some(packed.clone()), "Sam");
        tokio::spawn(host(h, [3; 8], p));
        let friend = |on: bool| {
            let (mut p, _, _, state) = pipe_for(false, Some(f_mod.0.clone()));
            p.token = 77;
            p.desk.set_join_save(on);
            (p, state)
        };

        let (p, state) = friend(false);
        let desk = p.desk.clone();
        let f = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| state.status.lock().unwrap().connected.then_some(())).await;
        sleep(Duration::from_millis(500)).await;
        assert!(desk.loading().is_none() && !saves::planned(&f_mod.0));
        f.abort();

        let (p, state) = friend(true);
        let desk = p.desk.clone();
        let mut half = Assembly::new(hash, packed.len()).unwrap();
        for n in (0..packed.len().div_ceil(PIECE)).step_by(2) {
            half.put(n, &packed[n * PIECE..packed.len().min((n + 1) * PIECE)]).unwrap();
        }
        let before = half.got();
        desk.keep(half);
        let f = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| state.status.lock().unwrap().connected.then_some(())).await;
        let first = until(|| desk.loading()).await;
        assert!(first.host == "Sam" && first.got >= before && first.size == packed.len());
        until(|| desk.loading().filter(|l| l.step == Step::Ready)).await;
        until(|| host_desk.news().filter(|n| n.contains("has your story save"))).await;
        assert_eq!(saves::known(&f_mod.0).planned, Some(hash));
        assert!(saves::newest(&theirs.0).unwrap().0 == own, "nothing changes before the next start");
        f.abort();

        let (p, state) = friend(true);
        let desk = p.desk.clone();
        let f = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| state.status.lock().unwrap().connected.then_some(())).await;
        until(|| desk.loading().filter(|l| l.step == Step::Ready && l.got == l.size)).await;
        assert!(desk.news().is_some_and(|n| n.contains("waits for you")));
        f.abort();

        saves::at_start(&f_mod.0, Ok(theirs.0.clone()), &|| false);
        assert_eq!(saves::newest(&theirs.0).unwrap().0, story);
        assert_eq!(saves::rejoin(&f_mod.0).as_deref(), Some("Sam"));
        let (p, state) = friend(true);
        let desk = p.desk.clone();
        let f = tokio::spawn(join(local().await, to.clone(), [3; 8], p));
        until(|| state.status.lock().unwrap().connected.then_some(())).await;
        until(|| desk.news().filter(|n| n.contains("already"))).await;
        assert!(desk.loading().is_none() && !saves::planned(&f_mod.0));
        f.abort();
    }
}
