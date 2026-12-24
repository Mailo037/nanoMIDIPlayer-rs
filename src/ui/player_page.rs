//! "Play a song", "Play drums" and "Play guitar": the song with its picture and playback buttons on top,
//! below it how the song is played, the hotkeys and the log.

use gpui::prelude::*;
use gpui::{Context, Div, ElementId, FontWeight, MouseButton, Pixels, Stateful, Window, div, px};

use super::base::{OptionTile, file_name, song_name};
use super::icons::Icon;
use super::note_roll::{self, RollColors};
use super::palette::{Kind, Palette, shade};
use super::widgets::*;
use super::{Control, DropId, DropdownOptions, EntryId, MenuItem, RootView, SettingsSection};
use crate::config::{self, Config, GuitarLayout};
use crate::console;
use crate::core::{Core, FileList, Tab, Target};
use crate::midi_file::format_time;
use crate::net;
use crate::slots::SlotSong;

const PITCHES: [(&str, i64); 5] = [("Lowest", -24), ("Low", -12), ("Middle", 0), ("High", 12), ("Highest", 24)];
const KEYS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const SPEED_PRESETS: [f64; 7] = [25.0, 50.0, 75.0, 100.0, 125.0, 150.0, 200.0];
/// Finger limit that means "no limit" in the config.
const NO_LIMIT: i64 = 11;
const ROLL_H: f32 = 92.0;

fn section_of(target: Target) -> &'static str {
    match target {
        // Themes have no colors of their own for the guitar.
        Target::Midi | Target::Guitar => "MidiPlayer",
        Target::Drums => "DrumsMacro",
    }
}

impl RootView {
    fn player_of(&self, target: Target) -> std::sync::Arc<crate::player::Player> {
        self.core.player(target).clone()
    }

    fn files_of(&self, target: Target) -> FileList {
        let state = self.core.state.lock();
        match target {
            Target::Midi => state.midi.clone(),
            Target::Drums => state.drums.clone(),
            Target::Guitar => state.guitar.clone(),
        }
    }

    // ------------------------------------------------------------ right-click menus

    fn playback_menu(&self, target: Target) -> Vec<MenuItem> {
        let player = self.player_of(target);
        let running = player.is_running();
        let paused = player.is_paused();
        let has_file = self.core.current_file(target).is_some();
        let hk = config::get().read().hotkeys.clone();
        let speed = (player.speed() * 100.0).round();
        let loop_on = config::get().read().loop_song(target);
        let mut items = vec![
            if !running {
                MenuItem::new(Icon::Play, "Play", move |this, _, cx| {
                    this.core.start(target);
                    cx.notify();
                })
                .hint(hk.play.to_uppercase())
                .enabled(has_file)
            } else {
                MenuItem::new(if paused { Icon::Play } else { Icon::Pause }, if paused { "Resume" } else { "Pause" }, move |this, _, cx| {
                    this.core.pause(target);
                    cx.notify();
                })
                .hint(hk.pause.to_uppercase())
            },
            MenuItem::new(Icon::Restart, "Start again from the beginning", move |this, _, cx| {
                this.core.restart(target);
                cx.notify();
            })
            .enabled(has_file),
            MenuItem::new(Icon::Stop, "Stop", move |this, _, cx| {
                this.core.stop(target);
                cx.notify();
            })
            .hint(hk.stop.to_uppercase())
            .enabled(running),
            MenuItem::Separator,
            MenuItem::title("Speed"),
        ];
        for preset in SPEED_PRESETS {
            let label = if preset == 100.0 { "100% (normal)".to_string() } else { format!("{preset}%") };
            items.push(MenuItem::check(label, (speed - preset).abs() < 0.5, move |this, _, cx| {
                this.core.set_speed(target, preset);
                this.core.bump();
                cx.notify();
            }));
        }
        items.push(MenuItem::Separator);
        items.push(MenuItem::check("Repeat song", loop_on, move |this, _, cx| {
            config::get().update(|c| c.set_loop_song(target, !loop_on));
            this.core.bump();
            cx.notify();
        }));
        items.push(MenuItem::new(Icon::Sliders, "Player settings", |this, _, cx| this.show_settings(SettingsSection::Players, cx)));
        items
    }

    fn song_menu(&self, target: Target) -> Vec<MenuItem> {
        let files = self.files_of(target);
        let has = files.current.is_some();
        let path = files.current.unwrap_or_default();
        let deletes = has && Core::removal_deletes_file(&path);
        let count = files.files.len();
        let (p1, p2, p3) = (path.clone(), path.clone(), path);
        let mut items = vec![
            MenuItem::new(Icon::Play, "Play from the beginning", move |this, _, cx| {
                this.core.restart(target);
                cx.notify();
            })
            .enabled(has),
            MenuItem::new(Icon::Folder, "Open file", move |this, _, cx| {
                this.core.select_file(target);
                cx.notify();
            }),
        ];
        if target != Target::Drums {
            items.push(MenuItem::new(Icon::Search, "Find songs in the MIDI Hub", |this, _, cx| this.show_tab(Tab::Hub, cx)));
        }
        // The song hotkeys load into "Play a song".
        if target == Target::Midi {
            let song = has.then(|| SlotSong::from_file(&p1, &self.hub.lock()));
            items.push(MenuItem::Separator);
            items.extend(self.slot_items(song));
        }
        let remove_icon = if deletes { Icon::Trash } else { Icon::Close };
        items.extend([
            MenuItem::Separator,
            MenuItem::new(Icon::External, format!("Show in {}", net::FILE_MANAGER), move |_, _, _| net::reveal(std::path::Path::new(&p1))).enabled(has),
            MenuItem::new(Icon::Copy, "Copy file path", move |this, _, cx| this.copy_text(p2.clone(), "File path", cx)).enabled(has),
            MenuItem::Separator,
            MenuItem::new(remove_icon, if deletes { "Delete song" } else { "Remove from list" }, move |this, _, cx| {
                let path = p3.clone();
                if deletes {
                    let text = format!("{} will be deleted from your computer.", file_name(&path));
                    this.ask("Delete this song?", text, "Delete", move |this, _| this.core.remove_file(target, &path), cx);
                } else {
                    this.core.remove_file(target, &path);
                    cx.notify();
                }
            })
            .enabled(has)
            .danger(),
            MenuItem::new(Icon::Trash, "Clear the whole list", move |this, _, cx| this.ask_clear_list(target, cx))
                .hint(format!("{count} songs"))
                .enabled(count > 0)
                .danger(),
        ]);
        items
    }

    pub fn ask_clear_list(&mut self, target: Target, cx: &mut Context<Self>) {
        self.ask(
            "Clear the song list?",
            "The files stay on your computer.",
            "Clear list",
            move |this, _| {
                this.core.clear_list(target);
                console::toast("Song list cleared");
            },
            cx,
        );
    }

    // ------------------------------------------------------------------ the player

    /// Shown until there is a song.
    fn empty_player(&self, target: Target, p: &Palette, cx: &mut Context<Self>) -> Div {
        let open = self.action(p, format!("open-{target:?}"), Kind::Primary, Some(Icon::Folder), "Open file", true, cx, move |this, _, _| {
            this.core.select_file(target)
        });
        let mut buttons = div().flex().gap(px(8.)).pt(px(16.)).child(open);
        let hint = if target != Target::Drums {
            let hub = self.action(p, "open-hub", Kind::Neutral, Some(Icon::Search), "Find in the MIDI Hub", true, cx, |this, _, cx| this.show_tab(Tab::Hub, cx));
            buttons = buttons.child(hub);
            "Open a MIDI file from your computer or find one in the MIDI Hub."
        } else {
            "Open a MIDI file that has a drum track."
        };
        div()
            .rounded(px(R))
            .bg(p.s1)
            .px(px(20.))
            .py(px(56.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(text(&self.theme, "No song yet", 22.0, p.t1).font_weight(FontWeight::BOLD))
            .child(self.hint(p, hint))
            .child(buttons)
    }

    fn status_line(&self, target: Target, files: &FileList, use_device: bool) -> &'static str {
        let player = self.player_of(target);
        if !player.is_running() {
            if target == Target::Drums && !files.has_track {
                "This file has no drum track."
            } else if target == Target::Guitar && !files.has_track {
                "No guitar track in this song, so the guitar plays all notes."
            } else if use_device {
                "Press Play to send the notes to your MIDI device."
            } else {
                "Press Play, then click into your game."
            }
        } else if player.is_paused() {
            if self.core.auto_paused[target as usize].load(std::sync::atomic::Ordering::Acquire) {
                "Paused. Click back into your game to continue."
            } else {
                "Paused"
            }
        } else if use_device {
            "Playing on your MIDI device."
        } else {
            "Playing. Click into your game to send the keys there."
        }
    }

    fn song_header(&self, target: Target, p: &Palette, files: &FileList, width: f32, use_device: bool, cx: &mut Context<Self>) -> Div {
        let name = files.current.as_deref().map(song_name).unwrap_or_default();
        let names = files.files.iter().map(|f| song_name(f)).collect();
        let paths = files.files.clone();
        let id = match target {
            Target::Midi => DropId::MidiFile,
            Target::Drums => DropId::DrumsFile,
            Target::Guitar => DropId::GuitarFile,
        };
        let options = DropdownOptions { label: Some("Change song"), menu_width: 340.0, ..Default::default() };
        let songs = self.dropdown(id, options, name.clone(), names, p, cx, move |this, i, _, _| {
            if let Some(path) = paths.get(i) {
                this.core.switch_file(target, path.clone());
            }
        });
        let open = self.action(p, format!("open-{target:?}"), Kind::Neutral, Some(Icon::Folder), "", true, cx, move |this, _, _| {
            this.core.select_file(target)
        });
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .on_mouse_down(MouseButton::Right, Self::menu_trigger(cx, move |this| this.song_menu(target)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(text(&self.theme, ellipsize(&name, 23.0, width - 200.0), 22.0, p.t1).font_weight(FontWeight::BOLD).whitespace_nowrap())
                    .child(text(&self.theme, self.status_line(target, files, use_device), 13.0, p.t2)),
            )
            .child(songs)
            .child(self.tip(open, "Open a MIDI file"))
    }

    /// Picture of the song and timeline in one.
    fn timeline(&self, target: Target, p: &Palette, files: &FileList, cx: &mut Context<Self>) -> Stateful<Div> {
        let player = self.player_of(target);
        let running = player.is_running();
        let show_time = config::get().read().app_ui.timestamp;
        let scrubbing = self.scrub.filter(|(t, _)| *t == target).map(|(_, f)| f);
        let position = scrubbing.or_else(|| {
            let (at, len) = player.position();
            (running && show_time && len > 0.0).then(|| (at / len).clamp(0.0, 1.0) as f32)
        });
        let notes = files.notes.clone();
        let colors = RollColors { played: p.accent_soft, ahead: shade(p.bg, 0.27), playhead: p.t1 };
        let bounds_map = self.scrub_bounds.clone();
        let picture = gpui::canvas(
            move |b, _, _| {
                bounds_map.borrow_mut().insert(target, b);
            },
            move |b, _, window, _| note_roll::paint(&notes, position, &colors, b, window),
        );
        let el = div().id(ElementId::Name(format!("timeline-{target:?}").into())).w_full().h(px(ROLL_H)).child(picture.size_full());
        if !running {
            return self.tip(el, "Start the song to jump around in it");
        }
        let on_down = Self::handler(cx, move |this, x: Pixels, _, cx| {
            this.scrub = Some((target, 0.0));
            this.scrub_to(x);
            cx.notify();
        });
        el.cursor_pointer().on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            cx.stop_propagation();
            on_down(ev.position.x, window, cx)
        })
    }

    /// Position and length of the song.
    fn times(&self, target: Target, p: &Palette, length: f64) -> Div {
        let player = self.player_of(target);
        let (mut at, len) = if player.is_running() { player.position() } else { (0.0, length) };
        if let Some((_, frac)) = self.scrub.filter(|(t, _)| *t == target) {
            at = len * frac as f64;
        }
        let show = config::get().read().app_ui.timestamp;
        div()
            .flex()
            .justify_between()
            .child(text(&self.theme, if show { format_time(at) } else { String::new() }, 13.0, p.t1))
            .child(text(&self.theme, format_time(len), 13.0, p.t2))
    }

    /// One of the large playback buttons.
    fn big_button(&self, target: Target, id: &str, colors: ButtonColors, glyph: Icon, label: &'static str, key: &str, enabled: bool, on: ClickHandler) -> Stateful<Div> {
        button(
            &self.theme,
            ButtonSpec {
                id: format!("{id}-{target:?}").into(),
                label: label.into(),
                height: BIG_H,
                enabled,
                colors,
                icon: Some(glyph),
                key: (!key.is_empty()).then(|| key.to_uppercase()),
            },
            on,
        )
    }

    fn transport(&mut self, target: Target, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let player = self.player_of(target);
        let running = player.is_running();
        let hotkeys = config::get().read().hotkeys.clone();
        let (label, glyph, key) = if !running {
            ("Play", Icon::Play, &hotkeys.play)
        } else if player.is_paused() {
            ("Resume", Icon::Play, &hotkeys.pause)
        } else {
            ("Pause", Icon::Pause, &hotkeys.pause)
        };
        let neutral = p.button(Kind::Neutral);
        let run = |cx: &Context<Self>, f: fn(&Core, Target)| {
            Self::click(cx, move |this, _, cx| {
                f(&this.core, target);
                cx.notify();
            })
        };
        let play = self.big_button(target, "play", p.button(Kind::Primary), glyph, label, key, true, run(cx, |c, t| c.play_button(t)));
        let stop = self.big_button(target, "stop", neutral, Icon::Stop, "Stop", &hotkeys.stop, running, run(cx, |c, t| c.stop(t)));
        let restart = self.big_button(target, "restart", neutral, Icon::Restart, "", "", true, run(cx, |c, t| c.restart(t)));
        let open_menu = Self::handler(cx, move |this, pos: gpui::Point<Pixels>, _, cx| {
            let items = this.playback_menu(target);
            this.open_menu(pos, items);
            cx.notify();
        });
        let more = self.big_button(target, "more", neutral, Icon::More, "", "", true, Box::new(move |ev, window, cx| open_menu(ev.position(), window, cx)));
        let buttons = div()
            .flex()
            .gap(px(8.))
            .child(play)
            .child(stop)
            .child(self.tip(restart, "Start again from the beginning"))
            .child(self.tip(more, "Speed presets, repeat and more"));

        let speed = match target {
            Target::Midi => Control::MidiSpeed,
            Target::Drums => Control::DrumsSpeed,
            Target::Guitar => Control::GuitarSpeed,
        };
        let changed = (speed.get(&self.core) - 100.0).abs() > 0.5;
        let reset = self.action(p, format!("reset-{speed:?}"), Kind::Ghost, Some(Icon::Restart), "", true, cx, move |this, _, _| speed.reset(&this.core));
        let reset = self.tip(reset, "Back to normal speed");
        // The "speedup" slot of the original config slows down and "slowdown" speeds up.
        let keys = format!("{} slower, {} faster", hotkeys.speedup.to_uppercase(), hotkeys.slowdown.to_uppercase());
        let slider = self.tip(self.control_slider(speed, 116.0, p, cx), keys);
        let entry = self.entry(EntryId::Control(speed), 58.0, "", None, p, window, cx);
        div().flex().flex_wrap().items_center().justify_between().gap(px(12.)).child(buttons).child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(changed, |d| d.child(reset))
                .child(text(&self.theme, "Speed", 13.0, p.t2))
                .child(slider)
                .child(entry),
        )
    }

    // ------------------------------------------------------------------ options

    /// "Most keys at once": 1 to 10 or no limit.
    fn finger_select(&self, target: Target, p: &Palette, cx: &mut Context<Self>) -> Div {
        let limit = config::get().read().finger_limit(target);
        let name = |n: i64| match n {
            1 => "1 key".to_string(),
            2..NO_LIMIT => format!("{n} keys"),
            _ => "No limit".to_string(),
        };
        let id = match target {
            Target::Midi => DropId::MidiFingers,
            Target::Drums => DropId::DrumsFingers,
            Target::Guitar => DropId::GuitarFingers,
        };
        let names = (1..=NO_LIMIT).rev().map(name).collect();
        self.dropdown(id, DropdownOptions::default(), name(limit), names, p, cx, move |_, i, _, _| {
            let limit = NO_LIMIT - i as i64;
            config::get().update(|c| c.set_finger_limit(target, limit));
        })
    }

    fn octave_select(&self, id: DropId, offset: i64, p: &Palette, cx: &mut Context<Self>, set: fn(&mut Config, i64)) -> Div {
        let name = PITCHES.iter().find(|x| x.1 == offset).map_or("Middle", |x| x.0);
        let names = PITCHES.iter().map(|x| x.0.to_string()).collect();
        self.dropdown(id, DropdownOptions::default(), name.into(), names, p, cx, move |_, i, _, _| config::get().update(|c| set(c, PITCHES[i].1)))
    }

    fn key_select(&self, id: DropId, offset: i64, p: &Palette, cx: &mut Context<Self>, set: fn(&mut Config, i64)) -> Div {
        let name = KEYS.get(offset as usize).copied().unwrap_or("C");
        let names = KEYS.iter().map(|k| k.to_string()).collect();
        self.dropdown(id, DropdownOptions::default(), name.into(), names, p, cx, move |_, i, _, _| config::get().update(|c| set(c, i as i64)))
    }

    fn guitar_selects(&self, p: &Palette, width: f32, cx: &mut Context<Self>) -> Div {
        const LAYOUTS: [(&str, GuitarLayout); 2] = [("Like the piano", GuitarLayout::Piano), ("One row per string", GuitarLayout::Strings)];
        let cfg = config::get().read().guitar.clone();
        let layout = LAYOUTS.iter().find(|l| l.1 == cfg.key_layout).map_or("", |l| l.0);
        let layouts = LAYOUTS.iter().map(|l| l.0.to_string()).collect();
        let layout = self.dropdown(DropId::GuitarLayout, DropdownOptions::default(), layout.into(), layouts, p, cx, |_, i, _, _| {
            config::get().update(|c| c.guitar.key_layout = LAYOUTS[i].1)
        });
        let octave = self.octave_select(DropId::GuitarPitch, cfg.pitch_offset, p, cx, |c, v| c.guitar.pitch_offset = v);
        let key = self.key_select(DropId::GuitarKey, cfg.transpose_offset, p, cx, |c, v| c.guitar.transpose_offset = v);
        let fingers = self.finger_select(Target::Guitar, p, cx);
        self.columns(
            vec![
                self.labelled(p, "Keys in your game", layout),
                self.labelled(p, "Octave", octave),
                self.labelled(p, "Key", key),
                self.labelled(p, "Most keys at once", fingers),
            ],
            if width >= 600.0 { 4 } else { 2 },
        )
    }

    fn midi_selects(&self, p: &Palette, width: f32, cx: &mut Context<Self>) -> Div {
        let cfg = config::get().read().midi_player.clone();
        let pitch = self.octave_select(DropId::Pitch, cfg.pitch_offset, p, cx, |c, v| c.midi_player.pitch_offset = v);
        let key = self.key_select(DropId::Key, cfg.transpose_offset, p, cx, |c, v| c.midi_player.transpose_offset = v);

        const KEYBOARD: &str = "Keyboard";
        let (outputs, output) = {
            let st = self.core.state.lock();
            (st.outputs.clone(), st.output.clone())
        };
        let value = output.filter(|_| cfg.use_midi_output).unwrap_or_else(|| KEYBOARD.into());
        let mut names = vec![KEYBOARD.to_string()];
        names.extend(outputs.iter().cloned());
        let options = DropdownOptions { menu_width: 280.0, ..Default::default() };
        let output = self.dropdown(DropId::MidiOutput, options, value, names, p, cx, move |this, i, _, _| {
            this.core.set_midi_output(i.checked_sub(1).and_then(|i| outputs.get(i).cloned()))
        });

        let fingers = self.finger_select(Target::Midi, p, cx);
        self.columns(
            vec![
                self.labelled(p, "Octave", pitch),
                self.labelled(p, "Key", key),
                self.labelled(p, "Most keys at once", fingers),
                self.labelled(p, "Send notes to", output),
            ],
            if width >= 600.0 { 4 } else { 2 },
        )
    }

    pub fn player_page(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let section = section_of(target);
        let p = self.palette(section);
        let width = self.content_width(window);
        let cfg = config::get().read().clone();
        let files = self.files_of(target);
        let use_device = target == Target::Midi && cfg.midi_player.use_midi_output && self.core.state.lock().output.is_some();

        let player = if files.current.is_none() && !self.player_of(target).is_running() {
            self.empty_player(target, &p, cx)
        } else {
            div()
                .rounded(px(R))
                .bg(p.s1)
                .p(px(20.))
                .flex()
                .flex_col()
                .on_mouse_down(MouseButton::Right, Self::menu_trigger(cx, move |this| this.playback_menu(target)))
                .child(self.song_header(target, &p, &files, width - 40.0, use_device, cx))
                .child(div().pt(px(20.)).pb(px(8.)).child(self.timeline(target, &p, &files, cx)))
                .child(self.times(target, &p, files.length))
                .child(div().pt(px(16.)).child(self.transport(target, &p, window, cx)))
        };

        let tile = |id, label, hint, on, set| OptionTile { id, label, hint, on, set };
        let options = match target {
            Target::Midi => {
                let m = &cfg.midi_player;
                let tiles = vec![
                    tile("mp-sustain", "Hold pedal", "Holds Space with the song's pedal", m.sustain, |c, v| c.midi_player.sustain = v),
                    tile("mp-nodoubles", "No double presses", "Skips keys already held down", m.no_doubles, |c, v| c.midi_player.no_doubles = v),
                    tile("mp-velocity", "Loud and soft", "Alt + key, if your game supports it", m.velocity, |c, v| c.midi_player.velocity = v),
                    tile("mp-88", "Full 88 keys", "Ctrl + key for very low and high notes", m.keys_88, |c, v| c.midi_player.keys_88 = v),
                    tile("mp-loop", "Repeat song", "Starts again at the end", m.loop_song, |c, v| c.midi_player.loop_song = v),
                    tile("mp-mistakes", "Human mistakes", "Plays slightly off on purpose", m.random_fail.enabled, |c, v| c.midi_player.random_fail.enabled = v),
                ];
                let tiles = self.option_tiles(&p, width, tiles, cx);
                div().flex().flex_col().gap(px(16.)).child(tiles).child(self.midi_selects(&p, width, cx))
            }
            Target::Drums => {
                let d = &cfg.drums;
                let tiles = vec![
                    tile("dr-loop", "Repeat song", "Starts again at the end", d.loop_song, |c, v| c.drums.loop_song = v),
                    tile("dr-release", "Release on pause", "Lets go of all keys while paused", d.release_on_pause, |c, v| c.drums.release_on_pause = v),
                    tile("dr-mistakes", "Human mistakes", "Plays slightly off on purpose", d.random_fail.enabled, |c, v| c.drums.random_fail.enabled = v),
                ];
                let tiles = self.option_tiles(&p, width, tiles, cx);
                let fingers = self.finger_select(target, &p, cx);
                let fingers = self.labelled(&p, "Most keys at once", fingers);
                div().flex().flex_col().gap(px(16.)).child(tiles).child(self.columns(vec![fingers], if width >= 600.0 { 3 } else { 2 }))
            }
            Target::Guitar => {
                let g = &cfg.guitar;
                let tiles = vec![
                    tile("gt-loop", "Repeat song", "Starts again at the end", g.loop_song, |c, v| c.guitar.loop_song = v),
                    tile("gt-release", "Release on pause", "Lets go of all keys while paused", g.release_on_pause, |c, v| c.guitar.release_on_pause = v),
                    tile("gt-mistakes", "Human mistakes", "Plays slightly off on purpose", g.random_fail.enabled, |c, v| c.guitar.random_fail.enabled = v),
                ];
                let tiles = self.option_tiles(&p, width, tiles, cx);
                div().flex().flex_col().gap(px(16.)).child(tiles).child(self.guitar_selects(&p, width, cx))
            }
        };

        let mut parts = Vec::new();
        if !use_device {
            parts.extend(self.keys_problem(&p));
        }
        parts.push(player);
        parts.push(self.section(&p, "How it plays", options));
        parts.push(self.hotkey_section(&p, section, cx));
        parts.extend(self.log_section(&p, 8, cx));
        let handle = self.player_scroll[target as usize].clone();
        let id = match target {
            Target::Midi => "midi-page",
            Target::Drums => "drums-page",
            Target::Guitar => "guitar-page",
        };
        self.page(id, &p, &handle, parts)
    }
}
