//! Building blocks shared by all pages: page frame, sections, rows, option tiles,
//! hotkeys and the log.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, ScrollHandle, SharedString, Stateful, Window, div, px, relative};

use super::icons::{Icon, icon};
use super::palette::{Kind, Palette};
use super::widgets::*;
use super::{MenuItem, RootView, SettingsSection};
use crate::config::{self, Config, HotkeySlot};
use crate::console;
use crate::live::PIANO;

pub type Setter = fn(&mut Config, bool);

/// An on/off option with its explanation.
pub struct OptionTile {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub on: bool,
    pub set: Setter,
}

pub fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// File name without folder and ".mid".
pub fn song_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

impl RootView {
    pub fn palette(&self, section: &str) -> Palette {
        Palette::new(&self.theme, section)
    }

    /// Width available to a page's content.
    pub fn content_width(&self, window: &Window) -> f32 {
        let w: f32 = window.viewport_size().width.into();
        w - self.sidebar_width - 20.0
    }

    /// Scrolling page with the standard insets.
    pub fn page(&self, id: &'static str, p: &Palette, handle: &ScrollHandle, children: Vec<Div>) -> Div {
        let body = div().w_full().pl(px(8.)).pr(px(12.)).pt(px(8.)).pb(px(16.)).flex().flex_col().gap(px(24.)).children(children);
        scroll_frame(id, handle, p.bg, body)
    }

    pub fn heading(&self, p: &Palette, s: impl Into<SharedString>) -> Div {
        text(&self.theme, s, 15.0, p.t1).font_weight(FontWeight::BOLD)
    }

    /// A heading with its content below.
    pub fn section(&self, p: &Palette, title: impl Into<SharedString>, body: impl IntoElement) -> Div {
        div().flex().flex_col().gap(px(12.)).child(self.heading(p, title)).child(body)
    }

    /// Filled panel for rows.
    pub fn card(&self, p: &Palette) -> Div {
        div().rounded(px(R)).bg(p.s1).px(px(16.)).py(px(12.)).flex().flex_col().gap(px(12.))
    }

    pub fn hint(&self, p: &Palette, s: &str) -> Div {
        paragraph(&self.theme, s, 12.0, p.t2)
    }

    /// Label (+ optional explanation) on the left, control on the right.
    pub fn form_row(&self, p: &Palette, label: &str, description: &str, control: impl IntoElement) -> Div {
        let mut left = div()
            .flex_1()
            .min_w(px(140.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(text(&self.theme, label.to_string(), 13.0, p.t1).font_weight(FontWeight::SEMIBOLD));
        if !description.is_empty() {
            left = left.child(self.hint(p, description));
        }
        div().flex().items_center().gap(px(16.)).min_h(px(ROW_H)).child(left).child(control)
    }

    /// Standard button. An empty label makes a square icon button.
    #[allow(clippy::too_many_arguments)]
    pub fn action(
        &self,
        p: &Palette,
        id: impl Into<SharedString>,
        kind: Kind,
        glyph: Option<Icon>,
        label: impl Into<SharedString>,
        enabled: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        button(
            &self.theme,
            ButtonSpec { id: id.into(), label: label.into(), height: ROW_H, enabled, colors: p.button(kind), icon: glyph, key: None },
            Self::click(cx, move |this, window, cx| {
                f(this, window, cx);
                cx.notify();
            }),
        )
    }

    pub fn tip(&self, el: Stateful<Div>, s: impl Into<SharedString>) -> Stateful<Div> {
        with_tooltip(el, self.tooltips(), s, &self.theme)
    }

    /// On/off options as tiles; the whole tile is clickable.
    pub fn option_tiles(&self, p: &Palette, width: f32, items: Vec<OptionTile>, cx: &mut Context<Self>) -> Div {
        let columns = if width >= 600.0 { 3 } else { 2 };
        let mut tiles: Vec<AnyElement> = Vec::new();
        for OptionTile { id, label, hint, on, set } in items {
            let hover = p.s1_hover;
            tiles.push(
                div()
                    .id(id)
                    .flex_1()
                    .min_w_0()
                    .min_h(px(78.))
                    .rounded(px(R))
                    .bg(p.s1)
                    .px(px(14.))
                    .py(px(12.))
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(text(&self.theme, label, 13.0, p.t1).font_weight(FontWeight::SEMIBOLD))
                            .child(self.hint(p, hint)),
                    )
                    .child(switch_track(id, on, p.switch()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        config::get().update(|c| set(c, !on));
                        this.core.bump();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        self.columns(tiles, columns)
    }

    /// Lays out elements in equal columns; the last row keeps the column width.
    pub fn columns(&self, items: Vec<AnyElement>, columns: usize) -> Div {
        let mut grid = div().flex().flex_col().gap(px(8.));
        let mut items = items.into_iter().peekable();
        while items.peek().is_some() {
            let mut row = div().flex().gap(px(8.));
            for _ in 0..columns {
                // Same box for every cell, also the empty ones, so all columns are equally wide.
                row = row.child(div().flex_1().min_w_0().flex().flex_col().children(items.next()));
            }
            grid = grid.child(row);
        }
        grid
    }

    /// Small label above a control, sharing a row equally with its neighbours.
    pub fn labelled(&self, p: &Palette, label: &'static str, control: impl IntoElement) -> AnyElement {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(text(&self.theme, label, 13.0, p.t2))
            .child(control)
            .into_any_element()
    }

    /// The five playback hotkeys; click one to change it.
    pub fn hotkey_row(&self, p: &Palette, section: &str, cx: &mut Context<Self>) -> Div {
        let mut keys = Vec::new();
        for (label, slot) in [
            ("Play", HotkeySlot::Play),
            ("Pause", HotkeySlot::Pause),
            ("Stop", HotkeySlot::Stop),
            ("Slower", HotkeySlot::SpeedUp),
            ("Faster", HotkeySlot::SlowDown),
        ] {
            let button = self.hotkey_button(p, slot, label, section, cx);
            keys.push(self.labelled(p, label, button));
        }
        self.columns(keys, 5)
    }

    pub fn hotkey_section(&self, p: &Palette, section: &str, cx: &mut Context<Self>) -> Div {
        let hint = if self.core.state.lock().capturing.is_some() {
            "Press the new key now."
        } else {
            "These keys also work while your game is in front. Click one to change it."
        };
        self.section(p, "Hotkeys", self.hotkey_row(p, section, cx).child(self.hint(p, hint)))
    }

    /// The last log lines, or nothing when the log is turned off.
    pub fn log_section(&self, p: &Palette, max: usize, cx: &mut Context<Self>) -> Option<Div> {
        if !config::get().read().app_ui.console {
            return None;
        }
        let mut body = div()
            .rounded(px(R))
            .bg(p.s1)
            .h(px(150.))
            .overflow_hidden()
            .px(px(16.))
            .py(px(12.))
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Right, Self::menu_trigger(cx, |this| this.log_menu()));
        for msg in console::lines(max) {
            for line in msg.split('\n') {
                // The log uses the theme's monospace font.
                body = body.child(
                    text(&self.theme, line.to_string(), 12.0, p.t2)
                        .font_family(self.theme.font.clone())
                        .font_weight(FontWeight::NORMAL)
                        .line_height(px(16.))
                        .whitespace_nowrap(),
                );
            }
        }
        Some(self.section(p, "Log", body))
    }

    fn log_menu(&self) -> Vec<MenuItem> {
        vec![
            MenuItem::new(Icon::Copy, "Copy log", |this, _, cx| this.copy_text(console::all_text(), "Log", cx)),
            MenuItem::new(Icon::Sliders, "Log settings", |this, _, cx| this.show_settings(SettingsSection::General, cx)),
            MenuItem::Separator,
            MenuItem::new(Icon::Trash, "Clear log", |_, _, cx| {
                console::clear();
                cx.notify();
            })
            .danger(),
        ]
    }

    /// Shown instead of silently doing nothing when the system blocks key presses.
    pub fn keys_problem(&self, p: &Palette) -> Option<Div> {
        let message = crate::keys::problem()?;
        Some(
            div()
                .rounded(px(R))
                .bg(p.s2)
                .px(px(16.))
                .py(px(12.))
                .flex()
                .gap(px(12.))
                .child(icon(Icon::Warning, 18.0, p.t1))
                .child(div().flex_1().min_w_0().child(paragraph(&self.theme, message, 13.0, p.t1))),
        )
    }

    /// 88-key piano (21..=108) showing held notes; scales with the window width.
    pub fn piano(&self) -> Div {
        let c = |key: &str| self.color("MidiToQWERTY", key);
        let (white, white_held, black, black_held) = (c("WhiteNoteColor"), c("WhiteNoteColorHeld"), c("BlackNoteColor"), c("BlackNoteColorHeld"));
        let key_w = 1.0 / 52.0;
        let black_w = key_w * 0.64;
        let has_black = |i: i32| !((i - 1).rem_euclid(7) == 0 || (i - 1).rem_euclid(7) == 3) && i != 51;

        let mut whites = Vec::new();
        let mut blacks = Vec::new();
        let mut note = 21u8;
        for i in 0..52 {
            whites.push(
                div()
                    .absolute()
                    .left(relative(i as f32 * key_w))
                    .top_0()
                    .w(relative(key_w))
                    .h_full()
                    .px(px(0.5))
                    .child(div().size_full().rounded_b(px(3.)).bg(if PIANO.is_down(note) { white_held } else { white })),
            );
            note += 1;
            if has_black(i) {
                blacks.push(
                    div()
                        .absolute()
                        .left(relative((i + 1) as f32 * key_w - black_w / 2.0))
                        .top_0()
                        .w(relative(black_w))
                        .h(relative(0.6))
                        .rounded_b(px(2.))
                        .bg(if PIANO.is_down(note) { black_held } else { black }),
                );
                note += 1;
            }
        }
        div().relative().w_full().h(px(92.)).children(whites).children(blacks)
    }
}
