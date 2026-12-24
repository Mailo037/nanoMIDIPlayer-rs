//! Application state and actions shared by the UI, global hotkeys and worker threads.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;

use crate::config::{self, HotkeySlot};
use crate::console;
use crate::keys;
use crate::live::{self, LiveInput};
use crate::midi_file::{self, NoteSpan};
use crate::slots;
use crate::player::{Mode, Player};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Midi,
    Drums,
    Guitar,
    Hub,
    ToQwerty,
    Settings,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Midi,
    Drums,
    Guitar,
}

impl Target {
    pub const ALL: [Target; 3] = [Target::Midi, Target::Drums, Target::Guitar];

    /// The page of this player.
    pub fn tab(self) -> Tab {
        match self {
            Target::Midi => Tab::Midi,
            Target::Drums => Tab::Drums,
            Target::Guitar => Tab::Guitar,
        }
    }

    /// Drum files are kept apart; the other players also list the downloads.
    fn lists_downloads(self) -> bool {
        self != Target::Drums
    }
}

#[derive(Default, Clone)]
pub struct FileList {
    pub files: Vec<String>,
    pub current: Option<String>,
    pub length: f64,
    /// Notes of the current song, for its picture in the player.
    pub notes: Arc<Vec<NoteSpan>>,
    /// The song has a track for this player's instrument (always true for "Play a song").
    pub has_track: bool,
}

#[derive(Default)]
pub struct CoreState {
    pub tab: Option<Tab>,
    pub midi: FileList,
    pub drums: FileList,
    pub guitar: FileList,
    pub outputs: Vec<String>,
    pub output: Option<String>,
    pub inputs: Vec<String>,
    pub input: Option<String>,
    pub capturing: Option<HotkeySlot>,
}

pub struct Core {
    pub piano: Arc<Player>,
    pub drums: Arc<Player>,
    pub guitar: Arc<Player>,
    pub live: Arc<LiveInput>,
    pub state: Mutex<CoreState>,
    /// Set while a player is paused because the game window lost focus
    /// (index: `Target as usize`), see `focus.rs`.
    pub auto_paused: [std::sync::atomic::AtomicBool; 3],
    version: AtomicU64,
}

fn alert(title: &'static str, message: String) {
    std::thread::spawn(move || {
        rfd::MessageDialog::new()
            .set_title(title)
            .set_description(message)
            .set_level(rfd::MessageLevel::Warning)
            .show();
    });
}

impl Core {
    pub fn new() -> Arc<Self> {
        let core = Arc::new(Self {
            piano: Player::new(Target::Midi, 1),
            drums: Player::new(Target::Drums, 2),
            guitar: Player::new(Target::Guitar, 4),
            live: LiveInput::new(3),
            state: Mutex::new(CoreState::default()),
            auto_paused: Default::default(),
            version: AtomicU64::new(0),
        });
        for target in Target::ALL {
            core.load_saved_files(target);
        }
        core
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
            + self.piano.version()
            + self.drums.version()
            + self.guitar.version()
            + self.live.version()
    }

    pub fn bump(&self) {
        self.version.fetch_add(1, Ordering::AcqRel);
    }

    pub fn player(&self, target: Target) -> &Arc<Player> {
        match target {
            Target::Midi => &self.piano,
            Target::Drums => &self.drums,
            Target::Guitar => &self.guitar,
        }
    }

    // ------------------------------------------------------------------ files

    fn files(state: &mut CoreState, target: Target) -> &mut FileList {
        match target {
            Target::Midi => &mut state.midi,
            Target::Drums => &mut state.drums,
            Target::Guitar => &mut state.guitar,
        }
    }

    /// Length and notes of a song file, and whether it has a track for the instrument.
    fn read_song(target: Target, path: &str) -> (f64, Arc<Vec<NoteSpan>>, bool) {
        let Ok(song) = midi_file::load(path) else { return Default::default() };
        let (notes, has_track) = match target {
            Target::Midi => (midi_file::note_spans(&song, false), true),
            Target::Drums => {
                let notes = midi_file::note_spans(&song, true);
                let has_track = !notes.is_empty();
                (notes, has_track)
            }
            Target::Guitar => {
                let (part, has_track) = midi_file::guitar_part(&song);
                (midi_file::note_spans(&part, false), has_track)
            }
        };
        (song.length, Arc::new(notes), has_track)
    }

    /// Restores the dropdown list from config (+ downloaded MIDIs, except for the drums).
    pub fn load_saved_files(&self, target: Target) {
        let (list, current) = config::get().update(|c| {
            let (list, current) = c.songs_mut(target);
            list.retain(|f| Path::new(f).exists());
            if !current.is_empty() && !Path::new(current.as_str()).exists() {
                current.clear();
            }
            if current.is_empty() {
                if let Some(first) = list.first() {
                    *current = first.clone();
                }
            }
            (list.clone(), current.clone())
        });

        let mut entries: Vec<String> = Vec::new();
        if target.lists_downloads() {
            if let Ok(rd) = std::fs::read_dir(crate::hub::recent_dir()) {
                let mut recent: Vec<(std::time::SystemTime, String)> = rd
                    .filter_map(|e| e.ok())
                    .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path().to_string_lossy().into_owned())))
                    .filter(|(_, p)| p.to_lowercase().ends_with(".mid") || p.to_lowercase().ends_with(".midi"))
                    .collect();
                recent.sort_by(|a, b| b.0.cmp(&a.0));
                entries.extend(recent.into_iter().map(|(_, p)| p).filter(|p| !list.contains(p)));
            }
            if let Ok(rd) = std::fs::read_dir(config::midis_dir()) {
                let mut found: Vec<String> = rd
                    .filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.eq_ignore_ascii_case("mid") || e.eq_ignore_ascii_case("midi"))
                            .unwrap_or(false)
                    })
                    .map(|p| p.to_string_lossy().into_owned())
                    .filter(|p| !list.contains(p))
                    .collect();
                found.sort();
                entries.extend(found);
            }
        }
        for p in &list {
            if !entries.contains(p) {
                entries.push(p.clone());
            }
        }
        let mut current = (!current.is_empty()).then_some(current);
        if target == Target::Guitar && current.is_none() {
            // Downloads open in "Play a song"; the guitar offers the newest one.
            current = entries.first().cloned();
        }
        if let Some(c) = &current {
            if !entries.contains(c) {
                entries.push(c.clone());
            }
        }
        let (length, notes, has_track) = current.as_deref().map(|c| Self::read_song(target, c)).unwrap_or_default();
        {
            let mut state = self.state.lock();
            *Self::files(&mut state, target) = FileList { files: entries, current, length, notes, has_track };
        }
        self.bump();
    }

    /// Adds `path` to the list and makes it the current file.
    pub fn use_file(&self, target: Target, path: &Path) {
        let path = path.to_string_lossy().into_owned();
        config::get().update(|c| {
            let (list, current) = c.songs_mut(target);
            let in_recent = Path::new(&path).starts_with(crate::hub::recent_dir());
            if !in_recent && !list.contains(&path) {
                list.push(path.clone());
            }
            *current = path.clone();
        });
        // Reload so songs pruned from the recent cache disappear from the dropdown.
        self.load_saved_files(target);
        self.reload_downloads(target);
    }

    /// Downloads were added or deleted: updates the other lists that show them.
    pub fn reload_downloads(&self, done: Target) {
        for target in Target::ALL {
            if target != done && target.lists_downloads() {
                self.load_saved_files(target);
            }
        }
    }

    /// Switches to another entry of the dropdown.
    pub fn switch_file(&self, target: Target, path: String) {
        let (length, notes, has_track) = Self::read_song(target, &path);
        config::get().update(|c| *c.songs_mut(target).1 = path.clone());
        {
            let mut state = self.state.lock();
            let files = Self::files(&mut state, target);
            files.current = Some(path);
            files.length = length;
            files.notes = notes;
            files.has_track = has_track;
        }
        self.bump();
    }

    /// "Select File" button: stops playback, then opens a file dialog (off the UI thread).
    pub fn select_file(self: &Arc<Self>, target: Target) {
        self.stop(target);
        let core = self.clone();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .add_filter("MIDI files", &["mid", "midi"])
                .set_title("Select MIDI File")
                .pick_file();
            if let Some(path) = picked {
                core.use_file(target, &path);
            }
        });
    }

    /// Whether removing `path` from the list deletes the file: downloads live in the
    /// app's own folders and would otherwise reappear on the next scan.
    pub fn removal_deletes_file(path: &str) -> bool {
        let p = Path::new(path);
        p.starts_with(crate::hub::recent_dir()) || p.starts_with(config::midis_dir())
    }

    /// Takes one song out of the dropdown (deleting it if it is a download).
    pub fn remove_file(&self, target: Target, path: &str) {
        let is_current = {
            let state = self.state.lock();
            Self::files_ref(&state, target).current.as_deref() == Some(path)
        };
        if is_current {
            self.stop(target);
        }
        if Self::removal_deletes_file(path) {
            let _ = std::fs::remove_file(path);
        }
        config::get().update(|c| {
            let (list, current) = c.songs_mut(target);
            list.retain(|f| f != path);
            if current == path {
                current.clear();
            }
        });
        self.load_saved_files(target);
        self.reload_downloads(target);
        console::insert(format!("Removed {}", Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    }

    fn files_ref(state: &CoreState, target: Target) -> &FileList {
        match target {
            Target::Midi => &state.midi,
            Target::Drums => &state.drums,
            Target::Guitar => &state.guitar,
        }
    }

    pub fn current_file(&self, target: Target) -> Option<String> {
        Self::files_ref(&self.state.lock(), target).current.clone()
    }

    pub fn clear_list(&self, target: Target) {
        config::get().update(|c| {
            let (list, current) = c.songs_mut(target);
            list.clear();
            current.clear();
        });
        {
            let mut state = self.state.lock();
            *Self::files(&mut state, target) = FileList::default();
        }
        self.load_saved_files(target);
        console::log("MIDI list fully cleared");
    }

    // --------------------------------------------------------------- devices

    pub fn refresh_outputs(&self) {
        let devices = live::output_devices();
        let default = devices
            .iter()
            .find(|d| d.contains("LoopBe"))
            .or(devices.first())
            .cloned();
        if devices.is_empty() {
            config::get().update(|c| c.midi_player.use_midi_output = false);
        }
        {
            let mut state = self.state.lock();
            let previous = state.output.take().filter(|p| devices.contains(p));
            state.outputs = devices;
            state.output = previous.or(default);
        }
        self.bump();
    }

    pub fn refresh_inputs(&self) {
        let devices = live::input_devices();
        let mut state = self.state.lock();
        let previous = state.input.clone();
        state.input = previous
            .filter(|p| devices.contains(p))
            .or_else(|| devices.iter().find(|d| d.contains("LoopBe")).cloned())
            .or_else(|| devices.first().cloned());
        state.inputs = devices;
        drop(state);
        self.bump();
    }

    /// Sends the notes to a MIDI device, or presses keys (`None`).
    pub fn set_midi_output(&self, device: Option<String>) {
        let on = device.is_some();
        if on {
            self.state.lock().output = device;
        }
        config::get().update(|c| c.midi_player.use_midi_output = on);
        console::clear();
        self.refresh_outputs();
        if on {
            console::insert("-------< WARNING >-------   This will not press keys for you!");
        } else {
            console::insert("Macro Mode.");
        }
    }

    // -------------------------------------------------------------- playback

    pub fn play_button(&self, target: Target) {
        if self.player(target).is_running() {
            self.pause(target);
        } else {
            self.start(target);
        }
    }

    pub fn start(&self, target: Target) {
        let player = self.player(target);
        if player.is_running() {
            return;
        }
        let (current, output) = {
            let state = self.state.lock();
            (Self::files_ref(&state, target).current.clone(), state.output.clone())
        };
        let Some(path) = current.filter(|p| Path::new(p).exists()) else {
            console::insert("MIDI File does not exist.");
            return;
        };
        let mode = match target {
            Target::Drums => Mode::Drums,
            Target::Guitar => Mode::Guitar,
            Target::Midi if config::get().read().midi_player.use_midi_output => Mode::MidiOut,
            Target::Midi => Mode::Qwerty,
        };
        if Path::new(&path).starts_with(crate::hub::recent_dir()) {
            crate::hub::touch(Path::new(&path));
        }
        if let Err(e) = player.start(PathBuf::from(path), mode, output) {
            console::insert(e.to_string());
        }
        self.bump();
    }

    pub fn pause(&self, target: Target) {
        let player = self.player(target);
        if player.is_running() {
            player.toggle_pause();
        }
    }

    pub fn stop(&self, target: Target) {
        self.player(target).stop();
        self.bump();
    }

    /// Jumps to `fraction` (0..1) of the running song.
    pub fn seek(&self, target: Target, fraction: f64) {
        let player = self.player(target);
        let (_, len) = player.position();
        player.seek(len * fraction.clamp(0.0, 1.0));
        self.bump();
    }

    /// Starts the current song again from the beginning.
    pub fn restart(&self, target: Target) {
        self.stop(target);
        self.start(target);
    }

    pub fn set_speed(&self, target: Target, percent: f64) {
        self.player(target).set_speed_percent(percent);
    }

    /// `faster = false` is the "Slow Down" hotkey (config key `speedup`).
    pub fn step_speed(&self, target: Target, faster: bool) {
        let size = config::get().read().speed_step(target) / 100.0;
        self.player(target).change_speed(if faster { size } else { -size });
    }

    // ------------------------------------------------------------- MIDI→QWERTY

    pub fn toggle_live(&self) {
        if self.live.is_running() {
            self.live.stop();
        } else {
            let input = self.state.lock().input.clone();
            match input {
                None => console::insert("No MIDI output device selected."),
                Some(name) => {
                    if let Err(e) = self.live.start(&name) {
                        console::log(e.to_string());
                    }
                }
            }
        }
        self.bump();
    }

    // --------------------------------------------------------------- hotkeys

    pub fn set_tab(&self, tab: Tab) {
        let mut state = self.state.lock();
        if state.tab == Some(tab) {
            return;
        }
        state.tab = Some(tab);
        drop(state);
        console::clear();
        if tab == Tab::Drums {
            console::insert("Note: This will only work if your MIDI file specifically uses a drum instrument.");
        }
        self.bump();
    }

    pub fn begin_capture(&self, slot: HotkeySlot) {
        self.state.lock().capturing = Some(slot);
        self.bump();
    }

    fn finish_capture(&self, slot: HotkeySlot, name: String) {
        let conflict = {
            let cfg = config::get().read();
            HotkeySlot::ALL
                .iter()
                .copied()
                .filter(|s| *s != slot)
                .find(|s| keys::normalize_hotkey(cfg.hotkeys.get(*s)) == name)
        };
        match conflict {
            Some(other) => alert(
                "Keybind Conflict",
                format!("This keybind is in use!\n{}: {}", other.config_name(), name),
            ),
            None => config::get().update(|c| c.hotkeys.set(slot, name)),
        }
        self.state.lock().capturing = None;
        self.bump();
    }

    /// Called on a worker thread for every physical key press.
    pub fn on_global_key(&self, vk: u32) {
        let Some(name) = keys::vk_to_name(vk) else { return };
        let (capturing, tab) = {
            let state = self.state.lock();
            (state.capturing, state.tab)
        };
        if let Some(slot) = capturing {
            self.finish_capture(slot, name);
            return;
        }
        let target = match tab {
            Some(Tab::Midi) => Target::Midi,
            Some(Tab::Drums) => Target::Drums,
            Some(Tab::Guitar) => Target::Guitar,
            _ => return,
        };
        let slot = {
            let cfg = config::get().read();
            HotkeySlot::ALL
                .iter()
                .copied()
                .find(|s| keys::normalize_hotkey(cfg.hotkeys.get(*s)) == name)
        };
        match slot {
            Some(HotkeySlot::Play) => self.start(target),
            Some(HotkeySlot::Pause) => self.pause(target),
            Some(HotkeySlot::Stop) => self.stop(target),
            Some(HotkeySlot::SpeedUp) => self.step_speed(target, false),
            Some(HotkeySlot::SlowDown) => self.step_speed(target, true),
            None => {}
        }
        self.bump();
    }

    pub fn shutdown(&self) {
        for target in Target::ALL {
            self.player(target).stop();
        }
        self.live.stop();
        config::get().flush();
    }
}

/// Key presses from the global hook and from the app's own window go here.
static HOTKEY_TX: std::sync::OnceLock<crossbeam_channel::Sender<(u32, bool)>> = std::sync::OnceLock::new();

/// A key pressed while the app's own window has focus (`code` as from the global hook).
/// Needed where the global hook cannot see the app's window (Linux under Wayland);
/// a press that both paths report is handled once.
pub fn app_key(code: u32) {
    if let Some(tx) = HOTKEY_TX.get() {
        let _ = tx.send((code, true));
    }
}

/// Starts the global keyboard hook; key presses are handled on a worker thread so the
/// hook itself returns immediately.
pub fn start_hotkeys(core: Arc<Core>) {
    let (tx, rx) = crossbeam_channel::unbounded::<(u32, bool)>();
    let _ = HOTKEY_TX.set(tx.clone());
    std::thread::Builder::new()
        .name("hotkeys".into())
        .spawn(move || {
            // Last press per source (global hook, app window), to drop the duplicate.
            let mut last: [Option<(u32, std::time::Instant)>; 2] = [None, None];
            for (code, from_app) in rx {
                let other = last[!from_app as usize];
                last[from_app as usize] = Some((code, std::time::Instant::now()));
                if other.is_some_and(|(c, t)| c == code && t.elapsed() < std::time::Duration::from_millis(150)) {
                    last = [None, None];
                    continue;
                }
                // Alt+1 … Alt+9 load song slots (unless a hotkey is being recorded).
                if let Some(slot) = keys::alt_digit(code) {
                    if core.state.lock().capturing.is_none() {
                        slots::activate(&core, slot);
                        continue;
                    }
                }
                core.on_global_key(code & !keys::ALT_FLAG);
            }
        })
        .ok();
    keys::start_hook(move |vk| {
        let _ = tx.send((vk, false));
        false
    });
}
