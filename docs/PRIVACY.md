# Privacy

Kastrel has no accounts, no analytics and no telemetry. It only talks to the services below, each for the reason given. Every request carries what any web request carries (your IP address) and the user agent `Kastrel/<version>`; nothing else about you or your PC is sent.

| Service | When | What for |
|---|---|---|
| thunderstore.io and its download servers | when you browse, install or update mods, or share/import a profile code | the mod list, mod downloads, profile codes |
| raw.githubusercontent.com (r2modman's repository) | with the mod list | the list of packages mod managers leave out |
| api.github.com and github.com (this repository) | once a day, unless switched off under Settings, Updates | looking for a new Kastrel version and downloading it if you agree |
| raw.githubusercontent.com (this repository) | when you use Archipelago | the list of games Kastrel can connect |
| github.com (kastrel-app/archipelago-connect) | when you use Archipelago | the signed index of supported games and their adapter mods |
| The Archipelago server you enter, and archipelago.gg if you paste a room link | when you use Archipelago | connecting to your multiworld |
| store.steampowered.com and Steam's image servers | in the Archipelago companion and on game pages | game pictures; only a game's name or Steam id is sent |
| api.dicebear.com | in the Archipelago companion | drawn faces for players; only a number computed from the player name is sent, never the name |

Your profiles, settings and mods stay in `%APPDATA%\Kastrel` (`~/Library/Application Support/Kastrel` on macOS, `~/.config/Kastrel` on Linux) and are never uploaded, except a profile you choose to share as a code, which goes to thunderstore.io like it does in r2modman.
