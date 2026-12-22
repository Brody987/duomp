# Duomp Launcher

One window that installs, updates and repairs Duomp and starts the game through the port you already have.

- `src/ports.rs`: finds the ports, knows where each keeps its mods and how each is started (sources are named there).
- `src/update.rs`: what is installed, and putting the newest release in place. The checking of signatures and the
  installing with its way back are the mod's own file, `../src/signed.rs`.
- `src/app.rs`: what the window says in each situation. `src/window.rs`: the window. `src/system.rs`: Windows.

It keeps the chosen port and the last download in `%LOCALAPPDATA%\Duomp Launcher` and writes no log. In the port's folder it only
touches `mods\duomp.dll`, `mods\duomp\shvi`, `mods\duomp\licenses` and `mods\duomp\update`.

Build: `cargo build --release` in this folder. Tests: `cargo test`, and `cargo test -- --ignored` for the one that installs the
real release into a temporary folder.

It updates itself too: when a signed note on the release page tells of a newer launcher, the update button offers it. The new
one is checked the same way, takes the place of the old one and is started. The mod's own update goes first.
