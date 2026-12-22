//! "Live keyboard": turns a connected MIDI keyboard into key presses while you play.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, Window, div, px};

use super::base::OptionTile;
use super::icons::Icon;
use super::palette::{Kind, Palette};
use super::widgets::*;
use super::{Control, DropId, DropdownOptions, MenuItem, RootView};
use crate::config;
use crate::console;

const S: &str = "MidiToQWERTY";

impl RootView {
    fn refresh_keyboards(&mut self) {
        self.core.refresh_inputs();
        let found = self.core.state.lock().inputs.len();
        console::toast(match found {
            0 => "No MIDI keyboard found".to_string(),
            1 => "1 MIDI keyboard found".to_string(),
            n => format!("{n} MIDI keyboards found"),
        });
    }

    fn listen_panel(&self, p: &Palette, width: f32, cx: &mut Context<Self>) -> Div {
        let running = self.core.live.is_running();
        let (inputs, input) = {
            let st = self.core.state.lock();
            (st.inputs.clone(), st.input.clone())
        };
        let found = !inputs.is_empty();
        let title = input.clone().filter(|_| found).unwrap_or_else(|| "No MIDI keyboard found".into());
        let status = if running {
            "Listening. Click into your game and play."
        } else if found {
            "Start listening, then play. Your notes become key presses."
        } else {
            "Plug one in, then look for it again."
        };
        let mut head = div().flex().items_start().gap(px(8.)).child(
            div()
                .flex_1()
                .min_w_0()
                .child(text(&self.theme, ellipsize(&title, 23.0, width - 260.0), 22.0, p.t1).font_weight(FontWeight::BOLD).whitespace_nowrap())
                .child(text(&self.theme, status, 13.0, p.t2)),
        );
        if inputs.len() > 1 {
            let names = inputs.clone();
            let options = DropdownOptions { label: Some("Change keyboard"), menu_width: 300.0, disabled: running, ..Default::default() };
            head = head.child(self.dropdown(DropId::QwInput, options, input.unwrap_or_default(), inputs, p, cx, move |this, i, _, _| {
                this.core.state.lock().input = names.get(i).cloned();
                this.core.bump();
            }));
        }
        let refresh = self.action(p, "refresh-in", Kind::Neutral, Some(Icon::Restart), "", !running, cx, |this, _, _| this.refresh_keyboards());
        head = head.child(self.tip(refresh, "Look for MIDI keyboards again"));

        let toggle = button(
            &self.theme,
            ButtonSpec {
                id: "qw-enable".into(),
                label: if running { "Stop listening" } else { "Start listening" }.into(),
                height: BIG_H,
                enabled: running || found,
                colors: p.button(if found { Kind::Primary } else { Kind::Neutral }),
                icon: Some(if running { Icon::Stop } else { Icon::Play }),
                key: None,
            },
            Self::click(cx, |this, _, cx| {
                this.core.toggle_live();
                cx.notify();
            }),
        );
        let menu = Self::menu_trigger(cx, move |_| {
            let (glyph, label) = if running { (Icon::Stop, "Stop listening") } else { (Icon::Play, "Start listening") };
            vec![
                MenuItem::new(glyph, label, |this, _, cx| {
                    this.core.toggle_live();
                    cx.notify();
                })
                .enabled(running || found),
                MenuItem::new(Icon::Restart, "Look for keyboards again", |this, _, cx| {
                    this.refresh_keyboards();
                    cx.notify();
                })
                .enabled(!running),
            ]
        });
        div()
            .rounded(px(R))
            .bg(p.s1)
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(20.))
            .on_mouse_down(MouseButton::Right, menu)
            .child(head)
            .child(self.piano())
            .child(div().flex().child(toggle))
    }

    pub fn live_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette(S);
        let width = self.content_width(window);
        let cfg = config::get().read().midi_to_qwerty.clone();

        let tile = |id, label, hint, on, set| OptionTile { id, label, hint, on, set };
        let tiles = vec![
            tile("qw-sustain", "Hold pedal", "Holds Space while your pedal is down", cfg.sustain, |c, v| c.midi_to_qwerty.sustain = v),
            tile("qw-nodoubles", "No double presses", "Skips keys already held down", cfg.no_doubles, |c, v| c.midi_to_qwerty.no_doubles = v),
            tile("qw-velocity", "Loud and soft", "Alt + key, if your game supports it", cfg.velocity, |c, v| c.midi_to_qwerty.velocity = v),
            tile("qw-88", "Full 88 keys", "Ctrl + key for very low and high notes", cfg.keys_88, |c, v| c.midi_to_qwerty.keys_88 = v),
            tile("qw-hold", "Fixed note length", "Releases every key after a set time", cfg.custom_hold_length.enabled, |c, v| {
                c.midi_to_qwerty.custom_hold_length.enabled = v
            }),
        ];
        let tiles = self.option_tiles(&p, width, tiles, cx);

        let mut tuning = self.card(&p);
        if cfg.custom_hold_length.enabled {
            let length = self.value_control(Control::QwNoteLength, &p, window, cx);
            tuning = tuning.child(self.form_row(&p, "Note length in seconds", "", length));
        }
        let cutoff = self.value_control(Control::QwSustainCutoff, &p, window, cx);
        tuning = tuning.child(self.form_row(&p, "Pedal threshold", "Pedal values above this count as pressed", cutoff));
        // The two key-press methods only exist on Windows.
        if cfg!(windows) {
            let module = self.module_select(DropId::QwModule, cfg.input_module, &p, cx, |c, m| c.midi_to_qwerty.input_module = m);
            tuning = tuning.child(self.form_row(&p, "Key press method", "Try \"keyboard\" if a game ignores the keys", module));
        }

        let mut parts = Vec::new();
        parts.extend(self.keys_problem(&p));
        parts.push(self.listen_panel(&p, width - 40.0, cx));
        parts.push(self.section(&p, "How it plays", div().flex().flex_col().gap(px(8.)).child(tiles).child(tuning)));
        parts.extend(self.log_section(&p, 8, cx));
        let handle = self.live_scroll.clone();
        self.page("live-page", &p, &handle, parts)
    }
}
