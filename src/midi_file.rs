//! MIDI file loading. All tracks are merged into one time-ordered event list with
//! delta times already converted to seconds (tempo map applied), mirroring how
//! `mido.MidiFile` iterates a file. Parsing happens once per file, so playback
//! itself does no tick/tempo math.

use std::path::Path;
use std::sync::Arc;

use midly::{MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiEvent {
    NoteOn { channel: u8, note: u8, velocity: u8 },
    NoteOff { channel: u8, note: u8, velocity: u8 },
    Control { channel: u8, control: u8, value: u8 },
    /// The channel switches to another instrument.
    Program { channel: u8, program: u8 },
    /// Meta / sysex / other messages only contribute timing.
    Other,
}

impl MidiEvent {
    pub fn is_meta(&self) -> bool {
        matches!(self, MidiEvent::Other | MidiEvent::Program { .. })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TimedEvent {
    /// Seconds since the previous event (at 100% speed).
    pub delta: f64,
    pub event: MidiEvent,
}

#[derive(Debug)]
pub struct MidiSong {
    pub events: Vec<TimedEvent>,
    /// Total length in seconds.
    pub length: f64,
}

pub fn load(path: impl AsRef<Path>) -> anyhow::Result<Arc<MidiSong>> {
    let bytes = std::fs::read(path.as_ref())?;
    parse(&bytes).map(Arc::new)
}

pub fn parse(bytes: &[u8]) -> anyhow::Result<MidiSong> {
    let smf = Smf::parse(bytes).map_err(|e| anyhow::anyhow!("invalid MIDI file: {e}"))?;

    // (absolute tick, track index, index in track, kind)
    let mut merged: Vec<(u64, usize, usize, TrackEventKind)> = Vec::new();
    for (track_idx, track) in smf.tracks.iter().enumerate() {
        let mut tick: u64 = 0;
        for (i, ev) in track.iter().enumerate() {
            tick += ev.delta.as_int() as u64;
            merged.push((tick, track_idx, i, ev.kind));
        }
    }
    // Stable sort keeps file order for simultaneous events (same as mido's merge).
    merged.sort_by_key(|&(tick, ..)| tick);

    let mut tempo: f64 = 500_000.0; // microseconds per beat
    let seconds_per_tick = |tempo: f64| -> f64 {
        match smf.header.timing {
            Timing::Metrical(tpb) => tempo / 1_000_000.0 / (tpb.as_int().max(1) as f64),
            Timing::Timecode(fps, sub) => 1.0 / (fps.as_f32() as f64 * sub.max(1) as f64),
        }
    };

    let mut events = Vec::with_capacity(merged.len());
    let mut last_tick = 0u64;
    let mut length = 0.0;
    for (tick, _, _, kind) in merged {
        let delta = (tick - last_tick) as f64 * seconds_per_tick(tempo);
        last_tick = tick;
        length += delta;
        let event = match kind {
            TrackEventKind::Midi { channel, message } => {
                let channel = channel.as_int();
                match message {
                    MidiMessage::NoteOn { key, vel } => MidiEvent::NoteOn {
                        channel,
                        note: key.as_int(),
                        velocity: vel.as_int(),
                    },
                    MidiMessage::NoteOff { key, vel } => MidiEvent::NoteOff {
                        channel,
                        note: key.as_int(),
                        velocity: vel.as_int(),
                    },
                    MidiMessage::Controller { controller, value } => MidiEvent::Control {
                        channel,
                        control: controller.as_int(),
                        value: value.as_int(),
                    },
                    MidiMessage::ProgramChange { program } => MidiEvent::Program { channel, program: program.as_int() },
                    _ => MidiEvent::Other,
                }
            }
            TrackEventKind::Meta(MetaMessage::Tempo(t)) => {
                tempo = t.as_int() as f64;
                MidiEvent::Other
            }
            _ => MidiEvent::Other,
        };
        events.push(TimedEvent { delta, event });
    }

    Ok(MidiSong { events, length })
}

/// One note for the picture of a song: when it sounds (0..1 of the song) and how high.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteSpan {
    pub start: f32,
    pub end: f32,
    pub note: u8,
}

/// General MIDI drums are on channel 10 (counted from 0 here).
const DRUM_CHANNEL: u8 = 9;

/// General MIDI guitars, from nylon to harmonics (counted from 0).
const GUITAR_PROGRAMS: std::ops::RangeInclusive<u8> = 24..=31;

/// The part of a song for the guitar, with the same timing, and whether the song has guitar
/// tracks. Without any, the guitar plays every note except the drums.
pub fn guitar_part(song: &MidiSong) -> (MidiSong, bool) {
    let pick = |all: bool| {
        let mut guitar = [all; 16];
        // Notes to end, also when the channel has switched to another instrument by then.
        let mut open = std::collections::HashSet::new();
        let mut found = false;
        let events = song
            .events
            .iter()
            .map(|ev| {
                let keep = match ev.event {
                    MidiEvent::Program { channel, program } => {
                        guitar[channel as usize & 15] = all || GUITAR_PROGRAMS.contains(&program);
                        false
                    }
                    MidiEvent::NoteOn { channel, note, velocity } if velocity > 0 => {
                        let keep = channel != DRUM_CHANNEL && guitar[channel as usize & 15];
                        if keep {
                            open.insert((channel, note));
                        }
                        found |= keep;
                        keep
                    }
                    MidiEvent::NoteOn { channel, note, .. } | MidiEvent::NoteOff { channel, note, .. } => open.remove(&(channel, note)),
                    _ => false,
                };
                TimedEvent { delta: ev.delta, event: if keep { ev.event } else { MidiEvent::Other } }
            })
            .collect();
        (MidiSong { events, length: song.length }, found)
    };
    let (part, found) = pick(false);
    if found { (part, true) } else { (pick(true).0, false) }
}

/// Every note of the song, either the melodic ones or the drums.
pub fn note_spans(song: &MidiSong, drums: bool) -> Vec<NoteSpan> {
    if song.length <= 0.0 {
        return Vec::new();
    }
    let mut spans: Vec<NoteSpan> = Vec::new();
    let mut open: std::collections::HashMap<(u8, u8), usize> = std::collections::HashMap::new();
    let mut now = 0.0;
    for ev in &song.events {
        now += ev.delta;
        let at = (now / song.length) as f32;
        match ev.event {
            MidiEvent::NoteOn { channel, note, velocity } if velocity > 0 && (channel == DRUM_CHANNEL) == drums => {
                open.insert((channel, note), spans.len());
                spans.push(NoteSpan { start: at, end: at, note });
            }
            MidiEvent::NoteOn { channel, note, .. } | MidiEvent::NoteOff { channel, note, .. } => {
                if let Some(i) = open.remove(&(channel, note)) {
                    spans[i].end = at;
                }
            }
            _ => {}
        }
    }
    spans
}

/// Formats seconds as `M:SS`, or `H:MM:SS` from one hour on.
pub fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time() {
        assert_eq!(format_time(58.9), "0:58");
        assert_eq!(format_time(174.0), "2:54");
        assert_eq!(format_time(3725.0), "1:02:05");
    }

    #[test]
    fn splits_notes_and_drums() {
        let on = |delta, channel, note, velocity| TimedEvent { delta, event: MidiEvent::NoteOn { channel, note, velocity } };
        // A note on with velocity 0 ends the note.
        let song = MidiSong { events: vec![on(0.0, 0, 60, 90), on(1.0, 9, 36, 90), on(1.0, 0, 60, 0), on(2.0, 9, 36, 0)], length: 4.0 };
        assert_eq!(note_spans(&song, false), vec![NoteSpan { start: 0.0, end: 0.5, note: 60 }]);
        assert_eq!(note_spans(&song, true), vec![NoteSpan { start: 0.25, end: 1.0, note: 36 }]);
    }

    #[test]
    fn finds_the_guitar_part() {
        let ev = |delta, event| TimedEvent { delta, event };
        let on = |channel, note| MidiEvent::NoteOn { channel, note, velocity: 90 };
        let off = |channel, note| MidiEvent::NoteOff { channel, note, velocity: 0 };
        let song = |program| MidiSong {
            events: vec![
                ev(0.0, MidiEvent::Program { channel: 1, program }),
                ev(0.0, on(0, 60)),
                ev(0.0, on(1, 45)),
                ev(0.0, on(9, 36)),
                // The note still ends after the channel became a piano.
                ev(1.0, MidiEvent::Program { channel: 1, program: 0 }),
                ev(1.0, off(1, 45)),
                ev(1.0, on(1, 50)),
                ev(1.0, off(0, 60)),
            ],
            length: 4.0,
        };
        let notes = |s: &MidiSong| s.events.iter().filter(|e| !e.event.is_meta()).map(|e| e.event).collect::<Vec<_>>();

        let (part, has_guitar) = guitar_part(&song(27));
        assert!(has_guitar);
        assert_eq!(notes(&part), vec![on(1, 45), off(1, 45)]);
        assert_eq!(part.events.iter().map(|e| e.delta).sum::<f64>(), 4.0);

        let (part, has_guitar) = guitar_part(&song(0));
        assert!(!has_guitar);
        assert_eq!(notes(&part), vec![on(0, 60), on(1, 45), off(1, 45), on(1, 50), off(0, 60)]);
    }
}
