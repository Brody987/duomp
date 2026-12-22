use crate::ports::Port;
use crate::signed::{Version, dots};
use crate::update::State;

#[derive(Clone, Debug, PartialEq)]
pub enum Newest {
    Asking,
    Offline,
    Is(Version),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Calm,
    Good,
    Attention,
}

pub struct App {
    pub ports: Vec<Port>,
    pub chosen: Option<usize>,
    pub searching: bool,
    pub state: Option<State>,
    pub other_copy: Option<String>,
    pub needs: Option<String>,
    pub opens: bool,
    pub newest: Newest,
    pub working: Option<(usize, usize)>,
    pub running: bool,
    pub said: Option<(String, Tone)>,
    pub newer_launcher: Option<Version>,
    pub news: String,
}

impl Default for App {
    fn default() -> App {
        App { ports: vec![], chosen: None, searching: true, state: None, other_copy: None, needs: None, opens: false, newest: Newest::Asking, working: None, running: false, said: None,
            newer_launcher: None, news: String::new() }
    }
}

#[derive(Debug, PartialEq)]
pub struct View {
    pub port: String,
    pub play: &'static str,
    pub play_on: bool,
    pub update: String,
    pub update_on: bool,
    pub update_first: bool,
    pub update_launcher: bool,
    pub versions: String,
    pub status: String,
    pub tone: Tone,
    pub part: Option<f32>,
}

impl App {
    pub fn port(&self) -> Option<&Port> {
        self.ports.get(self.chosen?)
    }

    pub fn add(&mut self, found: Vec<Port>) -> bool {
        let before = self.ports.len();
        for p in found {
            if !self.ports.iter().any(|o| o.same(&p)) {
                self.ports.push(p);
            }
        }
        self.ports.len() > before
    }

    pub fn settle(&mut self) -> bool {
        let only = self.chosen.is_none() && self.ports.len() == 1;
        if only {
            self.chosen = Some(0);
        }
        only
    }

    pub fn view(&self) -> View {
        let port = match (self.port(), self.ports.len(), self.searching) {
            (Some(p), ..) => p.title(),
            (None, 0, true) => "Looking for your port...".into(),
            (None, 0, false) => "Choose your port".into(),
            (None, n, _) => format!("Choose your port ({n} found)"),
        };
        let newest = match self.newest {
            Newest::Is(v) => Some(v),
            _ => None,
        };
        let state = self.port().and(self.state);
        let have = state.and_then(State::version);
        let behind = newest.is_some_and(|n| have.is_none_or(|h| h < n));
        let (update, first) = match state {
            Some(State::Missing) => ("Install Duomp".into(), true),
            Some(State::Broken(_)) => ("Repair Duomp".into(), true),
            Some(State::Whole(_)) if behind => (format!("Update to {}", dots(newest.unwrap_or_default())), true),
            _ => match self.newer_launcher {
                Some(v) => (format!("Update launcher to {}", dots(v)), true),
                None => ("Check for updates".into(), false),
            },
        };
        let launcher = self.newer_launcher.is_some() && !matches!(state, Some(State::Missing | State::Broken(_))) && !(behind && matches!(state, Some(State::Whole(_))));
        let versions = match (self.port(), state) {
            (None, _) | (_, None) => String::new(),
            (_, Some(State::Missing)) => "Installed: not yet".into(),
            (_, Some(State::Private(_))) => format!("Installed: {} (testers)", have.map_or("unknown".into(), dots)),
            (_, Some(_)) => format!("Installed: {}", have.map_or("an old version".into(), dots)),
        };
        let latest = match &self.newest {
            Newest::Asking => "Newest: checking...".into(),
            Newest::Offline => "Newest: can't reach GitHub".into(),
            Newest::Is(v) => format!("Newest: {}", dots(*v)),
        };
        let versions = if versions.is_empty() { latest } else { format!("{versions}     {latest}") };
        let (status, tone) = self.status(state, behind);
        let part = self.working.map(|(a, b)| if b == 0 { 0.0 } else { (a as f32 / b as f32).clamp(0.0, 1.0) });
        let play = if self.running { "GAME IS RUNNING" } else if self.port().is_some() && self.opens { "OPEN LAUNCHER" } else { "PLAY" };
        View { port, play, play_on: self.port().is_some() && !self.running && part.is_none(), update_on: (self.port().is_some() || launcher) && part.is_none() && !self.running,
            update, update_first: first, update_launcher: launcher, versions, status, tone, part }
    }

    fn status(&self, state: Option<State>, behind: bool) -> (String, Tone) {
        let old = |s: &str| (s.to_owned(), Tone::Attention);
        if let Some((a, b)) = self.working {
            let mb = |n: usize| n as f64 / 1e6;
            return (if a == 0 { "Getting the update...".into() } else if a < b { format!("Downloading {:.1} of {:.1} MB", mb(a), mb(b)) } else { "Installing...".into() }, Tone::Calm);
        }
        let warned = self.other_copy.is_some() || self.needs.is_some();
        if let Some((s, tone)) = self.said.as_ref().filter(|s| !(warned && s.1 == Tone::Good)) {
            return (s.clone(), *tone);
        }
        let Some(port) = self.port() else {
            return match (self.ports.len(), self.searching) {
                (0, true) => ("Looking on this PC for the port you play on.".into(), Tone::Calm),
                (0, false) => old("No port found. Press \"Choose your port\" and pick the file you start it with."),
                _ => old("Pick the port you play on."),
            };
        };
        if self.running {
            return ("The game is running. Updates wait until you close it.".into(), Tone::Calm);
        }
        if let Some(other) = &self.other_copy {
            return (format!("There is a second copy of this mod, {other}, in the mods folder. Delete it and its folder, or the game crashes."), Tone::Attention);
        }
        match state {
            None => ("Checking the mod...".into(), Tone::Calm),
            Some(State::Missing) => old("Duomp isn't installed yet. Press Install Duomp."),
            Some(State::Broken(_)) => old("Part of Duomp is missing or from another version, so joining won't work. Press Repair Duomp."),
            Some(State::Whole(_)) if behind => old("A new version is out. Everyone you play with needs the same one."),
            _ if self.needs.is_some() => old(self.needs.as_deref().unwrap_or_default()),
            Some(State::Private(_)) => ("This is the testers' edition. It is updated by hand.".into(), Tone::Calm),
            Some(State::Whole(_)) if self.opens => (format!("Ready. {} opens its own launcher, start the game there.", port.kind.name()), Tone::Good),
            Some(State::Whole(_)) => match self.newest {
                Newest::Is(_) => ("Ready to play.".into(), Tone::Good),
                _ => ("Ready. Couldn't check for updates yet.".into(), Tone::Calm),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::tests::Place;
    use crate::ports::{in_folder, picked};

    fn with(state: State) -> (Place, App) {
        let p = Place::new();
        p.put("VODKA/vodka.exe", "MZ");
        p.put("VODKA/vodka-launcher.exe", "MZ --play");
        let mut a = App { searching: false, newest: Newest::Is([0, 4, 0]), state: Some(state), ..App::default() };
        assert!(a.add(in_folder(&p.0.join("VODKA"), &p.homes())) && a.settle());
        (p, a)
    }

    #[test]
    fn the_button_says_what_it_will_do() {
        for (state, button, first) in [(State::Missing, "Install Duomp", true), (State::Broken(Some([0, 4, 0])), "Repair Duomp", true), (State::Whole(Some([0, 3, 2])), "Update to 0.4.0", true),
            (State::Whole(None), "Update to 0.4.0", true), (State::Whole(Some([0, 4, 0])), "Check for updates", false), (State::Whole(Some([0, 5, 0])), "Check for updates", false),
            (State::Private(Some([0, 3, 0])), "Check for updates", false)] {
            let (_p, a) = with(state);
            let v = a.view();
            assert_eq!((v.update.as_str(), v.update_first, v.play_on, v.play), (button, first, true, "PLAY"), "{state:?}");
        }
    }

    #[test]
    fn the_launchers_own_update_comes_after_the_mods() {
        for (state, button, launcher) in [(State::Missing, "Install Duomp", false), (State::Whole(Some([0, 3, 2])), "Update to 0.4.0", false),
            (State::Whole(Some([0, 4, 0])), "Update launcher to 1.1.0", true), (State::Private(Some([0, 3, 0])), "Update launcher to 1.1.0", true)] {
            let (_p, mut a) = with(state);
            a.newer_launcher = Some([1, 1, 0]);
            let v = a.view();
            assert_eq!((v.update.as_str(), v.update_launcher, v.update_first), (button, launcher, true));
        }
        let a = App { newer_launcher: Some([1, 1, 0]), ..App::default() };
        assert!(a.view().update_on && a.view().update_launcher);
    }

    #[test]
    fn nothing_can_be_pressed_at_a_wrong_time() {
        let (_p, mut a) = with(State::Whole(Some([0, 4, 0])));
        assert_eq!(a.view().status, "Ready to play.");
        a.said = Some(("Duomp 0.4.0 is installed. Ready to play.".into(), Tone::Good));
        a.other_copy = Some("old.dll".into());
        assert!(a.view().status.contains("second copy") && a.view().tone == Tone::Attention);
        (a.other_copy, a.said) = (None, None);
        a.running = true;
        assert!(!a.view().play_on && !a.view().update_on && a.view().status.contains("running"));
        a.running = false;
        a.working = Some((5_000_000, 10_000_000));
        let v = a.view();
        assert!(!v.play_on && !v.update_on && v.part == Some(0.5));
        assert_eq!(v.status, "Downloading 5.0 of 10.0 MB");
        a.working = None;
        a.chosen = None;
        assert!(!a.view().play_on && !a.view().update_on);
    }

    #[test]
    fn several_ports_are_the_players_choice_and_none_is_too() {
        let p = Place::new();
        let mut a = App::default();
        assert_eq!(a.view().port, "Looking for your port...");
        a.searching = false;
        assert_eq!(a.view().port, "Choose your port");
        p.put("VODKA/vodka.exe", "MZ");
        let other = p.put("nv/Play-VIctory.cmd", "");
        p.put("nv/victory.exe", "MZ");
        assert!(a.add(in_folder(&p.0.join("VODKA"), &p.homes())) && a.add(picked(&other, &p.homes())));
        assert!(!a.add(in_folder(&p.0.join("VODKA"), &p.homes())), "found twice");
        assert!(!a.settle() && a.view().port == "Choose your port (2 found)");
        a.chosen = Some(1);
        a.opens = true;
        a.state = Some(State::Whole(Some([0, 4, 0])));
        a.newest = Newest::Is([0, 4, 0]);
        assert_eq!((a.view().play, a.view().port.as_str()), ("OPEN LAUNCHER", "VIctory-NVIDIA"));
    }
}
