//! Base components built from GPUI primitives. Every screen uses only these.
//!
//! One scale for the whole app (see `DESIGN.md`): two corner radii ([`R`], [`R_SM`]),
//! controls [`ROW_H`] high, spacing in steps of 4 px, no outlines.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Corner, Div, ElementId, FontWeight, Hsla, MouseButton, MouseDownEvent, ScrollHandle, SharedString,
    Stateful, Window, anchored, deferred, div, fill, linear_color_stop, linear_gradient, point, px, relative, size,
};

use super::anim;
use super::icons::{Icon, icon, swapping_icon};
use super::palette::{Palette, shade};
use crate::theme::Theme;

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
pub type SelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// Height of buttons, fields and dropdowns.
pub const ROW_H: f32 = 36.0;
/// Height of the playback buttons.
pub const BIG_H: f32 = 44.0;
/// The corner radius.
pub const R: f32 = 10.0;
/// Corner radius of tiny things and of rows inside a menu.
pub const R_SM: f32 = 6.0;

/// Base text element: interface font at the given size.
pub fn text(theme: &Theme, s: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    div()
        .font_family(theme.ui_font.clone())
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(size))
        .line_height(px(size + 5.0))
        .text_color(color)
        .child(s.into())
}

/// Text that wraps to the available width.
pub fn paragraph(theme: &Theme, s: &str, size: f32, color: Hsla) -> Div {
    let mut d = div()
        .flex()
        .flex_col()
        .min_w_0()
        .font_family(theme.ui_font.clone())
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(size))
        .line_height(px(size + 4.0))
        .text_color(color);
    for line in s.split('\n') {
        d = d.child(div().child(SharedString::from(line.to_string())));
    }
    d
}

/// A key name in a small filled box ("F1").
pub fn keycap(theme: &Theme, label: &str, color: Hsla) -> Div {
    div()
        .h(px(18.))
        .min_w(px(18.))
        .px(px(6.))
        .flex_shrink_0()
        .rounded(px(R_SM))
        .bg(Hsla { a: color.a * 0.12, ..color })
        .flex()
        .items_center()
        .justify_center()
        .child(text(theme, label.to_string(), 11.0, color).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap())
}

/// Small round marker (playing, update available, …).
pub fn dot(color: Hsla) -> Div {
    div().w(px(8.)).h(px(8.)).rounded_full().bg(color).flex_shrink_0()
}

/// Tooltip below the mouse.
pub fn with_tooltip(el: Stateful<Div>, enabled: bool, text: impl Into<SharedString>, theme: &Theme) -> Stateful<Div> {
    tooltip_at(el, enabled, text, theme, 14.0, 18.0)
}

/// Tooltip with its own distance to the mouse, for places where it would cover the icon.
pub fn tooltip_at(el: Stateful<Div>, enabled: bool, text: impl Into<SharedString>, theme: &Theme, dx: f32, dy: f32) -> Stateful<Div> {
    let text = text.into();
    if !enabled || text.is_empty() {
        return el;
    }
    let font = theme.ui_font.clone();
    let p = Palette::new(theme, "MidiPlayer");
    el.tooltip(move |_window, cx| {
        let (font, text) = (font.clone(), text.clone());
        cx.new(|_| TooltipView { text, font, bg: p.menu, color: p.t1, dx, dy }).into()
    })
}

pub struct TooltipView {
    text: SharedString,
    font: String,
    bg: Hsla,
    color: Hsla,
    dx: f32,
    dy: f32,
}

impl Render for TooltipView {
    fn render(&mut self, _window: &mut Window, _cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let mut d = div()
            .ml(px(self.dx))
            .mt(px(self.dy))
            .bg(self.bg)
            .rounded(px(R))
            .px(px(12.))
            .py(px(8.))
            .shadow_md()
            .font_family(self.font.clone())
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(12.))
            .line_height(px(17.))
            .text_color(self.color)
            .flex()
            .flex_col();
        for line in self.text.split('\n') {
            d = d.child(div().whitespace_nowrap().child(SharedString::from(line.to_string())));
        }
        d
    }
}

// ---------------------------------------------------------------------------
// Button
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct ButtonColors {
    pub bg: Hsla,
    pub hover: Hsla,
    pub text: Hsla,
}

pub struct ButtonSpec {
    pub id: SharedString,
    /// Empty = icon button (square).
    pub label: SharedString,
    pub height: f32,
    pub enabled: bool,
    pub colors: ButtonColors,
    pub icon: Option<Icon>,
    /// Key that does the same, shown after the label.
    pub key: Option<String>,
}

pub fn button(theme: &Theme, spec: ButtonSpec, on_click: ClickHandler) -> Stateful<Div> {
    let ButtonSpec { id, label, height, enabled, colors, icon: glyph, key } = spec;
    let square = label.is_empty();
    let icon_size = if height < 32.0 { 15.0 } else if height < 40.0 { 17.0 } else { 18.0 };
    let mut el = div()
        .id(ElementId::Name(id.clone()))
        .when(square, |d| d.w(px(height)))
        .when(!square, |d| d.px(px(if height >= BIG_H { 16. } else { 12. })))
        .h(px(height))
        .flex_shrink_0()
        .rounded(px(R))
        .bg(colors.bg)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.));
    if let Some(glyph) = glyph {
        el = el.child(swapping_icon(&id, glyph, icon_size, colors.text));
    }
    if !square {
        el = el.child(text(theme, label, 13.0, colors.text).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap());
    }
    if let Some(key) = key {
        el = el.child(keycap(theme, &key, colors.text));
    }
    if !enabled {
        return el.opacity(0.45);
    }
    let hover = colors.hover;
    el.cursor_pointer().hover(move |s| s.bg(hover)).on_click(move |ev, window, cx| {
        cx.stop_propagation();
        on_click(ev, window, cx)
    })
}

// ---------------------------------------------------------------------------
// Switch
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct SwitchColors {
    pub on: Hsla,
    pub off: Hsla,
    pub knob: Hsla,
    pub knob_off: Hsla,
}

/// The switch itself, without label or click handling. The knob slides on changes.
pub fn switch_track(id: &str, checked: bool, colors: SwitchColors) -> Div {
    let (w, h, knob) = (32.0, 18.0, 14.0);
    let inset = (h - knob) / 2.0;
    let p = anim::slide(&format!("switch-{id}"), checked, anim::FAST);
    div()
        .relative()
        .w(px(w))
        .h(px(h))
        .flex_shrink_0()
        .rounded_full()
        .bg(colors.off)
        .child(div().absolute().size_full().rounded_full().bg(colors.on).opacity(p))
        .child(
            div()
                .absolute()
                .top(px(inset))
                .left(px(inset + (w - knob - 2.0 * inset) * p))
                .w(px(knob))
                .h(px(knob))
                .rounded_full()
                .bg(if checked { colors.knob } else { colors.knob_off }),
        )
}

pub fn switch(id: &str, checked: bool, colors: SwitchColors, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.to_string().into()))
        .h(px(ROW_H))
        .flex()
        .items_center()
        .cursor_pointer()
        .child(switch_track(id, checked, colors))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            on_toggle(!checked, window, cx)
        })
}

// ---------------------------------------------------------------------------
// Slider (dragging is handled by the root view, see `RootView::drag_to`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct SliderColors {
    pub track: Hsla,
    pub fill: Hsla,
    pub knob: Hsla,
}

pub const SLIDER_KNOB: f32 = 14.0;

pub fn slider(
    id: impl Into<ElementId>,
    fraction: f32,
    width: f32,
    colors: SliderColors,
    on_bounds: impl Fn(gpui::Bounds<gpui::Pixels>) + 'static,
    on_down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (h, knob) = (24.0, SLIDER_KNOB);
    let f = fraction.clamp(0.0, 1.0);
    div()
        .id(id.into())
        .relative()
        .w(px(width))
        .flex_shrink_0()
        .h(px(h))
        .cursor_pointer()
        .child(gpui::canvas(move |bounds, _, _| on_bounds(bounds), |_, _, _, _| {}).absolute().size_full())
        .child(
            div()
                .absolute()
                .left(px(knob / 2.0))
                .right(px(knob / 2.0))
                .top(px(h / 2.0 - 2.0))
                .h(px(4.))
                .rounded_full()
                .bg(colors.track)
                .child(div().h_full().w(relative(f)).rounded_full().bg(colors.fill)),
        )
        .child(
            // The knob travels from 0 to (width - knob): `left: f * 100%` minus `f * knob`.
            div()
                .absolute()
                .left(relative(f))
                .ml(px(-knob * f))
                .top(px((h - knob) / 2.0))
                .w(px(knob))
                .h(px(knob))
                .rounded_full()
                .bg(colors.knob),
        )
        .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
            cx.stop_propagation();
            on_down(ev, window, cx)
        })
}

// ---------------------------------------------------------------------------
// Dropdown
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct DropdownColors {
    pub bg: Hsla,
    pub hover: Hsla,
    pub menu_bg: Hsla,
    pub item_hover: Hsla,
    pub text: Hsla,
}

pub struct DropdownSpec {
    pub id: SharedString,
    pub value: String,
    /// Fixed text on the field instead of the value ("Change song").
    pub label: Option<&'static str>,
    /// Field width; `0.0` fills the available width (or fits the label).
    pub width: f32,
    /// Menu width; `0.0` = as wide as the field.
    pub menu_width: f32,
    pub enabled: bool,
    pub open: bool,
    pub items: Vec<String>,
    pub colors: DropdownColors,
}

/// Shortens `s` with "…" to fit `max_w` pixels, estimating the width per character
/// (generous for the UI font); GPUI's own `truncate()` measures too early in flex
/// layouts and would cut everything.
pub fn ellipsize(s: &str, size: f32, max_w: f32) -> String {
    let max_chars = ((max_w / (size * 0.54)).floor() as usize).max(4);
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max_chars - 1).collect();
    t.push('…');
    t
}

thread_local! {
    /// Last measured width of each dropdown field, so its menu can match it exactly.
    static FIELD_WIDTHS: std::cell::RefCell<std::collections::HashMap<SharedString, f32>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub fn dropdown(
    theme: &Theme,
    spec: DropdownSpec,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    on_close: Rc<dyn Fn(&mut Window, &mut App) + 'static>,
    on_select: SelectHandler,
) -> Div {
    let DropdownSpec { id, value, label, width, menu_width, enabled, open, items, colors } = spec;
    let open = open && enabled;
    let hover = colors.hover;
    let fixed = width > 0.0;
    let fills = !fixed && label.is_none();
    let field_w = FIELD_WIDTHS.with(|m| m.borrow().get(&id).copied()).unwrap_or(if fixed { width } else { 160.0 });
    let shown = match label {
        Some(l) => l.to_string(),
        None => ellipsize(&value, 13.0, field_w - 48.0),
    };
    let mut field = div()
        .id(ElementId::Name(id.clone()))
        .when(fills, |d| d.w_full())
        .when(fixed, |d| d.w(px(width)))
        .h(px(ROW_H))
        .rounded(px(R))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .bg(if open { colors.hover } else { colors.bg })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .child(text(theme, shown, 13.0, colors.text).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap()),
        )
        .child(icon(Icon::ChevronDown, 16.0, colors.text));
    if enabled {
        field = field.cursor_pointer().hover(move |s| s.bg(hover)).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            on_toggle(window, cx)
        });
    } else {
        field = field.opacity(0.45);
    }

    let measure_id = id.clone();
    let mut root = div()
        .relative()
        .when(fills, |d| d.w_full())
        .when(!fills, |d| d.flex_shrink_0())
        .h(px(ROW_H))
        .child(field)
        .child(
            gpui::canvas(
                move |bounds, _, _| {
                    let w: f32 = bounds.size.width.into();
                    FIELD_WIDTHS.with(|m| m.borrow_mut().insert(measure_id, w));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        );

    let opacity = anim::fade(&format!("drop-{id}"), open);
    if open || opacity > 0.01 {
        // Wider menus line up with the right edge of the field.
        let menu_w = if menu_width > 0.0 { menu_width } else { field_w.max(140.0) };
        let align_right = menu_w > field_w + 1.0;
        let mut menu = div()
            .id(ElementId::Name(format!("{id}-menu").into()))
            .w(px(menu_w))
            .max_h(px(320.))
            .overflow_y_scroll()
            .bg(colors.menu_bg)
            .rounded(px(R))
            .p(px(6.))
            .flex()
            .flex_col()
            .shadow_lg()
            .opacity(opacity)
            .when(open, |d| d.occlude())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (i, item) in items.iter().enumerate() {
            let select = on_select.clone();
            let close = on_close.clone();
            let hover = colors.item_hover;
            let selected = *item == value;
            menu = menu.child(
                div()
                    .id(ElementId::NamedInteger(format!("{id}-item").into(), i as u64))
                    .w_full()
                    .h(px(32.))
                    .flex_shrink_0()
                    .px(px(8.))
                    .rounded(px(R_SM))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(text(theme, ellipsize(item, 13.0, menu_w - 58.0), 13.0, colors.text).whitespace_nowrap()),
                    )
                    .when(selected, |d| d.child(icon(Icon::Check, 16.0, colors.text)))
                    .when(open, |d| {
                        d.cursor_pointer().hover(move |s| s.bg(hover)).on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            close(window, cx);
                            select(i, window, cx);
                        })
                    }),
            );
        }
        let anchor = if align_right { Corner::TopRight } else { Corner::TopLeft };
        root = root.child(
            div()
                .absolute()
                .top(px(ROW_H + 4.0))
                .when(align_right, |d| d.right_0().w(px(0.)))
                .when(!align_right, |d| d.left_0())
                .child(deferred(anchored().anchor(anchor).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(1)),
        );
    }
    root
}

// ---------------------------------------------------------------------------
// Entry
// ---------------------------------------------------------------------------

pub struct EntrySpec<'a> {
    pub id: ElementId,
    pub value: &'a str,
    pub placeholder: &'a str,
    pub icon: Option<Icon>,
    pub focused: bool,
    /// `0.0` fills the available width.
    pub width: f32,
}

pub fn entry(theme: &Theme, spec: EntrySpec, p: &Palette) -> Stateful<Div> {
    let EntrySpec { id, value, placeholder, icon: glyph, focused, width } = spec;
    let empty = value.is_empty() && !focused;
    let hover = p.s2_hover;
    div()
        .id(id)
        .when(width > 0.0, |d| d.w(px(width)).flex_shrink_0().justify_center())
        .when(width <= 0.0, |d| d.w_full().px(px(12.)))
        .h(px(ROW_H))
        .rounded(px(R))
        .bg(if focused { p.s2_hover } else { p.s2 })
        .hover(move |s| s.bg(hover))
        .flex()
        .items_center()
        .gap(px(8.))
        .overflow_hidden()
        .cursor_text()
        .when_some(glyph, |d, g| d.child(icon(g, 17.0, p.t2)))
        .child(
            div()
                .flex()
                .items_center()
                .child(text(theme, if empty { placeholder.to_string() } else { value.to_string() }, 13.0, if empty { p.t2 } else { p.t1 }).whitespace_nowrap())
                .when(focused, |d| d.child(div().w(px(1.)).h(px(16.)).bg(p.t1).flex_shrink_0())),
        )
}

// ---------------------------------------------------------------------------
// Scroll frame
// ---------------------------------------------------------------------------

/// Scrolling area whose content fades out at the edges, with a thin scrollbar.
pub fn scroll_frame(id: &'static str, handle: &ScrollHandle, bg: Hsla, body: Div) -> Div {
    let overlay = handle.clone();
    div()
        .relative()
        .size_full()
        .child(div().id(id).size_full().overflow_y_scroll().track_scroll(handle).child(body))
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    // Painted after the content, so the scroll position is already up to date.
                    let max = overlay.max_offset().height;
                    let top = -overlay.offset().y;
                    if max <= px(1.) {
                        return;
                    }
                    let h = px(28.);
                    let clear = Hsla { a: 0.0, ..bg };
                    // Starts beside the round corner of the page (see `RootView::render`).
                    let edge = size(b.size.width - px(8.), h);
                    if top > px(1.) {
                        let g = linear_gradient(180., linear_color_stop(bg, 0.), linear_color_stop(clear, 1.));
                        window.paint_quad(fill(gpui::Bounds::new(b.origin + point(px(8.), px(0.)), edge), g));
                    }
                    if top < max - px(1.) {
                        let g = linear_gradient(180., linear_color_stop(clear, 0.), linear_color_stop(bg, 1.));
                        window.paint_quad(fill(gpui::Bounds::new(b.origin + point(px(8.), b.size.height - h), edge), g));
                    }
                    let track = b.size.height - px(16.);
                    let thumb = (track * (b.size.height / (b.size.height + max))).max(px(32.));
                    let y = px(8.) + (track - thumb) * (top / max).clamp(0.0, 1.0);
                    let at = b.origin + point(b.size.width - px(6.), y);
                    window.paint_quad(fill(gpui::Bounds::new(at, size(px(3.), thumb)), shade(bg, 0.158)).corner_radii(px(1.5)));
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
}
