# Duomp

![Duomp](images/banner.png)

Play GTA 6 with a friend. Same world, both on your own PCs. You send them a code, they join, that's it. No port forwarding.

It's still a test version so expect bugs and the odd freeze. **Copy your story save before you use it.**

**[Download it here](https://github.com/Brody987/duomp/releases/latest/download/Duomp.zip)** ·
[all versions and patch notes](https://github.com/Brody987/duomp/releases)

Anyone can download it and play. If you want something changed, open an issue or a pull request and I'll have a look. Nothing goes in unless I say yes.

## What you both need

- Your own copy of the game (Xbox build 1.0.2.1) already running in VODKA 0.8.1
- The same version of this mod

## How to install or update

1. Close the game and unzip the download.
2. Press Windows+R, paste `%LOCALAPPDATA%\VODKA` and hit Enter.
3. Open the `mods` folder in there (make one if it's not there).
4. Copy both things from the zip's `mods` folder into it: `duomp.dll` and the `duomp` folder. Say yes if it asks to replace.
5. Start the game like normal and load in.

Only keep one copy of the mod in there. If you've got an older one with a different name, delete its `.dll` and folder first.

## How to play

- **F6** opens the menu.
- Hosting: **Create game**, then **Copy join code**, and send it to your friend privately. Anyone with the code can join you, so don't post it.
- Joining: copy the whole code, then **Join with copied code**.
- **Enter** opens the chat.
- **F2** marks a spot you both can see.
- **F3** twice takes you to your friend. If they're driving it puts you in their car. You can turn F2 and F3 off with **Quick keys** in the menu.
- **Start a race** in the menu does three laps, both in the same car.

When you join, you go into the host's story. Their save gets sent over, you restart the game and load it. Your own saves get
backed up first, and **Put my own saves back** in F6 brings them back.

## What it does with your stuff

- **No logs.** It doesn't write any and doesn't send any, to me or anyone.
- **No tracking, no accounts, no update checks.**
- The only thing going over the internet is the game you're playing together: where you are, cars, chat, clothes, and the
  host's save when someone joins. It's encrypted and goes straight between your two PCs. If that can't work it goes through a
  public [iroh](https://github.com/n0-computer/iroh) relay, still encrypted. That's the networking library I use, and its servers also help your PCs find each other.
- `mods\duomp\host-identity.bin` is what your join code is made from. Never send it to anyone.
- ScriptHook VI, which the mod needs, keeps its own little file on your PC (`mods\duomp\shvi\shvi.log`). It doesn't get sent anywhere.

## Bugs and ideas

- **Found a bug or got an idea?** [Open an issue](https://github.com/Brody987/duomp/issues/new/choose).
- **Wrote some code?** Open a pull request. Source code only, no logging, and nothing goes in unless I say yes.

## Credits

Built with help from other open source mods, all listed in [CREDITS.md](CREDITS.md). Duomp is GPL-3.0-or-later.

## Building it yourself

`cargo build --release` with Rust and the Visual C++ build tools on Windows. The result goes in twice, as
`mods\duomp.dll` and `mods\duomp\shvi\plugins\duomp.asi`.
