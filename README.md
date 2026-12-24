# nanoMIDIPlayer-rs

Plays MIDI songs in your game by pressing the keys for you. It runs on Windows, Linux and macOS as one small program.

This is an **unofficial fork** of [NotHammer043/nanoMIDIPlayer](https://github.com/NotHammer043/nanoMIDIPlayer), rebuilt in Rust. All credit for the original app, the MIDI Hub and the nanoMIDI community goes to NotHammer043 and the nanoMIDI team. Report problems with this version in this fork's issues, not the original project's.

**Download:** see [Releases](https://github.com/Mailo037/nanoMIDIPlayer-rs/releases).

## Install
Open the downloaded file and click **Install** at the top, or later under Settings → General. You don't have to install it, the file also runs as it is.

- **Windows**: adds the app to the Start menu, the desktop and the list of installed apps. No administrator rights needed. Uninstall it there or in Settings → General.
- **Linux**: adds the app to the app menu. Uninstall it in Settings → General.
- **macOS**: drag the app into your Applications folder.

Your settings and songs stay when you uninstall the app.

## What it does
- **Play a song**: turns a MIDI file into key presses, or sends it to a MIDI device. The song is shown as a picture; click or drag in it to jump. You can change speed, octave and key, hold the pedal, repeat, limit how many keys are pressed at once, and add small human mistakes.
- **Play drums**: the same for the drum track of a song.
- **Play guitar**: plays the guitar tracks of a song, or all its notes if it has none. Choose the keys your game uses: the same as the piano, or one row of keys per string.
- **Live keyboard**: connect a MIDI keyboard and play your game with it.
- **MIDI Hub**: search, listen to and download songs from nanomidi.net, and keep favorites.
- **Hotkeys** that work while your game is in front: F1 to F5 for playing, Alt+1 to 9 to load your own songs.
- **Pause when you leave the game**, and go on when you come back.
- **Hide from recordings** (Windows, and macOS up to 14): you still see the app, but streams, videos and screenshots don't. Turn it on under Settings → General.
- **Right-click** songs, the player, hotkeys and the log for more actions.
- **Themes** from nanomidi.net or your own files, and a sidebar that folds away (Ctrl+B).
- **Updates** itself on Windows and Linux.

Settings, songs and themes are in `Documents/nanoMIDIPlayer`, in the same format as the original app, so everything you already have keeps working.

## Good to know
Linux and macOS support is new: the Linux build is compile-checked, the macOS code has not run on a real Mac yet. Please report what does not work.

- **Linux**: key presses and hotkeys go through X11, so they work in X11 sessions and with XWayland windows (most games) on Wayland. Native Wayland windows cannot receive simulated keys this way. Keys are sent by position on a US keyboard layout. Hotkeys work everywhere when your user can read `/dev/input` (`sudo usermod -aG input $USER`, then log in again); without that they only work while the app window or an X11 game window is focused. Song previews use FluidSynth/TiMidity if one is running, otherwise a small built-in synth.
- **macOS**: allow nanoMIDIPlayer under System Settings → Privacy & Security → **Accessibility** (key presses) and **Input Monitoring** (hotkeys), then restart the app. The app shows a note until that is done. F1–F5 may need the Fn key, depending on your keyboard settings. Releases are not notarized, so the first start needs right-click → Open.
- **Hide from recordings**: covers the app window itself, not the window for choosing files. Windows before version 2004 of Windows 10 shows a black box instead. From macOS 15 on, many recording apps show the window anyway, so make a short test recording first. On Linux an app cannot hide itself, so the switch is missing there; KDE Plasma 6.6 and newer can do it for you: right-click the title bar → More Actions → hide from screencast.

## License
GPL-3.0, like the original. The font [Figtree](https://github.com/erikdkennedy/figtree) is included under the SIL Open Font License (`assets/fonts/Figtree-OFL.txt`).
