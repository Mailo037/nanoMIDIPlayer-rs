//! Settings: categories on the left, the settings of one category on the right.
//! Every setting is a row with a label and a short explanation on the left and its control
//! on the right. Sub-settings only appear when their switch is on.

use gpui::prelude::*;
use gpui::{Context, Div, FontWeight, MouseButton, ScrollHandle, SharedString, Stateful, Window, div, px};

use super::base::Setter;
use super::icons::{Icon, icon};
use super::palette::{Kind, Palette};
use super::widgets::*;
use super::{CAN_HIDE_FROM_CAPTURE, Control, DropId, DropdownOptions, MenuItem, RootView};
use crate::config::{self, Config};
use crate::core::{Tab, Target};
use crate::update::{self, Status};
use crate::{console, install, net, slots, theme};

const S: &str = "Settings";
/// Width of the category list.
const NAV_W: f32 = 152.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSection {
    General,
    Players,
    Hotkeys,
    Library,
    Theme,
    Updates,
    Advanced,
}

impl SettingsSection {
    const ALL: [(SettingsSection, &'static str, Icon); 7] = [
        (SettingsSection::General, "General", Icon::Sliders),
        (SettingsSection::Players, "Players", Icon::Music),
        (SettingsSection::Hotkeys, "Hotkeys", Icon::Keycap),
        (SettingsSection::Library, "Library", Icon::Folder),
        (SettingsSection::Theme, "Theme", Icon::Palette),
        (SettingsSection::Updates, "Updates", Icon::Download),
        (SettingsSection::Advanced, "Advanced", Icon::Terminal),
    ];
}

impl RootView {
    fn set_switch(&self, id: &'static str, checked: bool, p: &Palette, cx: &Context<Self>, set: Setter) -> Stateful<Div> {
        let h = Self::handler(cx, move |this, on: bool, _, cx| {
            config::get().update(|c| set(c, on));
            this.core.bump();
            cx.notify();
        });
        switch(id, checked, p.switch(), h)
    }

    /// Row with a switch.
    #[allow(clippy::too_many_arguments)]
    fn switch_row(&self, p: &Palette, id: &'static str, label: &str, description: &str, on: bool, cx: &Context<Self>, set: Setter) -> Div {
        self.form_row(p, label, description, self.set_switch(id, on, p, cx, set))
    }

    /// Neutral text button for a row.
    fn row_button(
        &self,
        p: &Palette,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        enabled: bool,
        cx: &Context<Self>,
        f: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        self.action(p, id, Kind::Neutral, None, label, enabled, cx, move |this, _, cx| f(this, cx))
    }

    /// Category list on the left.
    fn settings_nav(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let has_update = matches!(update::state().status, Status::Available | Status::Installed);
        let mut nav = div().w(px(NAV_W)).flex_shrink_0().flex().flex_col().gap(px(4.));
        for (section, label, glyph) in SettingsSection::ALL {
            let selected = self.settings_section == section;
            let hover = if selected { p.s2 } else { p.s1 };
            let color = if selected { p.t1 } else { p.t2 };
            nav = nav.child(
                div()
                    .id(label)
                    .h(px(ROW_H))
                    .px(px(12.))
                    .rounded(px(R))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(p.s2))
                    .hover(move |s| s.bg(hover))
                    .child(icon(glyph, 16.0, color))
                    .child(div().flex_1().child(text(&self.theme, label, 13.0, color).font_weight(FontWeight::SEMIBOLD)))
                    .when(section == SettingsSection::Updates && has_update, |d| d.child(dot(p.accent_soft)))
                    .on_click(cx.listener(move |this, _, _, cx| this.show_settings(section, cx))),
            );
        }
        nav
    }

    // ----------------------------------------------------------------- General

    fn general_settings(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let ui = config::get().read().app_ui.clone();
        let window = self
            .card(p)
            .child(self.switch_row(p, "a-top", "Always on top", "Keeps this window above all others", ui.topmost, cx, |c, v| c.app_ui.topmost = v))
            .when(CAN_HIDE_FROM_CAPTURE, |d| {
                d.child(self.switch_row(
                    p,
                    "a-capture",
                    "Hide from recordings",
                    if cfg!(target_os = "macos") {
                        "From macOS 15 on, many recording apps show this window anyway. Make a test first"
                    } else {
                        "You still see this window, but streams, videos and screenshots don't"
                    },
                    ui.hide_from_capture,
                    cx,
                    |c, v| c.app_ui.hide_from_capture = v,
                ))
            })
            .child(self.switch_row(p, "a-tooltip", "Tooltips", "Help text when the mouse is over a button", ui.tooltip, cx, |c, v| c.app_ui.tooltip = v));
        let playback = self
            .card(p)
            .child(self.switch_row(
                p,
                "a-focus-pause",
                "Pause when you leave the game",
                "Continues when you go back to it",
                ui.pause_on_focus_loss,
                cx,
                |c, v| c.app_ui.pause_on_focus_loss = v,
            ))
            .child(self.switch_row(p, "a-timestamp", "Show the position", "Time and line in the picture of the song", ui.timestamp, cx, |c, v| c.app_ui.timestamp = v))
            .child(self.switch_row(p, "a-console", "Show the log", "At the bottom of the player pages", ui.console, cx, |c, v| {
                c.app_ui.console = v;
                console::set_enabled(v);
            }));
        let mut parts = vec![self.section(p, "Window", window), self.section(p, "Playback", playback)];
        if install::SUPPORTED {
            parts.push(self.section(p, "App", self.card(p).child(self.install_row(p, cx))));
        }
        parts
    }

    /// Installs or removes the app.
    fn install_row(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        if install::running_installed() {
            let remove = self.action(p, "app-uninstall", Kind::Danger, None, "Uninstall", true, cx, |this, _, cx| this.ask_uninstall(cx));
            return self.form_row(p, "Installed on this computer", "Your settings and songs stay when you uninstall it", remove);
        }
        let hint = if install::is_installed() {
            "It is installed already. This replaces it with the version you are running now"
        } else if cfg!(windows) {
            "Adds it to the Start menu, the desktop and the list of installed apps"
        } else {
            "Adds it to the app menu"
        };
        let add = self.row_button(p, "app-install", "Install", true, cx, |this, cx| this.install_app(cx));
        self.form_row(p, "Install on this computer", hint, add)
    }

    // ----------------------------------------------------------------- Players

    /// Settings that every player has.
    fn player_settings(&mut self, target: Target, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let cfg = config::get().read().clone();
        let (title, hold, module) = match target {
            Target::Midi => ("Play a song", cfg.midi_player.custom_hold_length.enabled, cfg.midi_player.input_module.clone()),
            Target::Drums => ("Play drums", cfg.drums.custom_hold_length.enabled, cfg.drums.input_module.clone()),
            Target::Guitar => ("Play guitar", cfg.guitar.custom_hold_length.enabled, cfg.guitar.input_module.clone()),
        };
        let (loop_song, release, fail) = (cfg.loop_song(target), cfg.release_on_pause(target), cfg.random_fail(target).enabled);
        let (note_len, speed_fail, wrong_notes, step) = match target {
            Target::Midi => (Control::MidiNoteLength, Control::MidiSpeedFail, Some(Control::MidiTransposeFail), Control::MidiDecreaseSize),
            Target::Drums => (Control::DrumsNoteLength, Control::DrumsSpeedFail, None, Control::DrumsDecreaseSize),
            Target::Guitar => (Control::GuitarNoteLength, Control::GuitarSpeedFail, Some(Control::GuitarTransposeFail), Control::GuitarDecreaseSize),
        };
        let pick = |song: Setter, drums: Setter, guitar: Setter| match target {
            Target::Midi => song,
            Target::Drums => drums,
            Target::Guitar => guitar,
        };
        let id = |song: &'static str, drums: &'static str, guitar: &'static str| match target {
            Target::Midi => song,
            Target::Drums => drums,
            Target::Guitar => guitar,
        };

        let mut card = self
            .card(p)
            .child(self.switch_row(
                p,
                id("s-loop", "d-loop", "g-loop"),
                "Repeat song",
                "Starts again at the end",
                loop_song,
                cx,
                pick(|c, v| c.midi_player.loop_song = v, |c, v| c.drums.loop_song = v, |c, v| c.guitar.loop_song = v),
            ))
            .child(self.switch_row(
                p,
                id("s-release", "d-release", "g-release"),
                "Release on pause",
                "Lets go of all keys while paused",
                release,
                cx,
                pick(
                    |c, v| c.midi_player.release_on_pause = v,
                    |c, v| c.drums.release_on_pause = v,
                    |c, v| c.guitar.release_on_pause = v,
                ),
            ))
            .child(self.switch_row(
                p,
                id("s-hold", "d-hold", "g-hold"),
                "Fixed note length",
                "Releases every key after a set time",
                hold,
                cx,
                pick(
                    |c, v| c.midi_player.custom_hold_length.enabled = v,
                    |c, v| c.drums.custom_hold_length.enabled = v,
                    |c, v| c.guitar.custom_hold_length.enabled = v,
                ),
            ));
        if hold {
            let c = self.value_control(note_len, p, window, cx);
            card = card.child(self.form_row(p, "Length in seconds", "", c));
        }
        card = card.child(self.switch_row(
            p,
            id("s-fail", "d-fail", "g-fail"),
            "Human mistakes",
            "Plays slightly off on purpose",
            fail,
            cx,
            pick(
                |c, v| c.midi_player.random_fail.enabled = v,
                |c, v| c.drums.random_fail.enabled = v,
                |c, v| c.guitar.random_fail.enabled = v,
            ),
        ));
        if fail {
            let c = self.value_control(speed_fail, p, window, cx);
            card = card.child(self.form_row(p, "Timing mistakes in %", "", c));
            if let Some(control) = wrong_notes {
                let c = self.value_control(control, p, window, cx);
                card = card.child(self.form_row(p, "Wrong notes in %", "", c));
            }
        }
        let c = self.value_control(step, p, window, cx);
        card = card.child(self.form_row(p, "Speed step in %", "What the Slower and Faster hotkeys change", c));
        // The two key-press methods only exist on Windows.
        if cfg!(windows) {
            let (id, set): (_, fn(&mut Config, String)) = match target {
                Target::Midi => (DropId::MidiModule, |c, m| c.midi_player.input_module = m),
                Target::Drums => (DropId::DrumsModule, |c, m| c.drums.input_module = m),
                Target::Guitar => (DropId::GuitarModule, |c, m| c.guitar.input_module = m),
            };
            let module = self.module_select(id, module, p, cx, set);
            card = card.child(self.form_row(p, "Key press method", "Try \"keyboard\" if a game ignores the keys", module));
        }
        self.section(p, title, card)
    }

    // ----------------------------------------------------------------- Hotkeys

    fn hotkey_settings(&self, p: &Palette, window: &Window, cx: &mut Context<Self>) -> Vec<Div> {
        let reset_all = self.row_button(p, "hk-reset-all", "Reset all", true, cx, |this, _| {
            let defaults = Config::defaults().hotkeys;
            config::get().update(|c| c.hotkeys = defaults);
            this.core.bump();
            console::toast("Hotkeys reset");
        });
        let playback = self.hotkey_section(p, S, cx).child(div().flex().child(reset_all));

        // What the category list, the insets, the key and the buttons leave for the name.
        let name_w = self.content_width(window) - NAV_W - 262.0;
        let rows: Vec<Div> = (0..slots::SLOT_COUNT).map(|n| self.slot_row(n, name_w, p, cx)).collect();
        let slots = self
            .section(p, "Song hotkeys", self.card(p).gap(px(4.)).children(rows))
            .child(self.hint(p, "Press Alt and a number anywhere to load that song."));
        vec![playback, slots]
    }

    /// One Alt+number hotkey with its song.
    fn slot_row(&self, n: usize, name_w: f32, p: &Palette, cx: &Context<Self>) -> Div {
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(40.))
            .child(div().w(px(56.)).flex().child(keycap(&self.theme, &format!("Alt+{}", n + 1), p.t1)));
        let label = |s: &str, color| {
            div().flex_1().min_w_0().overflow_hidden().child(text(&self.theme, ellipsize(s, 13.0, name_w), 13.0, color).whitespace_nowrap())
        };
        let Some(song) = slots::get(n) else {
            let add = self.action(p, format!("slot-add-{n}"), Kind::Neutral, None, "Add song", true, cx, move |this, window, cx| this.open_song_picker(n, window, cx));
            return row.child(label("Empty", p.t2)).child(add);
        };
        let load = self.row_button(p, format!("slot-load-{n}"), "Load", true, cx, move |this, cx| this.load_slot(n, cx));
        let change = self.action(p, format!("slot-change-{n}"), Kind::Ghost, Some(Icon::Search), "", true, cx, move |this, window, cx| this.open_song_picker(n, window, cx));
        let clear = self.action(p, format!("slot-clear-{n}"), Kind::Ghost, Some(Icon::Close), "", true, cx, move |this, _, _| this.clear_slot(n));
        row.on_mouse_down(
            MouseButton::Right,
            Self::menu_trigger(cx, move |_| {
                vec![
                    MenuItem::new(Icon::Play, "Load", move |this, _, cx| this.load_slot(n, cx)),
                    MenuItem::new(Icon::Search, "Pick another song", move |this, window, cx| this.open_song_picker(n, window, cx)),
                    MenuItem::Separator,
                    MenuItem::new(Icon::Close, "Remove from this hotkey", move |this, _, _| this.clear_slot(n)),
                ]
            }),
        )
        .child(label(&song.name, p.t1))
        .child(load)
        .child(self.tip(change, "Pick another song"))
        .child(self.tip(clear, "Remove from this hotkey"))
    }

    fn load_slot(&mut self, n: usize, cx: &mut Context<Self>) {
        slots::activate(&self.core, n);
        self.show_tab(Tab::Midi, cx);
    }

    // ----------------------------------------------------------------- Library

    fn library_settings(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let ui = config::get().read().app_ui.clone();
        let kept = crate::hub::kept_download_count();
        let (songs, drums, guitar) = {
            let st = self.core.state.lock();
            (st.midi.files.len(), st.drums.files.len(), st.guitar.files.len())
        };
        let danger = |id: &'static str, label: &'static str, enabled: bool, f: fn(&mut Self, &mut Context<Self>)| {
            self.action(p, id, Kind::Danger, None, label, enabled, cx, move |this, _, cx| f(this, cx))
        };
        let delete = danger("delete-downloads", "Delete all", kept > 0, |this, cx| {
            let text = format!("{} songs will be deleted from your computer.", crate::hub::kept_download_count());
            this.ask(
                "Delete all downloaded songs?",
                text,
                "Delete all",
                |this, _| {
                    let n = crate::hub::delete_kept_downloads();
                    console::toast(format!("{n} songs deleted"));
                    this.core.load_saved_files(Target::Midi);
                    this.core.reload_downloads(Target::Midi);
                },
                cx,
            )
        });
        let clear_songs = danger("clear-midi", "Clear list", songs > 0, |this, cx| this.ask_clear_list(Target::Midi, cx));
        let clear_drums = danger("clear-drums", "Clear list", drums > 0, |this, cx| this.ask_clear_list(Target::Drums, cx));
        let clear_guitar = danger("clear-guitar", "Clear list", guitar > 0, |this, cx| this.ask_clear_list(Target::Guitar, cx));
        let count = |n: usize| if n == 1 { "1 song".to_string() } else { format!("{n} songs") };
        let open = self.row_button(p, "open-midis", "Open folder", true, cx, |_, _| net::open_folder(&config::midis_dir()));
        let downloads = self
            .card(p)
            .child(self.switch_row(
                p,
                "a-keep-dl",
                "Keep all downloads",
                &format!("When off, only the last {} songs from the MIDI Hub are kept", crate::hub::RECENT_LIMIT),
                ui.keep_downloads,
                cx,
                |c, v| c.app_ui.keep_downloads = v,
            ))
            .child(self.form_row(p, "Songs folder", "Documents/nanoMIDIPlayer/Midis", open))
            .child(self.form_row(p, "Downloaded songs", &count(kept), delete));
        let lists = self
            .card(p)
            .child(self.form_row(p, "Play a song", &count(songs), clear_songs))
            .child(self.form_row(p, "Play drums", &count(drums), clear_drums))
            .child(self.form_row(p, "Play guitar", &count(guitar), clear_guitar));
        vec![self.section(p, "Downloads", downloads), self.section(p, "Song lists", lists)]
    }

    // ------------------------------------------------------------------- Theme

    fn theme_settings(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let ui = config::get().read().app_ui.clone();
        let (mut names, loaded): (Vec<String>, bool) = {
            let t = self.themes.lock();
            (t.remote.iter().map(|(n, _)| n.clone()).collect(), t.loaded)
        };
        let active = self.theme.name.clone();
        if !names.contains(&active) {
            names.push(active.clone());
        }
        names.extend(theme::custom_theme_names());
        let options = DropdownOptions { width: 200.0, ..Default::default() };
        let select = self.dropdown(DropId::Theme, options, active, names.clone(), p, cx, move |this, i, _, _| {
            let Some(name) = names.get(i).cloned() else { return };
            config::get().update(|c| c.app_ui.force_theme = false);
            let remote = this.themes.lock().remote.clone();
            let pending = this.pending_theme.clone();
            console::toast(format!("Loading {name}"));
            std::thread::spawn(move || match theme::install_theme(&name, &remote) {
                Ok(t) => *pending.lock() = Some(t),
                Err(e) => console::toast(format!("Theme error: {e}")),
            });
        });
        let open = self.row_button(p, "open-custom-themes", "Open folder", true, cx, |_, _| net::open_folder(&theme::custom_themes_dir()));
        vec![
            self.card(p)
                .child(self.form_row(p, "Theme", if loaded { "From nanomidi.net and your own" } else { "Loading the list" }, select))
                .child(self.switch_row(p, "a-force", "Always use the default theme", "Goes back to it on every start", ui.force_theme, cx, |c, v| c.app_ui.force_theme = v))
                .child(self.form_row(p, "Your own themes", "Put theme files (.json) here, then pick them above", open)),
        ]
    }

    // ----------------------------------------------------------------- Updates

    fn update_settings(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let ui = config::get().read().app_ui.clone();
        let (status, latest, last_checked) = {
            let st = update::state();
            (st.status.clone(), st.latest.clone(), st.last_checked.clone())
        };
        let current = format!("v{}", update::current_version());
        let latest_v = latest.as_ref().map(|r| r.version.clone()).unwrap_or_default();

        let (headline, detail) = match &status {
            Status::Idle => ("Not checked yet".to_string(), format!("You have {current}.")),
            Status::Checking => ("Checking for updates".to_string(), format!("You have {current}.")),
            Status::UpToDate => (
                "You're up to date".to_string(),
                match last_checked {
                    Some(t) => format!("You have {current}. Last checked {t}."),
                    None => format!("You have {current}."),
                },
            ),
            Status::Available => (format!("Update {latest_v} is available"), format!("You have {current}.")),
            Status::Downloading(done) => (
                match done {
                    Some(done) => format!("Downloading {latest_v}, {}%", (done * 100.0).round() as u32),
                    None => format!("Downloading {latest_v}"),
                },
                "You can keep using the app.".to_string(),
            ),
            Status::Installed => (format!("{latest_v} is installed"), "Restart the app to use it.".to_string()),
            Status::Error(e) => ("Update failed".to_string(), e.clone()),
        };

        let mut buttons = div().pt(px(4.)).flex().flex_wrap().gap(px(8.));
        match &status {
            Status::Available => {
                buttons = buttons.child(self.action(p, "upd-install", Kind::Primary, Some(Icon::Download), "Update now", true, cx, |_, _, _| update::install()));
            }
            Status::Installed => {
                buttons = buttons.child(self.action(p, "upd-restart-s", Kind::Primary, None, "Restart now", true, cx, |this, _, cx| this.restart_app(cx)));
            }
            _ => {}
        }
        let can_check = !matches!(status, Status::Checking | Status::Downloading(_) | Status::Installed);
        let page = latest.as_ref().map(|r| r.page_url.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| format!("{}/releases", super::FORK_REPO));
        buttons = buttons
            .child(self.row_button(p, "upd-check", "Check now", can_check, cx, |_, _| update::check(false)))
            .child(self.action(p, "upd-page", Kind::Neutral, Some(Icon::External), "Release page", true, cx, move |_, _, _| net::open_url(&page)));

        let progress = match status {
            Status::Downloading(done) => Some(
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded_full()
                    .bg(p.s3)
                    .child(div().h_full().w(gpui::relative(done.unwrap_or(0.05))).rounded_full().bg(p.accent)),
            ),
            _ => None,
        };
        let mut parts = vec![
            self.card(p)
                .py(px(16.))
                .child(div().flex().flex_col().gap(px(2.)).child(self.heading(p, headline)).child(self.hint(p, &detail)))
                .when_some(progress, |d, bar| d.child(bar))
                .child(buttons),
        ];

        if let Some(r) = latest.as_ref().filter(|r| !r.notes.is_empty() && update::is_newer(&r.version, &update::current_version())) {
            let mut notes = self.card(p).gap(px(4.));
            for line in r.notes.lines().map(str::trim).filter(|l| !l.is_empty()).take(14) {
                let line = line.replace("**", "");
                notes = notes.child(if let Some(h) = line.strip_prefix("## ").or_else(|| line.strip_prefix("# ")) {
                    paragraph(&self.theme, h, 13.0, p.t1).font_weight(FontWeight::SEMIBOLD)
                } else if let Some(item) = line.strip_prefix("* ").or_else(|| line.strip_prefix("- ")) {
                    self.hint(p, &format!("• {item}"))
                } else {
                    self.hint(p, &line)
                });
            }
            let date = if r.published.is_empty() { String::new() } else { format!(" ({})", r.published) };
            parts.push(self.section(p, format!("What's new in {}{date}", r.version), notes));
        }
        let options = self
            .card(p)
            .child(self.switch_row(p, "a-updates", "Check on every start", "", ui.check_for_updates, cx, |c, v| c.app_ui.check_for_updates = v))
            .child(self.switch_row(
                p,
                "a-auto-update",
                "Install updates automatically",
                "Downloads them in the background, ready after the next start",
                ui.auto_update,
                cx,
                |c, v| {
                    c.app_ui.auto_update = v;
                    if v {
                        c.app_ui.check_for_updates = true;
                    }
                },
            ));
        parts.push(self.section(p, "Options", options));
        parts
    }

    // ---------------------------------------------------------------- Advanced

    fn advanced_settings(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<Div> {
        let ui = config::get().read().app_ui.clone();
        let terminal = div()
            .flex()
            .gap(px(8.))
            .child(self.row_button(p, "open-console", "Open", true, cx, |_, _| crate::logging::open_console()))
            .child(self.row_button(p, "close-console", "Close", true, cx, |_, _| crate::logging::close_console()));
        let logs = self.row_button(p, "open-logs", "Open folder", true, cx, |_, _| net::open_folder(&config::base_dir().join("logs")));
        let data = self.row_button(p, "open-data", "Open folder", true, cx, |_, _| net::open_folder(&config::base_dir()));
        let diagnostics = self
            .card(p)
            .child(self.form_row(p, "Debug console", "The detailed log in a terminal", terminal))
            .child(self.form_row(p, "Log files", "Documents/nanoMIDIPlayer/logs", logs));
        let data = self
            .card(p)
            .child(self.form_row(p, "Data folder", "Settings, themes and songs", data))
            .child(self.switch_row(
                p,
                "a-telemetry",
                "Usage statistics",
                "Tells nanomidi.net that the app is running, without your name. Used after a restart",
                ui.send_telemetry,
                cx,
                |c, v| c.app_ui.send_telemetry = v,
            ));
        vec![self.section(p, "Finding problems", diagnostics), self.section(p, "Data", data)]
    }

    pub fn settings_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette(S);
        let mut parts: Vec<Div> = match self.settings_section {
            SettingsSection::General => self.general_settings(&p, cx),
            SettingsSection::Players => Target::ALL.map(|target| self.player_settings(target, &p, window, cx)).into(),
            SettingsSection::Hotkeys => self.hotkey_settings(&p, window, cx),
            SettingsSection::Library => self.library_settings(&p, cx),
            SettingsSection::Theme => self.theme_settings(&p, cx),
            SettingsSection::Updates => self.update_settings(&p, cx),
            SettingsSection::Advanced => self.advanced_settings(&p, cx),
        };
        if !matches!(self.settings_section, SettingsSection::Theme | SettingsSection::Updates) {
            // These start with a heading: put it on one line with the first category.
            let first = parts.remove(0);
            parts.insert(0, first.pt(px(8.)));
        }
        let (_, fade_in) = super::anim::track("settings", self.settings_section as i64, super::anim::FAST);
        let handle: ScrollHandle = self.settings_scroll.clone();
        div()
            .size_full()
            .flex()
            .child(div().pl(px(8.)).pt(px(8.)).child(self.settings_nav(&p, cx)))
            .child(div().flex_1().min_w_0().h_full().pl(px(8.)).opacity(fade_in).child(self.page("settings-page", &p, &handle, parts)))
    }
}
