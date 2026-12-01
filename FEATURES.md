# Feature parity: Kastrel vs. r2modman 3.2.21

Reference: `docs/spec_ui.md` (UI inventory) and `docs/spec_core.md` (formats and logic).
Legend: ✅ done and tested · ✔️ done (implemented, not separately UI-tested) · ↔ deliberately different (with reason) · N/A not applicable on this platform.

## Data compatibility
| Feature | Status |
|---|---|
| Profile folders, `mods.yml` (field order, `enabled` semantics, unknown keys kept) | ✅ unit test with a real r2modman file, plus copied r2modman profiles open in the app |
| `_state/*.yml` and `installation_state.yml`, conflict resolution | ✔️ |
| Cache layout `cache/<Owner-Name>/<ver>`, online markers | ✅ |
| `.r2z` export (export.r2x + config/ + config-type files) and import (both `/` and `\` separators, executables blocked, zip-slip guard) | ✅ round-trip test |
| Profile codes (`legacyprofile/create` + `get`, `#r2modman` + base64, 20 MB limit, UUID check) | ✔️ implemented but **not live-tested**: uploading would publish a real profile on Thunderstore. Please test once yourself. |
| `ror2mm://` links, single instance with argv forwarding | ✅ second instance forwards, mod plus dependency installed |
| Ecosystem schema (bundled, plus remote update merged and cached) | ✅ |
| Data folder in r2modman's folder or a custom one (`.ddir.mm`) | ✔️ |
| Import r2modman profiles (first-start dialog and settings) | ✅ 6 Lethal Company profiles copied |

## Game selection → *Games* page and sidebar
| r2modman | Kastrel | Status |
|---|---|---|
| Choose a game from a list of 350+ games | Installed games are **detected automatically** (Steam libraries, Epic, Xbox on rescan). All other games can be searched and added. | ✅ (LC, PEAK, R.E.P.O., Machine Party detected) |
| Game/Server tabs | Servers appear in the search and are labelled "Dedicated server" | ↔ one list instead of tabs |
| Favourites (star) | Right-click → Add to favourites; favourites are listed first | ✔️ |
| List/card view | Sidebar = list, Games page = covers | ↔ both views shown at the same time |
| "New" badge | "New" tag for games that are not in the bundled schema | ✔️ |
| Platform selection modal | Platform is detected automatically and can be changed in Settings → Game | ↔ no dialog needed |
| Default game (skip the selection screen) | The last game opens automatically | ↔ |
| Request a new game link | "Request a new game" button on the Games page | ✔️ |
| Ecosystem update indicator | Updates in the background, silently | ↔ |

## Splash
Loading happens in the background. The status bar shows the same steps (Checking / Loading x% / Pruning / Processing). ↔ no blocking screen.

## Profiles
| Feature | Status |
|---|---|
| List, select, remember the last profile | ✅ |
| Create / rename with live validation (same regex, sanitize-filename) | ✔️ |
| Delete (moves to trash, **Ctrl+Z restores it**) | ✔️ |
| Duplicate profile | ✔️ (extra) |
| Import from file / code, review known and unknown packages, "I understand" checkbox, new or update existing (`_profile_update` swap) | ✅ file import via "Open with" tested (mods, configs, enabled state). Code import not live-tested. |
| Refresh the mod list when packages are unknown | ✔️ button in the dialog |
| Import progress | ✔️ via Downloads |
| Export as file (reveals the file) / as code (copied to clipboard, dialog) | ✔️ |

## Installed mods
| Feature | Status |
|---|---|
| Search (same key matching) | ✔️ |
| Sort Custom / Mod name / Author / Install date, Standard/Reverse, disabled None/Custom/First/Last (saved per game) | ✔️ |
| Update banner + "Update all" dialog | ✔️ |
| Unlinked ("concerning") banner, filter, review dialog (mark as safe / remove) | ✔️ |
| Card: icon, version and author, Disabled / Deprecated / Mod loader / Update / Dependency-issue tags, switch, expand | ✅ |
| Expanded: description, install and release date, missing / disabled dependencies, buttons (Uninstall, Enable/Disable, Associated, Website, Update, Download dependency, Enable dependency, Donate, Review) | ✔️ |
| Enable pulls in dependencies; disable or uninstall with a dependants dialog | ✅ verified on disk |
| Drag & drop load order (only when the sort allows it), saved to mods.yml | ✅ verified on disk |
| Associated mods dialog | ✔️ |
| Mod loaders cannot be disabled | ✅ |
| Undo after uninstall (reinstalls from the cache at the original position, including disabled state) | ✅ verified on disk |
| **Extras:** multi-select (Ctrl/Shift+click, Ctrl+A), Space/Delete/Esc, right-click menu, double-click toggles, **Ctrl+Z/Ctrl+Y** for toggle, order, uninstall and profile actions | ✅ |
| Expand cards by default, funky mode | ✔️ |

## Online / Browse
| Feature | Status |
|---|---|
| Search, Relevance bump, 5 sort orders, reverse | ✅ |
| Category filter Any / All / Exclude, NSFW, deprecated | ✔️ |
| Icons for deprecated, pinned, NSFW and installed | ✅ |
| Pagination with 40 per page | ↔ replaced by a virtualised list of all results (smooth scrolling through 50k mods) |
| Mod details | ↔ instead of the side panel: a **full-window popup** (Esc, X or a click outside closes it) with README / CHANGELOG / dependencies, Install/Update, Version…, Thunderstore and Donate | ✅ |
| Install directly from the list | **Install / Update button, or a check mark when installed**, plus a details button on every row | ✅ |
| Version-select dialog (installed → target, recommended / latest / outdated tag, size) | ✔️ |
| Dependency resolution (latest, modpacks exact, installed dependencies kept) | ✅ |
| Download progress | ↔ non-blocking: toast, status bar and Downloads page instead of a modal |
| Mod list from local cache plus a refresh every 5 minutes, F5 | ✔️ |
| Mod exclusion list, CDN check / toggle | ✔️ |

## Downloads page
Entries, progress, Retry, Remove, Clear finished ✅. A finished download has "Open profile"; after an import (and after an install watched on this page) a toast with "Open profile" leads back. Progress also shows on the game in the sidebar (line under its name, strip on its cover in the icon rail), below the game's header for the current profile, and in the profile list, where a profile still being imported appears greyed with its own bar.

## Config editor
| Feature | Status |
|---|---|
| File discovery (same rules), search, sort Name / Last updated, reverse | ✔️ |
| Edit, open with the default app, show in folder, delete (with confirmation) | ✔️ |
| Structured `.cfg` editor (Boolean switch, single select, multi-select chips, text input, comments, collapsible sections, section index) | ✔️ |
| Raw text editor with syntax highlighting for every file type | ✔️ |
| Save (Ctrl+S). **Non-destructive**: only changed lines are rewritten, comments and headers are kept | ↔ r2modman rewrites the whole file |

## Settings
Game folder (auto-detected, change, browse) · Store/platform · Steam folder (auto via registry) · Launch arguments dialog · Reset installation · Export profile · Enable / disable all · Update all · Import local mod · Mod cache switch + clean cache · Online mod list refresh / delete copy · CDN toggle · Theme light/dark · **Accent colour, transparency** · Expand cards · Funky mode · **Language (English/Deutsch)** · Tray while playing · ror2mm handler registration · Data folder (change / default / r2modman) · Copy log · Troubleshooting info · Dependency strings · Settings search and categories ✔️
- **One settings page for the app, every game and every profile.** A picker at the top right (games with their covers, their profiles with emoji or icon nested below, a search for long lists) chooses whose settings are shown. Theme, accent, transparency, expanded cards, funky mode, mod cache, tray while playing, the Archipelago companion, overlay key and DeathLink notes can be set for the app, differently for a game, and differently again for one profile; launch arguments belong to the game and a profile can use its own. Each setting says where its value comes from ("As the app", "Set for this game") and has a button back to the level above; "Reset all" clears a game's or profile's own choices. App-wide settings (language, updates, data folder, ...) show up greyed with a button to the app's settings.
- Ways in: the Settings button and Ctrl+, open the app's settings; the gear that appears on a game in the sidebar on hover opens the game's; the gear at the top right of a game's header opens the current profile's. The storage indicator opens the game's.
- Archipelago is a section of its own (Integrations, Archipelago): companion and overlay, DeathLink, and the profile's room.
- Profile settings are kept in `<profile>/_state/kastrel-local/settings.json`: they follow renames and copies of the profile, and stay out of shared codes and files.
- Game settings files from before (Archipelago choices in fields of their own) are moved to the new layout on first load; the old file is kept as `<game>.json.v1.bak`.
- `KASTREL_APP_DIR` points Kastrel at another app folder, to try a build on a copy of the settings.
- Linux/macOS launch behaviour (Proton/Native): N/A, Windows build.

## Launching
| Feature | Status |
|---|---|
| Arguments for all 15 loaders, doorstop v3/v4 (vanilla v4 fixed: `--doorstop-enabled false`) | ✅ live test (LC) |
| Steam `-applaunch`, direct exe, Xbox `gamelaunchhelper`, EGS URL + doorstop ini | ✔️ / ✅ direct |
| ModLinker (copy root files into the game folder) | ✔️ |
| Game-running modal | ↔ toast; **minimise to tray while playing, restore when the game exits** | ✅ tested with a fake game |

## Help
General / Game not starting / Mods not appearing, current launch arguments with copy button ✔️. "Updating" section N/A (see below).

## Navigation (Kastrel structure)
- Sidebar = app-wide only: All games, Downloads, the game list, Settings, Help. The search icon above the games opens out into a search field (animated; Esc or leaving it empty folds it back, Enter opens the first game found, Ctrl+F on pages without a search of their own). The search on the games page narrows "Your games" too.
- Inside a game: a header with cover, **profile dropdown** (switch, new, rename, duplicate, delete/clear with Ctrl+Z, export as code or file, open folder, import from file or code), a settings gear at the top right, storage indicator and Play button, plus tabs: Installed · Browse · Config editor. There is no separate profiles page any more. No breadcrumb trail in the title bar; Back/Forward (Alt+Left/Right, mouse buttons) remain.

## Hero header, sharing, profile extras (Kastrel extras)
- Game pages get a large **hero header** (Steam library hero art, or the profile banner) that collapses like a Flutter SliverAppBar while the list scrolls. It holds the avatar (icon, emoji or cover), title, profile dropdown, platform/loader tags, storage, **Share** and **Play**.
- The **Share** dialog offers: create a share code, save as `.r2z`, or copy the mod list as text.
- Profiles can have an **emoji** (picker when creating a profile and in "Customise"), an **icon** and a **banner**. Images are resized automatically. The emoji is shown in the profile dropdown.
- These extras are stored in `_state/kastrel/`. They travel inside the normal `.r2z` and the Thunderstore code, so one code works in r2modman (which ignores them) and in Kastrel (which restores them). The import dialog marks a Kastrel profile and shows the banner, emoji and an "imported too" hint. Tested end to end: export → import, with emoji, banner and 14 mods.

## Mod storage (Kastrel extra)
- Per-game storage drive and folder: drive cards show free and used space, and existing profiles and cache are **moved** (rename on the same volume, otherwise copy and delete, with progress). Tested C: → D: → C:.
- No bridge mod is needed, because the loader receives the profile path on launch; only the loader files go into the game folder.
- The game header shows how much space the game's mods use and how much is free on the drive.

## Archipelago (Kastrel extra)
- A profile can be an **Archipelago profile** (checkbox when creating it, or "Archipelago…" in the profile menu): server, slot name, password, and whether you host or join. "Check connection" tests the login and offers the room's slots to pick from. A room link of an Archipelago website works in place of the address.
- The data is stored in `_state/kastrel-local/`. **Sharing** an Archipelago profile asks what goes along: the connection (server and slot), optionally the password, and whether the receiver joins or hosts. The receiver's Kastrel takes it over on import, so a friend gets a profile that is ready to play. Shared without the connection, exports also blank the values that a recipe wrote into a mod's config file.
- Saving an Archipelago profile installs the game's Archipelago mod if it is missing. With nothing entered yet, the dialog starts from the connection the mod already has in its config, and the slot is picked from a dropdown once the room's players are known (room link, or a first successful login; the list is remembered).
- **Archipelago Connect** ([kastrel-app/archipelago-connect](https://github.com/kastrel-app/archipelago-connect)): a signed index names per game its Archipelago mod and the companion mods that go with it, usually a small adapter that connects the mod by itself. Saving or starting an Archipelago profile installs them; turning Archipelago off removes the adapter. Before a start Kastrel writes the connect file the mods read (the proxy's address and the slot, no password). Lethal Company (APLC) and R.E.P.O. are listed; for them the index replaces the recipe and the bridge.
- **Recipes** (`crates/core/src/archipelago/recipes.json`) say per game how the data reaches the game's own Archipelago mod: write its config file, call its connect function through the bridge plugin, or show the values for copying. A newer list is downloaded from the repository, so supporting another game needs no new Kastrel version.
- The **bridge** (`bridge/`, one BepInEx 5 plugin for all games) is placed into the profile by Kastrel when a recipe needs it. It only acts for the host; with "I join a friend" it is removed.
- The game connects **through Kastrel**: a local proxy (`127.0.0.1` and a port that stays the same per profile) logs in at the real server with the profile's slot and password, so what the game is told does not matter and the slot has a single connection. Kastrel has to be running while the game is played.
- The **companion window** reads along on that connection and shows what the multiworld means for the own slot: an overview (checks, hint budget, what I wait for, what others wait for), the received items as tiles with the item types still missing and a hint button, the own world with every item it still holds grouped by who gets it. The players, with how many are online and what lies here for each of them, open from a button at the top, the live log with chat from a round button at the bottom; both open as pop-ups, and the chat button counts new messages. What lies in other worlds is only known through hints, and which item unlocks what is the game's logic, which no client sees. It opens from the game header and, if wanted, when the game starts. While the window is open and the game is not connected, Kastrel logs in as a viewer of its own, and leaves again the moment the game connects, so the slot never has two connections at once. The same viewer login serves a player who only joins a friend's lobby.
- **Skill tree** (its own tab in the companion): every item of the own game drawn as a tree with the own slot at the root, a branch for whoever unlocks the items (the start, the own world, each player whose world holds some, and "not found yet"), and the items as leaves with curved edges. Received items are solid in their item colour, items whose place is known (from a hint, or because they lie in the own world) dashed in the hint's colour with the place and the hint's status (needed, not urgent, better not), unknown ones dashed and locked with a hint button. Each branch counts how many of its items are unlocked. Switched round ("Who waits on me") the tree runs from the own slot over the items of the own world to the players who get them (root | items | players): sent, asked for with a hint, or still waiting; small stuff and traps only on request. Branches show six items until opened ("+ N more"), and an opened one folds back in with "Show less"; the unknown ones show only when asked; the search filters items, places and players. A player opens their pop-up, an item its pop-up, a place of the own world its pop-up. Wide windows draw it left to right, the overlay's narrow column top-down. It moves: dots run the way an item travels, from where it lies to whoever gets it (what I need: item, player, me; who waits on me: me, item, player), slowly for items already there, faster for items whose place is known, fastest for urgent hints, and the border of every item that is known but not found breathes in its hint's colour. The lines are a view of their own that redraws every frame, so the rest of the window is not drawn again for them. Debug builds open the companion on a made-up room with `--companion-demo [needs|waits] [narrow]`, and `KASTREL_SHOT=<scene>` starts the main window in a given state for screenshots; `--companion-preview` (a real room) takes `KASTREL_COMPANION_TAB=tree|waits|items|world`, `KASTREL_TREE_OPEN=<player>,...` and `scroll=<px>`. Which item unlocks what inside a game stays the game's logic, which no client sees; the tree shows who unlocks which item.
- Everything in the companion window can be opened: the numbers at the top lead to their page, and an item, a place of the own world or a player opens a pop-up that says what it is, whose game it belongs to and where it lies.
- **Pictures** in the companion window: each game of the multiworld gets its cover from Thunderstore, or its picture from the Steam store, looked up by name once and remembered. Games that neither knows stay without a picture. Players get a drawn face from DiceBear: one of four styles (robot, pixel person, drawn person, line drawing) on one of eleven colours, both by slot, so the first 44 players of a room all look different and everyone in the room sees the same. Only a number computed from the name is sent there, not the name.
- How the companion shows up while playing (as an **overlay** over the game, as a window that opens with the game, or not by itself), the overlay key and the DeathLink notes are app settings (Settings, Archipelago). Each game, and each profile, can choose differently in its own settings; until it does, it follows the level above. By default: the overlay, Shift+F2, DeathLink notes on. The overlay and the DeathLink notes exist on Windows only; on macOS and Linux the companion opens as a window or not at all.
- The **overlay** comes up with a key (changed in the settings by clicking it and pressing the new combination). It covers the game's window: a black fade rolls out from the right, then the companion and a chat column fly in, one after the other; when it goes, the other way round. An arrow between the two folds the chat in and out (a dot shows new messages while it is folded in), and a button sends what is typed. It can also lie over the whole game. Esc or a click into the see-through part go back to the game. It follows the game's window as it moves or changes size and hides while another program is in front. Pinned, it stays in view while playing and lets clicks through. A few seconds after the game started, a small note names the key. It is a window of its own above the game, like Discord's current overlay: nothing is loaded into the game, and a game in exclusive fullscreen covers it (windowed and borderless fullscreen work). Windows only.
- **DeathLink notes**: when someone in the room dies with DeathLink, a short note in the bottom left corner of the game says who it was and what killed them, whether the overlay is open or not, and the death shows in the chat. On by default, switched off in the settings, for all games or one. The server only sends deaths to clients that take part, so DeathLink has to be on in the game.
- Each profile shows the **time played** with it (profile menu and game header). It is counted while a game started from Kastrel runs and stays on this computer.
- Connections to the server are compressed, as Archipelago asks of clients.
- In the installed list the game's Archipelago mod, everything it needs and the bridge form their own locked group, apart from the mods added on top.
- Lethal Company keeps the connection inside the save. On a new save the bridge connects by itself; a normal save with progress is never turned into an Archipelago save. An existing Archipelago save of the same slot is pointed at Kastrel right before the mod loads it, so it keeps working when the address changes. R.E.P.O. keeps its Archipelago progress per slot and seed, independent of the save.
- Status: recipes exist for Lethal Company (APLC) and R.E.P.O. The client, the dialog and the companion window are tested against a stand-in server, the recipes against stand-ins of the mods' classes. Both games are confirmed end to end against a real Archipelago server: R.E.P.O. connects in the main menu, Lethal Company on hosting a new save and on loading an existing Archipelago save, each through the proxy with the companion window filling from the game's connection.

## Other
| Feature | Status |
|---|---|
| Local mod import (zip/dll, manifest prefill, filename inference, validation) via dialog, **drag & drop onto the window** or "Open with" | ✅ zip via "Open with" tested |
| `.r2z` drag & drop onto the window | ✔️ |
| Back/forward history, Alt+←/→, mouse side buttons | ✅ |
| Window size and maximised state saved | ✔️ (not separately tested) |
| Window title with game and profile | ✔️ |
| i18n (r2modman: en/fr/ko/zh-CN) | ↔ en + de |
| Auto-update via electron-updater | N/A: no release server exists yet |
| Linux/macOS setup page, flatpak | N/A |

## Known limitations / next steps
- Memory: the full Thunderstore list for large communities (Lethal Company: 52k packages with every version) takes about 280 MB on disk and several hundred MB of RAM. Loading happens in the background (~1.5 s in the release build). A lazy version index would reduce this.
- The profile-code upload and download were not tested against the live API (see above).
- Translations cover the visible UI. A few composite texts and error messages from the core library are still in English.
