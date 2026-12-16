# Dictator

[![Build](https://github.com/ali-altemimi/Dicktator/actions/workflows/build.yml/badge.svg)](https://github.com/ali-altemimi/Dicktator/actions/workflows/build.yml)

Dictate while you game. Press a hotkey, talk, and your words land in an on-screen
draft drawn over the game, without ever taking focus away from it. Copy the draft
into your doc when you're done.

- Fully local: speech-to-text runs on your GPU (whisper.cpp), nothing leaves your machine
- Click-through overlay that sits above fullscreen (borderless) games
- Windows and Linux (including Wayland/Hyprland and the Steam Deck); macOS later
- Types straight into game chat if you'd rather talk to your guild than write a doc

**Status:** early development. Works end to end on Linux/Wayland. The Windows build
hasn't been tested yet.

## Install

Download the installer for your system from [Releases](https://github.com/ali-altemimi/Dicktator/releases).

On Windows, run `Dictator_x.y.z_x64-setup.exe`. It installs for your user only, so
there's no admin prompt. The installer isn't code-signed yet, so SmartScreen will
warn "Windows protected your PC". Click More info, then Run anyway.

On Linux, use the `.deb` on Debian or Ubuntu, the `.rpm` on Fedora, and the
`.AppImage` anywhere else.

The first time Dictator starts, the settings window opens and offers to download a
speech model.

## Usage

Dictator lives in the tray and starts **off**: the model isn't loaded and the mic
can't be opened. Turn it on, and the overlay appears with the model ready about 2 s later.

| Default hotkey | Does |
|---|---|
| Ctrl+Alt+D | Start / stop recording (or hold to talk; you can switch in settings) |
| Ctrl+Alt+Shift+D | Turn on / off |
| Ctrl+Alt+C | Copy the draft to the clipboard and clear it (also saved to `archive.txt`) |
| Ctrl+Alt+Z | Undo the last chunk (or say "scratch that") |
| Ctrl+Alt+O | Show / hide the overlay |

You can change all of these in the settings window (tray → Settings…). It also
has auto-off after idle time (default 30 min), start on login, chimes, the
overlay's position and the language.

**Wayland** doesn't let apps grab global keys, so on Wayland you bind the CLI
in your compositor. The settings window generates the Hyprland lines for you.
`dictator <command>` sends the command to the running instance:
`on`, `off`, `power`, `toggle`, `start`, `stop`, `cancel`, `undo`, `copy`,
`overlay`, `settings`, `quit`.

Say "new paragraph" or "new line" while dictating to break up the text.

Files live in `Documents/Dictator/`. `draft.txt` is the draft, and if you add a
`vocab.txt` there, names and jargon in it get spelled correctly more often.

The first time you open it, the settings window offers to download the speech
model (Whisper Large v3 Turbo, 574 MB; smaller ones are there for weaker PCs).
Downloads are checked against pinned SHA-256 hashes. The first "on" on a new
machine can take ~20 s while the GPU driver compiles shaders. After that it takes about 2 s.

The tray icon shows the state: grey when off, a red dot while listening, a yellow dot while busy.

### Typing into game chat

In settings, under "Where the text goes", pick the game's chat instead of the
draft. When you stop talking, Dictator presses Enter to open the chat box and
types what you said. By default it leaves the message there for you to check and
send. Turn on "Send it straight away" to have it press Enter for you.

With channel words on, the first word picks the channel: "guild, anyone up for
a dungeon?" becomes `/g Anyone up for a dungeon?`. The words are guild, officer,
party, raid, say, yell, reply, and "whisper Name" (or "tell Name"). Channel
words can be turned off.

On Linux, typing goes through a virtual keyboard (`/dev/uinput`). Steam's udev
rules give you access to it; without Steam, add yourself to the `input` group.
It types with a US keyboard layout and drops accents. On Windows it can't type
into a game that runs as administrator.

### Steam Deck

The Deck's Game Mode has no tray, keyboard shortcuts never leave the game, and
only the game is drawn, so the overlay can't show either. Dictator handles that
with a controller button and a headless mode:

1. In Desktop Mode, run the AppImage, download a model (Small is a good fit
   next to a game on the Deck's GPU), choose game chat, and under Controller
   click Set and press the button you want to talk with. Hold two buttons
   together for a combo. Steam still sends that button's own binding to the
   game, so set it to nothing in the game's controller layout.
2. In Steam, add this to the game's launch options:
   `/home/deck/Applications/Dictator.AppImage --headless -- %command%`
   (use wherever you saved the AppImage).

Dictator then starts and stops with the game. It loads the model at launch and
plays a rising chime when it's ready. Hold the button and talk; let go and the
message is typed into chat. It reads the controller next to Steam without
taking it over.

## Development

Needs Rust, Node + pnpm, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).
On Linux you also need `gtk-layer-shell`, and Vulkan headers plus `glslc` (shaderc)
for whisper.cpp.

On **Windows**, install the [Vulkan SDK](https://vulkan.lunarg.com/sdk/home#windows) and build
with a short target directory. whisper.cpp's Vulkan shader build nests deep, and
MSBuild fails on paths over 260 characters (error FTK1011):

```powershell
$env:CARGO_TARGET_DIR = "C:\t"   # set it permanently with: setx CARGO_TARGET_DIR C:\t
```

```sh
pnpm install
pnpm tauri dev
pnpm tauri build                            # installers in src-tauri/target/release/bundle
cd src-tauri && cargo test                  # unit tests
# real-model GPU test (see stt.rs for how to make the clip):
DICTATOR_TEST_CLIP=/tmp/s.f32 cargo test -- --ignored --nocapture
```

CI (`.github/workflows/build.yml`) builds and tests on Windows and Linux and uploads
the installers as artifacts. [TESTING.md](TESTING.md) is the manual checklist,
mostly for in-game behaviour that tests can't cover.

## Platform notes

- **Linux / Wayland:** the overlay is a wlr-layer-shell surface (Hyprland, Sway, KDE).
  GNOME has no layer-shell, so the overlay falls back to a normal always-on-top window.
- **Windows:** the overlay is a topmost, click-through window that can't be activated,
  so it never takes focus from the game. Use borderless/windowed fullscreen;
  exclusive fullscreen draws over everything.
- **NVIDIA on Wayland:** the app sets `__NV_DISABLE_EXPLICIT_SYNC=1` at startup. Without it,
  WebKitGTK either crashes with "Missing acquire timeline" or only repaints part of the overlay.

## License

MIT
