# Building and how it works

## Build
```
cargo build --release
```
The binary is written to `target/release/nanoMIDIPlayer` (`.exe` on Windows). Run with `--debug` to open the debug console at startup.

Linux needs the usual GPUI build libraries first (Debian/Ubuntu names):
```
sudo apt install libasound2-dev libfontconfig1-dev libfreetype-dev libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev libx11-xcb-dev libxcb1-dev libssl-dev libzstd-dev pkg-config clang cmake
```

`cargo test --release` runs the unit tests. `rust-lld` is the linker (`.cargo/config.toml`).

| Profile | Use |
|---|---|
| `release` | normal work, incremental and fast after the first build |
| `dist` | the final binary: smaller and faster, slow to build |

## Checks on GitHub
`.github/workflows/check.yml` compiles the app and runs the unit tests on Windows on every push to `main`. Started by hand (`gh workflow run check.yml`) it builds a Windows `.exe` to try out, kept for 7 days as `nanoMIDIPlayer-test`.

## Structure
| File | Content |
|---|---|
| `src/core.rs` | state shared by the UI and the hotkeys: song lists, devices, start/pause/stop |
| `src/midi_file.rs` | reads MIDI files into a flat event list and the notes for the song picture |
| `src/player.rs`, `src/live.rs` | playback thread; live MIDI input |
| `src/keys.rs`, `src/x11.rs`, `src/focus.rs` | key presses, global hotkeys and the window in front, per system |
| `src/hub.rs`, `src/preview.rs`, `src/synth.rs` | MIDI Hub, previews and the built-in synth |
| `src/simulate.rs` | turns notes into keys for piano, drums and guitar |
| `src/config.rs`, `src/theme.rs`, `src/update.rs` | settings, theme files, self-update |
| `src/install.rs` | installs and removes the app for the current user |
| `src/ui/mod.rs` | window, title bar, sidebar, drawing loop |
| `src/ui/palette.rs`, `src/ui/widgets.rs`, `src/ui/anim.rs` | design tokens, base components, transitions (see [DESIGN.md](DESIGN.md)) |
| `src/ui/base.rs`, `src/ui/menu.rs`, `src/ui/dialog.rs` | page frame, option tiles, right-click menus, dialogs |
| `src/slots.rs`, `src/ui/song_picker.rs` | songs on Alt+1 to 9 and the dialog that picks them |
| `src/ui/player_page.rs`, `note_roll.rs`, `live_page.rs`, `hub_page.rs`, `settings_page.rs`, `info_page.rs` | one file per screen |

## Why it is fast
- Each MIDI file is parsed once into a flat event list with times already in seconds. Playback does no tick or tempo math.
- Playback runs on one time-critical thread with a 1 ms timer resolution. It sleeps until shortly before each note, then spin-waits, and targets are absolute so timing doesn't drift.
- Hold-length releases go through one scheduler thread instead of one timer thread per note.
- Settings are cached per config generation, so there are no dictionary lookups per note.
- The GPU-rendered UI redraws only when state changes.
- Config writes are debounced instead of happening on every slider tick.

## Platforms
| | Key presses | Global hotkeys | Pause on focus loss | Always on top | Hide from recordings | Self-update |
|---|---|---|---|---|---|---|
| Windows | SendInput (virtual keys or scan codes) | low-level keyboard hook | yes | yes | yes | yes |
| Linux | XTest | keyboard devices (`/dev/input`), else X11 key state polling | yes | X11 only | no | yes (x64) |
| macOS | Quartz events | event tap | yes (per app) | yes | up to macOS 14 | opens the release page |

What users have to set up on Linux and macOS is in the [README](README.md#good-to-know).

## Installing
There is no separate setup program: the app copies itself into the user's program folder (`src/install.rs`), so the self-update can replace it there without administrator rights. `--uninstall` removes it again, `--uninstall --quiet` without asking. macOS uses the app bundle as it is.

## Guitar
Songs play their General MIDI guitar tracks (programs 25 to 32), or everything except the drums if there are none. Notes outside the range move by octaves. The keys are in `config.json` under `guitarMacro` → `guitarMap`: `piano` (the virtual piano keys) and `strings` (one row per string: `zxcv…` low E, `asdf…` A, `qwer…` D, `123` G, Shift + `qwer…` B, Shift + `123…` high E). Capital letters and `!@#$%^&*()` mean Shift.

## Testing without your own settings
`NANOMIDI_DATA_DIR=<folder>` uses another folder than `Documents/nanoMIDIPlayer`.

## Themes
Theme files keep the format of the original app. `assets/defaultTheme.json` holds the default colors; keys missing in a theme come from there. Older stock themes "Dark (Default)", which the server still sends, are recognized and get today's colors (`theme::is_old_default`).

## Releases
Pushing a tag like `v1.4.0` starts `.github/workflows/release.yml`: it builds Windows, Linux and a universal macOS app and publishes them as a GitHub release. Set the same version in `Cargo.toml` first. Compiler warnings stop the release.

The app looks for updates in this fork's releases. On Windows and Linux the new binary is downloaded next to the running one and swapped in (the old file stays as `<name>.old` until the next start); on macOS "Update" opens the release page. `NANOMIDI_PRETEND_VERSION=1.0.0` makes the app think it is older, to test this.
