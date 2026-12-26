//! Shared native feedback for controls, dialogs and inspector content.
use super::design;
use gpui::{Animation, AnimationExt, App, Hsla, Window, div, prelude::*, px};
use std::time::Duration;

// Mount the tint in the button's own element namespace. This keeps the
// hit rectangle fixed and lets an interrupted fade reverse in place.
#[derive(IntoElement)]
pub(super) struct ButtonTint {
    pub(super) color: Hsla,
    pub(super) hot: bool,
}

impl RenderOnce for ButtonTint {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let amount = hover(
            "button-fill",
            self.hot && !w.last_input_was_keyboard(),
            w,
            cx,
        );
        div()
            .absolute()
            .inset_0()
            .rounded(px(design::RADIUS_CONTROL - 1.))
            .bg(self.color.opacity(amount))
    }
}

/// Bidirectional, interruptible pointer feedback. The base component stops
/// requesting frames at the target, or immediately in reduced-motion mode.
pub(super) fn hover(
    id: impl Into<gpui::ElementId>,
    active: bool,
    w: &mut Window,
    cx: &mut App,
) -> f32 {
    gpui_kit::base::transition(
        id.into(),
        if active { 1.0_f32 } else { 0.0 },
        gpui_kit::base::Transition::new(Duration::from_millis(design::HOVER_TIME))
            .ease(design::ease),
        w,
        cx,
    )
}

// Capture modality on mount. A later mouse move must never replay the
// entrance of an inspector reached with an arrow key or a search result.
#[derive(IntoElement)]
struct Reveal<T: IntoElement + Styled + 'static> {
    id: gpui::ElementId,
    el: T,
    dy: f32,
}

impl<T: IntoElement + Styled + 'static> RenderOnce for Reveal<T> {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let instant = w.with_element_namespace(self.id.clone(), |w| {
            *w.use_keyed_state("instant", cx, |w, cx| {
                w.last_input_was_keyboard() || cx.reduce_motion()
            })
            .read(cx)
        });
        if instant {
            return self.el.into_any_element();
        }
        let dy = self.dy;
        self.el
            .relative()
            .with_animation(
                self.id,
                Animation::new(Duration::from_millis(design::REVEAL_TIME))
                    .with_easing(design::ease),
                move |el, t| el.top(px((1. - t) * dy)).opacity(0.72 + 0.28 * t),
            )
            .into_any_element()
    }
}

pub(super) fn reveal(
    id: impl Into<gpui::ElementId>,
    el: impl IntoElement + Styled + 'static,
    dy: f32,
) -> impl IntoElement {
    Reveal {
        id: id.into(),
        el,
        dy,
    }
}
