# Design

## Design language
- **Feel**: a calm, dark music player. The song comes first, everything else stays quiet.
- **Surface**: things stand out by a slightly lighter fill, never by an outline. Only menus, tooltips, toasts and dialogs have a shadow.
- **Shape**: one radius, 10 px. 6 px for keycaps and for things inside a padded box. Fully round only for switches, sliders and dots. Title bar and sidebar are one frame in their own color; the page sits in it with a round corner.
- **Color**: near-black greys, a lighter grey frame, two text strengths, one green accent for the main action and what is on. Red only for deleting.
- **Type**: Figtree, 13 px, medium / semibold / bold. Sentence case, no ALL-CAPS.
- **Motion**: 160 ms fades and moves, 220 ms for the sidebar, ease-out. Nothing pops in. "Reduce motion" in Windows turns movement off.
- **Signature**: the song as a picture of its notes, which is also the timeline.
- **Never**: pill buttons, outlines, gradients (except the fade at scroll edges), numbered steps, taglines, version numbers outside Settings > Updates.

## Tokens
Defined in `src/ui/palette.rs` (colors) and `src/ui/widgets.rs` (sizes). The colors come from the active theme; the values are the default theme's.

| Token | Value | Use |
|---|---|---|
| `bg` | `#131414` | page |
| frame | `#212323` | title bar and sidebar (`navigation_palette`) |
| `s1` | `#1b1c1c` | panels, tiles, cards |
| `s2` | `#262828` | buttons, fields, the selected row |
| `s3` | `#3a3d3c` | slider tracks, switches that are off |
| `menu` | `#303332` | menus, tooltips, toasts |
| `t1` / `t2` | `#f1f3f2` / `#a3a8a6` | text / explanations |
| `accent` | `#2f8f5b` | main action, switches that are on |
| `accent_soft` | derived, lighter | played notes, status dots, links |
| `danger` | `#f0716b` | deleting |
| `R` / `R_SM` | 10 / 6 px | corners |
| `ROW_H` / `BIG_H` | 36 / 44 px | controls / playback buttons |

Spacing goes in steps of 4 px: 8 between tiles, 12 from heading to content, 16 or 20 inside panels, 24 between sections. Headings are 15 px, the song title is 22 px.

Themes only set colors. `s1`, `s3` and the menu colors are derived from the theme's background, and so is the frame if a theme gives it the color of the page. A new component must take its colors from `Palette`, never from a fixed value. Exception: the close button of the window turns the usual Windows red.

## Components
Use what is in `widgets.rs` and `base.rs`: `button` / `action` (with `Kind`), `switch`, `slider`, `dropdown`, `entry`, `keycap`, `scroll_frame`, `card`, `section`, `form_row`, `option_tiles`, `columns`. Need a variant? Add it there.

- One `Kind::Primary` button per panel. `Kind::Danger` asks first with `RootView::ask`.
- Everything the user can act on has a right-click menu; a "…" button opens the same one. Red items are at the bottom.
- Icon buttons have a tooltip.

## Icons
Own set in `assets/icons`: 24 px grid, 2 px stroke, round ends and corners, small parts solid. Off is an outline, on is filled (star). New icons go into the `icons!` list in `src/ui/icons.rs`; use `swapping_icon` when an icon changes with a state.

The window buttons (`window-*`) are the exception: 16 px grid, 1 px stroke, always shown at 16 px, so they look like the system's own.
