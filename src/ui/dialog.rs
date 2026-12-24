//! Dialogs over a darkened window, and the question before something is deleted.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, SharedString, Window, deferred, div, px};

use super::RootView;
use super::anim;
use super::palette::Kind;
use super::widgets::*;

#[derive(Clone)]
pub struct Question {
    title: SharedString,
    text: SharedString,
    button: SharedString,
    action: Rc<dyn Fn(&mut RootView, &mut Context<RootView>)>,
}

impl RootView {
    /// Shows `card` in the middle of the darkened window; a click beside it calls `close`.
    pub(super) fn modal(&self, card: Div, open: bool, opacity: f32, priority: usize, cx: &Context<Self>, close: fn(&mut Self, &mut Window)) -> AnyElement {
        let backdrop = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::hsla(0., 0., 0., 0.5))
            .opacity(opacity)
            .when(open, |d| {
                d.occlude().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        close(this, window);
                        cx.notify();
                    }),
                )
            })
            .child(card.rounded(px(R)).shadow_lg().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
        deferred(backdrop).with_priority(priority).into_any_element()
    }

    /// Opens the dialog; `action` runs when the red button is clicked.
    pub fn ask(
        &mut self,
        title: impl Into<SharedString>,
        text: impl Into<SharedString>,
        button: impl Into<SharedString>,
        action: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.question = Some(Question { title: title.into(), text: text.into(), button: button.into(), action: Rc::new(action) });
        self.question_open = true;
        cx.notify();
    }

    pub(super) fn render_question(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.question_open;
        let opacity = anim::fade("question", open);
        if !open && opacity < 0.01 {
            self.question = None;
        }
        let q = self.question.clone()?;
        let p = self.palette("MidiPlayer");
        let cancel = self.action(&p, "question-cancel", Kind::Neutral, None, "Cancel", open, cx, |this, _, _| this.question_open = false);
        let action = q.action.clone();
        let confirm = self.action(&p, "question-confirm", Kind::Danger, None, q.button, open, cx, move |this, _, cx| {
            this.question_open = false;
            action(this, cx);
        });
        let card = div()
            .w(px(360.))
            .bg(p.s1)
            .p(px(20.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(text(&self.theme, q.title, 15.0, p.t1).font_weight(FontWeight::BOLD))
            .child(paragraph(&self.theme, &q.text, 13.0, p.t2))
            .child(div().pt(px(12.)).flex().justify_end().gap(px(8.)).child(cancel).child(confirm));
        Some(self.modal(card, open, opacity, 4, cx, |this, _| this.question_open = false))
    }
}
