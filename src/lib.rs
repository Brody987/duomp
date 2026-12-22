pub mod handover;
pub mod joinsave;
pub mod link;
pub mod motion;
pub mod saves;
pub mod state;
#[cfg(windows)]
mod ambience;
#[cfg(windows)]
pub mod arms;
#[cfg(windows)]
mod body;
#[cfg(windows)]
mod map;
#[cfg(windows)]
mod mark;
#[cfg(windows)]
mod race;
#[cfg(windows)]
#[cfg(windows)]
mod cars;
#[cfg(windows)]
mod damage;
#[cfg(windows)]
mod boot;
#[cfg(windows)]
mod chat;
#[cfg(windows)]
#[cfg(all(windows, feature = "dev"))]
mod dev;
#[cfg(windows)]
mod emotes;
#[cfg(windows)]
mod exact;
#[cfg(windows)]
mod starts;
#[cfg(windows)]
mod game;
#[cfg(windows)]
mod heat;
#[cfg(windows)]
mod paint;
#[cfg(windows)]
mod outfits;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
pub mod people;
pub mod police;
#[cfg(windows)]
pub mod moves;
#[cfg(windows)]
mod others;
#[cfg(windows)]
mod pause;
#[cfg(windows)]
mod plugin;
#[cfg(windows)]
mod story;
#[cfg(windows)]
pub mod update;
#[cfg(windows)]
pub mod signed;
mod keys {
    pub use iroh::{PublicKey, SecretKey, Signature};
}
#[cfg(windows)]
mod vitals;
#[cfg(windows)]
mod weather;
#[cfg(windows)]
mod world;
#[cfg(windows)]
mod seats;
#[cfg(windows)]
mod signals;
#[cfg(windows)]
mod patch;
