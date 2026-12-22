use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use crate::keys::PublicKey;
use crate::ports::{find, has};
use crate::signed::{self, Files, NOTE, Note, PACK, PLUGIN, Version, dots, version};

pub const EDITION: &str = "public";
pub const HOME: &str = "https://github.com/Brody987/duomp/releases";
const NEWS: &str = "https://api.github.com/repos/Brody987/duomp/releases?per_page=5";
const LAUNCHER_NOTE: &str = "duomp-launcher.txt";
const LAUNCHER: &str = "DuompLauncher.exe";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    Missing,
    Broken(Option<Version>),
    Whole(Option<Version>),
    Private(Option<Version>),
}

impl State {
    pub fn version(self) -> Option<Version> {
        match self {
            State::Missing => None,
            State::Broken(v) | State::Whole(v) | State::Private(v) => v,
        }
    }
}

fn version_in(body: &[u8]) -> Option<Version> {
    let mut left = body;
    while let Some(i) = find(left, b"Duomp ") {
        left = &left[i + 6..];
        let Some(n) = left.iter().take(20).position(|b| *b == b' ') else { continue };
        if left[n..].starts_with(b"  link version ") {
            let number = std::str::from_utf8(&left[..n]).ok().and_then(|t| version(t.split('-').next()?));
            if number.is_some() {
                return number;
            }
        }
    }
    None
}

fn is_private(body: &[u8]) -> bool {
    has(body, concat!("online", ".log").as_bytes())
}

pub fn look(mods: &Path, known: Option<&(Version, Files)>) -> State {
    let (dll, asi) = (fs::read(mods.join("duomp.dll")), fs::read(mods.join(PLUGIN)));
    let core = mods.join("duomp/shvi/shvi_core.dll").is_file();
    let natives = fs::read_dir(mods.join("duomp/shvi/natives")).is_ok_and(|mut d| d.next().is_some());
    if dll.is_err() && asi.is_err() && !core {
        return State::Missing;
    }
    let either = |f: &Result<Vec<u8>, _>| f.as_ref().ok().and_then(|b| version_in(b));
    let v = either(&dll).max(either(&asi));
    if [&dll, &asi].iter().any(|f| f.as_ref().is_ok_and(|b| is_private(b))) {
        return State::Private(v);
    }
    let whole = core && natives && dll.is_ok() && dll.as_ref().ok() == asi.as_ref().ok();
    let same = |files: &Files| files.iter().all(|(n, body)| fs::read(mods.join(n)).is_ok_and(|b| b == *body));
    if whole && known.is_none_or(|(k, files)| Some(*k) != v || same(files)) { State::Whole(v) } else { State::Broken(v) }
}

pub fn other_copy(mods: &Path) -> Option<String> {
    fs::read_dir(mods).ok()?.flatten().map(|f| f.path()).find_map(|p| {
        let (stem, name) = (p.file_stem()?.to_string_lossy().into_owned(), p.file_name()?.to_string_lossy().into_owned());
        let dll = p.extension()?.eq_ignore_ascii_case("dll") && !stem.eq_ignore_ascii_case("duomp");
        (dll && mods.join(&stem).join("shvi/shvi_core.dll").is_file()).then_some(name)
    })
}

pub fn in_use(mods: &Path) -> bool {
    ["duomp.dll", PLUGIN, "duomp/shvi/shvi_core.dll"].iter().any(|n| {
        fs::OpenOptions::new().write(true).open(mods.join(n)).is_err_and(|e| matches!(e.raw_os_error(), Some(32 | 1224)))
    })
}

pub struct Source {
    pub home: String,
    pub key: PublicKey,
    pub cache: PathBuf,
}

impl Source {
    pub fn real(cache: PathBuf) -> Result<Source> {
        Ok(Source { home: HOME.into(), key: PublicKey::from_bytes(&signed::KEY)?, cache })
    }

    pub fn newest(&self) -> Result<Note> {
        let raw = signed::get(&format!("{}/latest/download/{NOTE}", self.home), 4096, &mut |_| ())?;
        Note::read(&raw, EDITION, &self.key)
    }

    pub fn newest_launcher(&self) -> Result<Version> {
        Ok(self.launcher_note()?.version)
    }

    fn launcher_note(&self) -> Result<Note> {
        let raw = signed::get(&format!("{}/latest/download/{LAUNCHER_NOTE}", self.home), 4096, &mut |_| ())?;
        Note::read(&raw, "launcher", &self.key)
    }

    pub fn update_launcher(&self, exe: &Path, mine: Version, so_far: &mut dyn FnMut(usize, usize)) -> Result<Version> {
        let note = self.launcher_note().context("Couldn't get the new launcher. Check your internet and try again.")?;
        ensure!(note.version > mine, "You already have the newest launcher.");
        let body = signed::get(&format!("{}/latest/download/{LAUNCHER}", self.home), note.size, &mut |n| so_far(n, note.size))
            .context("The download was cut off. Try again.")?;
        ensure!(note.fits(&body), "The download is damaged. Nothing was changed, try again.");
        so_far(note.size, note.size);
        swap(exe, &body).context("The launcher couldn't be replaced, so the old one was kept. Move it to another folder, like your desktop, and try again.")?;
        Ok(note.version)
    }

    pub fn kept(&self) -> Option<(Version, Files)> {
        let note = Note::read(&fs::read(self.cache.join(NOTE)).ok()?, EDITION, &self.key).ok()?;
        let body = fs::read(self.cache.join(PACK)).ok().filter(|b| note.fits(b))?;
        Some((note.version, signed::unpack(&body).ok()?))
    }

    fn files(&self, note: &Note, raw: &[u8], so_far: &mut dyn FnMut(usize, usize)) -> Result<Files> {
        if let Some(body) = fs::read(self.cache.join(PACK)).ok().filter(|b| note.fits(b)) {
            if fs::read(self.cache.join(NOTE)).is_ok_and(|n| n == raw) {
                return signed::unpack(&body);
            }
        }
        let body = signed::get(&format!("{}/download/v{}/{PACK}", self.home, dots(note.version)), note.size, &mut |n| so_far(n, note.size))
            .context("The download was cut off. Try again.")?;
        ensure!(note.fits(&body), "The download is damaged. Nothing was changed, try again.");
        let files = signed::unpack(&body).context("The download is damaged. Nothing was changed.")?;
        let _ = fs::create_dir_all(&self.cache);
        let _ = fs::remove_file(self.cache.join(NOTE));
        if fs::write(self.cache.join(PACK), &body).is_ok() {
            let _ = fs::write(self.cache.join(NOTE), raw);
        }
        Ok(files)
    }

    pub fn check(&self, mods: &Path) -> Result<Version> {
        let raw = signed::get(&format!("{}/latest/download/{NOTE}", self.home), 4096, &mut |_| ())?;
        let note = Note::read(&raw, EDITION, &self.key)?;
        if look(mods, None) == State::Whole(Some(note.version)) {
            self.files(&note, &raw, &mut |_, _| ())?;
        }
        Ok(note.version)
    }

    pub fn update(&self, mods: &Path, busy: &dyn Fn() -> bool, so_far: &mut dyn FnMut(usize, usize)) -> Result<Version> {
        let closed = || -> Result<()> {
            ensure!(!busy() && !in_use(mods), "The game is running. Close it first, then press the button again.");
            Ok(())
        };
        closed()?;
        let raw = signed::get(&format!("{}/latest/download/{NOTE}", self.home), 4096, &mut |_| ()).context("Couldn't reach GitHub. Check your internet and try again.")?;
        let note = Note::read(&raw, EDITION, &self.key).context("The update isn't signed by the maker of Duomp, so it wasn't used.")?;
        let now = look(mods, None);
        if let State::Private(_) = now {
            bail!("This is the testers' edition. It is updated by hand.");
        }
        ensure!(now.version().is_none_or(|v| v <= note.version), "The Duomp you have is newer than the one on GitHub, so nothing was changed.");
        let files = self.files(&note, &raw, so_far)?;
        so_far(note.size, note.size);
        closed()?;
        fs::create_dir_all(mods).context("Couldn't make the mods folder.")?;
        signed::install(&mods.join("duomp.dll"), files.clone()).context("Some files couldn't be changed, so the old version was kept. Close the game and try again.")?;
        let work = mods.join("duomp/update");
        let _ = fs::remove_dir_all(work.join("old"));
        let _ = fs::remove_file(work.join(NOTE));
        let _ = fs::remove_file(work.join(PACK));
        ensure!(look(mods, Some(&(note.version, files))) == State::Whole(Some(note.version)), "The files don't look right after installing. Press Repair to try again.");
        Ok(note.version)
    }
}

fn swap(exe: &Path, body: &[u8]) -> Result<()> {
    let (new, old) = (exe.with_extension("exe.new"), exe.with_extension("exe.old"));
    let step = || -> Result<()> {
        fs::write(&new, body)?;
        fs::File::options().write(true).open(&new)?.sync_all()?;
        ensure!(fs::read(&new)? == body, "it didn't write right");
        fs::rename(exe, &old)?;
        if let Err(e) = fs::rename(&new, exe) {
            fs::rename(&old, exe)?;
            return Err(e.into());
        }
        Ok(())
    };
    step().inspect_err(|_| drop(fs::remove_file(&new)))
}

pub fn old_launcher_back(exe: &Path) -> Result<()> {
    let bad = exe.with_extension("exe.new");
    fs::rename(exe, &bad)?;
    fs::rename(exe.with_extension("exe.old"), exe)?;
    let _ = fs::remove_file(bad);
    Ok(())
}

pub fn forget_old_launcher(exe: &Path) {
    let old = exe.with_extension("exe.old");
    for _ in 0..20 {
        if !old.exists() || fs::remove_file(&old).is_ok() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

pub fn news() -> Result<String> {
    read_news(&signed::get(NEWS, 4 << 20, &mut |_| ())?)
}

fn read_news(raw: &[u8]) -> Result<String> {
    let all: serde_json::Value = serde_json::from_slice(raw)?;
    let all = all.as_array().context("not a list")?;
    let mut text = vec![];
    for r in all {
        let title = r["name"].as_str().filter(|n| !n.is_empty()).or(r["tag_name"].as_str()).unwrap_or("Duomp");
        let body: Vec<String> = r["body"].as_str().unwrap_or("").lines().map(plain).collect();
        text.push(format!("{title}\r\n{}", body.join("\r\n").trim()));
    }
    Ok(text.join("\r\n\r\n").chars().filter(|c| !c.is_control() || matches!(c, '\r' | '\n')).take(20_000).collect())
}

fn plain(line: &str) -> String {
    let line = line.trim_end().trim_start_matches('#').replace("**", "").replace('`', "");
    match line.trim_start().strip_prefix("- ").or_else(|| line.trim_start().strip_prefix("* ")) {
        Some(rest) => format!("\u{2022} {rest}"),
        None => line.trim_start().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::SecretKey;
    use crate::ports::tests::Place;
    use std::cell::Cell;
    use std::io::{Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    const MINE: [&str; 3] = ["duomp/online.ini", "duomp/host-identity.bin", "duomp/join-code.txt"];

    fn fill(p: &Place, dir: &str, v: &str) {
        for n in ["duomp.dll", PLUGIN] {
            p.put(&format!("{dir}/{n}"), &format!("MZ Duomp versionsrc\\handover.rs\0 Duomp x Duomp {v}  link version 11"));
        }
        p.put(&format!("{dir}/duomp/shvi/shvi_core.dll"), &format!("core {v}"));
        p.put(&format!("{dir}/duomp/shvi/natives/1.json"), "{}");
    }

    fn release(v: &str, edition: &str, key: &SecretKey) -> (String, Vec<u8>) {
        let p = Place::new();
        fill(&p, "m", v);
        signed::make(&p.0.join("m"), edition, v, key).unwrap()
    }

    fn page(note: String, body: Vec<u8>) -> (String, Arc<AtomicU32>) {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (home, asked) = (format!("http://{}/r", door.local_addr().unwrap()), Arc::new(AtomicU32::new(0)));
        let count = asked.clone();
        std::thread::spawn(move || {
            for mut c in door.incoming().flatten() {
                let mut line = [0; 2048];
                let n = c.read(&mut line).unwrap_or(0);
                let line = String::from_utf8_lossy(&line[..n]).to_string();
                let way = line.split(' ').nth(1).unwrap_or("");
                let (code, sent) = if way.ends_with(NOTE) || way.ends_with(LAUNCHER_NOTE) {
                    ("200 OK", note.as_bytes())
                } else if way.starts_with("/r/download/v") || way.ends_with(LAUNCHER) {
                    count.fetch_add(1, Relaxed);
                    ("200 OK", &body[..])
                } else {
                    ("404 Not Found", &b""[..])
                };
                let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", sent.len());
                let _ = c.write_all(sent);
            }
        });
        (home, asked)
    }

    fn source(p: &Place, home: String, key: &SecretKey) -> Source {
        Source { home, key: key.public(), cache: p.0.join("cache") }
    }

    fn put_mine(p: &Place) {
        MINE.iter().for_each(|n| drop(p.put(&format!("mods/{n}"), &format!("my {n}"))));
    }

    fn mine_is_kept(p: &Place) -> bool {
        MINE.iter().all(|n| fs::read_to_string(p.0.join("mods").join(n)).is_ok_and(|t| t == format!("my {n}")))
    }

    const V3: Option<Version> = Some([0, 3, 0]);
    const V4: Option<Version> = Some([0, 4, 0]);

    #[test]
    fn what_is_installed_is_seen_and_so_is_half_of_it() {
        let p = Place::new();
        let mods = p.0.join("mods");
        assert_eq!(look(&mods, None), State::Missing);
        put_mine(&p);
        assert_eq!(look(&mods, None), State::Missing, "settings alone are no mod");
        fill(&p, "mods", "0.3.0");
        assert_eq!(look(&mods, None), State::Whole(V3));
        p.put(&format!("mods/{PLUGIN}"), "MZ Duomp 0.4.0  link version 12");
        assert_eq!(look(&mods, None), State::Broken(V4));
        fs::remove_file(mods.join(PLUGIN)).unwrap();
        assert_eq!(look(&mods, None), State::Broken(V3));
        fill(&p, "mods", "0.3.0");
        fs::remove_file(mods.join("duomp/shvi/shvi_core.dll")).unwrap();
        assert_eq!(look(&mods, None), State::Broken(V3));
        fill(&p, "mods", "0.3.0");
        let known = (V3.unwrap(), vec![("duomp/shvi/shvi_core.dll".to_owned(), b"core 0.3.0".to_vec())]);
        assert_eq!(look(&mods, Some(&known)), State::Whole(V3));
        p.put("mods/duomp/shvi/shvi_core.dll", "core 0.2.0");
        assert_eq!(look(&mods, Some(&known)), State::Broken(V3));
        assert_eq!(look(&mods, Some(&(V4.unwrap(), known.1))), State::Whole(V3));
        p.put("mods/duomp.dll", "MZ no number");
        p.put(&format!("mods/{PLUGIN}"), "MZ no number");
        assert_eq!(look(&mods, None), State::Whole(None));
        assert_eq!(other_copy(&mods), None);
        p.put("mods/older.dll", "MZ");
        p.put("mods/older/shvi/shvi_core.dll", "x");
        assert_eq!(other_copy(&mods).as_deref(), Some("older.dll"));
    }

    #[test]
    fn installs_updates_and_repairs_and_leaves_the_players_files() {
        let (p, key) = (Place::new(), SecretKey::generate());
        let mods = p.0.join("mods");
        let (note, body) = release("0.4.0", EDITION, &key);
        let (home, asked) = page(note, body);
        let s = source(&p, home, &key);
        assert_eq!(s.newest().unwrap().version, V4.unwrap());
        let mut seen = (0, 0);
        assert_eq!(s.update(&mods, &|| false, &mut |a, b| seen = (a, b)).unwrap(), V4.unwrap());
        assert!(seen.0 == seen.1 && seen.1 > 0);
        assert_eq!(look(&mods, s.kept().as_ref()), State::Whole(V4));
        put_mine(&p);
        fill(&p, "mods", "0.3.0");
        p.put(&format!("mods/duomp/update/{PACK}"), "waiting");
        s.update(&mods, &|| false, &mut |_, _| ()).unwrap();
        assert!(look(&mods, s.kept().as_ref()) == State::Whole(V4) && mine_is_kept(&p));
        assert!(!mods.join("duomp/update").join(PACK).exists() && !mods.join("duomp/update/old").exists());
        p.put("mods/duomp.dll", "MZ Duomp 0.3.0  link version 11");
        p.put("mods/duomp/shvi/shvi_core.dll", "bad");
        s.update(&mods, &|| false, &mut |_, _| ()).unwrap();
        assert!(look(&mods, s.kept().as_ref()) == State::Whole(V4) && mine_is_kept(&p));
        assert_eq!(asked.load(Relaxed), 1);
        p.put(&format!("cache/{PACK}"), "changed");
        assert!(s.kept().is_none());
        s.update(&mods, &|| false, &mut |_, _| ()).unwrap();
        assert_eq!(asked.load(Relaxed), 2);
    }

    #[test]
    fn a_check_finds_damage_that_the_two_copies_dont_show() {
        let (p, key) = (Place::new(), SecretKey::generate());
        let mods = p.0.join("mods");
        let (note, body) = release("0.4.0", EDITION, &key);
        let (home, asked) = page(note, body);
        let s = source(&p, home, &key);
        fill(&p, "mods", "0.3.0");
        assert!(s.check(&mods).unwrap() == V4.unwrap() && asked.load(Relaxed) == 0);
        fill(&p, "mods", "0.4.0");
        p.put("mods/duomp/shvi/shvi_core.dll", "bad");
        assert_eq!(look(&mods, s.kept().as_ref()), State::Whole(V4));
        s.check(&mods).unwrap();
        assert_eq!(look(&mods, s.kept().as_ref()), State::Broken(V4));
        s.update(&mods, &|| false, &mut |_, _| ()).unwrap();
        assert!(look(&mods, s.kept().as_ref()) == State::Whole(V4) && asked.load(Relaxed) == 1);
    }

    #[test]
    fn the_version_is_found_among_other_words() {
        assert_eq!(version_in(b"Duomp versionsrc/handover.rs\0aaaaaaaa Duomp is off: Duomp 0.3.3  link version 1"), Some([0, 3, 3]));
        assert_eq!(version_in(b"Duomp 0.4.0-test2  link version "), V4);
        assert_eq!(version_in(b"Duomp a.b  link version Duomp"), None);
    }

    #[test]
    fn what_isnt_signed_for_us_is_refused() {
        let (key, thief) = (SecretKey::generate(), SecretKey::generate());
        let good = release("0.4.0", EDITION, &key);
        let mut unsigned = good.clone();
        unsigned.0 = unsigned.0.lines().take(5).collect::<Vec<_>>().join("\n") + "\n";
        let renamed = (good.0.replace("0.4.0", "0.9.0"), good.1.clone());
        let swapped = (good.0.clone(), vec![7; good.1.len()]);
        for (what, (note, body)) in [("unsigned", unsigned), ("another key", release("0.4.0", EDITION, &thief)), ("the other edition", release("0.4.0", "private", &key)),
            ("a launcher", release("0.4.0", "launcher", &key)), ("renamed", renamed), ("swapped", swapped), ("a web page", ("<html>\nhi\n</html>".into(), vec![]))] {
            let p = Place::new();
            fill(&p, "mods", "0.3.0");
            put_mine(&p);
            let s = source(&p, page(note, body).0, &key);
            assert!(s.update(&p.0.join("mods"), &|| false, &mut |_, _| ()).is_err(), "{what}");
            assert!(look(&p.0.join("mods"), None) == State::Whole(V3) && mine_is_kept(&p) && s.kept().is_none(), "{what}");
        }
    }

    #[test]
    fn never_backwards_nor_over_the_testers_edition() {
        let (p, key) = (Place::new(), SecretKey::generate());
        let mods = p.0.join("mods");
        let (note, body) = release("0.4.0", EDITION, &key);
        let (home, asked) = page(note, body);
        let s = source(&p, home, &key);
        fill(&p, "mods", "0.5.0");
        assert!(s.update(&mods, &|| false, &mut |_, _| ()).unwrap_err().to_string().contains("newer"));
        for n in ["duomp.dll", PLUGIN] {
            p.put(&format!("mods/{n}"), concat!("MZ Duomp 0.3.0  link version 11 online", ".log"));
        }
        assert_eq!(look(&mods, None), State::Private(V3));
        assert!(s.update(&mods, &|| false, &mut |_, _| ()).is_err());
        assert!(look(&mods, None) == State::Private(V3) && asked.load(Relaxed) == 0);
    }

    #[test]
    fn a_failed_step_puts_the_old_version_back() {
        let (p, key) = (Place::new(), SecretKey::generate());
        let mods = p.0.join("mods");
        let (note, body) = release("0.4.0", EDITION, &key);
        let s = source(&p, page(note, body).0, &key);
        fill(&p, "mods", "0.3.0");
        put_mine(&p);
        let held = fs::OpenOptions::new().read(true).share_mode(3).open(mods.join("duomp.dll")).unwrap();
        assert!(!in_use(&mods));
        let e = s.update(&mods, &|| false, &mut |_, _| ()).unwrap_err();
        assert!(e.to_string().contains("old version was kept"), "{e:#}");
        assert_eq!(fs::read_to_string(mods.join("duomp/shvi/shvi_core.dll")).unwrap(), "core 0.3.0");
        assert!(look(&mods, None) == State::Whole(V3) && mine_is_kept(&p));
        drop(held);
        s.update(&mods, &|| false, &mut |_, _| ()).unwrap();
        assert_eq!(look(&mods, None), State::Whole(V4));
    }

    #[test]
    fn nothing_is_changed_while_the_game_runs() {
        let (p, key) = (Place::new(), SecretKey::generate());
        let mods = p.0.join("mods");
        let (note, body) = release("0.4.0", EDITION, &key);
        let (home, asked) = page(note, body);
        let s = source(&p, home, &key);
        fill(&p, "mods", "0.3.0");
        assert!(s.update(&mods, &|| true, &mut |_, _| ()).unwrap_err().to_string().contains("running"));
        assert_eq!(asked.load(Relaxed), 0);
        let calls = Cell::new(0);
        let later = || calls.replace(calls.get() + 1) > 0;
        assert!(s.update(&mods, &later, &mut |_, _| ()).unwrap_err().to_string().contains("running"));
        assert_eq!(look(&mods, None), State::Whole(V3));
        let exe = mods.join("duomp.dll");
        fs::copy(std::env::var("ComSpec").unwrap(), &exe).unwrap();
        let mut run = std::process::Command::new(&exe).args(["/c", "ping -n 20 127.0.0.1 >nul"]).spawn().unwrap();
        let used = in_use(&mods);
        let _ = run.kill();
        let _ = run.wait();
        assert!(used);
    }

    #[test]
    fn the_launcher_replaces_itself_while_it_runs() {
        let (p, key, thief) = (Place::new(), SecretKey::generate(), SecretKey::generate());
        let exe = p.0.join("My Launcher.exe");
        fs::copy(std::env::var("ComSpec").unwrap(), &exe).unwrap();
        let was = fs::read(&exe).unwrap();
        let kept = || fs::read(&exe).unwrap() == was && fs::read_dir(&p.0).unwrap().count() == 1;
        let mine = [1, 0, 0];
        let try_with = |note: String, body: &[u8]| source(&p, page(note, body.to_vec()).0, &key).update_launcher(&exe, mine, &mut |_, _| ());
        let good = signed::about(b"MZ new", "launcher", "1.1.0", &key).unwrap();
        assert!(try_with(signed::about(b"MZ new", "launcher", "1.1.0", &thief).unwrap(), b"MZ new").is_err() && kept());
        assert!(try_with(signed::about(b"MZ new", EDITION, "1.1.0", &key).unwrap(), b"MZ new").is_err() && kept(), "the mod isn't a launcher");
        assert!(try_with(signed::about(b"MZ new", "launcher", "1.0.0", &key).unwrap(), b"MZ new").is_err() && kept(), "not newer");
        assert!(try_with(good.clone(), b"MZ bad").is_err() && kept());
        assert!(try_with(good.clone(), b"MZ").is_err() && kept());
        let held = fs::OpenOptions::new().read(true).share_mode(3).open(&exe).unwrap();
        assert!(try_with(good.clone(), b"MZ new").unwrap_err().to_string().contains("old one was kept") && kept());
        drop(held);
        let mut run = std::process::Command::new(&exe).args(["/c", "ping -n 20 127.0.0.1 >nul"]).spawn().unwrap();
        let done = try_with(good.clone(), b"MZ new");
        let new = fs::read(&exe).unwrap();
        let back = old_launcher_back(&exe);
        let old = kept();
        let again = try_with(good, b"MZ new");
        let _ = run.kill();
        let _ = run.wait();
        assert!(done.unwrap() == [1, 1, 0] && new == b"MZ new" && back.is_ok() && old && again.is_ok());
        forget_old_launcher(&exe);
        assert!(fs::read(&exe).unwrap() == b"MZ new" && fs::read_dir(&p.0).unwrap().count() == 1);
    }

    #[test]
    fn a_newer_launcher_is_told_only_by_a_signed_note() {
        let (p, key, thief) = (Place::new(), SecretKey::generate(), SecretKey::generate());
        let told = |note: String| source(&p, page(note, vec![]).0, &key).newest_launcher();
        assert_eq!(told(signed::about(b"exe", "launcher", "1.2.0", &key).unwrap()).unwrap(), [1, 2, 0]);
        assert!(told(signed::about(b"exe", "launcher", "1.2.0", &thief).unwrap()).is_err());
        assert!(told(release("1.2.0", EDITION, &key).0).is_err());
    }

    #[test]
    fn release_notes_become_plain_text() {
        let raw = br###"[{"name":"Duomp 0.3.2","body":"## New\n- **Six** players\n* `F6`\u0007"},{"name":"","tag_name":"v0.3.1","body":null}]"###;
        assert_eq!(read_news(raw).unwrap(), "Duomp 0.3.2\r\nNew\r\n\u{2022} Six players\r\n\u{2022} F6\r\n\r\nv0.3.1\r\n");
        assert!(read_news(b"{\"message\":\"rate limit\"}").is_err());
    }

    #[test]
    #[ignore = "asks the internet"]
    fn the_real_release_installs() {
        let p = Place::new();
        let s = Source::real(p.0.join("cache")).unwrap();
        let v = s.update(&p.0.join("mods"), &|| false, &mut |_, _| ()).unwrap();
        assert_eq!(look(&p.0.join("mods"), s.kept().as_ref()), State::Whole(Some(v)));
        assert!(!news().unwrap().is_empty());
    }
}
