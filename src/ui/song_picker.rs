//! Puts songs on the hotkeys Alt+1 to 9: a dialog that picks a song for one hotkey
//! (Settings), and menu items that pick a hotkey for one song (hub and player).

use std::sync::atomic::Ordering;

use gpui::prelude::*;
use gpui::{AnyElement, Context, ElementId, FontWeight, ScrollHandle, Stateful, Window, div, px};

use super::icons::Icon;
use super::palette::{Kind, Palette};
use super::widgets::*;
use super::{EntryId, EntryState, MenuItem, RootView, anim};
use crate::hub::{self, HubStatus};
use crate::slots::{self, SlotSong};
use crate::console;

/// How many songs each part of the list shows; the search finds the rest.
const LIMIT: usize = 50;
const WIDTH: f32 = 460.0;

#[derive(Clone)]
struct Choice {
    song: SlotSong,
    detail: String,
}

pub struct SongPicker {
    slot: usize,
    query: String,
    /// Songs in the list of "Play a song".
    own: Vec<Choice>,
    hub: Vec<Choice>,
    /// `hub_version` the lists were made with.
    version: u64,
    scroll: ScrollHandle,
}

impl RootView {
    /// Opens the dialog that picks the song for hotkey `slot`.
    pub fn open_song_picker(&mut self, slot: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.song_picker = Some(SongPicker {
            slot,
            query: String::new(),
            own: Vec::new(),
            hub: Vec::new(),
            version: 0,
            scroll: ScrollHandle::new(),
        });
        self.song_picker_open = true;
        self.search_song_picker(String::new());
        // Typing searches right away.
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.entries.insert(EntryId::SongPicker, EntryState { focus, buffer: String::new(), editing: true });
        cx.notify();
    }

    pub(super) fn close_song_picker(&mut self, window: &mut Window) {
        self.song_picker_open = false;
        window.focus(&self.focus);
    }

    pub(super) fn song_picker_query(&self) -> String {
        self.song_picker.as_ref().map(|s| s.query.clone()).unwrap_or_default()
    }

    /// Fills the lists of the dialog with the songs that fit `query`.
    pub(super) fn search_song_picker(&mut self, query: String) {
        let Some(picker) = self.song_picker.as_mut() else { return };
        let files = self.core.state.lock().midi.files.clone();
        picker.version = self.hub_version.load(Ordering::Acquire);
        let hub = self.hub.lock();
        let own: Vec<Choice> = files
            .iter()
            .map(|path| {
                let song = SlotSong::from_file(path, &hub);
                let artists = hub.all.iter().find(|m| m.key() == song.key).map(|m| m.artists.clone());
                Choice { song, detail: artists.unwrap_or_else(|| "On this computer".into()) }
            })
            .collect();
        picker.hub = hub
            .search(&query)
            .into_iter()
            .filter_map(|m| Some(Choice { song: SlotSong::from_hub(m)?, detail: m.artists.clone() }))
            .filter(|c| !own.iter().any(|o| o.song.key == c.song.key))
            .take(LIMIT)
            .collect();
        picker.own = own.into_iter().filter(|c| hub::matches(&query, &c.song.name, &c.detail)).take(LIMIT).collect();
        if picker.query != query {
            picker.query = query;
            picker.scroll.set_offset(gpui::point(px(0.), px(0.)));
        }
    }

    /// Enter in the search field takes the song at the top.
    pub(super) fn pick_first_song(&mut self, window: &mut Window) {
        let Some(picker) = self.song_picker.as_ref().filter(|_| self.song_picker_open) else { return };
        if let Some(choice) = picker.own.first().or(picker.hub.first()) {
            let (slot, song) = (picker.slot, choice.song.clone());
            self.assign_slot(slot, song);
            self.close_song_picker(window);
        }
    }

    fn assign_slot(&self, slot: usize, song: SlotSong) {
        let name = song.name.clone();
        slots::assign(slot, song);
        console::insert(format!("Alt+{} → {name}", slot + 1));
        console::toast(format!("Alt+{} loads {name}", slot + 1));
        self.hub_version.fetch_add(1, Ordering::Release);
    }

    pub fn clear_slot(&self, slot: usize) {
        slots::clear(slot);
        console::toast(format!("Alt+{} is empty now", slot + 1));
        self.hub_version.fetch_add(1, Ordering::Release);
    }

    /// Picks a MIDI file from the computer for `slot` (off the UI thread).
    fn pick_slot_file(&self, slot: usize) {
        let (hub, version) = (self.hub.clone(), self.hub_version.clone());
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new().add_filter("MIDI files", &["mid", "midi"]).set_title("Select MIDI File").pick_file();
            let Some(path) = picked else { return };
            let song = SlotSong::from_file(&path.to_string_lossy(), &hub.lock());
            console::toast(format!("Alt+{} loads {}", slot + 1, song.name));
            slots::assign(slot, song);
            version.fetch_add(1, Ordering::Release);
        });
    }

    /// Menu items that give `song` a hotkey or take it away (`None`: there is no song).
    pub fn slot_items(&self, song: Option<SlotSong>) -> Vec<MenuItem> {
        let current = song.as_ref().and_then(|s| slots::slot_of(&s.key));
        let label = match current {
            Some(n) => format!("Change hotkey Alt+{}", n + 1),
            None => "Assign a hotkey (Alt+1 to 9)".into(),
        };
        let enabled = song.is_some();
        let assign = MenuItem::new(Icon::Keycap, label, move |this, window, cx| {
            let Some(song) = song.clone() else { return };
            let mut items = vec![MenuItem::title("Load this song with")];
            items.extend((0..slots::SLOT_COUNT).map(|n| {
                let song = song.clone();
                let taken = slots::get(n).map_or("Empty".into(), |s| ellipsize(&s.name, 12.0, 180.0));
                MenuItem::check(format!("Alt+{}", n + 1), current == Some(n), move |this, _, _| this.assign_slot(n, song.clone())).hint(taken)
            }));
            this.open_menu(window.mouse_position(), items);
            cx.notify();
        });
        let mut items = vec![assign.enabled(enabled)];
        if let Some(n) = current {
            items.push(MenuItem::new(Icon::Close, format!("Remove hotkey Alt+{}", n + 1), move |this, _, _| this.clear_slot(n)));
        }
        items
    }

    fn choice_row(&self, id: ElementId, choice: &Choice, slot: usize, open: bool, p: &Palette, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let hover = p.s2;
        let song = choice.song.clone();
        let line = |s: &str, size: f32, color| text(&self.theme, ellipsize(s, size, WIDTH - 130.0), size, color).whitespace_nowrap();
        div()
            .id(id)
            .h(px(48.))
            .flex_shrink_0()
            .px(px(12.))
            .rounded(px(R))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(line(&choice.song.name, 13.0, p.t1).font_weight(FontWeight::SEMIBOLD))
                    .child(line(&choice.detail, 12.0, p.t2)),
            )
            .children(slots::slot_of(&choice.song.key).map(|n| keycap(&self.theme, &format!("Alt+{}", n + 1), p.t2)))
            .when(open, |d| {
                d.cursor_pointer().hover(move |s| s.bg(hover)).on_click(cx.listener(move |this, _, window, cx| {
                    this.assign_slot(slot, song.clone());
                    this.close_song_picker(window);
                    cx.notify();
                }))
            })
    }

    pub(super) fn render_song_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.song_picker_open;
        let opacity = anim::fade("song-picker", open);
        if !open && opacity < 0.01 {
            self.song_picker = None;
        }
        if self.song_picker.as_ref()?.version != self.hub_version.load(Ordering::Acquire) {
            // The song list from the server arrived.
            self.search_song_picker(self.song_picker_query());
        }
        let p = self.palette("Settings");
        let search = self.entry(EntryId::SongPicker, 0.0, "Search songs or artists", Some(Icon::Search), &p, window, cx);
        let picker = self.song_picker.as_ref()?;
        let slot = picker.slot;

        let title = |s: &'static str| div().px(px(12.)).pt(px(8.)).pb(px(4.)).child(text(&self.theme, s, 12.0, p.t2));
        let mut list = div().w_full().pr(px(12.)).flex().flex_col();
        for (name, id, choices) in [("Your songs", "picker-own", &picker.own), ("MIDI Hub", "picker-hub", &picker.hub)] {
            if !choices.is_empty() {
                list = list.child(title(name));
            }
            for (i, choice) in choices.iter().enumerate() {
                list = list.child(self.choice_row(ElementId::NamedInteger(id.into(), i as u64), choice, slot, open, &p, cx));
            }
        }
        let status = match self.hub.lock().status {
            HubStatus::Loading => Some("Loading the songs from nanomidi.net"),
            HubStatus::Error(_) => Some("Couldn't reach nanomidi.net. You can still open a file."),
            HubStatus::Ready if picker.own.is_empty() && picker.hub.is_empty() => Some("No songs found. Try another name or fewer letters."),
            HubStatus::Ready => None,
        };
        if let Some(status) = status {
            list = list.child(div().p(px(12.)).child(self.hint(&p, status)));
        }

        let window_h: f32 = window.viewport_size().height.into();
        let file = self.action(&p, "picker-file", Kind::Neutral, Some(Icon::Folder), "Open file", open, cx, move |this, window, _| {
            this.close_song_picker(window);
            this.pick_slot_file(slot);
        });
        let cancel = self.action(&p, "picker-cancel", Kind::Neutral, None, "Cancel", open, cx, |this, window, _| this.close_song_picker(window));
        let card = div()
            .w(px(WIDTH))
            .bg(p.s1)
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(self.heading(&p, format!("Pick a song for Alt+{}", slot + 1)))
            .child(search)
            .child(div().h(px((window_h - 260.0).clamp(200.0, 380.0))).child(scroll_frame("song-picker-list", &picker.scroll, p.s1, list)))
            .child(div().flex().justify_between().child(file).child(cancel));
        Some(self.modal(card, open, opacity, 2, cx, Self::close_song_picker))
    }
}
