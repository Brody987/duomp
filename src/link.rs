use std::{fs, path::{Path, PathBuf}, sync::{Arc, Mutex, mpsc as std_mpsc}, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use data_encoding::BASE32_NOPAD;
use iroh::{Endpoint, EndpointAddr, EndpointId, SecretKey, endpoint::{Connection, presets}};
use tokio::{sync::{Notify, mpsc}, time::{sleep, timeout}};

use crate::{handover::Desk, state::VERSION};

const ALPN: &[u8] = b"duomp/1";
pub type Secret = [u8; 8];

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

pub struct Link { pub desk: Arc<Desk>, shared: Shared, out: mpsc::Sender<Vec<u8>>, inbox: std_mpsc::Receiver<Vec<u8>>, stop: Arc<Notify> }

impl Link {
    pub fn start(role: Role, log: Log) -> Link { Link::start_with(role, log, None) }

    pub fn start_with(role: Role, log: Log, folder: Option<PathBuf>) -> Link {
        let shared = Shared { status: Arc::default(), log };
        let (out, outbox) = mpsc::channel(32);
        let (inlet, inbox) = std_mpsc::sync_channel(256);
        let stop = Arc::new(Notify::new());
        let desk = Arc::new(Desk::new(folder));
        let (hosting, parcels) = (matches!(role, Role::Host { .. }), desk.clone());
        let (s, halt) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            let run = async {
                let pipe = Pipe { outbox, inlet, shared: s.clone(), hosting, desk: parcels };
                tokio::select! { r = go(role, pipe) => r, _ = halt.notified() => Ok(()) }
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
        Link { desk, shared, out, inbox, stop }
    }

    pub fn status(&self) -> Status { self.shared.status.lock().unwrap().clone() }
    pub fn send(&self, packet: Vec<u8>) { let _ = self.out.try_send(packet); }
    pub fn receive(&self) -> Option<Vec<u8>> { self.inbox.try_recv().ok() }
}

impl Drop for Link { fn drop(&mut self) { self.stop.notify_one() } }

struct Pipe { outbox: mpsc::Receiver<Vec<u8>>, inlet: std_mpsc::SyncSender<Vec<u8>>, shared: Shared, hosting: bool, desk: Arc<Desk> }

impl Pipe {
    async fn carry(&mut self, conn: &Connection) {
        while self.outbox.try_recv().is_ok() {}
        self.shared.status.lock().unwrap().connected = true;
        self.shared.say("Connected");
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let saves = self.desk.clone().serve(conn.clone(), self.hosting, self.shared.log.clone());
        tokio::pin!(saves);
        loop {
            tokio::select! {
                () = &mut saves => {}
                Some(packet) = self.outbox.recv() => { let _ = conn.send_datagram(packet.into()); }
                got = conn.read_datagram() => match got {
                    Ok(packet) => { let _ = self.inlet.try_send(packet.to_vec()); }
                    Err(_) => break,
                },
                _ = tick.tick() => {
                    let paths = conn.paths();
                    let path = paths.iter().find(|p| p.is_selected());
                    let mut s = self.shared.status.lock().unwrap();
                    let route = path.as_ref().map_or("", |p| if p.is_ip() { "direct" } else { "through a relay" });
                    if route != s.route { (self.shared.log)(&format!("link: route {route}")); s.route = route; }
                    s.ping_ms = path.map(|p| p.rtt().as_millis() as u32);
                }
            }
        }
        let why = conn.closed().await;
        (self.shared.log)(&format!("link: ended: {why}"));
        let mut s = self.shared.status.lock().unwrap();
        (s.connected, s.ping_ms, s.route) = (false, None, "");
    }
}

async fn go(role: Role, pipe: Pipe) -> Result<()> {
    pipe.shared.say("Going online...");
    match role {
        Role::Host { identity: file } => {
            let (key, secret) = identity(&file)?;
            let ep = Endpoint::builder(presets::N0).secret_key(key).alpns(vec![ALPN.to_vec()]).bind().await?;
            pipe.shared.status.lock().unwrap().code = Some(code(ep.id(), &secret));
            if timeout(Duration::from_secs(20), ep.online()).await.is_err() {
                pipe.shared.say("No relay answered: check this PC's internet");
            }
            host(ep, secret, pipe).await
        }
        Role::Join { code } => {
            let (id, secret) = parse_code(&code)?;
            let ep = Endpoint::builder(presets::N0).bind().await?;
            join(ep, id.into(), secret, pipe).await
        }
    }
}

const OK: u8 = 1;
const WRONG_CODE: u8 = 0;
const WRONG_VERSION: u8 = 2;

async fn check_friend(conn: &Connection, secret: &Secret) -> Result<()> {
    let (mut send, mut recv) = conn.accept_bi().await?;
    let mut got = [0; 10];
    recv.read_exact(&mut got).await?;
    let same = got[2..].iter().zip(secret).fold(0, |d, (a, b)| d | (a ^ b)) == 0;
    let answer = if !same { WRONG_CODE } else if got[..2] != VERSION.to_le_bytes() { WRONG_VERSION } else { OK };
    send.write_all(&[answer]).await?;
    send.finish()?;
    if answer != OK {
        let _ = timeout(Duration::from_secs(2), conn.closed()).await;
        bail!(if answer == WRONG_CODE { "wrong code" } else { "a different Duomp version" })
    }
    Ok(())
}

async fn host(ep: Endpoint, secret: Secret, mut pipe: Pipe) -> Result<()> {
    let (tx, mut rx) = mpsc::channel::<Connection>(4);
    let shared = pipe.shared.clone();
    let door = ep.clone();
    let accepting = async move {
        while let Some(incoming) = door.accept().await {
            let (tx, log) = (tx.clone(), shared.log.clone());
            tokio::spawn(async move {
                let joined = timeout(Duration::from_secs(15), async {
                    let conn = incoming.await?;
                    check_friend(&conn, &secret).await?;
                    anyhow::Ok(conn)
                }).await;
                match joined {
                    Ok(Ok(conn)) => { let _ = tx.send(conn).await; }
                    Ok(Err(e)) => log(&format!("link: turned someone away: {e:#}")),
                    Err(_) => log("link: turned someone away: too slow"),
                }
            });
        }
    };
    let serving = async {
        let mut waiting = None;
        loop {
            if waiting.is_none() { pipe.shared.say("Waiting for your friend"); }
            let conn = match waiting.take() { Some(c) => c, None => match rx.recv().await { Some(c) => c, None => return } };
            tokio::select! {
                _ = pipe.carry(&conn) => {}
                Some(newer) = rx.recv() => { conn.close(1u32.into(), b"joined again"); waiting = Some(newer); }
            }
        }
    };
    tokio::select! { _ = accepting => {}, _ = serving => {} }
    Ok(())
}

async fn join(ep: Endpoint, to: EndpointAddr, secret: Secret, mut pipe: Pipe) -> Result<()> {
    loop {
        pipe.shared.say("Looking for the host...");
        let linked = timeout(Duration::from_secs(20), async {
            let conn = ep.connect(to.clone(), ALPN).await?;
            let (mut send, mut recv) = conn.open_bi().await?;
            send.write_all(&VERSION.to_le_bytes()).await?;
            send.write_all(&secret).await?;
            send.finish()?;
            let mut answer = [0];
            recv.read_exact(&mut answer).await?;
            anyhow::Ok((conn, answer[0]))
        }).await;
        match linked {
            Ok(Ok((conn, OK))) => pipe.carry(&conn).await,
            Ok(Ok((conn, answer))) => {
                conn.close(0u32.into(), b"refused");
                bail!(if answer == WRONG_CODE { "That code is wrong: ask for it again" } else { "You two have different Duomp versions" });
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
    fn codes_survive_spaces_and_case_and_reject_mistakes() {
        let id = SecretKey::generate().public();
        let text = code(id, &[7; 8]);
        assert_eq!(parse_code(&format!(" {}\n", text.to_lowercase())).unwrap(), (id, [7; 8]));
        assert!(parse_code(&text[1..]).is_err());
        assert!(parse_code("").is_err());
    }

    async fn local() -> Endpoint {
        Endpoint::builder(presets::Minimal).alpns(vec![ALPN.to_vec()]).bind().await.unwrap()
    }

    fn pipe() -> (Pipe, mpsc::Sender<Vec<u8>>, std_mpsc::Receiver<Vec<u8>>, Shared) { pipe_for(false, None) }

    fn pipe_for(hosting: bool, folder: Option<PathBuf>) -> (Pipe, mpsc::Sender<Vec<u8>>, std_mpsc::Receiver<Vec<u8>>, Shared) {
        let shared = Shared { status: Arc::default(), log: Arc::new(|_| {}) };
        let (out, outbox) = mpsc::channel(4);
        let (inlet, inbox) = std_mpsc::sync_channel(64);
        (Pipe { outbox, inlet, shared: shared.clone(), hosting, desk: Arc::new(Desk::new(folder)) }, out, inbox, shared)
    }

    async fn until_heard(out: &mpsc::Sender<Vec<u8>>, inbox: &std_mpsc::Receiver<Vec<u8>>, what: &[u8]) {
        for _ in 0..200 {
            let _ = out.try_send(what.to_vec());
            sleep(Duration::from_millis(50)).await;
            if inbox.try_iter().any(|p| p == what) { return }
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
        }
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
            let (p, _, _, state) = pipe_for(false, Some(f_mod.0.clone()));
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
