//! The design tokens: every color a component may use, taken from the active theme.
//!
//! See `DESIGN.md`. Surfaces go from `bg` (window) over `s1` (panels) and `s2` (controls)
//! to `s3` (tracks); text has two strengths; `accent` marks the main action and what is
//! switched on; `danger` is only for destructive actions.

use gpui::Hsla;

use super::widgets::{ButtonColors, DropdownColors, SliderColors, SwitchColors};
use crate::theme::Theme;

/// Slightly lighter (dark themes) or darker (light themes) shade of a color.
pub fn shade(c: Hsla, amount: f32) -> Hsla {
    let l = if c.l < 0.5 { (c.l + amount).min(1.0) } else { (c.l - amount).max(0.0) };
    Hsla { l, ..c }
}

fn alpha(c: Hsla, a: f32) -> Hsla {
    Hsla { a, ..c }
}

/// White or near black, whichever is readable on `c`.
fn on_color(c: Hsla) -> Hsla {
    let rgb = c.to_rgb();
    let luminance = 0.299 * rgb.r + 0.587 * rgb.g + 0.114 * rgb.b;
    if luminance > 0.62 { gpui::hsla(0., 0., 0.08, 1.) } else { gpui::white() }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Neutral,
    /// The one main action of a screen.
    Primary,
    /// Deletes or empties something.
    Danger,
    /// No fill until hovered.
    Ghost,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Hsla,
    pub s1: Hsla,
    pub s1_hover: Hsla,
    pub s2: Hsla,
    pub s2_hover: Hsla,
    pub s3: Hsla,
    pub menu: Hsla,
    pub menu_hover: Hsla,
    pub t1: Hsla,
    pub t2: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    /// The accent as a line or dot on a dark panel.
    pub accent_soft: Hsla,
    pub danger: Hsla,
}

impl Palette {
    /// Colors of one section of a theme file (the sections name their colors differently).
    pub fn new(theme: &Theme, section: &str) -> Self {
        let c = |key: &str| theme.color(section, key);
        let (s2, s2_hover, accent, accent_hover, t2) = match section {
            "MIDIHub" => (
                c("NextButtonColor"),
                c("NextButtonHoverColor"),
                c("DownloadButtonColor"),
                c("DownloadButtonHoverColor"),
                theme.color("Settings", "TextColorDisabled"),
            ),
            "Settings" => (
                c("ButtonColor"),
                c("ButtonHoverColor"),
                theme.color("MidiPlayer", "PlayColor"),
                theme.color("MidiPlayer", "PlayColorHover"),
                c("TextColorDisabled"),
            ),
            _ => (c("ButtonColor"), c("ButtonHoverColor"), c("PlayColor"), c("PlayColorHover"), c("TextColorDisabled")),
        };
        let bg = c("BackgroundColor");
        let s1 = shade(bg, 0.032);
        // Some themes have buttons in the color of a panel; those would be invisible on it.
        let (s2, s2_hover) = if (s2.l - s1.l).abs() < 0.03 { (shade(bg, 0.077), shade(bg, 0.12)) } else { (s2, s2_hover) };
        Self {
            bg,
            s1,
            s1_hover: shade(bg, 0.052),
            s2,
            s2_hover,
            s3: shade(bg, 0.158),
            menu: shade(bg, 0.115),
            menu_hover: shade(bg, 0.18),
            t1: c("TextColor"),
            t2,
            accent,
            accent_hover,
            accent_soft: if bg.l < 0.5 { Hsla { l: (accent.l + 0.19).min(0.75), s: accent.s * 0.82, ..accent } } else { accent },
            danger: theme.color("MidiPlayer", "StopColor"),
        }
    }

    pub fn button(&self, kind: Kind) -> ButtonColors {
        let (bg, hover, text) = match kind {
            Kind::Neutral => (self.s2, self.s2_hover, self.t1),
            Kind::Primary => (self.accent, self.accent_hover, on_color(self.accent)),
            Kind::Danger => (alpha(self.danger, 0.14), alpha(self.danger, 0.24), self.danger),
            Kind::Ghost => (gpui::transparent_black(), self.s2, self.t2),
        };
        ButtonColors { bg, hover, text }
    }

    pub fn switch(&self) -> SwitchColors {
        SwitchColors { on: self.accent, off: self.s3, knob: gpui::white(), knob_off: self.t2 }
    }

    pub fn slider(&self) -> SliderColors {
        SliderColors { track: self.s3, fill: self.t2, knob: self.t1 }
    }

    pub fn dropdown(&self) -> DropdownColors {
        DropdownColors {
            bg: self.s2,
            hover: self.s2_hover,
            menu_bg: self.menu,
            item_hover: self.menu_hover,
            text: self.t1,
        }
    }
}
