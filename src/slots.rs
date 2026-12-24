//! Song slots: up to nine songs (from the MIDI Hub or this computer) bound to Alt+1 … Alt+9, stored in
//! `Documents/nanoMIDIPlayer/songSlots.json`. Pressing the hotkey (globally, also
//! while a game is focused) loads that song into the MIDI Player.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::console;
use crate::core::{Core, Target};
use crate::{config, hub};

pub const SLOT_COUNT: usize = 9;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SlotSong {
    /// [`hub::HubMidi::key`] of the song, or the path of a file on this computer.
    pub key: String,
    pub name: String,
    /// Name of the download; empty for a file on this computer.
    pub midi_filename: String,
    /// A file on this computer that is not a download.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl SlotSong {
    /// `None` when the song has no MIDI file.
    pub fn from_hub(song: &hub::HubMidi) -> Option<Self> {
        let file = song.midi_filename.clone().filter(|f| !f.is_empty())?;
        Some(Self { key: song.key(), name: song.name.clone(), midi_filename: file, path: None })
    }

    /// A song from the list of a player. Downloads are kept by name, not by path: they can
    /// be deleted to save space and are then downloaded again.
    pub fn from_file(path: &str, hub: &hub::Hub) -> Self {
        let part = |p: Option<&std::ffi::OsStr>| p.map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = part(Path::new(path).file_stem());
        if !Core::removal_deletes_file(path) {
            return Self { key: path.to_string(), name, midi_filename: String::new(), path: Some(path.to_string()) };
        }
        let file = part(Path::new(path).file_name());
        hub.by_file_name(&file)
            .and_then(Self::from_hub)
            .unwrap_or_else(|| Self { key: file.clone(), name, midi_filename: file, path: None })
    }

    /// The file to play, downloaded if needed.
    fn fetch(&self) -> anyhow::Result<PathBuf> {
        match &self.path {
            Some(path) if Path::new(path).is_file() => Ok(path.into()),
            Some(path) => anyhow::bail!("{path} does not exist anymore"),
            None => hub::download_midi(&self.midi_filename),
        }
    }
}

type Slots = [Option<SlotSong>; SLOT_COUNT];

fn store() -> &'static Mutex<Slots> {
    static SLOTS: OnceLock<Mutex<Slots>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(load()))
}

fn path() -> std::path::PathBuf {
    config::base_dir().join("songSlots.json")
}

fn load() -> Slots {
    let list: Vec<Option<SlotSong>> = std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    std::array::from_fn(|i| list.get(i).cloned().flatten())
}

fn save(slots: &Slots) {
    if let Ok(bytes) = serde_json::to_vec_pretty(slots) {
        let _ = std::fs::write(path(), bytes);
    }
}

pub fn get(slot: usize) -> Option<SlotSong> {
    store().lock().get(slot).cloned().flatten()
}

/// Slot index (0-based) the song with `key` is assigned to, if any.
pub fn slot_of(key: &str) -> Option<usize> {
    store().lock().iter().position(|s| s.as_ref().is_some_and(|s| s.key == key))
}

/// Puts `song` into `slot`, removing it from any other slot it was in.
pub fn assign(slot: usize, song: SlotSong) {
    let mut slots = store().lock();
    for s in slots.iter_mut() {
        if s.as_ref().is_some_and(|s| s.key == song.key) {
            *s = None;
        }
    }
    slots[slot] = Some(song);
    save(&slots);
}

pub fn clear(slot: usize) {
    let mut slots = store().lock();
    if let Some(s) = slots.get_mut(slot) {
        *s = None;
    }
    save(&slots);
}

/// Alt+<n>: stops the MIDI Player and loads the slot's song (downloaded if needed).
pub fn activate(core: &Arc<Core>, slot: usize) {
    let Some(song) = get(slot) else {
        console::insert(format!("Alt+{}: no song assigned (add one under Settings > Hotkeys)", slot + 1));
        return;
    };
    core.stop(Target::Midi);
    let core = core.clone();
    std::thread::spawn(move || match song.fetch() {
        Ok(path) => {
            core.use_file(Target::Midi, &path);
            console::log(format!("Slot {}:", slot + 1));
            console::insert(song.name);
        }
        Err(e) => {
            console::insert(format!("Slot {} failed: {e}", slot + 1));
            console::toast(format!("Couldn't load {}", song.name));
        }
    });
}
