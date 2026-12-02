# Developing Kastrel

## Build & run
Requirements: Rust (stable). On Windows also the Visual Studio Build Tools (MSVC). On Linux the packages listed in `.github/workflows/release.yml`.

```powershell
cargo run -p kastrel --release
```

The executable is `target\release\Kastrel.exe` (`target/release/Kastrel` elsewhere).

Tests:

```powershell
cargo test -p kastrel-core                                        # unit tests
cargo test -p kastrel                                             # app tests (headless UI, ~10 min)
cargo test -p kastrel-core --test live -- --ignored --nocapture   # live test against Thunderstore
```

Coverage (needs `cargo install cargo-llvm-cov` and `rustup component add llvm-tools-preview`); test code is left out of the count:

```powershell
cargo llvm-cov --workspace --no-fail-fast --summary-only --fail-under-lines 95 --ignore-filename-regex "([\\/]tests[\\/]|[\\/]examples[\\/])"
```

The `Tests` workflow (`.github/workflows/tests.yml`) runs exactly this on Windows, Linux and macOS for every pushed branch, and every release waits for it: nothing is published if a test fails or the lines covered drop below 95 % on any of the three.

How the tests are built:

- Test code lives in `src/tests/` of each crate. A module pulls in its own tests with `#[cfg(test)] #[path = "tests/x.rs"] mod tests;`, so they can reach private items and still stay out of the coverage count.
- `kastrel_core::sandbox` keeps tests from reaching outside:
  - no network except servers on 127.0.0.1;
  - a harmless `cmd /C exit` in place of a game or Steam;
  - no registry writes, no file manager;
  - an `%APPDATA%` of the test's own, and no games found on the machine.
  
  The app's fake hotkeys and missing tray icon follow it too. Every app test fixture turns it on.
- The app's UI tests run headless with gpui-kit's `test-support`.
  - `tests/harness.rs` builds a made-up app folder: a game, profiles, a package list and a filled download cache.
  - `tests/crawl.rs` clicks every control a view shows, and everything those clicks open.
- Anything clickable has to be a real control, so it is announced, reachable with Tab and pressed with Enter/Space. For areas like cards and rows that is `widgets::pressable(id)`. The crawler finds controls the way assistive technology does; it never clicks by coordinates.
- Don't `use gpui_kit::*;` in a test module. It brings in a `test` macro that breaks `#[test]`.

## Windows installer
`installer/kastrel.iss` is an Inno Setup 6 script. It installs for the current user into `%LOCALAPPDATA%\Programs\Kastrel`, so the built-in updater can replace `Kastrel.exe` without admin rights. To build it locally:

```powershell
cargo run -p kastrel --release --example export_icon -- installer/kastrel.ico
iscc /DAppVersion=0.1.0 installer\kastrel.iss
```

## Updates
Release builds look for a new version once a day and ask before installing anything. An update is downloaded from the GitHub release, checked against `SHA256SUMS.txt` and takes effect after a restart. The installed and the portable Windows version update the same way: `Kastrel.exe` is replaced in place, and for the installed one the version shown in the Windows settings is updated too. Builds made locally do not update themselves.

## Pull requests
Changes reach `main` only through pull requests (a ruleset of the repository):

- [CodeRabbit](https://coderabbit.ai) reviews every pull request, strictly (`.coderabbit.yaml`). It requests changes for what has to be fixed, reviews every push again and approves once its threads are resolved.
- Fix what CodeRabbit found and push to the pull request's branch, or answer in the thread where a finding is wrong; CodeRabbit then reviews again, until it approves. Its comments end with a prompt for coding agents, for fixing them with one.
- On the free plan for open-source projects, CodeRabbit reviews pull requests of repositories with fewer than 10 stars only when asked: comment `@coderabbitai review` (or `@coderabbitai full review`), or use "Trigger review" in its status comment.
- A pull request can be merged once CodeRabbit and the owner approved its newest commit: the status "Owner OK and CodeRabbit" (`merge-gate.yml`, set by GitHub Actions only). The owner approves the pull request; on their own pull requests, which GitHub does not let them approve, they comment `/ok` followed by the full SHA of the newest commit, which the pending status shows. Any new push needs both again. To take an OK back, edit or delete every `/ok` comment for that commit: one left is enough. The gate always runs from `main`'s own workflow file and never runs code of the pull request; reviews reach it through `merge-gate-trigger.yml`.
- Every review thread has to be resolved, and the `Tests` workflow has to pass on all three systems, too. Pull requests are squashed.
- Reply to CodeRabbit in the thread (`@coderabbitai`) when a finding is wrong; it answers there.
- Only the version commit of the release workflow goes to `main` directly, pushed with a deploy key that the ruleset lets through. The key is a secret of the environment `release`, which only `main` may use, so no pull request's workflow can reach it.

## Releasing
Every push to `main` is a release (`.github/workflows/main.yml`): the version in `Cargo.toml` goes up by one patch step, is committed back as "Version X.Y.Z" and tagged, and the `Release` workflow builds all three platforms plus the Windows installer, writes `SHA256SUMS.txt` and publishes the release. Players get it through the in-app updater.

- `[minor]` or `[major]` in a commit message of the push raises that part of the version instead. A merged pull request is one commit with the pull request's title and description as its message.
- `[skip release]` in a commit message of the push makes no release.
- Pull the version commit (`git pull`) before working on.
- If the release of a version failed, run `Release` by hand from the Actions tab with its tag (`vX.Y.Z`); that publishes it. Without a tag it only builds, without publishing, and can be limited to Windows.

The updater can only reach releases of a public repository.

## Archipelago
The game's Archipelago mod is not pointed at the real server but at Kastrel's local proxy (`crates/core/src/archipelago/proxy.rs`). The proxy opens the connection to the server, replaces slot name and password of the game's login with the profile's, passes everything else through and reads along for the companion window. `ws.rs` is the WebSocket client used towards the server; it exists because Archipelago wants compressed connections.

Games listed by [Archipelago Connect](https://github.com/kastrel-app/archipelago-connect) take precedence (`crates/core/src/archipelago/connect.rs`). Its signed index names per Thunderstore community the game's Archipelago mod and companion mods; usually an adapter of ours that teaches the mod the connect protocol. Kastrel installs both with an Archipelago profile and, before a start, writes `_state/kastrel-local/archipelago-connect.json` with the proxy's address instead of a recipe's config or bridge. The index is only used with a valid Ed25519 signature (public key in `connect.rs`), packages only with the checksum the index names. Games, adapters and the protocol are maintained in that repository; Kastrel needs no new version for a new game. `cargo test -p kastrel-core -- --ignored published_index companion_installs` checks the real release.

For games without an entry the recipes below still apply. Kastrel does not talk to a game directly. Per game, a recipe in `crates/core/src/archipelago/recipes.json` says how the connection data of a profile reaches the game's own Archipelago mod:

- `config`: the mod reads its connection from a BepInEx config file. Kastrel writes the values before the game starts.
- `bridge`: the bridge plugin calls the mod's own connect function inside the game. The recipe names a trigger (`method:Type.Method`, `scene:Name` or `start`), conditions to wait for, conditions that must hold, and the steps. The language is described at the top of `bridge/Script.cs`.
- `manual`: lines the player types in the game; Kastrel shows them with a copy button.

To support another game, read its Archipelago mod's source, add a recipe, raise `revision`, and add stand-ins for the classes the recipe touches to `bridge/tests/Program.cs` (and the game method its trigger names to `bridge/tests/PluginChecks.cs`). Set `tested` to true once someone has seen it work in the game. Released versions download the list from the `main` branch, so a recipe reaches players without a new release.

The bridge is a single .NET 3.5 plugin without references to any game. After changing it, run `bridge/build.ps1` (needs the .NET SDK): it builds, runs the bridge checks and copies the DLL to `crates/core/assets/`, from where Kastrel embeds it. Commit that DLL together with the source; it serves builds on your own machine. A release builds the DLL from the sources itself, so what players get always matches the code.

The bridge checks (`bridge/tests`) run the built DLL on .NET Framework, as in a game, with the real BepInEx and Harmony:

- the bundled recipes through the script interpreter, and the rest of the recipe language;
- the whole plugin: Kastrel's file in a profile, `Awake`, the triggers (a game method patched by Harmony, a scene, the start), waiting, guards, timeouts and errors, and both recipes from the start of the game to the connect.

Unity's own UnityEngine.dll from NuGet is hollow outside a game, so `bridge/tests/unity` stands in for it with the few types the bridge uses; every one of them is compared with the real UnityEngine.dll on each run. The bridge's clock is the real one, so instead of waiting, a check moves the moment the bridge waits for to now. The `Tests` workflow runs the checks on every push with coverage; they have to run at least 95 % of the bridge's lines:

```powershell
dotnet tool restore
dotnet build bridge/tests/BridgeTests.csproj -c Debug -p:DebugType=portable
dotnet coverlet bridge/tests/bin/Debug/net48/BridgeTests.exe --target bridge\tests\bin\Debug\net48\BridgeTests.exe --include "[KastrelArchipelagoBridge]*" --threshold 95 --threshold-type line
```

The adapters that replace the bridge game by game live in [archipelago-connect](https://github.com/kastrel-app/archipelago-connect), with their own tests and pipeline.

`cargo run -p kastrel-core --example ap_probe -- <host> <port> [slot] [password] [--watch]` looks at a room from the command line, and `--example ap_proxy -- <host> <port> <slot> [password] [local port]` runs the proxy on its own. Pointing `ap_probe` at the proxy tests the whole path without a game.

The overlay (`crates/app/src/companion/overlay.rs`) is the same companion in a topmost, frameless, see-through window. It is not injected into the game: `platform_win.rs` registers the key with `RegisterHotKey` and follows the game's window with `SetWinEventHook` (moved, in front, closed), the way Discord's out-of-process overlay does. Add `--overlay` to the preview command below to try it over any window.

The companion window lives in `crates/app/src/companion.rs`. A debug build opens it alone, without the main window and next to a running Kastrel: `cargo run -p kastrel -- --companion-preview <host> <port> <slot> [password] [--overlay]`. Where its pictures come from is in `crates/core/src/archipelago/art.rs`.

## Layout
- `crates/core`: all logic, with no UI (ecosystem, detection, profiles, mods.yml, Thunderstore API, install engine, export/import, launching, cfg parser, self-update, Archipelago client and recipes).
- `crates/app`: the GPUI app (workspace, pages, dialogs, tray, single instance, i18n, updater UI, Archipelago dialog and companion window).
- `bridge/`: the Archipelago bridge plugin for BepInEx games (C#) and its checks.
- `installer/`: the Windows installer script.
- `docs/`: specifications of r2modman's behaviour that the compatibility work is based on.
- `tools/`: PowerShell helpers for screenshots and UI automation during development.

Data lives in `%APPDATA%\Kastrel` (`~/Library/Application Support/Kastrel` on macOS, `~/.config/Kastrel` on Linux). The mod data folder is `Kastrel/data` inside it by default and can be changed under Settings, Data & folders. Older versions named JustModMan are moved over on first start.
