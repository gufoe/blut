# blut

[![CI](https://github.com/gufoe/blut/actions/workflows/ci.yml/badge.svg)](https://github.com/gufoe/blut/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/gufoe/blut)](https://github.com/gufoe/blut/releases/latest)

A small, fast Bluetooth manager for Linux, written in Rust. It is meant as a
lighter, friendlier replacement for blueman: one window to find, connect and
configure devices, plus a tray icon for one-click connections.

![blut, dark theme, with the details panel open](docs/screenshot.png)

## Features

- **Devices at a glance**: favorites, connected, paired and nearby devices, grouped
  into sections. Search, filter, and sort by status, name, signal, last use or address.
- **One-click settings**: favorite, auto-connect, trusted and blocked are switches
  that apply immediately. Click the name to rename a device.
- **Fast keyboard flow**: ↑/↓ (or J/K) step through devices with the details panel
  open, so configuring many devices takes no extra clicks.
- **Audio mode**: switch headphones between *Music* (best sound, microphone off) and
  *Calls* (microphone on). blut remembers the choice and applies it every time the
  device connects.
- **Phone tethering**: phones that share internet over Bluetooth (the NAP profile)
  connect through NetworkManager. You get a network connection instead of the
  phone's audio taking over the laptop.
- **Tray icon** with a quick-connect menu of your favorites. It follows the light or
  dark theme. At login it connects the devices marked *auto-connect*.
- **Pairing** with PIN, passkey and confirmation prompts.
- **Themes**: Auto (follows the desktop), Light and Dark.
- **Responsive**: works from a tiny tiling window to a full screen.
- **Single instance**: running `blut` again brings the open window to the front.
- **Command line** for the everyday actions: `blut connect buds`, `blut status`, …

## Requirements

- Linux with BlueZ (`bluetoothd`) running, and OpenGL (Mesa or a GPU driver)
- Optional: PipeWire or PulseAudio with `pactl`, for audio modes
- Optional: NetworkManager with `nmcli`, for phone tethering
- Rust 1.88 or newer to build
- Build libraries (Debian/Ubuntu names): `libdbus-1-dev`, `libgtk-3-dev`,
  `libayatana-appindicator3-dev` (or `libappindicator3-dev`), `pkg-config`

The *Inter* font is used when it is installed (`fc-match Inter`). Otherwise blut
uses egui's bundled font. Icons are bundled, so no icon theme is needed.

## Install

### Prebuilt (x86_64 or ARM64 Linux)

Download the tarball for your machine from the
[latest release](https://github.com/gufoe/blut/releases/latest), then:

```sh
tar xzf blut-*-linux-*.tar.gz
cd blut-*-linux-*/
./install.sh
```

The prebuilt binary needs GTK 3 and D-Bus, which desktop Linux already has.
Builds target Ubuntu 22.04's glibc, so they also run on newer distros.

### From source

```sh
./install.sh
```

From a checkout, this builds a release binary first. Either way it installs for
the current user:

| Path | What |
| --- | --- |
| `~/.local/bin/blut` | the binary (replaced atomically, safe while running) |
| `~/.local/share/applications/blut.desktop` | launcher entry |
| `~/.local/share/bash-completion/completions/blut` | tab completion for bash |

Run it again after pulling changes. It also restarts the tray if the tray is running.

### Starting with the desktop (i3 example)

```
exec --no-startup-id ~/.local/bin/blut tray
bindsym $mod+Shift+b exec --no-startup-id ~/.local/bin/blut
```

If blueman is installed, disable its applet so the two don't fight over the
pairing agent and the tray.

## Usage

```
blut            open the window (focuses it if already open)
blut --scan     open the window and start scanning
blut tray       run the tray icon
```

### From the terminal

The everyday actions work without opening the window:

```
blut status                       Bluetooth on/off and what is connected
blut list [--all]                 paired devices (--all: every known device)
blut connect <device>             connect (phones: internet sharing)
blut disconnect <device>
blut toggle <device>              connect or disconnect
blut on | off                     turn Bluetooth on or off
blut audio <device> [music|calls] show or set the audio mode (remembered)
```

`<device>` is a name, a nickname, part of a name or an address, in any case:
`blut connect buds`, `blut audio "studio buds" calls`. If a name matches
several devices, blut lists them rather than guessing; paired devices win
over merely nearby ones, and a typo gets a "did you mean" suggestion.

`blut --help` gives the overview and `blut help <command>` the details and
examples of one command. **Tab completes commands and device names**:
`install.sh` sets this up for bash; for other shells:

```sh
echo 'source <(COMPLETE=zsh blut)' >> ~/.zshrc
echo 'COMPLETE=fish blut | source' >> ~/.config/fish/config.fish
```

Exit status is 0 on success, 1 on failure and 2 for usage mistakes, so
commands combine in scripts and key bindings:

```
bindsym $mod+Shift+h exec --no-startup-id blut toggle buds
```

```
$ blut status
Bluetooth on
● Keychron K3  connected                0A:00:00:00:00:01
● Studio Buds  connected · 80% · music  0A:00:00:00:00:02
```

### In the window

| Key | Action |
| --- | --- |
| Ctrl+F | search |
| F5 | start or stop scanning |
| ↑ / ↓, K / J | previous / next device |
| Esc | cancel rename, then close the panel, then clear the search |
| Double-click a row | connect or disconnect |
| Right-click a row | quick actions (connect, rename, favorite, copy address, remove) |

## Configuration

Preferences live in `~/.config/blut/config.toml` (or under `$XDG_CONFIG_HOME`).
blut writes the file atomically whenever something changes in the UI. You can
also edit it by hand while blut is closed. Unknown or missing keys fall back to
their defaults.

```toml
theme = "system"            # system | light | dark
sort = "status"             # status | name | signal | recent | address
sort_descending = false
filter = "all"              # all | connected | paired | nearby | favorites
favorites_first = true
show_unnamed = false        # list devices that only advertise an address
scan_on_start = false
scan_timeout_secs = 60      # 0 = scan until stopped
favorites = ["AA:BB:CC:DD:EE:FF"]
auto_connect = []           # connected at login by `blut tray`

[nicknames]                 # names shown only in blut
"AA:BB:CC:DD:EE:FF" = "Desk speaker"

[audio_mode]                # music | calls, applied on every connection
"AA:BB:CC:DD:EE:FF" = "music"

[last_connected]            # unix timestamps, maintained by blut
```

## How it works

```
src/
├── main.rs          entry: window, tray or a command
├── cli/             terminal commands (clap): status, connect, audio, …
├── config.rs        preferences (TOML)
├── model.rs         naming, filtering, sorting: pure logic, unit-tested
├── bt/              BlueZ backend (bluer, on its own tokio thread)
│   ├── worker.rs    session loop, polling, commands
│   ├── ops.rs       connect/disconnect/read, shared with the CLI
│   └── agent.rs     pairing agent → prompts in the UI
├── audio.rs         audio modes via pactl card profiles
├── net.rs           tethering via nmcli
├── proc.rs          helper programs with a time limit
├── demo.rs          made-up devices for screenshots (BLUT_DEMO=1)
├── theme.rs         light/dark from the desktop portal or gsettings
├── instance.rs      single instance over a unix socket
├── ui/              egui window: header, list, details panel, dialogs, widgets
└── tray/            tray icon and GTK menu (tray-icon + gtk)
```

The backend thread owns the D-Bus session. It publishes everything it knows into a
shared `State` and takes commands over a channel. The window and the tray are
front-ends that read that state and send commands; neither talks to BlueZ
directly. The audio and network watchers are small threads that poll
`pactl`/`nmcli` only while relevant devices are connected.

The tray also handles auto-connect at login and applies saved audio modes, so
both work while the window is closed. Calls to `pactl`, `nmcli` and `gsettings`
run with a time limit (`proc.rs`), so a stuck service cannot hang blut.

## Development

```sh
cargo run              # window
cargo run -- tray      # tray
cargo test
cargo clippy && cargo fmt --check
```

`tools/` holds helpers for checking the UI without touching your real setup. Each
run uses a throwaway config and runtime directory:

| Script | Purpose |
| --- | --- |
| `tools/shot.sh OUT.png [xdotool args]` | screenshot a fresh debug build (`BLUT_SIZE`, `BLUT_THEME`, `BLUT_SELECT`) |
| `tools/sizes.sh OUT.png [WxH ...]` | contact sheet at several window sizes |
| `tools/smoke.sh` | check the window maps quickly |
| `tools/hover.sh OUT.png X Y` | record frames while hovering, to catch flicker |
| `tools/measure.py IMG X ...` | measure box heights in a screenshot |
| `tools/edit.py` | all-or-nothing scripted source edits |
| `tools/size.sh [label]` | release build and binary size (profile overrides via env) |

The screenshot tools drive the real BlueZ state, so avoid clicks that would
connect or disconnect real devices. Use `BLUT_SELECT=<address>` to open a
device's panel without clicking. Set `BLUT_DEMO=1` to show made-up devices
instead of BlueZ (commands are ignored and nothing is saved); the README
screenshot is taken that way:

```sh
BLUT_DEMO=1 BLUT_THEME=dark BLUT_SELECT=0A:00:00:00:00:02 BLUT_SIZE=1400x900 \
  tools/shot.sh docs/screenshot.png mousemove --window WIN 2 2
```

### Releasing

CI (`.github/workflows/ci.yml`) checks formatting, clippy and tests on every
push and pull request. To publish a release, bump `version` in `Cargo.toml`,
commit, then tag and push:

```sh
git tag v0.2.0 && git push origin v0.2.0
```

`.github/workflows/release.yml` builds x86_64 and ARM64 binaries, packages
them with `install.sh`, and publishes a GitHub release with generated notes.
The tag must match the `Cargo.toml` version.

## License

[MIT](LICENSE)
