//! The app's own icon set: 24 px line icons with rounded strokes (`assets/icons`),
//! embedded in the binary and tinted with the theme's text colors.

use std::borrow::Cow;

use gpui::prelude::*;
use gpui::{AssetSource, Div, Hsla, SharedString, Svg, div, px, svg};

use super::anim;

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Icon {
            $($variant),*
        }

        impl Icon {
            const ALL: &'static [Icon] = &[$(Icon::$variant),*];

            fn path(self) -> &'static str {
                match self {
                    $(Icon::$variant => concat!("icons/", $file, ".svg")),*
                }
            }
        }

        const FILES: &[(&str, &str)] = &[
            $((concat!("icons/", $file, ".svg"), include_str!(concat!("../../assets/icons/", $file, ".svg")))),*
        ];
    };
}

icons! {
    Music => "music",
    Drum => "drum",
    Guitar => "guitar",
    Keyboard => "keyboard",
    Search => "search",
    Settings => "settings",
    Help => "help",
    Play => "play",
    Pause => "pause",
    Stop => "stop",
    Restart => "restart",
    ChevronDown => "chevron-down",
    ChevronRight => "chevron-right",
    ChevronLeft => "chevron-left",
    Check => "check",
    Close => "close",
    WindowMinimize => "window-minimize",
    WindowMaximize => "window-maximize",
    WindowRestore => "window-restore",
    WindowClose => "window-close",
    More => "more",
    Folder => "folder",
    Download => "download",
    Copy => "copy",
    Trash => "trash",
    Star => "star",
    StarFilled => "star-filled",
    External => "external",
    ViewList => "view-list",
    ViewCompact => "view-compact",
    ViewGrid => "view-grid",
    Keycap => "keycap",
    Sliders => "sliders",
    Warning => "warning",
    Palette => "palette",
    Terminal => "terminal",
}

/// Serves the embedded icons to GPUI's SVG renderer.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES.iter().find(|(name, _)| *name == path).map(|(_, data)| Cow::Borrowed(data.as_bytes())))
    }

    fn list(&self, _path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(FILES.iter().map(|(name, _)| SharedString::from(*name)).collect())
    }
}

/// A square icon in the given color.
pub fn icon(icon: Icon, size: f32, color: Hsla) -> Svg {
    svg().path(icon.path()).w(px(size)).h(px(size)).flex_shrink_0().text_color(color)
}

/// Like [`icon`], but cross-fades when the icon behind `key` changes (play to pause, …).
pub fn swapping_icon(key: &str, glyph: Icon, size: f32, color: Hsla) -> Div {
    let (previous, p) = anim::track(&format!("icon-{key}"), glyph as i64, anim::FAST);
    let old = Icon::ALL.get(previous as usize).copied().filter(|_| p < 1.0);
    div()
        .relative()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .when_some(old, |d, old| d.child(icon(old, size, color).absolute().opacity(1.0 - p)))
        .child(icon(glyph, size, color).absolute().opacity(p))
}
