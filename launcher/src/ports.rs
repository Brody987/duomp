use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const GAME: &str = "game_scarlett_master.exe";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Vodka,
    VodkaRdna,
    LarpCity,
    LarpAmd,
    VictoryNvidia,
    Bogdy,
    Foxhound,
    Darner,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Vodka => "VODKA",
            Kind::VodkaRdna => "VODKA RDNA",
            Kind::LarpCity => "LarpCity",
            Kind::LarpAmd => "larp-amd",
            Kind::VictoryNvidia => "VIctory-NVIDIA",
            Kind::Bogdy => "VIctory Bogdy",
            Kind::Foxhound => "foxhound",
            Kind::Darner => "Darner",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Homes {
    pub local: PathBuf,
    pub victory: Option<PathBuf>,
    pub darner: Option<PathBuf>,
    pub roaming: PathBuf,
}

impl Homes {
    pub fn here() -> Homes {
        let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        Homes { local: var("LOCALAPPDATA").unwrap_or_default(), victory: var("VICTORY_HOME"), darner: var("DARNER_HOME"), roaming: var("APPDATA").unwrap_or_default() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub kind: Kind,
    pub folder: PathBuf,
    pub script: Option<&'static str>,
    pub picked: Option<PathBuf>,
    pub mods: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum How {
    Game { file: PathBuf, args: Vec<String> },
    Setup(PathBuf),
    Launcher(PathBuf),
    Unknown,
}

fn lower(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

fn holds(file: &Path, words: &[u8]) -> bool {
    fs::read(file).is_ok_and(|b| has(&b, words))
}

pub fn has(all: &[u8], words: &[u8]) -> bool {
    find(all, words).is_some()
}

pub fn find(all: &[u8], words: &[u8]) -> Option<usize> {
    let mut at = 0;
    while let Some(i) = all[at..].iter().position(|b| *b == words[0]) {
        if all[at + i..].starts_with(words) {
            return Some(at + i);
        }
        at += i + 1;
    }
    None
}

fn vodka_settings(kind: Kind, folder: &Path, homes: &Homes) -> serde_json::Value {
    const FILE: &str = "launcher-config.json";
    let own = homes.roaming.join(if kind == Kind::VodkaRdna { "app.vglalala.vodka-rdna" } else { "app.skuza.vodka" });
    let beside = folder.join(FILE).is_file() || folder.join("vodka-portable.txt").is_file();
    let text = fs::read_to_string(if beside { folder.join(FILE) } else { own.join(FILE) }).unwrap_or_default();
    serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default()
}

fn setting(file: &Path, name: &str) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    text.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_owned()).filter(|v| !v.is_empty())
}

const MARKS: [&str; 9] = ["vodka.exe", "vodka-launcher.exe", "larp.exe", "vi-sp.exe", "victory-amd.exe", "bogdy.exe", "victory.exe", "foxhound.exe", "darner.exe"];

fn is_engine(name: &str) -> bool {
    ["vodka.exe", "larp.exe", "vi-sp.exe", "victory.exe", "victory-amd.exe", "bogdy.exe", "foxhound.exe", GAME].contains(&name)
}

fn kind_of(folder: &Path) -> Option<Kind> {
    let there = |names: &[&str]| names.iter().find_map(|n| ["", "bin"].iter().map(|d| folder.join(d).join(n)).find(|p| p.is_file()));
    let called = lower(folder);
    if there(&["vodka.exe", "vodka-launcher.exe"]).is_some() {
        let rdna = called.contains("rdna") || holds(&folder.join("vodka-launcher.exe"), b"vodka-rdna");
        return Some(if rdna { Kind::VodkaRdna } else { Kind::Vodka });
    }
    if there(&["victory-amd.exe", "bogdy.exe"]).is_some() || there(&["victory.exe"]).is_some() && called.contains("bogdy") {
        return Some(Kind::Bogdy);
    }
    if there(&["darner.exe"]).is_some() {
        return Some(Kind::Darner);
    }
    if there(&["larp.exe", "vi-sp.exe"]).is_some() {
        let amd = called.contains("amd") || fs::read_to_string(folder.join("BUILD.txt")).is_ok_and(|t| t.to_lowercase().contains("amd"));
        return Some(if amd { Kind::LarpAmd } else { Kind::LarpCity });
    }
    if there(&["foxhound.exe"]).is_some() {
        return Some(Kind::Foxhound);
    }
    let engine = there(&["victory.exe"]).or_else(|| Some(folder.join("target/release/victory.exe")).filter(|p| p.is_file()));
    if let Some(engine) = engine {
        if holds(&engine, b"revictory") {
            return None;
        }
        return Some(if called.contains("foxhound") { Kind::Foxhound } else { Kind::VictoryNvidia });
    }
    None
}

fn mods_of(kind: Kind, folder: &Path, homes: &Homes) -> PathBuf {
    let victory = || homes.victory.clone().unwrap_or_else(|| homes.local.join("victory")).join("mods");
    match kind {
        Kind::Vodka | Kind::VodkaRdna => {
            let set = vodka_settings(kind, folder, homes)["paths"]["larpExe"].as_str().map(PathBuf::from);
            set.filter(|p| p.is_absolute() && p.is_file()).and_then(|p| Some(p.parent()?.join("mods"))).unwrap_or_else(|| folder.join("mods"))
        }
        Kind::LarpCity | Kind::LarpAmd => folder.join("mods"),
        Kind::VictoryNvidia | Kind::Foxhound => victory(),
        Kind::Darner => {
            let usual = homes.local.join("darner");
            let moved = || setting(&usual.join("folders.txt"), "DARNER_HOME").map(PathBuf::from);
            homes.darner.clone().or_else(moved).unwrap_or(usual).join("mods")
        }
        Kind::Bogdy => {
            let own = ["victory-amd.exe", "bogdy.exe", "bin/victory-amd.exe", "bin/bogdy.exe"].iter().any(|n| holds(&folder.join(n), b"BOGDY_NO_MODS"));
            if own { folder.join("mods") } else { victory() }
        }
    }
}

pub fn in_folder(folder: &Path, homes: &Homes) -> Vec<Port> {
    let Some(kind) = kind_of(folder) else { return vec![] };
    let port = |script| Port { kind, folder: folder.to_owned(), script, picked: None, mods: mods_of(kind, folder, homes) };
    if matches!(kind, Kind::LarpCity | Kind::LarpAmd) {
        let both: Vec<Port> = ["series-x.cmd", "series-s.cmd"].into_iter().filter(|s| folder.join(s).is_file()).map(|s| port(Some(s))).collect();
        if !both.is_empty() {
            return both;
        }
    }
    vec![port(None)]
}

pub fn picked(at: &Path, homes: &Homes) -> Vec<Port> {
    let mut dir = if at.is_dir() { at } else { at.parent().unwrap_or(at) };
    for _ in 0..3 {
        let inside = ["bin", "scripts", "release", "target"].contains(&lower(dir).as_str());
        let mut found = if inside { vec![] } else { in_folder(dir, homes) };
        if !found.is_empty() {
            let name = lower(at);
            if found.iter().any(|p| p.script == Some("series-s.cmd")) && name == "series-s.cmd" {
                found.reverse();
            }
            if at.is_file() && !is_engine(&name) && !name.starts_with("series-") {
                found.iter_mut().for_each(|p| p.picked = Some(at.to_owned()));
            }
            return found;
        }
        let Some(up) = dir.parent().filter(|_| inside) else { break };
        dir = up;
    }
    vec![]
}

impl Port {
    pub fn title(&self) -> String {
        match self.script {
            Some("series-x.cmd") => format!("{} (Series X)", self.kind.name()),
            Some("series-s.cmd") => format!("{} (Series S)", self.kind.name()),
            _ => self.kind.name().to_owned(),
        }
    }

    pub fn same(&self, other: &Port) -> bool {
        let key = |p: &Port| p.folder.to_string_lossy().to_lowercase().trim_end_matches('\\').to_owned();
        key(self) == key(other) && self.script == other.script
    }

    pub fn how(&self) -> How {
        let at = |n: &str| Some(self.folder.join(n)).filter(|p| p.is_file());
        match self.kind {
            Kind::Vodka | Kind::VodkaRdna => {
                if let Some(file) = at("vodka-launcher.exe") {
                    return if holds(&file, b"--play") { How::Game { file, args: vec!["--play".into()] } } else { How::Launcher(file) };
                }
            }
            Kind::LarpCity | Kind::LarpAmd => {
                if let Some(file) = self.script.and_then(at) {
                    let noted = |n: &str| fs::read_to_string(self.folder.join(n)).is_ok_and(|t| !t.trim_matches(['\u{feff}', ' ', '\r', '\n']).is_empty());
                    let known = noted("game-dir.txt") || noted("bin/game-dir.txt") || setting(&self.folder.join("options.ini"), "game_dir").is_some();
                    return match at("configure.cmd").filter(|_| !known) {
                        Some(setup) => How::Setup(setup),
                        None => How::Game { file, args: vec![] },
                    };
                }
            }
            Kind::Darner => {
                if let (Some(file), Some(game)) = (at("darner.exe"), at(GAME)) {
                    return How::Game { file, args: vec!["play".into(), game.to_string_lossy().into_owned()] };
                }
            }
            _ => {}
        }
        if let Some(file) = self.picked.clone().filter(|p| p.is_file()) {
            return How::Launcher(file);
        }
        let usual: &[&str] = match self.kind {
            Kind::LarpCity | Kind::LarpAmd => &["larp-launcher.exe", "launcher.cmd"],
            Kind::VictoryNvidia | Kind::Foxhound => &["Play-VIctory.cmd"],
            Kind::Darner => &["darner.exe", "bin/darner.exe"],
            _ => &[],
        };
        usual.iter().find_map(|n| at(n)).or_else(|| self.any_launcher()).map_or(How::Unknown, How::Launcher)
    }

    fn any_launcher(&self) -> Option<PathBuf> {
        let mut all: Vec<PathBuf> = fs::read_dir(&self.folder).ok()?.flatten().map(|f| f.path()).filter(|p| {
            let name = lower(p);
            name.contains("launcher") && [".exe", ".cmd", ".bat"].iter().any(|e| name.ends_with(e)) && !name.contains("unins")
        }).collect();
        all.sort();
        all.into_iter().next()
    }

    pub fn needs(&self, homes: &Homes) -> Option<String> {
        if matches!(self.kind, Kind::Vodka | Kind::VodkaRdna) {
            let off = vodka_settings(self.kind, &self.folder, homes)["launch"]["disableNativeMods"] == true;
            return off.then(|| format!("Mods are switched off in {}'s own settings. Turn native mods on there, or Duomp won't load.", self.kind.name()));
        }
        let asks = || ["darner.exe", "bin/darner.exe"].iter().any(|n| holds(&self.folder.join(n), b"DARNER_MODS"));
        if self.kind != Kind::Darner || !asks() {
            return None;
        }
        let file = self.mods.with_file_name("darner-settings.txt");
        let on = setting(&file, "DARNER_MODS").as_deref() == Some("1");
        (!on).then(|| format!("Darner doesn't load mods yet. Put DARNER_MODS=1 on its own line in {}", file.display()))
    }

    pub fn is_game(&self, name: &str, path: Option<&Path>) -> bool {
        let name = name.to_lowercase();
        let ours = match self.kind {
            Kind::Vodka | Kind::VodkaRdna => name.starts_with("vodka"),
            Kind::LarpCity | Kind::LarpAmd => name.starts_with("larp") || name.starts_with("vi-sp"),
            Kind::Bogdy => name.starts_with("victory") || name.starts_with("bogdy"),
            Kind::VictoryNvidia | Kind::Foxhound => name.starts_with("victory") || name.starts_with("foxhound"),
            Kind::Darner => name.starts_with("darner"),
        } && !name.contains("launcher") || name == GAME;
        let own = self.mods.starts_with(&self.folder);
        ours && (!own || path.is_none_or(|p| Path::new(&p.to_string_lossy().to_lowercase()).starts_with(self.folder.to_string_lossy().to_lowercase())))
    }
}

const SKIP: [&str; 14] = ["windows", "winsxs", "programdata", "$recycle.bin", "system volume information", "$windows.~bt", "node_modules", "target", "appdata",
    "recovery", "perflogs", "windowsapps", "steamapps", "site-packages"];

pub fn search(top: &Path, deep: u32, until: Instant, homes: &Homes, found: &mut dyn FnMut(Vec<Port>)) {
    if Instant::now() > until {
        return;
    }
    let Ok(list) = fs::read_dir(top) else { return };
    let (mut below, mut marked) = (vec![], false);
    for f in list.flatten() {
        let name = f.file_name().to_string_lossy().to_lowercase();
        match f.file_type() {
            Ok(t) if t.is_dir() => {
                if !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                    below.push(f.path());
                }
            }
            Ok(t) if t.is_file() => marked |= MARKS.contains(&name.as_str()),
            _ => {}
        }
    }
    marked |= ["bin", "target/release"].iter().any(|d| MARKS.iter().any(|m| top.join(d).join(m).is_file()));
    let here = if marked && lower(top) != "bin" { in_folder(top, homes) } else { vec![] };
    if !here.is_empty() {
        return found(here);
    }
    if deep > 0 {
        for d in below {
            search(&d, deep - 1, until, homes, found);
        }
    }
}

pub fn everywhere(homes: &Homes, installed: Vec<PathBuf>, found: &mut dyn FnMut(Vec<Port>)) {
    for folder in std::iter::once(homes.local.join("VODKA")).chain(installed) {
        found(in_folder(&folder, homes));
    }
    let until = Instant::now() + Duration::from_secs(20);
    if let Some(me) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for (dir, deep) in [("Desktop", 3), ("Downloads", 3), ("Documents", 2), ("Games", 3), ("OneDrive/Desktop", 3)] {
            search(&me.join(dir), deep, until, homes, found);
        }
        search(&me, 1, until, homes, found);
    }
    search(&homes.local, 1, until, homes, found);
    search(&homes.local.join("Programs"), 2, until, homes, found);
    for drive in crate::system::drives() {
        search(&drive, 2, until, homes, found);
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    pub struct Place(pub PathBuf);
    impl Place {
        pub fn new() -> Place {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!("duomp-launcher-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
            fs::create_dir_all(&p).unwrap();
            Place(p)
        }
        pub fn put(&self, name: &str, what: &str) -> PathBuf {
            let at = self.0.join(name);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(&at, what).unwrap();
            at
        }
        pub fn homes(&self) -> Homes {
            Homes { local: self.0.join("local"), roaming: self.0.join("roaming"), ..Homes::default() }
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn only(p: &Place, folder: &str) -> Port {
        let mut all = in_folder(&p.0.join(folder), &p.homes());
        assert_eq!(all.len(), 1, "{folder}: {all:?}");
        all.remove(0)
    }

    #[test]
    fn every_port_is_known_with_its_own_mods_folder() {
        let p = Place::new();
        for f in ["VODKA/vodka.exe", "vodka-rdna-1/vodka.exe", "LarpCity/bin/larp.exe", "larp-amd-4/bin/larp.exe", "flat/larp.exe", "ViSp/bin/VI-SP.exe", "VIctory-NVIDIA/victory.exe",
            "foxhound-main/target/release/victory.exe", "fox2/foxhound.exe", "Darner/darner.exe", "bogdy-old/victory-amd.exe"] {
            p.put(f, "MZ");
        }
        p.put("bogdy-new/victory-amd.exe", "MZ .. BOGDY_NO_MODS ..");
        p.put("other/vodka.exe", "MZ");
        p.put("other/vodka-launcher.exe", "MZ app.vglalala.vodka-rdna");
        let victory = p.0.join("local/victory/mods");
        for (folder, kind, mods) in [("VODKA", Kind::Vodka, p.0.join("VODKA/mods")), ("vodka-rdna-1", Kind::VodkaRdna, p.0.join("vodka-rdna-1/mods")),
            ("other", Kind::VodkaRdna, p.0.join("other/mods")), ("LarpCity", Kind::LarpCity, p.0.join("LarpCity/mods")), ("flat", Kind::LarpCity, p.0.join("flat/mods")),
            ("ViSp", Kind::LarpCity, p.0.join("ViSp/mods")), ("larp-amd-4", Kind::LarpAmd, p.0.join("larp-amd-4/mods")), ("VIctory-NVIDIA", Kind::VictoryNvidia, victory.clone()),
            ("foxhound-main", Kind::Foxhound, victory.clone()), ("fox2", Kind::Foxhound, victory.clone()), ("Darner", Kind::Darner, p.0.join("local/darner/mods")),
            ("bogdy-old", Kind::Bogdy, victory.clone()), ("bogdy-new", Kind::Bogdy, p.0.join("bogdy-new/mods"))] {
            let port = only(&p, folder);
            assert_eq!((port.kind, port.mods), (kind, mods), "{folder}");
        }
        assert!(in_folder(&p.0, &p.homes()).is_empty() && in_folder(&p.0.join("nowhere"), &p.homes()).is_empty());
        let moved = Homes { victory: Some(p.0.join("v")), darner: Some(p.0.join("d")), ..p.homes() };
        assert_eq!(in_folder(&p.0.join("Darner"), &moved)[0].mods, p.0.join("d/mods"));
        assert_eq!(in_folder(&p.0.join("VIctory-NVIDIA"), &moved)[0].mods, p.0.join("v/mods"));
    }

    #[test]
    fn vodka_plays_without_its_window_only_if_it_can() {
        let p = Place::new();
        p.put("a/vodka.exe", "MZ");
        assert_eq!(only(&p, "a").how(), How::Unknown);
        let file = p.put("a/vodka-launcher.exe", "MZ an old one");
        assert_eq!(only(&p, "a").how(), How::Launcher(file.clone()));
        p.put("a/vodka-launcher.exe", "MZ -- --play x");
        assert_eq!(only(&p, "a").how(), How::Game { file, args: vec!["--play".into()] });
    }

    #[test]
    fn vodkas_own_settings_are_heeded() {
        let p = Place::new();
        p.put("a/vodka.exe", "MZ");
        let other = p.put("b/vodka.exe", "MZ");
        assert_eq!(only(&p, "a").needs(&p.homes()), None);
        let set = serde_json::json!({"paths": {"larpExe": other}, "launch": {"disableNativeMods": true}}).to_string();
        p.put("roaming/app.skuza.vodka/launcher-config.json", &set);
        let port = only(&p, "a");
        assert_eq!(port.mods, p.0.join("b/mods"));
        assert!(port.needs(&p.homes()).unwrap().contains("switched off"));
        p.put("a/launcher-config.json", "{\"paths\":{\"larpExe\":\"C:\\\\gone\\\\vodka.exe\"}}");
        assert_eq!((only(&p, "a").mods, only(&p, "a").needs(&p.homes())), (p.0.join("a/mods"), None));
        p.put("re/victory.exe", "MZ revictory");
        assert!(in_folder(&p.0.join("re"), &p.homes()).is_empty());
    }

    #[test]
    fn larpcity_has_a_start_for_each_console_and_asks_for_the_game_once() {
        let p = Place::new();
        p.put("LarpCity/bin/larp.exe", "MZ");
        let x = p.put("LarpCity/series-x.cmd", "");
        p.put("LarpCity/series-s.cmd", "");
        let setup = p.put("LarpCity/configure.cmd", "");
        let all = in_folder(&p.0.join("LarpCity"), &p.homes());
        assert_eq!(all.iter().map(Port::title).collect::<Vec<_>>(), ["LarpCity (Series X)", "LarpCity (Series S)"]);
        assert_eq!(all[0].how(), How::Setup(setup));
        let ini = p.put("LarpCity/options.ini", "a = 1\ngame_dir = C:\\Game\n");
        assert!(matches!(all[0].how(), How::Game { .. }));
        fs::write(ini, "game_dir =\n").unwrap();
        assert!(matches!(all[0].how(), How::Setup(_)));
        p.put("LarpCity/game-dir.txt", "\u{feff}C:\\Game\r\n");
        assert_eq!(all[0].how(), How::Game { file: x, args: vec![] });
        assert_eq!(picked(&p.0.join("LarpCity/series-s.cmd"), &p.homes())[0].script, Some("series-s.cmd"));
        assert_eq!(picked(&p.0.join("LarpCity/bin/larp.exe"), &p.homes())[0].folder, p.0.join("LarpCity"));
    }

    #[test]
    fn darner_starts_the_game_beside_it_and_says_when_mods_are_off() {
        let p = Place::new();
        let file = p.put("g/darner.exe", "MZ DARNER_MODS");
        let port = only(&p, "g");
        assert_eq!(port.how(), How::Launcher(file.clone()));
        let game = p.put(&format!("g/{GAME}"), "MZ");
        let How::Game { file: starts, args } = port.how() else { panic!("{:?}", port.how()) };
        assert_eq!((starts, args[0].as_str(), Path::new(&args[1])), (file, "play", game.as_path()));
        assert!(port.needs(&p.homes()).unwrap().contains("DARNER_MODS=1"));
        p.put("local/darner/darner-settings.txt", "DARNER_MODS=0\n");
        assert!(port.needs(&p.homes()).is_some());
        p.put("local/darner/darner-settings.txt", "a=b\r\n DARNER_MODS = 1\r\n");
        assert_eq!(port.needs(&p.homes()), None);
        p.put("old/darner.exe", "MZ");
        p.put("local/darner/folders.txt", &format!("DARNER_HOME={}\n", p.0.join("moved").display()));
        let old = only(&p, "old");
        assert_eq!((old.needs(&p.homes()), old.mods), (None, p.0.join("moved/mods")));
    }

    #[test]
    fn the_others_open_what_the_player_opens() {
        let p = Place::new();
        let engine = p.put("VIctory-NVIDIA/victory.exe", "MZ");
        assert_eq!(picked(&engine, &p.homes())[0].how(), How::Unknown);
        let script = p.put("VIctory-NVIDIA/scripts/play-nvidia.cmd", "");
        let port = &picked(&script, &p.homes())[0];
        assert_eq!((port.kind, port.how()), (Kind::VictoryNvidia, How::Launcher(script)));
        let usual = p.put("VIctory-NVIDIA/Play-VIctory.cmd", "");
        assert_eq!(only(&p, "VIctory-NVIDIA").how(), How::Launcher(usual));
        p.put("bogdy/bogdy.exe", "MZ");
        let own = p.put("bogdy/Bogdy Launcher.exe", "MZ");
        assert_eq!(only(&p, "bogdy").how(), How::Launcher(own));
        assert!(picked(&p.put("stuff/readme.exe", "MZ"), &p.homes()).is_empty());
    }

    #[test]
    fn ports_are_found_some_folders_down_and_only_once() {
        let p = Place::new();
        p.put("d/Games/one/LarpCity/bin/larp.exe", "MZ");
        p.put("d/VODKA/vodka.exe", "MZ");
        p.put("d/VODKA/mods/deep/vodka.exe", "MZ");
        p.put("d/node_modules/x/vodka.exe", "MZ");
        p.put("d/1/2/3/4/vodka.exe", "MZ");
        let mut all = vec![];
        search(&p.0.join("d"), 3, Instant::now() + Duration::from_secs(9), &p.homes(), &mut |f| all.extend(f));
        let mut names: Vec<_> = all.iter().map(|f| f.folder.strip_prefix(&p.0).unwrap().to_string_lossy().replace('\\', "/")).collect();
        names.sort();
        assert_eq!(names, ["d/Games/one/LarpCity", "d/VODKA"]);
        all.clear();
        search(&p.0.join("d"), 3, Instant::now() - Duration::from_secs(1), &p.homes(), &mut |f| all.extend(f));
        assert!(all.is_empty());
    }

    #[test]
    fn only_this_ports_game_counts_as_running() {
        let p = Place::new();
        p.put("VODKA/vodka.exe", "MZ");
        p.put("n/victory.exe", "MZ");
        let (vodka, victory) = (only(&p, "VODKA"), only(&p, "n"));
        let inside = p.0.join("vodka").join("VODKA.exe");
        assert!(vodka.is_game("vodka.exe", Some(&inside)) && vodka.is_game("Vodka-Tuned.exe", None));
        assert!(!vodka.is_game("vodka-launcher.exe", Some(&inside)) && !vodka.is_game("vodka.exe", Some(Path::new("C:/other/vodka.exe"))) && !vodka.is_game("vodka.exe", Some(&p.0.join("VODKA RDNA/vodka.exe"))) && !vodka.is_game("chrome.exe", None));
        assert!(victory.is_game("victory.exe", Some(Path::new("C:/other/victory.exe"))) && !victory.is_game("vodka.exe", None));
    }
}
