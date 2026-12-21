use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use iroh::{PublicKey, SecretKey, Signature};
use windows_sys::Win32::Networking::WinHttp::*;

const HOME: Option<&str> = Some("https://github.com/Brody987/duomp/releases");
const EDITION: &str = "public";
pub const KEY: [u8; 32] = [196, 76, 202, 245, 174, 179, 168, 80, 145, 183, 137, 107, 118, 195, 63, 70, 85, 59, 94, 225, 52, 26, 189, 61, 99, 247, 194, 58, 140, 18, 5, 196];

pub const NOTE: &str = "duomp-update.txt";
pub const PACK: &str = "duomp-update.bin";
const HEAD: &str = "duomp update 1";
const MOST_PACK: usize = 64 << 20;
const MOST_FILES: usize = 128 << 20;
pub const SAID: &str = "said.txt";

type Version = [u32; 3];

static GATE: Mutex<bool> = Mutex::new(true);

pub fn close_gate() {
    *GATE.lock().unwrap_or_else(|e| e.into_inner()) = false;
}

fn version(text: &str) -> Option<Version> {
    let all: Vec<u32> = text.split('.').map(|n| n.parse().ok().filter(|_| n.bytes().all(|b| b.is_ascii_digit()))).collect::<Option<_>>()?;
    all.try_into().ok()
}

fn dots(v: Version) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

#[derive(Clone, Debug, PartialEq)]
struct Note {
    version: Version,
    size: usize,
    hash: String,
}

impl Note {
    fn text(&self, edition: &str) -> String {
        format!("{HEAD}\nedition {edition}\nversion {}\nsize {}\nhash {}\n", dots(self.version), self.size, self.hash)
    }

    fn sign(&self, edition: &str, key: &SecretKey) -> String {
        let text = self.text(edition);
        let sig = key.sign(text.as_bytes()).to_bytes();
        text + &data_encoding::HEXLOWER.encode(&sig) + "\n"
    }

    fn read(raw: &[u8], edition: &str, key: &PublicKey) -> Result<Note> {
        let text = std::str::from_utf8(raw)?.replace('\r', "");
        let (said, sig) = text.trim_end().rsplit_once('\n').context("no signature")?;
        let said = format!("{said}\n");
        let sig: [u8; Signature::LENGTH] = data_encoding::HEXLOWER.decode(sig.as_bytes())?.try_into().ok().context("no signature")?;
        ensure!(key.verify(said.as_bytes(), &Signature::from_bytes(&sig)).is_ok(), "not signed by us");
        let get = |name: &str| said.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(' ')).with_context(|| format!("no {name}"));
        ensure!(said.lines().next() == Some(HEAD), "another kind of note");
        ensure!(get("edition")? == edition, "for the other edition");
        let note = Note { version: version(get("version")?).context("no version")?, size: get("size")?.parse()?, hash: get("hash")?.to_owned() };
        ensure!(note.size <= MOST_PACK, "too big");
        Ok(note)
    }

    fn fits(&self, pack: &[u8]) -> bool {
        pack.len() == self.size && blake3::hash(pack).to_hex().as_str() == self.hash
    }
}

type Files = Vec<(String, Vec<u8>)>;

fn ours(name: &str) -> bool {
    let plain = name.split('/').all(|p| !p.is_empty() && p.trim_matches('.') == p && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"._- ".contains(&b)));
    plain && (name == "duomp.dll" || name.starts_with("duomp/shvi/") || name.starts_with("duomp/licenses/"))
}

fn pack(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut raw = vec![];
    for (name, body) in files {
        raw.extend((name.len() as u16).to_le_bytes());
        raw.extend(name.as_bytes());
        raw.extend((body.len() as u32).to_le_bytes());
        raw.extend(body);
    }
    miniz_oxide::deflate::compress_to_vec(&raw, 9)
}

fn unpack(pack: &[u8]) -> Result<Files> {
    let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(pack, MOST_FILES).map_err(|e| anyhow::anyhow!("damaged: {e:?}"))?;
    let (mut left, mut files) = (&raw[..], vec![]);
    while !left.is_empty() {
        let mut take = |n: usize| -> Result<&[u8]> {
            let (a, b) = left.split_at_checked(n).context("cut short")?;
            left = b;
            Ok(a)
        };
        let n = u16::from_le_bytes(take(2)?.try_into()?);
        let name = std::str::from_utf8(take(n.into())?)?.to_owned();
        let n = u32::from_le_bytes(take(4)?.try_into()?);
        let body = take(n as usize)?.to_vec();
        ensure!(ours(&name), "a file that isn't ours: {name}");
        files.push((name, body));
    }
    ensure!(files.iter().any(|f| f.0 == "duomp.dll"), "without the mod in it");
    Ok(files)
}

pub fn make(mods: &Path, edition: &str, number: &str, key: &SecretKey) -> Result<(String, Vec<u8>)> {
    fn walk(dir: &Path, top: &Path, all: &mut Files) -> Result<()> {
        for f in fs::read_dir(dir)? {
            let p = f?.path();
            if p.is_dir() {
                walk(&p, top, all)?;
            } else {
                let name = p.strip_prefix(top)?.to_string_lossy().replace('\\', "/");
                ensure!(ours(&name), "not a part of the mod: {name}");
                all.push((name, fs::read(&p)?));
            }
        }
        Ok(())
    }
    let mut files = vec![];
    walk(mods, mods, &mut files)?;
    files.sort();
    let twin = files.iter().find(|f| f.0 == "duomp.dll").context("no duomp.dll")?.1.clone();
    let asi = files.iter().position(|f| f.0 == PLUGIN).context("no plugin")?;
    ensure!(files.remove(asi).1 == twin, "the two copies of the mod differ");
    let body = pack(&files);
    let note = Note { version: version(number).context("not a release number")?, size: body.len(), hash: blake3::hash(&body).to_hex().to_string() };
    let text = note.sign(edition, key);
    let back = Note::read(text.as_bytes(), edition, &key.public())?;
    ensure!(back == note && back.fits(&body) && unpack(&body)? == files, "it doesn't read back");
    Ok((text, body))
}
const PLUGIN: &str = "duomp/shvi/plugins/duomp.asi";

fn install(file: &Path, mut files: Files) -> Result<usize> {
    let mods = file.parent().context("no folder")?;
    let work = mods.join("duomp").join("update");
    let (new, old) = (work.join("new"), work.join("old"));
    let twin = files.iter().find(|f| f.0 == "duomp.dll").context("no mod in it")?.1.clone();
    files.retain(|f| f.0 != PLUGIN);
    files.push((PLUGIN.into(), twin));
    files.sort_by_key(|f| f.0 == "duomp.dll");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new)?;
    fs::create_dir_all(&old)?;
    let mut moves: Vec<(PathBuf, PathBuf, PathBuf)> = vec![];
    for (i, (name, body)) in files.into_iter().enumerate() {
        let to = if name == "duomp.dll" { file.to_owned() } else { mods.join(&name) };
        if fs::read(&to).is_ok_and(|was| was == body) {
            continue;
        }
        let from = new.join(i.to_string());
        fs::write(&from, &body)?;
        fs::File::options().write(true).open(&from)?.sync_all()?;
        ensure!(fs::read(&from)? == body, "it didn't write right");
        let aside = (0..1000).map(|n| old.join(format!("{i}-{n}"))).find(|p| !p.exists()).context("no room for the old files")?;
        moves.push((from, to, aside));
    }
    let mut done: Vec<&(PathBuf, PathBuf, PathBuf)> = vec![];
    for m in &moves {
        let (from, to, aside) = m;
        let step = || -> Result<()> {
            fs::create_dir_all(to.parent().context("no folder")?)?;
            let had = to.exists();
            if had {
                fs::rename(to, aside)?;
            }
            if let Err(e) = fs::rename(from, to) {
                if had {
                    fs::rename(aside, to)?;
                }
                return Err(e.into());
            }
            Ok(())
        };
        if let Err(e) = step() {
            for (from, to, aside) in done.into_iter().rev() {
                let _ = fs::rename(to, from);
                let _ = fs::rename(aside, to);
            }
            return Err(e.context("the old version was put back"));
        }
        done.push(m);
    }
    let _ = fs::remove_dir_all(&new);
    Ok(moves.len())
}

struct Start<'a> {
    file: &'a Path,
    home: &'a str,
    edition: &'a str,
    key: PublicKey,
    now: Version,
    gate: &'a Mutex<bool>,
}

impl Start<'_> {
    fn work(&self) -> PathBuf {
        self.file.with_file_name("duomp").join("update")
    }

    fn put(&self, note: &Note, body: &[u8]) -> Result<bool> {
        let files = unpack(body)?;
        let open = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        if !*open {
            self.say(&format!("Duomp {} is downloaded. Restart the game to use it", dots(note.version)));
            return Ok(false);
        }
        install(self.file, files)?;
        drop(open);
        self.say(&format!("Updated to Duomp {}", dots(note.version)));
        self.forget();
        Ok(true)
    }

    fn say(&self, text: &str) {
        let _ = fs::write(self.work().join(SAID), text);
    }

    fn forget(&self) {
        let _ = fs::remove_file(self.work().join(NOTE));
        let _ = fs::remove_file(self.work().join(PACK));
    }

    fn run(&self) -> Result<String> {
        let work = self.work();
        fs::create_dir_all(&work)?;
        let _ = fs::remove_dir_all(work.join("old"));
        let mut now = self.now;
        if let (Ok(note), Ok(body)) = (fs::read(work.join(NOTE)), fs::read(work.join(PACK))) {
            match Note::read(&note, self.edition, &self.key) {
                Ok(n) if n.version > now && n.fits(&body) => {
                    if self.put(&n, &body)? {
                        now = n.version;
                    }
                }
                _ => self.forget(),
            }
        }
        let raw = get(&format!("{}/latest/download/{NOTE}", self.home), 4096)?;
        let note = Note::read(&raw, self.edition, &self.key)?;
        if note.version <= now {
            return Ok(if now > self.now { format!("updated to {}", dots(now)) } else { format!("{} is the newest", dots(now)) });
        }
        if fs::read(work.join(PACK)).is_ok_and(|b| note.fits(&b)) {
            return Ok(format!("{} is ready for the next start", dots(note.version)));
        }
        let body = get(&format!("{}/download/v{}/{PACK}", self.home, dots(note.version)), note.size)?;
        ensure!(note.fits(&body), "the download is damaged");
        let _ = fs::remove_file(work.join(NOTE));
        fs::write(work.join(PACK), &body)?;
        fs::write(work.join(NOTE), &raw)?;
        Ok(format!("{} {}", dots(note.version), if self.put(&note, &body)? { "installed" } else { "is ready for the next start" }))
    }
}

pub fn at_start(file: &Path) -> String {
    let began = Instant::now();
    let ini = fs::read_to_string(file.with_file_name("duomp").join("online.ini")).unwrap_or_default();
    let Some(home) = HOME else { return "this edition is updated by hand".into() };
    if ini.lines().any(|l| l.trim() == "auto_update=0") {
        return "switched off".into();
    }
    let said = PublicKey::from_bytes(&KEY).map_err(anyhow::Error::from).and_then(|key| {
        Start { file, home, edition: EDITION, key, now: version(env!("CARGO_PKG_VERSION")).context("a test version")?, gate: &GATE }.run()
    });
    let took = began.elapsed().as_secs_f32();
    match said {
        Ok(s) => format!("{s}, after {took:.1} s"),
        Err(e) => format!("no update: {e:#}, after {took:.1} s"),
    }
}

pub const CAN: bool = HOME.is_some();

pub fn said(root: &Path) -> Option<String> {
    let at = root.join("update").join(SAID);
    let text = fs::read_to_string(&at).ok()?;
    let _ = fs::remove_file(at);
    Some(text.chars().filter(|c| !c.is_control()).take(120).collect())
}

struct Handle(*mut c_void);

impl Handle {
    fn new(h: *mut c_void, what: &str) -> Result<Handle> {
        ensure!(!h.is_null(), "{what}: {}", std::io::Error::last_os_error());
        Ok(Handle(h))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle of ours, closed once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn get(url: &str, most: usize) -> Result<Vec<u8>> {
    let (scheme, rest) = url.split_once("://").context("not an address")?;
    let (host, path) = rest.split_once('/').context("not an address")?;
    let safe = scheme == "https";
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse()?),
        None => (host, if safe { 443 } else { 80 }),
    };
    ensure!(safe || cfg!(test), "only https");
    let (host, path, verb, agent) = (wide(host), wide(&format!("/{path}")), wide("GET"), wide("Duomp"));
    let none = std::ptr::null();
    let ok = |r: i32, what: &str| -> Result<()> {
        ensure!(r != 0, "{what}: {}", std::io::Error::last_os_error());
        Ok(())
    };
    // SAFETY: strings that end in a nought and buffers with their sizes, all alive over each call; the
    // handles are closed in the reverse order.
    unsafe {
        let all = Handle::new(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, none, none, 0), "no internet")?;
        ok(WinHttpSetTimeouts(all.0, 5000, 5000, 5000, 10_000), "times")?;
        let to = Handle::new(WinHttpConnect(all.0, host.as_ptr(), port, 0), "connect")?;
        let ask = Handle::new(WinHttpOpenRequest(to.0, verb.as_ptr(), path.as_ptr(), none, none, std::ptr::null(), if safe { WINHTTP_FLAG_SECURE } else { 0 }), "ask")?;
        ok(WinHttpSendRequest(ask.0, none, 0, std::ptr::null(), 0, 0, 0), "can't reach the page")?;
        ok(WinHttpReceiveResponse(ask.0, std::ptr::null_mut()), "no answer")?;
        let (mut code, mut size) = (0u32, 4u32);
        ok(WinHttpQueryHeaders(ask.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, none, (&raw mut code).cast(), &mut size, std::ptr::null_mut()), "answer")?;
        if code != 200 {
            bail!("the page answered {code}");
        }
        let (mut body, mut part, began) = (vec![], vec![0u8; 64 << 10], Instant::now());
        loop {
            let mut n = 0;
            ok(WinHttpReadData(ask.0, part.as_mut_ptr().cast(), part.len() as u32, &mut n), "cut off")?;
            if n == 0 {
                return Ok(body);
            }
            body.extend(&part[..n as usize]);
            ensure!(body.len() <= most, "more than it should be");
            ensure!(began.elapsed() < Duration::from_secs(600), "too slow");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    struct Place(PathBuf);
    impl Place {
        fn new() -> Place {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = Place(std::env::temp_dir().join(format!("duomp-update-{}-{}", std::process::id(), N.fetch_add(1, Relaxed))));
            p.fill("old", &["duomp/online.ini", "duomp/host-identity.bin"]);
            p
        }
        fn fill(&self, what: &str, more: &[&str]) {
            for n in ["duomp.dll", PLUGIN, "duomp/shvi/shvi_core.dll", "duomp/shvi/natives/1.json"].iter().chain(more) {
                let at = self.0.join(n);
                fs::create_dir_all(at.parent().unwrap()).unwrap();
                fs::write(at, if n.contains("natives") { "same".into() } else if n.contains("duomp.") { format!("{what} mod") } else { format!("{what} {n}") }).unwrap();
            }
        }
        fn has(&self, n: &str) -> String {
            fs::read_to_string(self.0.join(n)).unwrap_or_default()
        }
        fn all_are(&self, what: &str) -> bool {
            self.has("duomp.dll") == format!("{what} mod") && self.has(PLUGIN) == format!("{what} mod")
                && self.has("duomp/shvi/shvi_core.dll") == format!("{what} duomp/shvi/shvi_core.dll")
                && self.has("duomp/online.ini") == "old duomp/online.ini" && self.has("duomp/host-identity.bin") == "old duomp/host-identity.bin"
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn release(number: &str, edition: &str, key: &SecretKey) -> (String, Vec<u8>) {
        let from = Place(std::env::temp_dir().join(format!("duomp-kit-{}-{number}-{edition}-{:?}", std::process::id(), std::thread::current().id())));
        from.fill("new", &[]);
        make(&from.0, edition, number, key).unwrap()
    }

    fn page(note: String, body: Vec<u8>) -> (String, std::sync::Arc<AtomicU32>) {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (home, asked) = (format!("http://{}/r", door.local_addr().unwrap()), std::sync::Arc::new(AtomicU32::new(0)));
        let count = asked.clone();
        std::thread::spawn(move || {
            for mut c in door.incoming().flatten() {
                let mut line = [0; 2048];
                let n = c.read(&mut line).unwrap_or(0);
                let line = String::from_utf8_lossy(&line[..n]).to_string();
                let way = line.split(' ').nth(1).unwrap_or("").to_owned();
                let (head, sent) = if way == format!("/r/latest/download/{NOTE}") {
                    ("200 OK", note.as_bytes().to_vec())
                } else if way.starts_with("/r/download/v") {
                    ("302 Found\r\nLocation: /elsewhere", vec![])
                } else if way == "/elsewhere" {
                    count.fetch_add(1, Relaxed);
                    ("200 OK", body.clone())
                } else {
                    ("404 Not Found", vec![])
                };
                let _ = write!(c, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", sent.len());
                let _ = c.write_all(&sent);
            }
        });
        (home, asked)
    }

    fn start(p: &Place, home: &str, key: &SecretKey, now: Version, open: bool) -> Result<String> {
        Start { file: &p.0.join("duomp.dll"), home, edition: "public", key: key.public(), now, gate: &Mutex::new(open) }.run()
    }

    #[test]
    fn a_newer_release_is_installed_before_the_start_and_only_once() {
        let (key, p) = (SecretKey::generate(), Place::new());
        let (note, body) = release("0.4.0", "public", &key);
        let (home, asked) = page(note, body);
        assert_eq!(start(&p, &home, &key, [0, 3, 9], true).unwrap(), "0.4.0 installed");
        assert!(p.all_are("new"));
        assert_eq!(said(&p.0.join("duomp")).as_deref(), Some("Updated to Duomp 0.4.0"));
        assert_eq!(said(&p.0.join("duomp")), None);
        assert_eq!(start(&p, &home, &key, [0, 4, 0], true).unwrap(), "0.4.0 is the newest");
        assert!(!p.0.join("duomp/update/old").exists() && !p.0.join("duomp/update").join(PACK).exists());
        assert_eq!(asked.load(Relaxed), 1);
    }

    #[test]
    fn too_late_for_this_start_it_is_there_for_the_next_even_without_internet() {
        let (key, p) = (SecretKey::generate(), Place::new());
        let (note, body) = release("0.4.0", "public", &key);
        let (home, asked) = page(note, body);
        assert_eq!(start(&p, &home, &key, [0, 3, 9], false).unwrap(), "0.4.0 is ready for the next start");
        assert!(p.all_are("old"));
        assert!(said(&p.0.join("duomp")).unwrap().contains("Restart"));
        assert!(start(&p, "http://127.0.0.1:1/r", &key, [0, 3, 9], true).is_err());
        assert!(p.all_are("new"));
        assert_eq!(asked.load(Relaxed), 1);
    }

    #[test]
    fn a_fake_an_old_a_damaged_and_the_other_editions_are_all_refused() {
        let (key, thief) = (SecretKey::generate(), SecretKey::generate());
        let good = release("0.4.0", "public", &key);
        let swapped = (good.0.clone(), release("0.4.0", "public", &thief).1.iter().map(|b| b ^ 1).collect());
        let renamed = (good.0.replace("0.4.0", "0.9.0"), good.1.clone());
        let mut cut = good.clone();
        cut.1.truncate(good.1.len() / 2);
        for (what, (note, body)) in [("fake", release("0.4.0", "public", &thief)), ("swapped", swapped), ("renamed", renamed), ("cut", cut),
            ("private", release("0.4.0", "private", &key)), ("empty", (String::new(), vec![])), ("page", ("<html>\nno\n</html>".into(), vec![]))] {
            let p = Place::new();
            let (home, _) = page(note, body);
            assert!(start(&p, &home, &key, [0, 3, 9], true).is_err(), "{what}");
            assert!(p.all_are("old") && !p.0.join("duomp/update").join(PACK).exists(), "{what}");
        }
        let p = Place::new();
        let (home, asked) = page(release("0.2.0", "public", &key).0, vec![]);
        assert_eq!(start(&p, &home, &key, [0, 3, 9], true).unwrap(), "0.3.9 is the newest");
        assert!(p.all_are("old") && asked.load(Relaxed) == 0);
        let (note, _) = release("0.4.0", "public", &thief);
        fs::write(p.0.join("duomp/update").join(NOTE), note).unwrap();
        fs::write(p.0.join("duomp/update").join(PACK), b"x").unwrap();
        start(&p, &home, &key, [0, 3, 9], true).unwrap();
        assert!(p.all_are("old") && !p.0.join("duomp/update").join(PACK).exists());
    }

    #[test]
    fn if_one_file_cant_be_changed_none_are() {
        use std::os::windows::fs::OpenOptionsExt;
        let p = Place::new();
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(p.0.join("duomp.dll")).unwrap();
        let new = |n: &str| (n.to_owned(), if n.contains("duomp.") { b"new mod".to_vec() } else { format!("new {n}").into_bytes() });
        let files = vec![new("duomp.dll"), new("duomp/shvi/shvi_core.dll"), new("duomp/shvi/added.json")];
        assert!(install(&p.0.join("duomp.dll"), files.clone()).is_err());
        assert!(p.all_are("old") && !p.0.join("duomp/shvi/added.json").exists());
        drop(held);
        assert_eq!(install(&p.0.join("duomp.dll"), files).unwrap(), 4);
        assert!(p.all_are("new"));
    }

    #[test]
    fn a_running_file_is_replaced_and_keeps_its_name() {
        let p = Place::new();
        let exe = p.0.join("duomp.dll");
        let cmd = std::env::var("ComSpec").unwrap();
        fs::copy(cmd, &exe).unwrap();
        let mut run = std::process::Command::new(&exe).args(["/c", "ping -n 4 127.0.0.1 >nul"]).spawn().unwrap();
        assert!(fs::write(&exe, b"x").is_err());
        let done = install(&exe, vec![("duomp.dll".into(), b"new mod".to_vec())]);
        let _ = run.kill();
        let _ = run.wait();
        done.unwrap();
        assert_eq!(p.has("duomp.dll"), "new mod");
    }

    #[test]
    fn only_the_mods_own_files_can_come_with_an_update() {
        for good in ["duomp.dll", PLUGIN, "duomp/shvi/shvi_core.dll", "duomp/licenses/ScriptHook-VI-GPL-3.0.txt"] {
            assert!(ours(good), "{good}");
        }
        for bad in ["", "other.dll", "duomp/online.ini", "duomp/join-code.txt", "duomp/shvi/../../x.dll", "../duomp.dll", "duomp/shvi/", "duomp/shvi//x",
            "C:/duomp.dll", "duomp/shvi/x:y", "duomp\\shvi\\x", "/duomp/shvi/x", "duomp/shvi/x.", "duomp/shvi/.."] {
            assert!(!ours(bad), "{bad}");
        }
        let evil = pack(&[("duomp.dll".into(), vec![1]), ("duomp/shvi/../../../x.dll".into(), vec![2])]);
        assert!(unpack(&evil).is_err());
        let body = pack(&[("duomp.dll".into(), vec![7; 5000])]);
        for n in 0..body.len() {
            assert!(unpack(&body[..n]).is_err(), "{n}");
        }
    }

    #[test]
    fn versions_are_numbers() {
        assert!(version("0.10.0") > version("0.9.9") && version("1.0.0") > version("0.99.99"));
        for bad in ["", "1", "0.3", "0.3.0-test6", "0.3.0.1", "+1.0.0", "a.b.c", "0.3."] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert_eq!(dots(version(env!("CARGO_PKG_VERSION")).unwrap()), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    #[ignore = "asks the internet"]
    fn a_page_on_the_internet_is_read() {
        assert!(get("https://github.com/Brody987/duomp/releases/latest/download/Duomp.zip", 64 << 20).unwrap().starts_with(b"PK"));
        assert!(get("https://github.com/Brody987/duomp/releases/latest/download/none.txt", 4096).is_err());
    }
}
