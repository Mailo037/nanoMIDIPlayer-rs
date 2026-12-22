//! The song as a picture: every note as a small dash, low notes at the bottom.
//! It is also the timeline: click or drag to jump.

use gpui::{Bounds, Hsla, Pixels, Window, fill, point, px, size};

use crate::midi_file::NoteSpan;

/// Width of one step of the picture; all notes inside a step become one dot.
const STEP: f32 = 4.0;
const DASH_H: f32 = 4.0;

pub struct RollColors {
    pub played: Hsla,
    pub ahead: Hsla,
    pub playhead: Hsla,
}

/// Draws the notes. `position` (0..1) is the playhead, `None` when nothing is playing.
pub fn paint(notes: &[NoteSpan], position: Option<f32>, colors: &RollColors, b: Bounds<Pixels>, window: &mut Window) {
    let (w, h): (f32, f32) = (b.size.width.into(), b.size.height.into());
    let steps = (w / STEP).floor() as usize;
    if steps == 0 {
        return;
    }
    let low = notes.iter().map(|n| n.note).min().unwrap_or(60);
    let high = notes.iter().map(|n| n.note).max().unwrap_or(60);
    // At least two octaves, so a song with few pitches does not fill the whole height.
    let span = (high - low).max(24) as f32;
    let middle = (high as f32 + low as f32) / 2.0;
    let y_of = |note: usize| (0.5 - (note as f32 - middle) / span) * (h - DASH_H);

    let row_count = (high - low) as usize + 1;
    let mut cells = vec![false; steps * row_count];
    for n in notes {
        let first = ((n.start * steps as f32) as usize).min(steps - 1);
        let last = ((n.end * steps as f32) as usize).clamp(first, steps - 1);
        let row = (n.note - low) as usize * steps;
        cells[row + first..=row + last].fill(true);
    }
    let head = position.map(|p| p * w);
    for (r, row) in cells.chunks(steps).enumerate() {
        let y = y_of(low as usize + r);
        let mut i = 0;
        while i < steps {
            if !row[i] {
                i += 1;
                continue;
            }
            let start = i;
            while i < steps && row[i] {
                i += 1;
            }
            let (x0, x1) = (start as f32 * STEP, i as f32 * STEP - 1.0);
            let mut dash = |from: f32, to: f32, color: Hsla| {
                let at = b.origin + point(px(from), px(y));
                let radius = px((to - from).min(DASH_H) / 2.0);
                window.paint_quad(fill(Bounds::new(at, size(px(to - from), px(DASH_H))), color).corner_radii(radius));
            };
            match head {
                Some(head) if x1 <= head => dash(x0, x1, colors.played),
                Some(head) if x0 < head => {
                    dash(x0, x1, colors.ahead);
                    dash(x0, head, colors.played);
                }
                _ => dash(x0, x1, colors.ahead),
            }
        }
    }
    if let Some(head) = head {
        let at = b.origin + point(px((head - 1.0).clamp(0.0, w - 2.0)), px(-6.));
        window.paint_quad(fill(Bounds::new(at, size(px(2.), px(h + 12.))), colors.playhead).corner_radii(px(1.)));
    }
}
