//! The main window: sidebar navigation + tab pages, rendered with GPUI.

mod anim;
mod base;
mod controls;
mod dialog;
mod hub_page;
mod icons;
mod info_page;
mod live_page;
mod menu;
mod note_roll;
mod palette;
mod player_page;
mod settings_page;
mod song_picker;
pub mod widgets;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, CursorStyle, Decorations, Div, ElementId, FocusHandle, FontWeight, Hsla, Image, ImageFormat,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, ResizeEdge, ScrollHandle, SharedString, Stateful,
    Window, WindowControlArea, div, img, px,
};
use parking_lot::Mutex;

pub use controls::Control;
pub use icons::{Assets, Icon};
pub use menu::MenuItem;
pub use settings_page::SettingsSection;

use crate::config::{self, HotkeySlot};
use crate::console;
use crate::core::{Core, Tab, Target};
use crate::hub::Hub;
use crate::install;
use crate::live::PIANO;
use crate::preview::Preview;
use crate::theme::{self, Theme};
use crate::update;
use icons::{icon, swapping_icon};
use palette::{Kind, Palette};
use widgets::*;

/// This Rust fork.
pub const FORK_REPO: &str = "https://github.com/Mailo037/nanoMIDIPlayer-rs";
/// The original Python nanoMIDIPlayer this is forked from.
pub const UPSTREAM_REPO: &str = "https://github.com/NotHammer043/nanoMIDIPlayer";

/// Sidebar width when open and as an icon rail.
const SIDEBAR_OPEN: f32 = 188.0;
const SIDEBAR_RAIL: f32 = 60.0;
/// Narrower windows always get the icon rail.
const SIDEBAR_MIN_WINDOW: f32 = 800.0;
const TITLEBAR_H: f32 = 44.0;

/// Registers the interface font (`assets/fonts`) under the name used by the theme.
pub fn load_fonts(cx: &App) {
    let fonts: [&'static [u8]; 3] = [
        include_bytes!("../../assets/fonts/Figtree-Medium.ttf"),
        include_bytes!("../../assets/fonts/Figtree-SemiBold.ttf"),
        include_bytes!("../../assets/fonts/Figtree-Bold.ttf"),
    ];
    if let Err(e) = cx.text_system().add_fonts(fonts.map(std::borrow::Cow::Borrowed).to_vec()) {
        log::error!("Failed to load the interface font: {e}");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubView {
    /// Large cards with cover, all details and a 2x2 button block.
    List,
    /// Small one-line rows.
    Compact,
    /// Cover tiles in a responsive grid.
    Grid,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DropId {
    MidiOutput,
    MidiFingers,
    DrumsFingers,
    GuitarFingers,
    GuitarPitch,
    GuitarKey,
    GuitarLayout,
    GuitarFile,
    GuitarModule,
    MidiFile,
    Pitch,
    Key,
    DrumsFile,
    QwInput,
    QwModule,
    MidiModule,
    DrumsModule,
    Theme,
    HubSort,
}

/// Look of a dropdown; the default fills the available width and shows its value.
#[derive(Clone, Copy, Default)]
pub struct DropdownOptions {
    /// Fixed text on the field instead of the value.
    pub label: Option<&'static str>,
    /// `0.0` = fill.
    pub width: f32,
    /// `0.0` = as wide as the field.
    pub menu_width: f32,
    pub disabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryId {
    Control(Control),
    Search,
    /// Search field of the song picker.
    SongPicker,
}

pub struct EntryState {
    pub focus: FocusHandle,
    pub buffer: String,
    pub editing: bool,
}

#[derive(Default)]
pub struct ThemeList {
    pub remote: Vec<(String, String)>,
    pub loaded: bool,
}

pub struct RootView {
    pub core: Arc<Core>,
    pub theme: Rc<Theme>,
    pub tab: Tab,
    pub open_drop: Option<DropId>,
    pub entries: HashMap<EntryId, EntryState>,
    pub slider_bounds: Rc<RefCell<HashMap<Control, Bounds<Pixels>>>>,
    pub drag: Option<Control>,
    /// Timeline being dragged and the position (0..1) under the mouse.
    pub scrub: Option<(Target, f32)>,
    pub scrub_bounds: Rc<RefCell<HashMap<Target, Bounds<Pixels>>>>,
    pub hub: Arc<Mutex<Hub>>,
    pub hub_version: Arc<AtomicU64>,
    pub hub_requested: bool,
    pub hub_scroll: ScrollHandle,
    pub preview: Arc<Preview>,
    pub settings_scroll: ScrollHandle,
    pub info: Arc<Mutex<Option<info_page::Doc>>>,
    pub info_version: Arc<AtomicU64>,
    pub info_scroll: ScrollHandle,
    /// The player pages (indexed by `Target`).
    pub player_scroll: [ScrollHandle; 3],
    pub live_scroll: ScrollHandle,
    pub themes: Arc<Mutex<ThemeList>>,
    pub pending_theme: Arc<Mutex<Option<Theme>>>,
    /// Current width, changes while the sidebar opens or closes.
    pub sidebar_width: f32,
    logo: Arc<Image>,
    /// Layout of the MIDI Hub song list.
    pub hub_view: HubView,
    pub topmost_applied: Option<bool>,
    capture_hidden: bool,
    /// Has the keyboard focus whenever no text field has it, for the shortcuts of the window.
    focus: FocusHandle,
    /// Right-click menu; kept until it has faded out.
    context_menu: Option<menu::ContextMenu>,
    menu_open: bool,
    /// "Are you sure?" dialog; kept until it has faded out.
    question: Option<dialog::Question>,
    question_open: bool,
    /// Dialog that picks the song of a hotkey; kept until it has faded out.
    song_picker: Option<song_picker::SongPicker>,
    song_picker_open: bool,
    pub settings_section: SettingsSection,
    /// This is a downloaded copy and the app is not installed yet.
    offer_install: bool,
    last_signature: u64,
}

impl RootView {
    pub fn new(core: Arc<Core>, theme: Theme, cx: &mut Context<Self>) -> Self {
        // UI refresh loop: only re-renders when something actually changed.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let themes = Arc::new(Mutex::new(ThemeList::default()));
        {
            let themes = themes.clone();
            std::thread::spawn(move || {
                let remote = theme::fetch_remote_list().map(|(_, l)| l).unwrap_or_default();
                let mut t = themes.lock();
                t.remote = remote;
                t.loaded = true;
            });
        }

        let mut view = Self {
            core,
            theme: Rc::new(theme),
            tab: Tab::Midi,
            open_drop: None,
            entries: HashMap::new(),
            slider_bounds: Rc::new(RefCell::new(HashMap::new())),
            drag: None,
            scrub: None,
            scrub_bounds: Rc::new(RefCell::new(HashMap::new())),
            hub: Arc::new(Mutex::new(Hub::new())),
            hub_version: Arc::new(AtomicU64::new(0)),
            hub_requested: false,
            hub_scroll: ScrollHandle::new(),
            preview: Preview::new(),
            settings_scroll: ScrollHandle::new(),
            info: Arc::new(Mutex::new(None)),
            info_version: Arc::new(AtomicU64::new(0)),
            info_scroll: ScrollHandle::new(),
            player_scroll: Default::default(),
            live_scroll: ScrollHandle::new(),
            themes,
            pending_theme: Arc::new(Mutex::new(None)),
            sidebar_width: SIDEBAR_OPEN,
            logo: Arc::new(Image::from_bytes(ImageFormat::Png, include_bytes!("../../assets/logo.png").to_vec())),
            hub_view: HubView::List,
            topmost_applied: None,
            capture_hidden: false,
            focus: cx.focus_handle(),
            context_menu: None,
            menu_open: false,
            question: None,
            question_open: false,
            song_picker: None,
            song_picker_open: false,
            settings_section: SettingsSection::General,
            offer_install: install::SUPPORTED && !install::is_installed(),
            last_signature: 0,
        };
        view.core.set_tab(Tab::Midi);
        console::insert("Hello! :)");
        view.load_info();
        // Load the song list (cache first, then the server) before the hub tab is opened.
        view.ensure_hub_loaded();
        view
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        console::flush();
        if let Some(theme) = self.pending_theme.lock().take() {
            self.theme = Rc::new(theme);
            self.last_signature = 0;
        }
        // The playhead moves in steps of a quarter second.
        let playhead = |p: &crate::player::Player| if p.is_running() { (p.position().0 * 4.0) as u64 } else { 0 };
        let mut sig = self.core.version();
        sig = sig.wrapping_mul(31).wrapping_add(console::version());
        sig = sig.wrapping_mul(31).wrapping_add(PIANO.version());
        sig = sig.wrapping_mul(31).wrapping_add(playhead(&self.core.piano));
        sig = sig.wrapping_mul(31).wrapping_add(playhead(&self.core.drums));
        sig = sig.wrapping_mul(31).wrapping_add(playhead(&self.core.guitar));
        sig = sig.wrapping_mul(31).wrapping_add(self.hub_version.load(Ordering::Acquire));
        sig = sig.wrapping_mul(31).wrapping_add(self.info_version.load(Ordering::Acquire));
        sig = sig.wrapping_mul(31).wrapping_add(config::get().generation());
        sig = sig.wrapping_mul(31).wrapping_add(self.themes.lock().loaded as u64);
        sig = sig.wrapping_mul(31).wrapping_add(update::version());
        let _ = console::current_toast(); // expires old toasts
        sig = sig.wrapping_mul(31).wrapping_add(console::toast_version());
        sig = sig.wrapping_mul(31).wrapping_add((console::toast_opacity() * 16.0) as u64);
        if sig != self.last_signature {
            self.last_signature = sig;
            cx.notify();
        }
    }

    // ------------------------------------------------------------- helpers

    /// Wraps a view method into a `'static` callback usable by widgets.
    pub fn handler<T: 'static>(
        cx: &Context<Self>,
        f: impl Fn(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let view = cx.entity().downgrade();
        move |arg, window, cx| {
            let _ = view.update(cx, |this, cx| f(this, arg, window, cx));
        }
    }

    pub fn click(
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> ClickHandler {
        let h = Self::handler(cx, move |this, _: (), window, cx| f(this, window, cx));
        Box::new(move |_, window, cx| h((), window, cx))
    }

    pub fn tooltips(&self) -> bool {
        let menu_open = self.menu_open || self.open_drop.is_some() || self.question_open || self.song_picker_open;
        config::get().read().app_ui.tooltip && !menu_open
    }

    pub fn color(&self, section: &str, key: &str) -> Hsla {
        self.theme.color(section, key)
    }

    /// Dropdown bound to a [`DropId`].
    #[allow(clippy::too_many_arguments)]
    pub fn dropdown(
        &self,
        id: DropId,
        options: DropdownOptions,
        value: String,
        items: Vec<String>,
        p: &Palette,
        cx: &Context<Self>,
        on_select: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div {
        let toggle = Self::handler(cx, move |this, _: (), _, cx| {
            this.close_menu();
            this.open_drop = if this.open_drop == Some(id) { None } else { Some(id) };
            if this.open_drop == Some(DropId::MidiOutput) {
                // Shows devices that were plugged in after the start.
                let core = this.core.clone();
                std::thread::spawn(move || core.refresh_outputs());
            }
            cx.notify();
        });
        let close = Self::handler(cx, |this, _: (), _, cx| {
            this.open_drop = None;
            cx.notify();
        });
        let select = Self::handler(cx, move |this, i: usize, window, cx| {
            on_select(this, i, window, cx);
            this.core.bump();
            cx.notify();
        });
        dropdown(
            &self.theme,
            DropdownSpec {
                id: SharedString::from(format!("{id:?}")),
                value,
                label: options.label,
                width: options.width,
                menu_width: options.menu_width,
                enabled: !options.disabled,
                open: self.open_drop == Some(id),
                items,
                colors: p.dropdown(),
            },
            move |window, cx| toggle((), window, cx),
            Rc::new(move |window, cx| close((), window, cx)),
            Rc::new(select),
        )
    }

    /// Slider bound to a [`Control`].
    pub fn control_slider(&self, control: Control, width: f32, p: &Palette, cx: &Context<Self>) -> Stateful<Div> {
        let bounds_map = self.slider_bounds.clone();
        let on_down = Self::handler(cx, move |this, ev: MouseDownEvent, window, cx| {
            window.blur();
            this.open_drop = None;
            this.close_menu();
            this.drag = Some(control);
            this.drag_to(ev.position.x);
            cx.notify();
        });
        slider(
            ElementId::Name(format!("slider-{control:?}").into()),
            control.fraction(&self.core),
            width,
            p.slider(),
            move |b| {
                bounds_map.borrow_mut().insert(control, b);
            },
            move |ev, window, cx| on_down(ev.clone(), window, cx),
        )
    }

    /// Slider + value box + reset button, for a settings row.
    pub fn value_control(&mut self, control: Control, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let slider = self.control_slider(control, 120.0, p, cx);
        let entry = self.entry(EntryId::Control(control), 58.0, "", None, p, window, cx);
        let reset = self.action(p, format!("reset-{control:?}"), Kind::Ghost, Some(Icon::Restart), "", true, cx, move |this, _, _| control.reset(&this.core));
        div().flex().items_center().gap(px(8.)).child(slider).child(entry).child(self.tip(reset, "Back to the default"))
    }

    /// The two ways of pressing keys on Windows.
    pub fn module_select(&self, id: DropId, value: String, p: &Palette, cx: &Context<Self>, set: fn(&mut config::Config, String)) -> Div {
        let modules = vec!["pynput".to_string(), "keyboard".to_string()];
        self.dropdown(id, DropdownOptions { width: 140.0, ..Default::default() }, value, modules.clone(), p, cx, move |_, i, _, _| {
            let m = modules[i].clone();
            config::get().update(|c| set(c, m));
        })
    }

    fn drag_to(&mut self, x: Pixels) {
        let Some(control) = self.drag else { return };
        let Some(bounds) = self.slider_bounds.borrow().get(&control).copied() else { return };
        let knob = px(SLIDER_KNOB);
        let usable = (bounds.size.width - knob).max(px(1.));
        let frac = ((x - bounds.origin.x - knob / 2.0) / usable) as f32;
        control.set_from_fraction(&self.core, frac);
    }

    pub fn scrub_to(&mut self, x: Pixels) {
        let Some((target, _)) = self.scrub else { return };
        let Some(bounds) = self.scrub_bounds.borrow().get(&target).copied() else { return };
        let frac = ((x - bounds.origin.x) / bounds.size.width.max(px(1.))) as f32;
        self.scrub = Some((target, frac.clamp(0.0, 1.0)));
    }

    /// Releases the timeline: jumps there.
    fn finish_scrub(&mut self) -> bool {
        match self.scrub.take() {
            Some((target, frac)) => {
                self.core.seek(target, frac as f64);
                true
            }
            None => false,
        }
    }

    /// Text entry bound to a [`Control`] or one of the search fields.
    #[allow(clippy::too_many_arguments)]
    pub fn entry(
        &mut self,
        id: EntryId,
        width: f32,
        placeholder: &str,
        glyph: Option<Icon>,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let current = match id {
            EntryId::Control(c) => format!("{}{}", c.format(c.get(&self.core)), c.unit()),
            EntryId::Search => self.hub.lock().query.clone(),
            EntryId::SongPicker => self.song_picker_query(),
        };
        let state = self.entries.entry(id).or_insert_with(|| EntryState {
            focus: cx.focus_handle(),
            buffer: String::new(),
            editing: false,
        });
        let focused = state.focus.is_focused(window);
        if state.editing && !focused {
            // Focus lost: commit like the original `<FocusOut>` binding.
            state.editing = false;
            let buffer = std::mem::take(&mut state.buffer);
            if let EntryId::Control(c) = id {
                c.set_from_text(&self.core, &buffer);
            }
        }
        let state = self.entries.get(&id).expect("entry exists");
        let shown = if state.editing { state.buffer.clone() } else { current };
        let focus = state.focus.clone();

        let on_down = Self::handler(cx, move |this, _: (), window, cx| {
            let picker_query = this.song_picker_query();
            if let Some(st) = this.entries.get_mut(&id) {
                if !st.editing {
                    st.editing = true;
                    st.buffer = match id {
                        EntryId::Control(c) => c.format(c.get(&this.core)),
                        EntryId::Search => this.hub.lock().query.clone(),
                        EntryId::SongPicker => picker_query,
                    };
                }
                window.focus(&st.focus);
            }
            this.open_drop = None;
            this.close_menu();
            cx.notify();
        });
        let on_key = Self::handler(cx, move |this, ev: KeyDownEvent, window, cx| {
            this.entry_key(id, &ev, window, cx);
        });
        let spec = EntrySpec {
            id: ElementId::Name(format!("entry-{id:?}").into()),
            value: &shown,
            placeholder,
            icon: glyph,
            focused,
            width,
        };
        widgets::entry(&self.theme, spec, p)
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                on_down((), window, cx)
            })
            .on_key_down(move |ev, window, cx| {
                cx.stop_propagation();
                on_key(ev.clone(), window, cx)
            })
    }

    fn entry_key(&mut self, id: EntryId, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        if id == EntryId::SongPicker && matches!(ks.key.as_str(), "enter" | "escape" | "tab") {
            match ks.key.as_str() {
                "enter" => self.pick_first_song(window),
                "escape" => self.close_song_picker(window),
                _ => {}
            }
            cx.notify();
            return;
        }
        let Some(state) = self.entries.get_mut(&id) else { return };
        let mut changed = false;
        match ks.key.as_str() {
            "backspace" => {
                state.buffer.pop();
                changed = true;
            }
            "enter" | "escape" | "tab" => {
                if id == EntryId::Search {
                    let q = state.buffer.clone();
                    let mut hub = self.hub.lock();
                    hub.query = q;
                    hub.page = 1;
                    hub.apply();
                    drop(hub);
                    self.hub_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    self.hub_version.fetch_add(1, Ordering::Release);
                }
                window.blur();
            }
            "v" if ks.modifiers.control || ks.modifiers.platform => {
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    state.buffer.push_str(text.trim_end_matches(['\r', '\n']));
                    changed = true;
                }
            }
            "a" if ks.modifiers.control || ks.modifiers.platform => {
                state.buffer.clear();
                changed = true;
            }
            _ => {
                if !ks.modifiers.control && !ks.modifiers.platform && !ks.modifiers.alt {
                    if let Some(ch) = &ks.key_char {
                        if !ch.chars().any(|c| c.is_control()) {
                            state.buffer.push_str(ch);
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            let buffer = state.buffer.clone();
            match id {
                EntryId::Control(c) => c.set_from_text(&self.core, &buffer),
                EntryId::Search => {
                    // Live search: the full list is local, so filter on every keystroke.
                    let mut hub = self.hub.lock();
                    hub.query = buffer;
                    hub.page = 1;
                    hub.apply();
                    drop(hub);
                    self.hub_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    self.hub_version.fetch_add(1, Ordering::Release);
                }
                EntryId::SongPicker => self.search_song_picker(buffer),
            }
        }
        cx.notify();
    }

    /// Shows a hotkey and records a new one when clicked. Fills the available width.
    pub fn hotkey_button(&self, p: &Palette, slot: HotkeySlot, name: &'static str, section: &str, cx: &Context<Self>) -> Stateful<Div> {
        let capturing = self.core.state.lock().capturing;
        let label = if capturing == Some(slot) {
            "Press a key".to_string()
        } else {
            config::get().read().hotkeys.get(slot).to_uppercase()
        };
        button(
            &self.theme,
            ButtonSpec {
                id: format!("hk-{section}-{slot:?}").into(),
                label: label.into(),
                height: ROW_H,
                enabled: capturing.is_none() || capturing == Some(slot),
                colors: p.button(if capturing == Some(slot) { Kind::Primary } else { Kind::Neutral }),
                icon: None,
                key: None,
            },
            Self::click(cx, move |this, _, cx| {
                this.core.begin_capture(slot);
                cx.notify();
            }),
        )
        .w_full()
        .on_mouse_down(
            MouseButton::Right,
            Self::menu_trigger(cx, move |_| {
                let default = config::Config::defaults().hotkeys.get(slot).to_string();
                let current = config::get().read().hotkeys.get(slot).to_string();
                let is_default = current.eq_ignore_ascii_case(&default);
                vec![
                    MenuItem::title(name),
                    MenuItem::new(Icon::Keycap, "Change key", move |this, _, cx| {
                        this.core.begin_capture(slot);
                        cx.notify();
                    }),
                    MenuItem::new(Icon::Restart, format!("Reset to {}", default.to_uppercase()), move |this, _, cx| {
                        let taken = HotkeySlot::ALL
                            .iter()
                            .any(|s| *s != slot && config::get().read().hotkeys.get(*s).eq_ignore_ascii_case(&default));
                        if taken {
                            console::toast(format!("{} is used by another hotkey", default.to_uppercase()));
                        } else {
                            config::get().update(|c| c.hotkeys.set(slot, default.clone()));
                            this.core.bump();
                        }
                        cx.notify();
                    })
                    .enabled(!is_default),
                ]
            }),
        )
    }

    // ------------------------------------------------------------- navigation

    pub fn show_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.close_menu();
        cx.notify();
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.open_drop = None;
        self.core.set_tab(tab);
        if tab == Tab::Hub {
            self.ensure_hub_loaded();
        } else {
            self.preview.stop();
        }
    }

    /// Opens one category of the settings.
    pub fn show_settings(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.settings_section != section {
            self.settings_section = section;
            self.open_drop = None;
            self.settings_scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
        self.show_tab(Tab::Settings, cx);
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        config::get().update(|c| c.app_ui.sidebar_collapsed = !c.app_ui.sidebar_collapsed);
        cx.notify();
    }

    pub fn copy_text(&self, text: String, what: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        console::toast(format!("{what} copied"));
    }

    /// Dot next to a sidebar entry (playing / paused / listening / update).
    fn nav_dot(&self, tab: Tab, p: &Palette) -> Option<Hsla> {
        let player_dot = |player: &crate::player::Player| player.is_running().then_some(if player.is_paused() { p.t2 } else { p.accent_soft });
        match tab {
            Tab::Midi => player_dot(&self.core.piano),
            Tab::Drums => player_dot(&self.core.drums),
            Tab::Guitar => player_dot(&self.core.guitar),
            Tab::ToQwerty => self.core.live.is_running().then_some(p.accent_soft),
            Tab::Settings => matches!(update::state().status, update::Status::Available | update::Status::Installed).then_some(p.accent_soft),
            _ => None,
        }
    }

    /// One sidebar row. `open` goes from 0 (icon rail) to 1; the icon never moves.
    #[allow(clippy::too_many_arguments)]
    fn nav_row(
        &self,
        id: &'static str,
        label: &'static str,
        glyph: Icon,
        selected: bool,
        dot_color: Option<Hsla>,
        open: f32,
        p: &Palette,
        on: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let color = if selected { p.t1 } else { p.t2 };
        let hover = if selected { p.s2 } else { p.s1 };
        // Labels are gone before the rail is narrow, so they are never cut off.
        let label_opacity = ((open - 0.45) / 0.55).clamp(0.0, 1.0);
        let row_w = self.sidebar_width - 16.0;
        let el = div()
            .id(id)
            .relative()
            .h(px(40.))
            .w_full()
            .flex_shrink_0()
            .rounded(px(R))
            .overflow_hidden()
            .cursor_pointer()
            .when(selected, |d| d.bg(p.s2))
            .hover(move |s| s.bg(hover))
            .child(swapping_icon(id, glyph, 18.0, color).absolute().left(px(13.)).top(px(11.)))
            .when(label_opacity > 0.0, |d| {
                d.child(
                    text(&self.theme, label, 13.0, color)
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_nowrap()
                        .absolute()
                        .left(px(43.))
                        .top(px(11.))
                        .opacity(label_opacity),
                )
            })
            .when_some(dot_color, |d, c| {
                // On the icon in the rail, at the right edge when open.
                let x = 27.0 + (row_w - 20.0 - 27.0) * open;
                d.child(dot(c).absolute().left(px(x)).top(px(8.0 + 8.0 * open)))
            })
            .on_click(cx.listener(move |this, _, _, cx| on(this, cx)));
        // The rail has no labels, so its tooltips are always on.
        tooltip_at(el, open < 0.5, label, &self.theme, 40.0, 0.0)
    }

    fn sidebar(&self, open: f32, narrow: bool, cx: &Context<Self>) -> Div {
        let p = self.navigation_palette();
        let tab_row = |id: &'static str, label: &'static str, glyph: Icon, tab: Tab| {
            self.nav_row(id, label, glyph, self.tab == tab, self.nav_dot(tab, &p), open, &p, move |this, cx| this.show_tab(tab, cx), cx)
        };
        let mut bar = div()
            .w(px(self.sidebar_width))
            .h_full()
            .flex_shrink_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(4.))
            .px(px(8.))
            .pt(px(8.))
            .pb(px(12.))
            .bg(p.bg)
            .child(tab_row("nav-midi", "Play a song", Icon::Music, Tab::Midi))
            .child(tab_row("nav-drums", "Play drums", Icon::Drum, Tab::Drums))
            .child(tab_row("nav-guitar", "Play guitar", Icon::Guitar, Tab::Guitar))
            .child(tab_row("nav-qwerty", "Live keyboard", Icon::Keyboard, Tab::ToQwerty))
            .child(tab_row("nav-hub", "MIDI Hub", Icon::Search, Tab::Hub))
            .child(div().flex_1());
        // Credits a theme author can put into a theme file.
        let credit = self.color("Navigation", "CustomWatermarkColor");
        for line in [&self.theme.watermark_ln1, &self.theme.watermark_ln2] {
            if !line.is_empty() && open > 0.5 {
                bar = bar.child(div().px(px(13.)).opacity(open * 2.0 - 1.0).child(text(&self.theme, ellipsize(line, 12.0, 146.0), 12.0, credit).whitespace_nowrap()));
            }
        }
        bar = bar
            .child(tab_row("nav-settings", "Settings", Icon::Settings, Tab::Settings))
            .child(tab_row("nav-info", "Help", Icon::Help, Tab::Info));
        if narrow {
            return bar;
        }
        let (label, glyph) = if config::get().read().app_ui.sidebar_collapsed { ("Expand", Icon::ChevronRight) } else { ("Collapse", Icon::ChevronLeft) };
        bar.child(self.nav_row("nav-collapse", label, glyph, false, None, open, &p, |this, cx| this.toggle_sidebar(cx), cx))
    }

    /// Colors of the frame around the page: title bar and sidebar.
    fn navigation_palette(&self) -> Palette {
        let c = |key: &str| self.color("Navigation", key);
        let page = self.palette("MidiPlayer");
        let bg = c("BackColor");
        if bg == page.bg {
            // The theme uses one color for everything: set the frame apart from the page.
            return Palette { bg: page.s1, s1: page.s2, s2: page.s3, t1: c("TextColor"), ..page };
        }
        Palette { bg, s1: c("TabButtonHoverColor"), s2: c("TabButtonSelectedColor"), t1: c("TextColor"), ..page }
    }

    /// Bar above the page while an update is available, downloading or installed.
    fn update_banner(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let (status, latest, dismissed) = {
            let st = update::state();
            (st.status.clone(), st.latest.clone(), st.dismissed)
        };
        if dismissed || (self.tab == Tab::Settings && self.settings_section == SettingsSection::Updates) {
            return None;
        }
        let version = latest.as_ref().map(|r| r.version.clone()).unwrap_or_default();
        let mut actions = Vec::new();
        let message = match status {
            update::Status::Available => {
                actions.push(self.action(p, "upd-details", Kind::Neutral, None, "What's new", true, cx, |this, _, cx| this.show_settings(SettingsSection::Updates, cx)));
                actions.push(self.action(p, "upd-now", Kind::Primary, None, "Update now", true, cx, |_, _, _| update::install()));
                format!("Update {version} is available")
            }
            update::Status::Downloading(Some(done)) => format!("Downloading {version}, {}%", (done * 100.0).round() as u32),
            update::Status::Downloading(None) => format!("Downloading {version}"),
            update::Status::Installed => {
                actions.push(self.action(p, "upd-restart", Kind::Primary, None, "Restart now", true, cx, |this, _, cx| this.restart_app(cx)));
                format!("{version} is installed")
            }
            _ => return None,
        };
        let close = self.action(p, "upd-close", Kind::Ghost, Some(Icon::Close), "", true, cx, |_, _, _| update::dismiss());
        Some(self.banner(p, message, actions, self.tip(close, "Not now")))
    }

    /// Offers to install a downloaded copy of the app, until it is installed or closed.
    fn install_banner(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        if !self.offer_install || config::get().read().app_ui.install_offer_closed {
            return None;
        }
        let install = self.action(p, "inst-now", Kind::Primary, None, "Install", true, cx, |this, _, cx| this.install_app(cx));
        let close = self.action(p, "inst-close", Kind::Ghost, Some(Icon::Close), "", true, cx, |_, _, _| {
            config::get().update(|c| c.app_ui.install_offer_closed = true);
            console::toast("You can still install it under Settings > General");
        });
        let message = format!("Install nanoMIDIPlayer to open it from the {}", if cfg!(windows) { "Start menu" } else { "app menu" });
        Some(self.banner(p, message, vec![install], self.tip(close, "Don't show again")))
    }

    /// Bar above the page.
    fn banner(&self, p: &Palette, message: String, actions: Vec<Stateful<Div>>, close: Stateful<Div>) -> Div {
        div().pl(px(8.)).pr(px(12.)).pt(px(8.)).child(
            div()
                .rounded(px(R))
                .bg(p.s1)
                .pl(px(16.))
                .pr(px(8.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1().min_w_0().child(text(&self.theme, message, 13.0, p.t1).font_weight(FontWeight::SEMIBOLD)))
                .children(actions)
                .child(close),
        )
    }

    /// Installs the app and goes on in the installed copy.
    pub fn install_app(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = install::install() {
            log::error!("install failed: {e}");
            console::toast(format!("Couldn't install the app: {e}"));
            return;
        }
        self.offer_install = false;
        // Saves the settings before the installed copy reads them.
        self.core.shutdown();
        if install::launch() {
            cx.quit();
        } else {
            console::toast("Installed. Open it from the menu of your system.");
        }
    }

    pub fn ask_uninstall(&mut self, cx: &mut Context<Self>) {
        self.ask(
            "Uninstall nanoMIDIPlayer?",
            "Your settings and songs in Documents/nanoMIDIPlayer stay.",
            "Uninstall",
            |this, cx| match install::uninstall() {
                Ok(()) => {
                    this.core.shutdown();
                    cx.quit();
                }
                Err(e) => {
                    log::error!("uninstall failed: {e}");
                    console::toast(format!("Couldn't uninstall the app: {e}"));
                }
            },
            cx,
        );
    }

    /// Quits and starts the (updated) app again.
    pub fn restart_app(&mut self, cx: &mut Context<Self>) {
        if update::relaunch() {
            self.core.shutdown();
            cx.quit();
        } else {
            console::toast("Couldn't restart. Please start the app again.");
        }
    }

    fn toast(&self, p: &Palette) -> Option<Div> {
        let msg = console::current_toast()?;
        Some(
            div().absolute().bottom(px(16.)).left_0().right_0().flex().justify_center().opacity(console::toast_opacity()).child(
                div()
                    .max_w(px(380.))
                    .px(px(16.))
                    .py(px(10.))
                    .rounded(px(R))
                    .bg(p.menu)
                    .shadow_lg()
                    .child(text(&self.theme, msg, 13.0, p.t1).font_weight(FontWeight::SEMIBOLD)),
            ),
        )
    }

    fn apply_topmost(&mut self, window: &Window) {
        let want = config::get().read().app_ui.topmost;
        if self.topmost_applied == Some(want) {
            return;
        }
        // A new window is not on top, so there is nothing to undo on the first frame.
        if self.topmost_applied.is_none() && !want {
            self.topmost_applied = Some(false);
            return;
        }
        use raw_window_handle::HasWindowHandle;
        if let Ok(handle) = HasWindowHandle::window_handle(window) {
            set_topmost(handle.as_raw(), want);
            self.topmost_applied = Some(want);
        }
    }

    /// Runs before the first frame is drawn, so the window never shows up in a recording.
    fn apply_hide_from_capture(&mut self, window: &Window) {
        let want = config::get().read().app_ui.hide_from_capture;
        if !CAN_HIDE_FROM_CAPTURE || self.capture_hidden == want {
            return;
        }
        use raw_window_handle::HasWindowHandle;
        let done = HasWindowHandle::window_handle(window).is_ok_and(|handle| set_hidden_from_capture(handle.as_raw(), want));
        if done {
            self.capture_hidden = want;
        } else {
            // The switch must show what is really the case.
            let actual = self.capture_hidden;
            config::get().update(|c| c.app_ui.hide_from_capture = actual);
            console::toast(if want { "Could not hide the window from recordings" } else { "Could not show the window in recordings again" });
        }
    }
}

/// On Linux an app cannot ask for this, only the user can in some desktops (see the README).
pub const CAN_HIDE_FROM_CAPTURE: bool = cfg!(any(windows, target_os = "macos"));

#[cfg(windows)]
fn set_hidden_from_capture(handle: raw_window_handle::RawWindowHandle, on: bool) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let raw_window_handle::RawWindowHandle::Win32(h) = handle else { return false };
    let hwnd = HWND(h.hwnd.get() as *mut _);
    let set = |affinity| unsafe { SetWindowDisplayAffinity(hwnd, affinity) };
    let result = if on {
        // Before Windows 10 2004 the window can only be blacked out, not left out.
        set(WDA_EXCLUDEFROMCAPTURE).or_else(|_| set(WDA_MONITOR))
    } else {
        set(WDA_NONE)
    };
    if let Err(e) = &result {
        log::warn!("hide from recordings ({on}) failed: {e}");
    }
    result.is_ok()
}

#[cfg(target_os = "macos")]
fn set_hidden_from_capture(handle: raw_window_handle::RawWindowHandle, on: bool) -> bool {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    let raw_window_handle::RawWindowHandle::AppKit(h) = handle else { return false };
    unsafe {
        let view = h.ns_view.as_ptr() as *mut Object;
        let window: *mut Object = msg_send![view, window];
        if window.is_null() {
            return false;
        }
        // NSWindowSharingNone = 0, NSWindowSharingReadOnly = 1
        let sharing: usize = if on { 0 } else { 1 };
        let _: () = msg_send![window, setSharingType: sharing];
    }
    true
}

#[cfg(not(any(windows, target_os = "macos")))]
fn set_hidden_from_capture(_handle: raw_window_handle::RawWindowHandle, _on: bool) -> bool {
    false
}

#[cfg(windows)]
fn set_topmost(handle: raw_window_handle::RawWindowHandle, on: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let raw_window_handle::RawWindowHandle::Win32(h) = handle else { return };
    unsafe {
        let _ = SetWindowPos(
            HWND(h.hwnd.get() as *mut _),
            Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// X11 and XWayland: ask the window manager. Wayland has no way to request this.
#[cfg(target_os = "linux")]
fn set_topmost(handle: raw_window_handle::RawWindowHandle, on: bool) {
    use raw_window_handle::RawWindowHandle;
    let window = match handle {
        RawWindowHandle::Xcb(h) => h.window.get(),
        RawWindowHandle::Xlib(h) => h.window as u32,
        _ => {
            log::warn!("\"Always on top\" is not available on Wayland");
            return;
        }
    };
    if let Some(x) = crate::x11::get() {
        x.set_above(window, on);
    }
}

#[cfg(target_os = "macos")]
fn set_topmost(handle: raw_window_handle::RawWindowHandle, on: bool) {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    let raw_window_handle::RawWindowHandle::AppKit(h) = handle else { return };
    unsafe {
        let view = h.ns_view.as_ptr() as *mut Object;
        let window: *mut Object = msg_send![view, window];
        if !window.is_null() {
            // NSFloatingWindowLevel = 3, NSNormalWindowLevel = 0
            let level: isize = if on { 3 } else { 0 };
            let _: () = msg_send![window, setLevel: level];
        }
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn set_topmost(_handle: raw_window_handle::RawWindowHandle, _on: bool) {}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.apply_topmost(window);
        self.apply_hide_from_capture(window);
        if window.focused(cx).is_none() {
            window.focus(&self.focus);
        }
        let window_w: f32 = window.viewport_size().width.into();
        let narrow = window_w < SIDEBAR_MIN_WINDOW;
        let open = anim::slide("sidebar", !narrow && !config::get().read().app_ui.sidebar_collapsed, anim::SLOW);
        self.sidebar_width = SIDEBAR_RAIL + (SIDEBAR_OPEN - SIDEBAR_RAIL) * open;

        let page = match self.tab {
            Tab::Midi => self.player_page(Target::Midi, window, cx),
            Tab::Drums => self.player_page(Target::Drums, window, cx),
            Tab::Guitar => self.player_page(Target::Guitar, window, cx),
            Tab::Hub => self.hub_page(window, cx),
            Tab::ToQwerty => self.live_page(window, cx),
            Tab::Settings => self.settings_page(window, cx),
            Tab::Info => self.info_page(window, cx),
        };
        let p = self.palette(match self.tab {
            // Themes have no colors of their own for the guitar.
            Tab::Midi | Tab::Guitar => "MidiPlayer",
            Tab::Drums => "DrumsMacro",
            Tab::Hub => "MIDIHub",
            Tab::ToQwerty => "MidiToQWERTY",
            Tab::Settings | Tab::Info => "Settings",
        });
        let banner = self.update_banner(&p, cx).or_else(|| self.install_banner(&p, cx));
        let toast = self.toast(&p);
        let menu = self.render_menu(cx);
        let question = self.render_question(cx);
        let song_picker = self.render_song_picker(window, cx);
        let titlebar = self.titlebar(window);
        let resize = self.resize_handles(window);
        let sidebar = self.sidebar(open, narrow, cx);
        // A new page fades in.
        let (_, page_in) = anim::track("page", self.tab as i64, anim::FAST);
        let content = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            // The sidebar has another color: the page sits in it with a round corner.
            .rounded_tl(px(R))
            .bg(p.bg)
            .when_some(banner, |d, b| d.child(b))
            .child(div().flex_1().min_h_0().opacity(page_in).child(page))
            .when_some(toast, |d, t| d.child(t));
        if anim::any_running() {
            window.request_animation_frame();
        }
        div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .font_family(self.theme.ui_font.clone())
            .bg(self.navigation_palette().bg)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let key = &ev.keystroke;
                if key.key == "b" && key.modifiers.secondary() {
                    this.toggle_sidebar(cx);
                } else if key.key == "escape" {
                    this.question_open = false;
                    if this.song_picker_open {
                        this.close_song_picker(window);
                    }
                    this.open_drop = None;
                    this.close_menu();
                    cx.notify();
                }
            }))
            // Keys pressed in this window also count as hotkeys (and for recording one):
            // on Linux under Wayland the global hook does not see this window.
            // Text entries stop propagation, so typing never reaches this.
            .when(!cfg!(windows), |d| {
                d.on_key_down(|ev, _, _| {
                    if let Some(vk) = crate::keys::name_to_vk(&ev.keystroke.key) {
                        let alt = if ev.keystroke.modifiers.alt { crate::keys::ALT_FLAG } else { 0 };
                        crate::core::app_key(vk | alt);
                    }
                })
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus);
                    let closed_menu = this.close_menu();
                    if this.open_drop.take().is_some() || closed_menu {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    if this.close_menu() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.scrub.is_some() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.scrub_to(ev.position.x);
                    } else {
                        this.finish_scrub();
                    }
                    cx.notify();
                }
                if this.drag.is_some() {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.drag_to(ev.position.x);
                    } else {
                        this.drag = None;
                    }
                    cx.notify();
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| {
                if this.drag.take().is_some() | this.finish_scrub() {
                    cx.notify();
                }
            }))
            .when_some(titlebar, |d, t| d.child(t))
            // The focus is tracked here and not on the root: GPUI marks clicks on a focusable
            // element as handled, and Windows then ignores them in the title bar.
            .child(div().track_focus(&self.focus).flex().flex_1().min_h_0().child(sidebar).child(content))
            .when_some(menu, |d, m| d.child(m))
            .when_some(question, |d, q| d.child(q))
            .when_some(song_picker, |d, s| d.child(s))
            .children(resize)
    }
}

impl RootView {
    /// Custom title bar: app name, drag area and window buttons.
    ///
    /// - Windows: the buttons are hit-tested natively through `WindowControlArea`, so
    ///   snap layouts keep working.
    /// - macOS: the system draws its own buttons on the left; this is only the title.
    /// - Linux: only shown when the window has no server-side decorations (for example
    ///   GNOME on Wayland); otherwise the window manager's title bar is used.
    fn titlebar(&self, window: &Window) -> Option<gpui::Stateful<gpui::Div>> {
        let linux = cfg!(target_os = "linux");
        let mac = cfg!(target_os = "macos");
        if linux && matches!(window.window_decorations(), Decorations::Server) {
            return None;
        }
        let p = self.navigation_palette();
        let hover = p.s2;
        let maximized = window.is_maximized();

        let control = |id: &'static str, glyph: Icon, area: WindowControlArea, close: bool| {
            let hover_bg = if close { gpui::rgb(0xc42b1c).into() } else { hover };
            div()
                .id(id)
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(hover_bg))
                .window_control_area(area)
                // Drawn on a 16 px grid: other sizes blur the thin lines.
                .child(icon(glyph, 16.0, p.t2))
                .when(!cfg!(windows), |d| {
                    d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(move |_, window, _| match area {
                        WindowControlArea::Min => window.minimize_window(),
                        WindowControlArea::Max => window.zoom_window(),
                        WindowControlArea::Close => window.remove_window(),
                        WindowControlArea::Drag => {}
                    })
                })
        };

        // A theme's own logo takes the place of the app's.
        let logo = match self.theme.icons.banner.clone() {
            Some(banner) => img(banner).w(px(86.)).h(px(26.)),
            None => img(self.logo.clone()).w(px(32.)).h(px(32.)),
        };
        let title = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .pl(px(if mac { 78. } else { 14. }))
            .child(logo)
            .child(text(&self.theme, "nanoMIDIPlayer", 13.0, p.t2).font_weight(FontWeight::SEMIBOLD));

        let bar = div()
            .id("titlebar")
            .h(px(TITLEBAR_H))
            .w_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .bg(p.bg)
            .child(
                div()
                    .id("titlebar-drag")
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .window_control_area(WindowControlArea::Drag)
                    .when(linux, |d| d.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move()))
                    .child(title),
            );
        if mac {
            return Some(bar);
        }
        Some(
            bar.child(control("tb-min", Icon::WindowMinimize, WindowControlArea::Min, false))
                .child(control("tb-max", if maximized { Icon::WindowRestore } else { Icon::WindowMaximize }, WindowControlArea::Max, false))
                .child(control("tb-close", Icon::WindowClose, WindowControlArea::Close, true)),
        )
    }

    /// Invisible resize zones along the window edges, for Linux windows that draw their
    /// own decorations (there the window manager provides no resize border).
    fn resize_handles(&self, window: &Window) -> Vec<gpui::Div> {
        if !cfg!(target_os = "linux") || window.is_maximized() || !matches!(window.window_decorations(), Decorations::Client { .. }) {
            return Vec::new();
        }
        let edge = px(5.);
        let corner = px(12.);
        let zone = |cursor: CursorStyle, edge: ResizeEdge| {
            div()
                .absolute()
                .occlude()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    window.start_window_resize(edge)
                })
        };
        vec![
            zone(CursorStyle::ResizeUpDown, ResizeEdge::Top).top_0().left(corner).right(corner).h(edge),
            zone(CursorStyle::ResizeUpDown, ResizeEdge::Bottom).bottom_0().left(corner).right(corner).h(edge),
            zone(CursorStyle::ResizeLeftRight, ResizeEdge::Left).left_0().top(corner).bottom(corner).w(edge),
            zone(CursorStyle::ResizeLeftRight, ResizeEdge::Right).right_0().top(corner).bottom(corner).w(edge),
            zone(CursorStyle::ResizeUpLeftDownRight, ResizeEdge::TopLeft).top_0().left_0().w(corner).h(corner),
            zone(CursorStyle::ResizeUpRightDownLeft, ResizeEdge::TopRight).top_0().right_0().w(corner).h(corner),
            zone(CursorStyle::ResizeUpRightDownLeft, ResizeEdge::BottomLeft).bottom_0().left_0().w(corner).h(corner),
            zone(CursorStyle::ResizeUpLeftDownRight, ResizeEdge::BottomRight).bottom_0().right_0().w(corner).h(corner),
        ]
    }
}
