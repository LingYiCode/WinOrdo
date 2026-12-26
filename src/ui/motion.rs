//! Transitions are keyed to navigation, never to sampling, scrolling or typing.
use super::*;
use std::{cell::Cell, rc::Rc};
pub(super) const PAGE_MS: u64 = design::PAGE_TIME;

#[derive(Default)]
pub(super) struct Motion {
    page: Page,
    section: usize,
    pub(super) sequence: usize,
    direction: f32,
    start: Marker,
    last: Rc<Cell<Marker>>,
    tab_offsets: Rc<Cell<[f32; 10]>>,
    tab_duration: u64,
    pub(super) hot_tab: Option<Page>,
    pub(super) hot_tile: Option<usize>,
    pub(super) hot_hour: Option<i64>,
    pub(super) hot_row: Option<usize>,
}

/// Position relative to the current tab. Retarget from the last rendered
/// geometry even if a second click interrupts a long jump across the header.
#[derive(Default, Copy, Clone, Debug, PartialEq)]
struct Marker {
    offset: f32,
    extra: f32,
}

impl Marker {
    fn frame(self, t: f32) -> Self {
        let stretch = 4. * t * (1. - t) * self.offset.abs().min(140.) * 0.21;
        Self {
            offset: self.offset * (1. - t),
            extra: self.extra * (1. - t).powi(2) + stretch,
        }
    }
}

impl Motion {
    pub(super) fn observe(&mut self, page: Page, section: usize) {
        let prev = (self.page as usize, self.section);
        let next = (page as usize, section);
        if prev == next {
            return;
        }
        self.direction = if next > prev { 1. } else { -1. };
        let x = self.tab_offsets.get();
        self.start = self.last.get();
        if x[prev.0] == 0. || x[next.0] == 0. {
            self.start = Marker::default();
        } else {
            self.start.offset += x[prev.0] - x[next.0];
        }
        // Add one millisecond per 12 logical pixels, including any interrupted travel.
        let extra_ms = (self.start.offset.abs() / 12.) as u64;
        self.tab_duration = design::NAV_TRAVEL_MIN_TIME
            .saturating_add(extra_ms)
            .min(design::NAV_TRAVEL_MAX_TIME);
        self.hot_tile = None;
        self.hot_hour = None;
        self.hot_row = None;
        self.page = page;
        self.section = section;
        self.sequence = self.sequence.wrapping_add(1);
    }

    pub(super) fn record_tab(
        &self,
        page: Page,
    ) -> impl FnOnce(Bounds<gpui::Pixels>, &mut Window, &mut App) + use<> {
        let positions = self.tab_offsets.clone();
        move |bounds, _, _| {
            let mut positions_now = positions.get();
            positions_now[page as usize] = bounds.center().x.into();
            positions.set(positions_now);
        }
    }

    pub(super) fn indicator(&self, color: gpui::Hsla) -> Div {
        let start = self.start;
        let last = self.last.clone();
        div()
            .absolute()
            .bottom_0()
            .w(px(design::NAV_INDICATOR_WIDTH))
            .h(px(design::NAV_INDICATOR_HEIGHT))
            .child(
                div()
                    .relative()
                    .h_full()
                    .rounded_full()
                    .bg(color)
                    .with_animation(
                        ("nav-travel", self.sequence),
                        Animation::new(Duration::from_millis(self.tab_duration.max(1)))
                            .with_easing(ease),
                        move |el, t| {
                            let frame = start.frame(t);
                            last.set(frame);
                            el.left(px(frame.offset - frame.extra / 2.))
                                .w(px(design::NAV_INDICATOR_WIDTH + frame.extra))
                        },
                    ),
            )
    }

    pub(super) fn transition(&self, content: Div) -> impl IntoElement + use<> {
        let direction = self.direction;
        let seq = self.sequence;
        let triggered = seq > 0;
        content.relative().with_animation(
            ("page-change", self.sequence),
            Animation::new(Duration::from_millis(if triggered { PAGE_MS } else { 1 }))
                .with_easing(ease),
            move |v, p| {
                if !triggered {
                    return v;
                }
                #[cfg(feature = "frame-metrics")]
                super::metrics::page(seq, p);
                page_frame(v, direction * (1. - p))
            },
        )
    }
}

pub(super) fn page_frame(view: Div, remaining: f32) -> Div {
    view.left(px(design::SLIDE_DISTANCE * remaining))
        .opacity(1. - 0.54 * remaining.abs())
}

pub(super) fn ease(t: f32) -> f32 {
    design::ease(t)
}

pub(super) fn reveal(
    id: impl Into<gpui::ElementId>,
    el: impl IntoElement + Styled + 'static,
    dy: f32,
) -> impl IntoElement {
    el.relative().with_animation(
        id,
        Animation::new(Duration::from_millis(design::REVEAL_TIME)).with_easing(ease),
        move |v, t| v.top(px((1. - t) * dy)).opacity(0.37 + 0.63 * t),
    )
}

pub(super) fn apply(preference: Option<bool>, cx: &mut App) {
    use gpui_kit::base::{ReduceMotionPreference as Choice, set_reduce_motion_preference};
    set_reduce_motion_preference(
        match preference {
            Some(false) => Choice::Allow,
            Some(true) => Choice::Reduce,
            None => Choice::System,
        },
        cx,
    );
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
        gpui_kit::base::Transition::new(Duration::from_millis(design::HOVER_TIME)).ease(ease),
        w,
        cx,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_time_tracks_distance_in_both_directions_within_theme_limits() {
        let mut motion = Motion::default();
        let mut x = [0.; 10];
        x[Page::Home as usize] = 50.;
        x[Page::Services as usize] = 170.;
        x[Page::Settings as usize] = 50. + 12. * design::NAV_TRAVEL_MAX_TIME as f32;
        motion.tab_offsets.set(x);

        motion.observe(Page::Home, 1);
        assert_eq!(motion.tab_duration, design::NAV_TRAVEL_MIN_TIME);
        let nearby = (design::NAV_TRAVEL_MIN_TIME + 10).min(design::NAV_TRAVEL_MAX_TIME);
        motion.observe(Page::Services, 0);
        assert_eq!(motion.tab_duration, nearby);
        motion.observe(Page::Home, 0);
        assert_eq!(motion.tab_duration, nearby);
        motion.observe(Page::Settings, 0);
        assert_eq!(motion.tab_duration, design::NAV_TRAVEL_MAX_TIME);
    }

    #[test]
    fn interrupted_navigation_keeps_the_visible_marker_position_and_width() {
        let mut motion = Motion::default();
        let mut x = [0.; 10];
        x[Page::Home as usize] = 50.;
        x[Page::Settings as usize] = 810.;
        x[Page::Tasks as usize] = 235.;
        motion.tab_offsets.set(x);
        motion.observe(Page::Settings, 0);
        let half = motion.start.frame(0.5);
        motion.last.set(half);
        motion.observe(Page::Tasks, 0);
        let frame = motion.start.frame(0.);
        assert_eq!(frame.offset + 235., half.offset + 810.);
        assert_eq!(frame.extra, half.extra);
        assert_eq!(motion.start.frame(1.), Marker::default());
        let seq = motion.sequence;
        motion.observe(Page::Tasks, 0);
        assert_eq!(motion.sequence, seq);
    }
}
