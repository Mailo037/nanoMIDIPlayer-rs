//! Short transitions for state changes: nothing in the app just pops in or out.
//!
//! A transition is found by its key. The render code reports the current value on every
//! frame; when the value changes, the transition starts by itself. The root view keeps
//! drawing frames while [`any_running`] is true.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Fades and small moves (switches, icons, menus).
pub const FAST: u64 = 160;
/// The sidebar.
pub const SLOW: u64 = 220;

struct Track {
    value: i64,
    previous: i64,
    started: Option<Instant>,
    duration: Duration,
}

thread_local! {
    static TRACKS: RefCell<HashMap<String, Track>> = RefCell::new(HashMap::new());
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// The value before the last change and how far the change has come (0..1, 1 = done).
/// The first value seen for a key counts as done.
pub fn track(key: &str, value: i64, ms: u64) -> (i64, f32) {
    TRACKS.with(|tracks| {
        let mut tracks = tracks.borrow_mut();
        let Some(t) = tracks.get_mut(key) else {
            tracks.insert(key.to_string(), Track { value, previous: value, started: None, duration: Duration::from_millis(ms) });
            return (value, 1.0);
        };
        if t.value != value {
            t.previous = t.value;
            t.value = value;
            t.started = Some(Instant::now());
            t.duration = Duration::from_millis(ms);
        }
        let progress = t.started.map_or(1.0, |at| (at.elapsed().as_secs_f32() / t.duration.as_secs_f32()).min(1.0));
        (t.previous, ease_out(progress))
    })
}

/// Position of something that moves between off (0) and on (1).
pub fn slide(key: &str, on: bool, ms: u64) -> f32 {
    let (previous, p) = track(key, on as i64, ms);
    let target = on as i64 as f32;
    if reduced_motion() { target } else { previous as f32 + (target - previous as f32) * p }
}

/// Opacity of something that is shown or hidden (also used under "reduce motion").
pub fn fade(key: &str, visible: bool) -> f32 {
    let (previous, p) = track(key, visible as i64, FAST);
    previous as f32 + (visible as i64 as f32 - previous as f32) * p
}

/// True while a transition still needs frames.
pub fn any_running() -> bool {
    TRACKS.with(|tracks| {
        let mut running = false;
        for t in tracks.borrow_mut().values_mut() {
            match t.started {
                Some(at) if at.elapsed() < t.duration => running = true,
                _ => t.started = None,
            }
        }
        running
    })
}

/// The system's "reduce motion" setting: things then fade but do not move.
fn reduced_motion() -> bool {
    static REDUCED: OnceLock<bool> = OnceLock::new();
    *REDUCED.get_or_init(|| {
        #[cfg(windows)]
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
            let mut on = 1i32;
            let ok = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut i32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
            return ok.is_ok() && on == 0;
        }
        #[cfg(not(windows))]
        false
    })
}
