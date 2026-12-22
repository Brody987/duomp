#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod ports;
mod system;
mod update;
mod window;
#[path = "../../src/signed.rs"]
#[allow(dead_code)]
mod signed;
mod keys {
    pub use iroh_base::{PublicKey, SecretKey, Signature};
}

use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use app::{App, Newest, Tone};
use ports::{Homes, How, Port};
use update::{Source, State};

const UPDATED: &str = "--updated";

static APP: LazyLock<Mutex<App>> = LazyLock::new(Mutex::default);

fn app() -> MutexGuard<'static, App> {
    APP.lock().unwrap_or_else(|e| e.into_inner())
}

fn own() -> PathBuf {
    Homes::here().local.join("Duomp Launcher")
}

fn source() -> anyhow::Result<Source> {
    Source::real(own().join("download"))
}

fn save(port: &Port) {
    let picked = port.picked.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
    let _ = std::fs::create_dir_all(own());
    let _ = std::fs::write(own().join("port.txt"), format!("{}\n{}\n{}\n", port.folder.display(), port.script.unwrap_or_default(), picked));
}

fn saved() -> Option<Port> {
    let text = std::fs::read_to_string(own().join("port.txt")).ok()?;
    let mut lines = text.lines();
    let (folder, script, picked) = (lines.next()?, lines.next()?, lines.next().unwrap_or_default());
    let mut port = ports::in_folder(Path::new(folder), &Homes::here()).into_iter().find(|p| p.script.unwrap_or_default() == script)?;
    port.picked = Some(PathBuf::from(picked)).filter(|p| p.is_file());
    Some(port)
}

fn look_again() {
    static LAST: AtomicU32 = AtomicU32::new(0);
    let mine = LAST.fetch_add(1, Relaxed) + 1;
    std::thread::spawn(move || {
        let Some(port) = app().port().cloned() else { return };
        let known = source().ok().and_then(|s| s.kept());
        let (state, other, needs) = (update::look(&port.mods, known.as_ref()), update::other_copy(&port.mods), port.needs(&Homes::here()));
        let (opens, running) = (matches!(port.how(), How::Launcher(_)), system::game_runs(&port));
        let mut a = app();
        if a.port() == Some(&port) && a.working.is_none() && LAST.load(Relaxed) == mine {
            (a.state, a.other_copy, a.needs, a.opens, a.running) = (Some(state), other, needs, opens, running);
        }
        drop(a);
        window::changed();
    });
}

fn choose(index: usize) {
    let mut a = app();
    let Some(port) = a.ports.get(index).cloned() else { return };
    (a.chosen, a.state, a.said, a.running, a.other_copy, a.needs, a.opens) = (Some(index), None, None, false, None, None, false);
    drop(a);
    save(&port);
    window::changed();
    look_again();
}

fn point_at(file: &Path) {
    let found = ports::picked(file, &Homes::here());
    let Some(first) = found.first().cloned() else {
        app().said = Some(("That isn't a port I know. Pick the file you start VODKA, LarpCity, larp-amd, VIctory, foxhound or Darner with.".into(), Tone::Attention));
        return window::changed();
    };
    let mut a = app();
    for p in found {
        match a.ports.iter_mut().find(|o| o.same(&p)) {
            Some(old) => *old = p,
            None => a.ports.push(p),
        }
    }
    let index = a.ports.iter().position(|p| p.same(&first)).unwrap_or(0);
    drop(a);
    choose(index);
}

fn find_ports() {
    std::thread::spawn(|| {
        ports::everywhere(&Homes::here(), system::installed(), &mut |found| {
            if app().add(found) {
                window::changed();
            }
        });
        let mut a = app();
        a.searching = false;
        let settled = a.settle();
        drop(a);
        window::changed();
        if settled {
            look_again();
        }
    });
}

fn check(pressed: bool) {
    app().newest = Newest::Asking;
    window::changed();
    std::thread::spawn(move || {
        let mods = app().port().map(|p| p.mods.clone()).filter(|_| pressed);
        let newest = source().and_then(|s| match mods {
            Some(mods) => s.check(&mods),
            None => Ok(s.newest()?.version),
        });
        let mut a = app();
        match &newest {
            Ok(v) => a.newest = Newest::Is(*v),
            Err(_) if a.newest == Newest::Asking => a.newest = Newest::Offline,
            Err(_) => {}
        }
        if pressed {
            a.said = newest.is_err().then(|| ("Couldn't reach GitHub. Check your internet and try again.".into(), Tone::Attention));
        }
        drop(a);
        window::changed();
        if pressed {
            look_again();
        }
        if let Ok(v) = source().and_then(|s| s.newest_launcher()) {
            app().newer_launcher = signed::version(env!("CARGO_PKG_VERSION")).filter(|mine| *mine < v).map(|_| v);
        }
        let news = update::news().unwrap_or_else(|_| "The patch notes couldn't be loaded.".into());
        app().news = news;
        window::changed();
    });
}

fn update_pressed() {
    let (port, first, launcher) = {
        let a = app();
        let v = a.view();
        (a.port().cloned(), v.update_first, v.update_launcher)
    };
    if launcher {
        return update_launcher();
    }
    let Some(port) = port else { return };
    app().said = None;
    if !first {
        return check(true);
    }
    app().working = Some((0, 0));
    window::changed();
    std::thread::spawn(move || {
        let mut percent = 0;
        let done = source().and_then(|s| s.update(&port.mods, &|| system::game_runs(&port), &mut |a, b| {
            app().working = Some((a, b));
            if a * 100 / b.max(1) != percent {
                percent = a * 100 / b.max(1);
                window::changed();
            }
        }));
        let state = source().ok().map(|s| update::look(&port.mods, s.kept().as_ref()));
        let mut a = app();
        a.working = None;
        a.state = state.or(Some(State::Broken(None)));
        a.said = Some(match done {
            Ok(v) => {
                a.newest = Newest::Is(v);
                (format!("Duomp {} is installed. Ready to play.", signed::dots(v)), Tone::Good)
            }
            Err(e) => (e.to_string(), Tone::Attention),
        });
        drop(a);
        window::changed();
        look_again();
    });
}

fn update_launcher() {
    let mut a = app();
    if a.working.is_some() || a.newer_launcher.is_none() {
        return;
    }
    (a.working, a.said) = (Some((0, 0)), None);
    drop(a);
    window::changed();
    std::thread::spawn(|| {
        let done = (|| {
            let (exe, mine) = (std::env::current_exe()?, signed::version(env!("CARGO_PKG_VERSION")).unwrap_or_default());
            source()?.update_launcher(&exe, mine, &mut |a, b| {
                app().working = Some((a, b));
                window::changed();
            })?;
            let new = std::process::Command::new(&exe).arg(UPDATED).spawn();
            if new.is_err() {
                update::old_launcher_back(&exe)?;
                anyhow::bail!("The new launcher didn't start, so the old one was put back.");
            }
            Ok(())
        })();
        let Err(e) = done else { std::process::exit(0) };
        let mut a = app();
        (a.working, a.said) = (None, Some((e.to_string(), Tone::Attention)));
        drop(a);
        window::changed();
    });
}

fn play_pressed() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|l| l.elapsed() < Duration::from_secs(5)) {
        return;
    }
    let Some(port) = app().port().cloned() else { return };
    let said = match system::play(&port) {
        Ok((said, child)) => {
            *last = Some(Instant::now());
            if let Some(child) = child {
                watch_start(child, port);
            }
            (said, Tone::Calm)
        }
        Err(e) => (e.to_string(), Tone::Attention),
    };
    app().said = Some(said);
    window::changed();
}

fn watch_start(mut child: std::process::Child, port: Port) {
    std::thread::spawn(move || {
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            match child.try_wait() {
                Ok(Some(end)) if !end.success() => {
                    let mut a = app();
                    if a.port() == Some(&port) {
                        a.said = Some((format!("{} closed right away. Start the game once the usual way to see what is wrong.", port.kind.name()), Tone::Attention));
                    }
                    drop(a);
                    return window::changed();
                }
                Ok(None) => {}
                _ => return,
            }
        }
    });
}

fn watch() {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let Some(port) = app().port().cloned() else { continue };
            let runs = system::game_runs(&port);
            let mut a = app();
            if a.port() != Some(&port) || a.running == runs {
                continue;
            }
            a.running = runs;
            a.said = None;
            drop(a);
            window::changed();
            look_again();
        }
    });
}

fn main() {
    let first = std::env::args_os().nth(1);
    let updated = first.as_ref().is_some_and(|a| a == UPDATED);
    if window::other_is_open(if updated { 100 } else { 0 }) {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        std::thread::spawn(move || update::forget_old_launcher(&exe));
    }
    if let Some(port) = saved() {
        let mut a = app();
        a.add(vec![port]);
        a.chosen = Some(0);
    }
    window::run(|| {
        match first.filter(|_| !updated).map(PathBuf::from) {
            Some(file) => point_at(&file),
            None => look_again(),
        }
        find_ports();
        check(false);
        watch();
    });
}
