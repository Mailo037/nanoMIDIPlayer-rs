//! Right-click menus: any element can open one with [`RootView::menu_trigger`].
//! The menu floats at the mouse position and closes on the next click.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, ElementId, MouseButton, MouseDownEvent, Pixels, Point, Window, anchored, deferred, div, px};

use super::RootView;
use super::anim;
use super::icons::{Icon, icon};
use super::widgets::*;

pub type MenuAction = Rc<dyn Fn(&mut RootView, &mut Window, &mut Context<RootView>)>;

pub enum MenuItem {
    Action {
        icon: Option<Icon>,
        label: String,
        hint: String,
        enabled: bool,
        danger: bool,
        checked: Option<bool>,
        action: MenuAction,
    },
    Title(String),
    Separator,
}

impl MenuItem {
    pub fn new(icon: Icon, label: impl Into<String>, action: impl Fn(&mut RootView, &mut Window, &mut Context<RootView>) + 'static) -> Self {
        MenuItem::Action {
            icon: Some(icon),
            label: label.into(),
            hint: String::new(),
            enabled: true,
            danger: false,
            checked: None,
            action: Rc::new(action),
        }
    }

    /// Item with a checkmark column (for on/off settings).
    pub fn check(label: impl Into<String>, on: bool, action: impl Fn(&mut RootView, &mut Window, &mut Context<RootView>) + 'static) -> Self {
        let mut item = Self::new(Icon::Check, label, action);
        if let MenuItem::Action { checked, icon, .. } = &mut item {
            *checked = Some(on);
            *icon = None;
        }
        item
    }

    pub fn title(s: impl Into<String>) -> Self {
        MenuItem::Title(s.into())
    }

    /// Shortcut or extra info shown dimmed on the right.
    pub fn hint(mut self, h: impl Into<String>) -> Self {
        if let MenuItem::Action { hint, .. } = &mut self {
            *hint = h.into();
        }
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        if let MenuItem::Action { enabled, .. } = &mut self {
            *enabled = on;
        }
        self
    }

    /// Red label for destructive actions.
    pub fn danger(mut self) -> Self {
        if let MenuItem::Action { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
}

pub struct ContextMenu {
    pub position: Point<Pixels>,
    pub items: Vec<MenuItem>,
}

impl RootView {
    /// Right-click handler that builds the menu when it is opened.
    pub fn menu_trigger(
        cx: &Context<Self>,
        build: impl Fn(&mut Self) -> Vec<MenuItem> + 'static,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        let open = Self::handler(cx, move |this, pos: Point<Pixels>, _, cx| {
            let items = build(this);
            this.open_menu(pos, items);
            cx.notify();
        });
        move |ev, window, cx| {
            cx.stop_propagation();
            open(ev.position, window, cx)
        }
    }

    pub fn open_menu(&mut self, position: Point<Pixels>, items: Vec<MenuItem>) {
        self.open_drop = None;
        self.menu_open = !items.is_empty();
        self.context_menu = self.menu_open.then_some(ContextMenu { position, items });
    }

    /// Lets the menu fade out; false when none was open.
    pub fn close_menu(&mut self) -> bool {
        std::mem::take(&mut self.menu_open)
    }

    pub(super) fn render_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.menu_open;
        let opacity = anim::fade("menu", open);
        if !open && opacity < 0.01 {
            self.context_menu = None;
        }
        let menu = self.context_menu.as_ref()?;
        let p = self.palette("MidiPlayer");
        let hover = p.menu_hover;

        let mut list = div()
            .id("context-menu")
            .min_w(px(240.))
            .max_w(px(340.))
            .bg(p.menu)
            .rounded(px(R))
            .p(px(6.))
            .flex()
            .flex_col()
            .shadow_lg()
            .opacity(opacity)
            .when(open, |d| d.occlude())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        for (i, item) in menu.items.iter().enumerate() {
            list = list.child(match item {
                MenuItem::Separator => div().my(px(6.)).mx(px(8.)).h(px(1.)).bg(p.menu_hover).into_any_element(),
                MenuItem::Title(t) => div()
                    .px(px(8.))
                    .py(px(4.))
                    .child(text(&self.theme, t.clone(), 12.0, p.t2).whitespace_nowrap())
                    .into_any_element(),
                MenuItem::Action { icon: glyph, label, hint, enabled, danger: is_danger, checked, .. } => {
                    let color = if *is_danger { p.danger } else { p.t1 };
                    let lead = match checked {
                        Some(true) => Some(icon(Icon::Check, 16.0, p.t1)),
                        Some(false) => None,
                        None => glyph.map(|g| icon(g, 16.0, color)),
                    };
                    div()
                        .id(ElementId::NamedInteger("menu-item".into(), i as u64))
                        .h(px(32.))
                        .px(px(8.))
                        .rounded(px(R_SM))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().w(px(18.)).flex().justify_center().when_some(lead, |d, l| d.child(l)))
                        .child(div().flex_1().min_w_0().overflow_hidden().child(text(&self.theme, ellipsize(label, 13.0, 250.0), 13.0, color).whitespace_nowrap()))
                        .when(!hint.is_empty(), |d| d.child(text(&self.theme, hint.clone(), 12.0, p.t2).whitespace_nowrap()))
                        .when(!enabled, |d| d.opacity(0.4))
                        .when(*enabled && open, |d| {
                            d.cursor_pointer().hover(move |s| s.bg(hover)).on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_menu();
                                if let Some(MenuItem::Action { action, .. }) = this.context_menu.as_ref().and_then(|m| m.items.get(i)) {
                                    let action = action.clone();
                                    action(this, window, cx);
                                }
                                cx.notify();
                            }))
                        })
                        .into_any_element()
                }
            });
        }
        Some(
            deferred(anchored().position(menu.position).snap_to_window_with_margin(px(8.)).child(list))
                .with_priority(3)
                .into_any_element(),
        )
    }
}
