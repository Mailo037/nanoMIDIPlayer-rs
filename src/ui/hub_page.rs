//! MIDI Hub tab: browse, search, sort and download MIDIs from nanomidi.net.

use std::sync::atomic::Ordering;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, ObjectFit, Pixels, Point, Window, div, img, px};

use super::icons::{Icon, icon};
use super::palette::{Kind, Palette, shade};
use super::widgets::*;
use super::{DropId, DropdownOptions, EntryId, HubView, MenuItem, RootView};
use crate::{console, net};
use crate::core::Target;
use crate::hub::{self, HubStatus, SortMode};
use crate::preview::PreviewState;
use crate::slots;

const S: &str = "MIDIHub";
/// Edge of the buttons on a song card.
const CARD_BUTTON: f32 = 32.0;

impl RootView {
    pub fn ensure_hub_loaded(&mut self) {
        if self.hub_requested {
            return;
        }
        self.hub_requested = true;
        let hub = self.hub.clone();
        let version = self.hub_version.clone();
        if !matches!(hub.lock().status, HubStatus::Ready) {
            hub.lock().status = HubStatus::Loading;
        }
        std::thread::spawn(move || {
            // Show the cached list right away, then refresh it from the server.
            let cached = matches!(hub.lock().status, HubStatus::Ready)
                || match hub::load_cached() {
                    Some(data) => {
                        hub.lock().set_data(data);
                        version.fetch_add(1, Ordering::Release);
                        true
                    }
                    None => false,
                };
            match hub::fetch_data() {
                Ok(data) => {
                    let mut hub = hub.lock();
                    hub.offline = false;
                    hub.set_data(data);
                }
                Err(e) => {
                    log::warn!("Failed to load MIDI data: {e}");
                    let mut hub = hub.lock();
                    if cached {
                        hub.offline = true;
                    } else {
                        let kind = if e.to_string().to_lowercase().contains("timeout") { "Timeout" } else { "ConnectionError" };
                        hub.status = HubStatus::Error(kind.into());
                    }
                }
            }
            version.fetch_add(1, Ordering::Release);
        });
    }

    /// Loads cover images for the visible and the next page in parallel (cached per file name).
    fn load_page_images(&self) {
        let missing: Vec<String> = {
            let mut hub = self.hub.lock();
            let names: Vec<String> = hub
                .wanted_images()
                .into_iter()
                .filter(|n| !hub.images.contains_key(n))
                .collect();
            for n in &names {
                hub.images.insert(n.clone(), None);
            }
            names
        };
        for name in missing {
            let hub = self.hub.clone();
            let version = self.hub_version.clone();
            std::thread::spawn(move || {
                let image = hub::fetch_image(&name);
                hub.lock().images.insert(name, image);
                version.fetch_add(1, Ordering::Release);
            });
        }
    }

    fn hub_reset_scroll(&self) {
        self.hub_scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.hub_version.fetch_add(1, Ordering::Release);
    }

    /// Small square button on a song card.
    fn card_button(&self, id: String, colors: ButtonColors, glyph: Icon, tooltip: &'static str, on: ClickHandler) -> AnyElement {
        let spec = ButtonSpec { id: id.into(), label: "".into(), height: CARD_BUTTON, enabled: true, colors, icon: Some(glyph), key: None };
        self.tip(button(&self.theme, spec, on), tooltip).into_any_element()
    }

    fn toggle_preview(&self, key: &str, file: &str) {
        if self.preview.state_of(key).is_some() {
            self.preview.stop();
        } else {
            self.preview.start(key.to_string(), file.to_string(), self.hub_version.clone());
        }
        self.hub_version.fetch_add(1, Ordering::Release);
    }

    /// Favorite, preview, more and download buttons of one song.
    fn hub_actions(&self, index: usize, midi: &hub::HubMidi, key: &str, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let ghost = p.button(Kind::Ghost);
        let active = ButtonColors { text: p.accent_soft, ..ghost };

        let favorite = self.hub.lock().is_favorite(key);
        let fav_key = key.to_string();
        out.push(self.card_button(
            format!("hub-fav-{index}"),
            if favorite { active } else { ghost },
            if favorite { Icon::StarFilled } else { Icon::Star },
            if favorite { "Remove from favorites" } else { "Add to favorites" },
            Self::click(cx, move |this, _, cx| {
                this.hub.lock().toggle_favorite(fav_key.clone());
                this.hub_version.fetch_add(1, Ordering::Release);
                cx.notify();
            }),
        ));

        let file = midi.midi_filename.clone().filter(|f| !f.is_empty());
        if let Some(file) = file.clone() {
            let state = self.preview.state_of(key);
            let preview_key = key.to_string();
            out.push(self.card_button(
                format!("hub-preview-{index}"),
                if state.is_some() { active } else { ghost },
                if state.is_some() { Icon::Stop } else { Icon::Play },
                match state {
                    Some(PreviewState::Loading) => "Loading the preview",
                    Some(PreviewState::Playing) => "Stop the preview",
                    None => "Listen to the first 30 seconds",
                },
                Self::click(cx, move |this, _, cx| {
                    this.toggle_preview(&preview_key, &file);
                    cx.notify();
                }),
            ));
        }

        let song = midi.clone();
        let open_menu = Self::handler(cx, move |this, pos: Point<Pixels>, _, cx| {
            let items = this.hub_song_menu(&song);
            this.open_menu(pos, items);
            cx.notify();
        });
        out.push(self.card_button(
            format!("hub-more-{index}"),
            ghost,
            Icon::More,
            "More",
            Box::new(move |ev, window, cx| open_menu(ev.position(), window, cx)),
        ));

        if let Some(file) = file {
            out.push(self.card_button(
                format!("hub-dl-{index}"),
                p.button(Kind::Primary),
                Icon::Download,
                "Download and open under Play a song",
                Self::click(cx, move |this, _, cx| this.hub_load(file.clone(), false, cx)),
            ));
        }
        out
    }

    /// One line of card text, shortened with "…" to `max_w` (see [`ellipsize`]).
    fn card_line(&self, s: &str, size: f32, max_w: f32, color: gpui::Hsla) -> Div {
        text(&self.theme, ellipsize(s, size, max_w), size, color).whitespace_nowrap().overflow_hidden()
    }

    fn cover(&self, image: Option<std::sync::Arc<gpui::Image>>, size: f32, p: &Palette) -> Div {
        div()
            .w(px(size))
            .h(px(size))
            .flex_shrink_0()
            .rounded(px(R_SM))
            .bg(p.s2)
            .flex()
            .items_center()
            .justify_center()
            .child(match image {
                Some(image) => img(image).w(px(size)).h(px(size)).rounded(px(R_SM)).object_fit(ObjectFit::Cover).into_any_element(),
                None => icon(Icon::Music, (size * 0.3).clamp(16.0, 28.0), shade(p.s2, 0.16)).into_any_element(),
            })
    }

    /// Card for one song in the current view mode. Text always shortens, so the buttons
    /// keep their size and never get pushed out of the card.
    fn hub_card(&self, index: usize, midi: &hub::HubMidi, image: Option<std::sync::Arc<gpui::Image>>, width: f32, p: &Palette, cx: &Context<Self>) -> Div {
        let key = midi.key();
        let slot = slots::slot_of(&key);
        let actions = self.hub_actions(index, midi, &key, p, cx);
        let actions_w = actions.len() as f32 * (CARD_BUTTON + 4.0);

        // Right-click opens the song menu (play, download, favorite, hotkey slot, …).
        let menu_song = midi.clone();
        let base = div()
            .on_mouse_down(MouseButton::Right, Self::menu_trigger(cx, move |this| this.hub_song_menu(&menu_song)))
            .rounded(px(R))
            .bg(p.s1)
            .flex();
        let title = |size: f32, w: f32| self.card_line(&midi.name, size, w, p.t1).font_weight(FontWeight::SEMIBOLD);
        let row = div().flex_shrink_0().flex().items_center().gap(px(4.)).children(actions);
        let hotkey = |w: f32| slot.map(|n| self.card_line(&format!("Alt+{}", n + 1), 12.0, w, p.accent_soft));

        let card = match self.hub_view {
            HubView::List => {
                let text_w = width - 72.0 - 40.0 - actions_w;
                let credits = match midi.arranger.as_deref().filter(|a| !a.is_empty()) {
                    Some(arranger) if arranger == midi.uploader => format!("Arranged and uploaded by {arranger}"),
                    Some(arranger) => format!("Arranged by {arranger}, uploaded by {}", midi.uploader),
                    None => format!("Uploaded by {}", midi.uploader),
                };
                base.items_center()
                    .gap(px(12.))
                    .p(px(8.))
                    .pr(px(12.))
                    .child(self.cover(image, 72.0, p))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(title(15.0, text_w))
                            .child(self.card_line(&midi.artists, 13.0, text_w, p.t2))
                            .child(self.card_line(&credits, 12.0, text_w, p.t2))
                            .children(hotkey(text_w)),
                    )
                    .child(row)
            }
            HubView::Compact => {
                let text_w = width - 40.0 - 40.0 - actions_w;
                let subtitle = match slot {
                    Some(n) => format!("{}, Alt+{}", midi.artists, n + 1),
                    None => midi.artists.clone(),
                };
                base.items_center()
                    .gap(px(12.))
                    .p(px(8.))
                    .pr(px(12.))
                    .child(self.cover(image, 40.0, p))
                    .child(div().flex_1().min_w_0().child(title(13.0, text_w)).child(self.card_line(&subtitle, 12.0, text_w, p.t2)))
                    .child(row)
            }
            HubView::Grid => {
                let inner = width - 16.0;
                base.w(px(width))
                    .flex_shrink_0()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(8.))
                    .child(self.cover(image, inner, p))
                    .child(div().min_w_0().child(title(13.0, inner)).child(self.card_line(&midi.artists, 12.0, inner, p.t2)))
                    .child(row.justify_center())
            }
        };

        if self.slot_picker.as_deref() != Some(key.as_str()) || midi.midi_filename.as_deref().is_none_or(str::is_empty) {
            return card;
        }
        div().flex().flex_col().gap(px(4.)).child(card).child(self.slot_picker_row(midi, slot, p, cx))
    }

    /// Downloads a song and loads it into "Play a song" (optionally starting it).
    fn hub_load(&mut self, file: String, play: bool, cx: &mut Context<Self>) {
        self.hub_load_into(Target::Midi, file, play, cx);
    }

    fn hub_load_into(&mut self, target: Target, file: String, play: bool, cx: &mut Context<Self>) {
        let core = self.core.clone();
        console::toast("Downloading");
        std::thread::spawn(move || match hub::download_midi(&file) {
            Ok(path) => {
                core.use_file(target, &path);
                console::log("Downloaded MIDI File:");
                console::insert(path.display().to_string());
                if play {
                    core.start(target);
                    console::toast("Playing. Click into your game.");
                } else {
                    console::toast("Song loaded");
                }
            }
            Err(e) => {
                console::insert(format!("Download failed: {e}"));
                console::toast("Download failed");
            }
        });
        self.show_tab(target.tab(), cx);
    }

    fn hub_song_menu(&self, midi: &hub::HubMidi) -> Vec<MenuItem> {
        let key = midi.key();
        let file = midi.midi_filename.clone().filter(|f| !f.is_empty());
        let has_file = file.is_some();
        let favorite = self.hub.lock().is_favorite(&key);
        let slot = slots::slot_of(&key);
        let previewing = self.preview.state_of(&key).is_some();
        let url = midi.page_url();
        let title = if midi.artists.is_empty() { midi.name.clone() } else { format!("{} by {}", midi.name, midi.artists) };

        let (f1, f2, f3, f4) = (file.clone().unwrap_or_default(), file.clone().unwrap_or_default(), file.clone().unwrap_or_default(), file.clone().unwrap_or_default());
        let (k1, k2, k3, k4) = (key.clone(), key.clone(), key.clone(), key.clone());
        let (u1, u2) = (url.clone().unwrap_or_default(), url.clone().unwrap_or_default());
        let mut items = vec![
            MenuItem::title(ellipsize(&title, 12.0, 260.0)),
            MenuItem::new(Icon::Play, "Play now", move |this, _, cx| this.hub_load(f1.clone(), true, cx)).enabled(has_file),
            MenuItem::new(Icon::Guitar, "Play on the guitar", move |this, _, cx| this.hub_load_into(Target::Guitar, f4.clone(), true, cx)).enabled(has_file),
            MenuItem::new(Icon::Download, "Load without playing", move |this, _, cx| this.hub_load(f2.clone(), false, cx)).enabled(has_file),
            MenuItem::new(if previewing { Icon::Stop } else { Icon::Music }, if previewing { "Stop the preview" } else { "Listen to the first 30 seconds" }, move |this, _, cx| {
                this.toggle_preview(&k1, &f3);
                cx.notify();
            })
            .enabled(has_file),
            MenuItem::Separator,
            MenuItem::new(if favorite { Icon::StarFilled } else { Icon::Star }, if favorite { "Remove from favorites" } else { "Add to favorites" }, move |this, _, cx| {
                this.hub.lock().toggle_favorite(k2.clone());
                console::toast(if favorite { "Removed from favorites" } else { "Added to favorites" });
                this.hub_version.fetch_add(1, Ordering::Release);
                cx.notify();
            }),
            MenuItem::new(Icon::Keycap, match slot { Some(n) => format!("Change hotkey Alt+{}", n + 1), None => "Assign a hotkey (Alt+1 to 9)".into() }, move |this, _, cx| {
                this.slot_picker = Some(k3.clone());
                this.hub_version.fetch_add(1, Ordering::Release);
                cx.notify();
            })
            .enabled(has_file),
        ];
        if let Some(n) = slot {
            items.push(MenuItem::new(Icon::Close, format!("Remove hotkey Alt+{}", n + 1), move |this, _, cx| {
                slots::clear_song(&k4);
                console::toast(format!("Alt+{} cleared", n + 1));
                this.hub_version.fetch_add(1, Ordering::Release);
                cx.notify();
            }));
        }
        items.extend([
            MenuItem::Separator,
            MenuItem::new(Icon::External, "Open on nanomidi.net", move |_, _, _| net::open_url(&u1)).enabled(url.is_some()),
            MenuItem::new(Icon::Copy, "Copy link", move |this, _, cx| this.copy_text(u2.clone(), "Link", cx)).enabled(url.is_some()),
            MenuItem::new(Icon::Copy, "Copy song name", move |this, _, cx| this.copy_text(title.clone(), "Song name", cx)),
        ]);
        items
    }

    /// Buttons of which exactly one is active, in a common box.
    fn segments(&self, p: &Palette, children: Vec<AnyElement>) -> Div {
        div().flex().flex_shrink_0().rounded(px(R)).bg(p.s1).p(px(4.)).gap(px(4.)).children(children)
    }

    fn segment(&self, p: &Palette, id: &'static str, glyph: Option<Icon>, label: String, active: bool, on: ClickHandler) -> gpui::Stateful<Div> {
        let colors = if active { ButtonColors { hover: p.s2, ..p.button(Kind::Neutral) } } else { p.button(Kind::Ghost) };
        button(
            &self.theme,
            ButtonSpec { id: id.into(), label: label.into(), height: 28.0, enabled: true, colors, icon: glyph, key: None },
            on,
        )
        .rounded(px(R_SM))
    }

    /// Switches between large cards, compact list and grid.
    fn hub_view_switch(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let views = [
            ("hub-view-list", Icon::ViewList, HubView::List, "Large cards"),
            ("hub-view-compact", Icon::ViewCompact, HubView::Compact, "Compact list"),
            ("hub-view-grid", Icon::ViewGrid, HubView::Grid, "Grid"),
        ];
        let children = views.map(|(id, glyph, mode, tip)| {
            let on = Self::click(cx, move |this, _, cx| {
                this.hub_view = mode;
                this.slot_picker = None;
                this.hub_version.fetch_add(1, Ordering::Release);
                cx.notify();
            });
            self.tip(self.segment(p, id, Some(glyph), String::new(), self.hub_view == mode, on), tip).into_any_element()
        });
        self.segments(p, children.into())
    }

    /// All songs or only the favorites.
    fn hub_filter(&self, all: usize, favorites: usize, showing_favorites: bool, p: &Palette, cx: &Context<Self>) -> Div {
        let tabs = [("hub-tab-all", format!("All {all}"), false), ("hub-tab-fav", format!("Favorites {favorites}"), true)];
        let children = tabs.map(|(id, label, favorites)| {
            let on = Self::click(cx, move |this, _, cx| {
                {
                    let mut hub = this.hub.lock();
                    if hub.show_favorites == favorites {
                        return;
                    }
                    hub.show_favorites = favorites;
                    hub.page = 1;
                    hub.apply();
                }
                this.hub_reset_scroll();
                cx.notify();
            });
            self.segment(p, id, None, label, showing_favorites == favorites, on).into_any_element()
        });
        self.segments(p, children.into())
    }

    /// Row of Alt+1…9 buttons for assigning the song a global hotkey slot.
    fn slot_picker_row(&self, midi: &hub::HubMidi, current: Option<usize>, p: &Palette, cx: &Context<Self>) -> Div {
        let mut row = div()
            .p(px(8.))
            .rounded(px(R))
            .bg(p.s1)
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .child(text(&self.theme, "Alt +", 13.0, p.t2).px(px(4.)));
        for n in 0..slots::SLOT_COUNT {
            let active = current == Some(n);
            let song = midi.clone();
            let spec = ButtonSpec {
                id: format!("hub-slot-{n}").into(),
                label: format!("{}", n + 1).into(),
                height: CARD_BUTTON,
                enabled: true,
                colors: p.button(if active { Kind::Primary } else { Kind::Neutral }),
                icon: None,
                key: None,
            };
            row = row.child(button(
                &self.theme,
                spec,
                Self::click(cx, move |this, _, cx| {
                    if active {
                        slots::clear_song(&song.key());
                    } else {
                        slots::assign(n, &song);
                        console::insert(format!("Alt+{} → {}", n + 1, song.name));
                        console::toast(format!("Alt+{} loads {}", n + 1, song.name));
                    }
                    this.slot_picker = None;
                    this.hub_version.fetch_add(1, Ordering::Release);
                    cx.notify();
                }),
            ));
        }
        let close = self.card_button(
            "hub-slot-close".into(),
            p.button(Kind::Ghost),
            Icon::Close,
            "Cancel",
            Self::click(cx, |this, _, cx| {
                this.slot_picker = None;
                cx.notify();
            }),
        );
        row.child(div().flex_1()).child(close)
    }

    /// Centered message instead of the list.
    fn hub_message(&self, p: &Palette, title: &str, detail: &str) -> Div {
        div()
            .pt(px(96.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .child(text(&self.theme, title.to_string(), 22.0, p.t1).font_weight(FontWeight::BOLD))
            .child(self.hint(p, detail).items_center())
    }

    fn hub_pages(&self, p: &Palette, page: usize, total: usize, cx: &Context<Self>) -> Div {
        let turn = |id: &'static str, label: &'static str, delta: i64, enabled: bool| {
            self.action(p, id, Kind::Neutral, None, label, enabled, cx, move |this, _, _| {
                {
                    let mut hub = this.hub.lock();
                    let total = hub.total_pages().max(1) as i64;
                    hub.page = (hub.page as i64 + delta).clamp(1, total) as usize;
                }
                this.hub_reset_scroll();
            })
        };
        div()
            .pt(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .child(turn("hub-prev", "Previous", -1, page > 1))
            .child(text(&self.theme, format!("Page {page} of {total}"), 13.0, p.t2))
            .child(turn("hub-next", "Next", 1, page < total))
    }

    pub fn hub_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        self.ensure_hub_loaded();
        let p = self.palette(S);
        let avail = self.content_width(window);

        let search = self.entry(EntryId::Search, 0.0, "Search songs or artists", Some(Icon::Search), &p, window, cx);
        let sort_name = SortMode::NAMES[[SortMode::Newest, SortMode::Oldest, SortMode::Downloads, SortMode::Views]
            .iter()
            .position(|m| *m == self.hub.lock().sort)
            .unwrap_or(0)];
        let sort_names = SortMode::NAMES.iter().map(|s| s.to_string()).collect();
        let sort = self.dropdown(DropId::HubSort, DropdownOptions { width: 150.0, ..Default::default() }, sort_name.into(), sort_names, &p, cx, |this, i, _, _| {
            {
                let mut hub = this.hub.lock();
                hub.sort = SortMode::from_name(SortMode::NAMES[i]);
                hub.apply();
            }
            this.hub_reset_scroll();
        });
        let mut header = div()
            .pl(px(8.))
            .pr(px(12.))
            .pt(px(8.))
            .pb(px(12.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().items_center().gap(px(8.)).child(div().flex_1().min_w_0().child(search)).child(sort));

        let mut body = div().w_full().pl(px(8.)).pr(px(12.)).pb(px(16.)).flex().flex_col().gap(px(8.));
        let status = self.hub.lock().status.clone();
        match status {
            HubStatus::Loading => {
                body = body.child(self.hub_message(&p, "Loading songs", "Getting the list from nanomidi.net"));
            }
            HubStatus::Error(kind) => {
                let retry = self.action(&p, "hub-retry", Kind::Primary, Some(Icon::Restart), "Try again", true, cx, |this, _, _| {
                    this.hub_requested = false;
                    this.ensure_hub_loaded();
                });
                let status_page = self.action(&p, "hub-status", Kind::Neutral, Some(Icon::External), "Server status", true, cx, |_, _, _| {
                    net::open_url("https://status.nanomidi.net")
                });
                let detail = if kind == "Timeout" {
                    "The server took too long to answer."
                } else {
                    "Check your internet connection. The server may also be offline."
                };
                body = body.child(
                    self.hub_message(&p, "Couldn't reach nanomidi.net", detail)
                        .child(div().pt(px(16.)).flex().gap(px(8.)).child(retry).child(status_page)),
                );
            }
            HubStatus::Ready => {
                self.load_page_images();
                let (items, page, total, all_count, fav_count, showing_favs, matches, searching, offline) = {
                    let hub = self.hub.lock();
                    (
                        hub.page_items(),
                        hub.page,
                        hub.total_pages(),
                        hub.all.len(),
                        hub.favorite_count(),
                        hub.show_favorites,
                        hub.filtered.len(),
                        !hub.query.trim().is_empty(),
                        hub.offline,
                    )
                };
                let mut info = Vec::new();
                if searching {
                    info.push(if matches == 1 { "1 match".to_string() } else { format!("{matches} matches") });
                }
                if offline {
                    info.push("Offline, showing the saved list".to_string());
                }
                header = header.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(self.hub_filter(all_count, fav_count, showing_favs, &p, cx))
                        .child(div().flex_1().min_w_0().child(text(&self.theme, info.join(". "), 13.0, p.t2)))
                        .child(self.hub_view_switch(&p, cx)),
                );
                if items.is_empty() {
                    body = body.child(if showing_favs && fav_count == 0 {
                        self.hub_message(&p, "No favorites yet", "Click the star on a song to add it here.")
                    } else {
                        self.hub_message(&p, "No songs found", "Try another name or fewer letters.")
                    });
                } else {
                    // Grid tiles split the available width evenly (min 160 px per tile).
                    let columns = ((avail + 8.0) / 168.0).floor().max(1.0);
                    let tile_w = ((avail - 8.0 * (columns - 1.0)) / columns).floor();
                    let grid = self.hub_view == HubView::Grid;
                    let mut list = div().flex().gap(px(8.)).when(grid, |d| d.flex_wrap()).when(!grid, |d| d.flex_col());
                    for (i, midi) in items.iter().enumerate() {
                        let image = midi.image_filename.as_ref().and_then(|n| self.hub.lock().images.get(n).cloned().flatten());
                        list = list.child(self.hub_card(i, midi, image, if grid { tile_w } else { avail }, &p, cx));
                    }
                    body = body.child(list);
                    if total > 1 {
                        body = body.child(self.hub_pages(&p, page, total, cx));
                    }
                }
            }
        }
        let frame = scroll_frame("hub-scroll", &self.hub_scroll, p.bg, body);
        div().size_full().flex().flex_col().child(header).child(div().flex_1().min_h_0().child(frame))
    }
}
