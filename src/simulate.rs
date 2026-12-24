//! MIDI → QWERTY translation. Piano and drums are ported 1:1 from the original
//! `simulateKey` / `parseMidi` logic but with all lookups precomputed into arrays; the
//! guitar is new in this fork.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::config::{self, DrumsConfig, GuitarConfig, GuitarLayout, MidiPlayerConfig, MidiToQwertyConfig, PianoMap};
use crate::console;
use crate::keys::{Backend, Key, KeySender};
use crate::midi_file::MidiEvent;
use crate::scheduler;

const SHIFTED_SYMBOLS: &[char] = &['!', '@', '$', '%', '^', '*', '('];

/// One key less is held down; never below zero.
fn count_down(count: &AtomicI64) {
    let mut now = count.load(Ordering::Relaxed);
    while now > 0 {
        match count.compare_exchange_weak(now, now - 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return,
            Err(other) => now = other,
        }
    }
}

fn note_table(map: &std::collections::BTreeMap<String, String>) -> [Option<char>; 128] {
    let mut table = [None; 128];
    for (k, v) in map {
        if let (Ok(n), Some(c)) = (k.trim().parse::<usize>(), v.chars().next()) {
            if n < 128 {
                table[n] = Some(c);
            }
        }
    }
    table
}

pub struct PianoSettings {
    pub backend: Backend,
    pub velocity: bool,
    pub sustain: bool,
    pub no_doubles: bool,
    /// When false only the 61-key map is used (MIDI Player "88 Keys" toggle).
    pub use_88: bool,
    pub sustain_cutoff: f64,
    pub hold: Option<Duration>,
    pub finger_limit: Option<i64>,
    pub offset: i64,
    pub map61: [Option<char>; 128],
    pub low: [Option<char>; 128],
    pub high: [Option<char>; 128],
    pub velocity_thresholds: Vec<(i64, char)>,
}

impl PianoSettings {
    fn from_map(map: &PianoMap) -> ([Option<char>; 128], [Option<char>; 128], [Option<char>; 128], Vec<(i64, char)>) {
        let mut thresholds: Vec<(i64, char)> = map
            .velocity_map
            .iter()
            .filter_map(|(k, v)| Some((k.trim().parse().ok()?, v.chars().next()?)))
            .collect();
        thresholds.sort_by_key(|t| t.0);
        (
            note_table(&map.key_map_61),
            note_table(&map.key_map_88.low_notes),
            note_table(&map.key_map_88.high_notes),
            thresholds,
        )
    }

    pub fn for_player(c: &MidiPlayerConfig) -> Self {
        let (map61, low, high, velocity_thresholds) = Self::from_map(&c.piano_map);
        Self {
            backend: Backend::from_name(&c.input_module),
            velocity: c.velocity,
            sustain: c.sustain,
            no_doubles: c.no_doubles,
            use_88: c.keys_88,
            sustain_cutoff: c.sustain_cutoff,
            hold: c
                .custom_hold_length
                .enabled
                .then(|| Duration::from_secs_f64(c.custom_hold_length.note_length.max(0.0))),
            finger_limit: (c.finger_limit <= 10).then_some(c.finger_limit),
            offset: c.pitch_offset + c.transpose_offset,
            map61,
            low,
            high,
            velocity_thresholds,
        }
    }

    pub fn for_live(c: &MidiToQwertyConfig) -> Self {
        let (map61, low, high, velocity_thresholds) = Self::from_map(&c.piano_map);
        Self {
            backend: Backend::from_name(&c.input_module),
            velocity: c.velocity,
            sustain: c.sustain,
            no_doubles: c.no_doubles,
            // The original live translator always used the full 88-key maps.
            use_88: true,
            sustain_cutoff: c.sustain_cutoff,
            hold: c
                .custom_hold_length
                .enabled
                .then(|| Duration::from_secs_f64(c.custom_hold_length.note_length.max(0.0))),
            finger_limit: None,
            offset: 0,
            map61,
            low,
            high,
            velocity_thresholds,
        }
    }

    /// Same (slightly unusual) binary search as the original `findVelocityKey`.
    fn velocity_key(&self, velocity: u8) -> Option<char> {
        let t = &self.velocity_thresholds;
        if t.is_empty() {
            return None;
        }
        let (mut min, mut max) = (0i64, t.len() as i64 - 1);
        let mut index = 0i64;
        while min <= max {
            index = (min + max) / 2;
            if index == 0 || index == t.len() as i64 - 1 {
                break;
            }
            if t[index as usize].0 < velocity as i64 {
                min = index + 1;
            } else {
                max = index - 1;
            }
        }
        Some(t[index as usize].1)
    }
}

/// Where the settings come from; they are re-derived whenever the config changes.
#[derive(Clone, Copy)]
pub enum PianoSource {
    Player,
    Live,
}

pub struct PianoSim {
    pub sender: Arc<KeySender>,
    source: PianoSource,
    settings: PianoSettings,
    generation: u64,
    held_count: Arc<AtomicI64>,
    pub sustain_active: bool,
    group: u32,
}

impl PianoSim {
    pub fn new(source: PianoSource, sender: Arc<KeySender>, group: u32) -> Self {
        let (settings, generation) = Self::load(source);
        Self {
            sender,
            source,
            settings,
            generation,
            held_count: Arc::new(AtomicI64::new(0)),
            sustain_active: false,
            group,
        }
    }

    fn load(source: PianoSource) -> (PianoSettings, u64) {
        let store = config::get();
        let generation = store.generation();
        let cfg = store.read();
        let settings = match source {
            PianoSource::Player => PianoSettings::for_player(&cfg.midi_player),
            PianoSource::Live => PianoSettings::for_live(&cfg.midi_to_qwerty),
        };
        (settings, generation)
    }

    /// Picks up config changes made while playing (toggles, sliders, transposition).
    pub fn refresh(&mut self) {
        if config::get().generation() != self.generation {
            let (settings, generation) = Self::load(self.source);
            self.settings = settings;
            self.generation = generation;
        }
    }

    pub fn backend(&self) -> Backend {
        self.settings.backend
    }

    fn press(&self, key: Key) {
        self.sender.press(key, self.settings.backend);
    }

    fn release(&self, key: Key) {
        self.sender.release(key, self.settings.backend);
    }

    fn press_and_maybe_release(&self, c: char) {
        if let Some(limit) = self.settings.finger_limit {
            if self.held_count.load(Ordering::Relaxed) >= limit {
                console::log(format!("Finger limit ({limit}) reached, skipping note"));
                return;
            }
        }
        self.held_count.fetch_add(1, Ordering::Relaxed);
        let key = Key::Char(c);
        self.press(key);
        if let Some(hold) = self.settings.hold {
            let sender = self.sender.clone();
            let backend = self.settings.backend;
            let count = self.held_count.clone();
            scheduler::schedule(self.group, hold, move || {
                sender.release(key, backend);
                count_down(&count);
            });
        }
    }

    fn lookup(&self, note: i64) -> Option<char> {
        if !(0..128).contains(&note) {
            return None;
        }
        let n = note as usize;
        let s = &self.settings;
        s.map61[n].or_else(|| if s.use_88 { s.low[n].or(s.high[n]) } else { None })
    }

    /// Returns the (possibly transposed) note that was simulated, if any.
    pub fn simulate_key(&self, on: bool, note: u8, velocity: u8) -> Option<i64> {
        let note = note as i64 + self.settings.offset;
        let Some(key) = self.lookup(note) else {
            console::log(format!("out of range: {note}"));
            return None;
        };
        let lower = key.to_ascii_lowercase();
        let in_61 = (36..=96).contains(&note);
        let symbol = SHIFTED_SYMBOLS.contains(&key);
        let base_of_symbol = || self.settings.map61[(note - 1).clamp(0, 127) as usize];

        if on {
            if self.settings.velocity {
                if let Some(vk) = self.settings.velocity_key(velocity) {
                    self.press(Key::Alt);
                    self.press(Key::Char(vk));
                    self.release(Key::Char(vk));
                    self.release(Key::Alt);
                }
            }
            if in_61 {
                if self.settings.no_doubles {
                    if symbol {
                        if let Some(b) = base_of_symbol() {
                            self.release(Key::Char(b));
                        }
                    } else {
                        self.release(Key::Char(lower));
                    }
                }
                if symbol {
                    if let Some(b) = base_of_symbol() {
                        self.press(Key::Shift);
                        self.press_and_maybe_release(b);
                        self.release(Key::Shift);
                    }
                } else if key.is_uppercase() {
                    self.press(Key::Shift);
                    self.press_and_maybe_release(lower);
                    self.release(Key::Shift);
                } else {
                    self.press_and_maybe_release(key);
                }
            } else {
                self.release(Key::Char(lower));
                self.press(Key::Ctrl);
                self.press_and_maybe_release(lower);
                self.release(Key::Ctrl);
            }
        } else {
            if in_61 && symbol {
                if let Some(b) = base_of_symbol() {
                    self.release(Key::Char(b));
                }
            } else {
                self.release(Key::Char(lower));
            }
            count_down(&self.held_count);
        }
        Some(note)
    }

    /// Handles one MIDI message (notes + sustain pedal).
    pub fn handle(&mut self, event: MidiEvent) -> Option<(bool, i64, u8)> {
        match event {
            MidiEvent::Control { control: 64, value, .. } if self.settings.sustain => {
                let value = value as f64;
                if !self.sustain_active && value > self.settings.sustain_cutoff {
                    self.sustain_active = true;
                    self.press(Key::Space);
                } else if self.sustain_active && value < self.settings.sustain_cutoff {
                    self.sustain_active = false;
                    self.release(Key::Space);
                }
                None
            }
            MidiEvent::NoteOn { note, velocity, .. } if velocity > 0 => {
                self.simulate_key(true, note, velocity).map(|n| (true, n, velocity))
            }
            MidiEvent::NoteOn { note, .. } | MidiEvent::NoteOff { note, .. } => {
                self.simulate_key(false, note, 0).map(|n| (false, n, 0))
            }
            _ => None,
        }
    }

    pub fn release_all(&mut self) {
        scheduler::clear(self.group);
        self.sender.release_all(self.settings.backend);
        if self.sustain_active {
            self.sustain_active = false;
        }
        self.held_count.store(0, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Drums
// ---------------------------------------------------------------------------

/// General-MIDI drum note → config key name (same table as the original).
const DRUM_NOTES: &[(u8, &str)] = &[
    (42, "closed_Hi-Hat"),
    (44, "closed_Hi-Hat2"),
    (46, "open_Hi-Hat"),
    (48, "tom1"),
    (50, "tom1_2"),
    (60, "tom"),
    (62, "tom2_2"),
    (49, "rightCrash"),
    (55, "leftCrash"),
    (38, "snare"),
    (40, "snare2"),
    (37, "snareSide"),
    (35, "kick"),
    (36, "kick2"),
    (51, "ride"),
    (53, "rideBell"),
    (39, "cowbell"),
    (52, "crashChina"),
    (57, "splashCrash"),
    (45, "lowTom"),
    (47, "lowMidTom"),
];

pub struct DrumSettings {
    pub backend: Backend,
    pub hold: Option<Duration>,
    pub finger_limit: Option<i64>,
    pub map: [Option<char>; 128],
}

impl DrumSettings {
    pub fn from_config(c: &DrumsConfig) -> Self {
        let mut map = [None; 128];
        for (note, name) in DRUM_NOTES {
            if let Some(c) = c.drums_map.get(*name).and_then(|k| k.chars().next()) {
                map[*note as usize] = Some(c.to_ascii_lowercase());
            }
        }
        Self {
            backend: Backend::from_name(&c.input_module),
            hold: c
                .custom_hold_length
                .enabled
                .then(|| Duration::from_secs_f64(c.custom_hold_length.note_length.max(0.0))),
            finger_limit: (c.finger_limit <= 10).then_some(c.finger_limit),
            map,
        }
    }
}

pub struct DrumSim {
    pub sender: Arc<KeySender>,
    settings: DrumSettings,
    generation: u64,
    held_count: Arc<AtomicI64>,
    group: u32,
}

impl DrumSim {
    pub fn new(sender: Arc<KeySender>, group: u32) -> Self {
        let store = config::get();
        Self {
            sender,
            generation: store.generation(),
            settings: DrumSettings::from_config(&store.read().drums),
            held_count: Arc::new(AtomicI64::new(0)),
            group,
        }
    }

    pub fn refresh(&mut self) {
        let store = config::get();
        if store.generation() != self.generation {
            self.generation = store.generation();
            self.settings = DrumSettings::from_config(&store.read().drums);
        }
    }

    pub fn backend(&self) -> Backend {
        self.settings.backend
    }

    pub fn handle(&mut self, event: MidiEvent) {
        match event {
            MidiEvent::NoteOn { note, velocity, .. } if velocity > 0 => {
                let Some(c) = self.settings.map[note as usize] else { return };
                if let Some(limit) = self.settings.finger_limit {
                    if self.held_count.load(Ordering::Relaxed) >= limit {
                        console::log(format!("Finger limit ({limit}) reached, skipping drum hit"));
                        return;
                    }
                }
                self.held_count.fetch_add(1, Ordering::Relaxed);
                let key = Key::Char(c);
                self.sender.press(key, self.settings.backend);
                if let Some(hold) = self.settings.hold {
                    let sender = self.sender.clone();
                    let backend = self.settings.backend;
                    let count = self.held_count.clone();
                    scheduler::schedule(self.group, hold, move || {
                        sender.release(key, backend);
                        count_down(&count);
                    });
                }
            }
            MidiEvent::NoteOn { note, .. } | MidiEvent::NoteOff { note, .. } => {
                let Some(c) = self.settings.map[note as usize] else { return };
                self.sender.release(Key::Char(c), self.settings.backend);
                count_down(&self.held_count);
            }
            _ => {}
        }
    }

    pub fn release_all(&mut self) {
        scheduler::clear(self.group);
        self.sender.release_all(self.settings.backend);
        self.held_count.store(0, Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Guitar
// ---------------------------------------------------------------------------

/// Doubled guitar tracks hit the same key almost at once: closer hits count as one.
const DOUBLE_HIT: Duration = Duration::from_millis(15);

/// Splits a key from the map into the key itself and whether Shift is held for it.
fn split_shift(c: char) -> (char, bool) {
    const SYMBOLS: &str = "!@#$%^&*()";
    match SYMBOLS.find(c) {
        Some(i) => (b"1234567890"[i] as char, true),
        None => (c.to_ascii_lowercase(), c.is_ascii_uppercase()),
    }
}

pub struct GuitarSettings {
    backend: Backend,
    hold: Option<Duration>,
    finger_limit: Option<i64>,
    offset: i64,
    map: [Option<char>; 128],
}

impl GuitarSettings {
    pub fn from_config(c: &GuitarConfig) -> Self {
        Self {
            backend: Backend::from_name(&c.input_module),
            hold: c
                .custom_hold_length
                .enabled
                .then(|| Duration::from_secs_f64(c.custom_hold_length.note_length.max(0.0))),
            finger_limit: (c.finger_limit <= 10).then_some(c.finger_limit),
            offset: c.pitch_offset + c.transpose_offset,
            map: note_table(match c.key_layout {
                GuitarLayout::Piano => &c.guitar_map.piano,
                GuitarLayout::Strings => &c.guitar_map.strings,
            }),
        }
    }

    /// Key for a note. Notes a guitar doesn't have move by octaves until they fit.
    fn key(&self, note: u8) -> Option<(char, bool)> {
        let low = self.map.iter().position(Option::is_some)? as i64;
        let high = self.map.iter().rposition(Option::is_some)? as i64;
        let mut n = note as i64 + self.offset;
        while n < low {
            n += 12;
        }
        while n > high {
            n -= 12;
        }
        self.map.get(usize::try_from(n).ok()?).copied().flatten().map(split_shift)
    }
}

/// The note that holds a key down.
struct HeldKey {
    channel: u8,
    note: u8,
    since: Instant,
}

pub struct GuitarSim {
    sender: Arc<KeySender>,
    settings: GuitarSettings,
    generation: u64,
    held: Arc<Mutex<HashMap<char, HeldKey>>>,
    group: u32,
}

impl GuitarSim {
    pub fn new(sender: Arc<KeySender>, group: u32) -> Self {
        let store = config::get();
        Self {
            sender,
            generation: store.generation(),
            settings: GuitarSettings::from_config(&store.read().guitar),
            held: Default::default(),
            group,
        }
    }

    pub fn refresh(&mut self) {
        let store = config::get();
        if store.generation() != self.generation {
            let new = GuitarSettings::from_config(&store.read().guitar);
            // Other keys from now on: let go of the old ones first.
            if new.map != self.settings.map || new.offset != self.settings.offset || new.backend != self.settings.backend {
                self.release_all();
            }
            self.generation = store.generation();
            self.settings = new;
        }
    }

    pub fn handle(&mut self, event: MidiEvent) {
        match event {
            MidiEvent::NoteOn { channel, note, velocity } if velocity > 0 => self.press(channel, note),
            MidiEvent::NoteOn { channel, note, .. } | MidiEvent::NoteOff { channel, note, .. } => {
                let mut held = self.held.lock();
                let key = held.iter().find(|(_, h)| h.note == note && h.channel == channel).map(|(c, _)| *c);
                if let Some(c) = key {
                    held.remove(&c);
                    self.sender.release(Key::Char(c), self.settings.backend);
                }
            }
            _ => {}
        }
    }

    fn press(&self, channel: u8, note: u8) {
        let Some((c, shift)) = self.settings.key(note) else {
            console::log(format!("out of range: {note}"));
            return;
        };
        let backend = self.settings.backend;
        let key = Key::Char(c);
        let since = Instant::now();
        {
            let mut held = self.held.lock();
            match held.get(&c) {
                Some(h) if since.duration_since(h.since) < DOUBLE_HIT => return,
                // Plucked again while it still sounds.
                Some(_) => self.sender.release(key, backend),
                None => {
                    if let Some(limit) = self.settings.finger_limit.filter(|l| held.len() as i64 >= *l) {
                        console::log(format!("Finger limit ({limit}) reached, skipping note"));
                        return;
                    }
                }
            }
            held.insert(c, HeldKey { channel, note, since });
            if shift {
                self.sender.press(Key::Shift, backend);
            }
            self.sender.press(key, backend);
            if shift {
                self.sender.release(Key::Shift, backend);
            }
        }
        if let Some(hold) = self.settings.hold {
            let (sender, held) = (self.sender.clone(), self.held.clone());
            scheduler::schedule(self.group, hold, move || {
                let mut held = held.lock();
                // Another note may have taken the key by now.
                if held.get(&c).is_some_and(|h| h.since == since) {
                    held.remove(&c);
                    sender.release(key, backend);
                }
            });
        }
    }

    pub fn release_all(&mut self) {
        scheduler::clear(self.group);
        self.held.lock().clear();
        self.sender.release_all(self.settings.backend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guitar(layout: GuitarLayout) -> GuitarSettings {
        let mut c = config::Config::defaults().guitar;
        c.key_layout = layout;
        GuitarSettings::from_config(&c)
    }

    #[test]
    fn guitar_keys_like_the_piano() {
        let g = guitar(GuitarLayout::Piano);
        assert_eq!(g.key(60), Some(('t', false)));
        assert_eq!(g.key(61), Some(('t', true)));
        assert_eq!(g.key(42), Some(('4', true)));
    }

    #[test]
    fn guitar_keys_per_string() {
        let g = guitar(GuitarLayout::Strings);
        // Open low E, A and D strings.
        assert_eq!((g.key(40), g.key(45), g.key(50)), (Some(('z', false)), Some(('a', false)), Some(('q', false))));
        // Open B string and the third fret of the high E string.
        assert_eq!((g.key(59), g.key(67)), (Some(('q', true)), Some(('3', true))));
    }

    #[test]
    fn guitar_holds_and_releases_keys() {
        let mut settings = guitar(GuitarLayout::Piano);
        settings.finger_limit = Some(2);
        let mut sim = GuitarSim { sender: KeySender::new(false), settings, generation: 0, held: Default::default(), group: 99 };
        let on = |channel, note| MidiEvent::NoteOn { channel, note, velocity: 90 };
        let off = |channel, note| MidiEvent::NoteOff { channel, note, velocity: 0 };
        let keys = |s: &str| s.chars().map(Key::Char).collect::<Vec<_>>();

        // 61 is Shift + t: Shift itself does not stay down.
        sim.handle(on(0, 61));
        sim.handle(on(0, 64));
        assert_eq!(sim.sender.held(), keys("tu"));
        // Two fingers are down already.
        sim.handle(on(0, 67));
        assert_eq!(sim.sender.held(), keys("tu"));
        // The end of a skipped note changes nothing, and a doubled track doesn't let go early.
        sim.handle(off(0, 67));
        sim.handle(on(1, 64));
        sim.handle(off(1, 64));
        assert_eq!(sim.sender.held(), keys("tu"));
        sim.handle(off(0, 61));
        assert_eq!(sim.sender.held(), keys("u"));
        sim.handle(on(0, 67));
        assert_eq!(sim.sender.held(), keys("ou"));
        sim.release_all();
        assert!(sim.sender.held().is_empty() && sim.held.lock().is_empty());
    }

    #[test]
    fn guitar_moves_notes_into_its_range() {
        for layout in [GuitarLayout::Piano, GuitarLayout::Strings] {
            let g = guitar(layout);
            assert!((0..128).all(|n| g.key(n).is_some()));
            assert_eq!(g.key(28), g.key(40));
        }
    }
}
