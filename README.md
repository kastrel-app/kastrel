<p align="center">
  <img src="docs/images/logo.png" width="96" alt="Kastrel logo">
</p>

<h1 align="center">Kastrel</h1>

<p align="center">
  A simple, fast mod manager for Thunderstore games like Lethal Company, R.E.P.O., PEAK and Risk of Rain 2.
</p>

<p align="center">
  <a href="../../releases/latest/download/kastrel-windows-x86_64-setup.exe"><b>⬇️ Download for Windows</b></a>
  &nbsp;·&nbsp;
  <a href="../../releases/latest">All downloads</a>
</p>

![Kastrel showing the mods of a Lethal Company profile](docs/images/installed.png)

## 👋 What is this?

Kastrel installs and manages mods for your games. You pick a game, click "Install" on the mods you want, and press "Play modded". Kastrel takes care of the rest: it downloads everything a mod needs, puts the files in the right place and starts the game with your mods.

If you used r2modman before, you will feel at home. Kastrel works with the same profiles, the same share codes and the same "Install with Mod Manager" buttons on thunderstore.io.

## ✨ What it can do

- 🎮 **Finds your games by itself.** Games from Steam, Epic Games and Xbox show up right away. No scrolling through a list of 300 games.
- 🔎 **Browse all of Thunderstore.** Search, sort, filter by category and read each mod's description and changelog. Mods that other mods need are installed for you.
- 📁 **Profiles.** Keep different mod setups side by side, for example one for playing with friends and one for solo runs. Give each profile its own picture or emoji.
- 🔗 **Share with friends.** Send a profile as a short code or a file, and your friends get exactly the same mods.
- ⚙️ **Change mod settings without a text editor.** Switches, dropdowns and text fields instead of raw config files.
- 🎛️ **Settings per game and per profile.** Keep the app's settings, or give one game (or one profile) its own theme, launch arguments, Archipelago overlay key and more. The gear on a game opens its settings.
- ↩️ **Undo.** Removed the wrong mod? Press Ctrl+Z.
- 🖱️ **Feels like a normal app.** Drag and drop to sort, right click menus, keyboard shortcuts, and you can drop mod files onto the window to add them.
- 🌍 **English and German.**
- 🔄 **Updates itself.** Kastrel tells you when a new version is out and asks before installing it.

## 📸 Screenshots

| Your games | Find new mods |
|---|---|
| ![All detected games](docs/images/games.png) | ![Browsing Thunderstore](docs/images/browse.png) |

| Mod settings | |
|---|---|
| ![Editing a config file](docs/images/config.png) | |

## 🚀 Getting started

1. Download **[kastrel-windows-x86_64-setup.exe](../../releases/latest/download/kastrel-windows-x86_64-setup.exe)** and open it.
2. Click through the setup. It does not need admin rights.
3. Open Kastrel and click your game.
4. Go to **Browse**, find a mod you like and click **Install**.
5. Press **Play modded**. Have fun! 🎉

Want to try it without installing? Grab the [portable version](../../releases/latest/download/kastrel-windows-x86_64.zip), unzip it anywhere and start `Kastrel.exe`.

## 🔁 Coming from r2modman?

When you start Kastrel for the first time, it offers to bring over your r2modman profiles. You can copy them, or let both apps use the same folder. Nothing is deleted, so r2modman keeps working as before.

## ❓ Questions

**Windows says "Windows protected your PC".**
Kastrel is new, so Windows does not know it yet. Click "More info" and then "Run anyway". Signed releases are on the way (see [Code signing policy](#-code-signing-policy)).

**Where are my mods and profiles?**
In `%APPDATA%\Kastrel`. You can move the mod folder to another drive in Settings.

**How do I uninstall it?**
Windows Settings, Apps, Kastrel, Uninstall. Your profiles stay on your PC in case you come back.

**Does it work on Mac or Linux?**
There are builds for both on the [downloads page](../../releases/latest), but they have not been tested on real machines yet. Windows is where Kastrel is at home for now. If you try it on Mac or Linux, please tell us how it went.

**Something is broken.**
Please [open an issue](../../issues) and describe what happened. A screenshot helps a lot.

## 🛠️ For developers

Kastrel is written in Rust. How to build it, run the tests and make a release is described in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). A detailed comparison with r2modman is in [FEATURES.md](FEATURES.md).

## 🤖 Made with AI

Kastrel is developed with AI coding tools, openly and on purpose. That is how one person in their spare time can build and maintain an app like this and give it to the community for free.

AI does not mean unchecked: every change goes through a pull request, an automated review by [CodeRabbit](https://coderabbit.ai) and the maintainer's approval, and it is only merged when the tests pass on Windows, Linux and macOS and cover at least 95 % of the code. The one exception is the commit the release workflow adds by itself, which only raises the version number.

If software made this way is not for you, that is fine; nobody has to use it. Whether AI is used here is not up for discussion, and issues or discussions about it will be closed.

## 🔏 Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

Only Kastrel's own release builds are signed. They are built by GitHub Actions from this repository (`.github/workflows/release.yml`); nothing built on a personal machine is signed.

Team roles:

- Committers and reviewers: [Leftwitch](https://github.com/Leftwitch)
- Approvers: [Leftwitch](https://github.com/Leftwitch)

Changes from people outside the team are reviewed by a team member before they are merged. Every signing request is approved by an approver.

Privacy: what Kastrel sends over the network, and to whom, is listed in [docs/PRIVACY.md](docs/PRIVACY.md).

## 📄 License

Kastrel is free software under the [GNU General Public License v3.0](LICENSE).
