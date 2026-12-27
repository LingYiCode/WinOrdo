//! Transitions are keyed to navigation, never to sampling, scrolling or typing.
pub(super) use super::feedback::{hover, reveal};
use super::*;
use std::{cell::Cell, rc::Rc, time::Instant};
pub(super) const PAGE_MS: u64 = design::PAGE_TIME;

// Repeated switches replace the body immediately. The selection marker has
// its own continuous position and can still travel to the latest target.
pub(super) fn interrupted(previous: Option<Instant>, now: Instant, duration_ms: u64) -> bool {
    previous.is_some_and(|last| now.duration_since(last) < Duration::from_millis(duration_ms))
}

#[derive(Default)]
pub(super) struct Motion {
    page: Page,
    section: usize,
    pub(super) sequence: usize,
    last_pointer: Option<Instant>,
    direction: f32,
    start: Marker,
    last: Rc<Cell<Marker>>,
    tab_offsets: Rc<Cell<[f32; 10]>>,
    tab_duration: u64,
    pub(super) hot_button: Option<gpui::ElementId>,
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
        let stretch = 4. * t * (1. - t) * self.offset.abs().min(120.) * 0.14;
        Self {
            offset: self.offset * (1. - t),
            extra: self.extra * (1. - t).powi(2) + stretch,
        }
    }
}

impl Motion {
    pub(super) fn observe(&mut self, page: Page, section: usize, instant: bool) {
        if self.page != page || self.section != section {
            self.change_page(page, section, instant, Instant::now());
        }
    }

    fn change_page(&mut self, page: Page, section: usize, instant: bool, now: Instant) {
        let prev = (self.page as usize, self.section);
        let next = (page as usize, section);
        let previous = self.last_pointer;
        self.last_pointer = (!instant).then_some(now);
        self.direction = if instant || interrupted(previous, now, PAGE_MS) {
            0.
        } else if next > prev {
            1.
        } else {
            -1.
        };
        let x = self.tab_offsets.get();
        self.start = self.last.get();
        if instant || x[prev.0] == 0. || x[next.0] == 0. {
            self.start = Marker::default();
            self.last.set(self.start);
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
        self.hot_button = None;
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
        let track = div()
            .absolute()
            .bottom_0()
            .w(px(design::NAV_INDICATOR_WIDTH))
            .h(px(design::NAV_INDICATOR_HEIGHT));
        if start == Marker::default() {
            return track.rounded_full().bg(color);
        }
        track.child(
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
        if direction == 0. {
            #[cfg(feature = "frame-metrics")]
            if seq != 0 {
                super::metrics::page(seq, 1.);
            }
            return content.into_any_element();
        }
        content
            .relative()
            .with_animation(
                ("page-change", seq),
                Animation::new(Duration::from_millis(PAGE_MS)).with_easing(ease),
                move |v, p| {
                    #[cfg(feature = "frame-metrics")]
                    super::metrics::page(seq, p);
                    page_frame(v, direction * (1. - p))
                },
            )
            .into_any_element()
    }
}

pub(super) fn page_frame(view: Div, remaining: f32) -> Div {
    view.left(px(design::SLIDE_DISTANCE * remaining))
        .opacity(1. - 0.23 * remaining.abs())
}

pub(super) fn ease(t: f32) -> f32 {
    design::ease(t)
}

pub(super) fn position(
    id: &'static str,
    target: usize,
    ms: u64,
    w: &mut Window,
    cx: &mut App,
) -> f32 {
    let duration = if w.last_input_was_keyboard() {
        Duration::ZERO
    } else {
        Duration::from_millis(ms)
    };
    gpui_kit::base::transition(
        id,
        target as f32,
        gpui_kit::base::Transition::new(duration).ease(ease),
        w,
        cx,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_reversals_replace_the_body_but_keep_the_marker_in_motion() {
        let mut motion = Motion::default();
        let mut x = [0.; 10];
        x[Page::Home as usize] = 50.;
        x[Page::Tasks as usize] = 210.;
        motion.tab_offsets.set(x);
        let start = Instant::now();
        motion.change_page(Page::Tasks, 0, false, start);
        assert_eq!(motion.direction, 1.);
        for (ms, page) in [(50, Page::Home), (125, Page::Tasks), (200, Page::Home)] {
            let frame = motion.start.frame(0.5);
            let center = x[motion.page as usize] + frame.offset;
            motion.last.set(frame);
            motion.change_page(page, 0, false, start + Duration::from_millis(ms));
            assert_eq!(motion.page, page);
            assert_eq!(motion.direction, 0.);
            assert_eq!(x[page as usize] + motion.start.offset, center);
            assert_eq!(motion.start.extra, frame.extra);
        }
        let last = start + Duration::from_millis(200);
        motion.observe(Page::Home, 0, false);
        assert_eq!(motion.last_pointer, Some(last));
        motion.change_page(Page::Tasks, 0, false, last + Duration::from_millis(PAGE_MS));
        assert_eq!(motion.direction, 1.);
        assert_eq!(motion.sequence, 5);
    }

    #[test]
    fn navigation_time_tracks_distance_in_both_directions_within_theme_limits() {
        let mut motion = Motion::default();
        let mut x = [0.; 10];
        x[Page::Home as usize] = 50.;
        x[Page::Services as usize] = 170.;
        x[Page::Settings as usize] = 50. + 12. * design::NAV_TRAVEL_MAX_TIME as f32;
        motion.tab_offsets.set(x);

        motion.observe(Page::Home, 1, false);
        assert_eq!(motion.tab_duration, design::NAV_TRAVEL_MIN_TIME);
        let nearby = (design::NAV_TRAVEL_MIN_TIME + 10).min(design::NAV_TRAVEL_MAX_TIME);
        motion.observe(Page::Services, 0, false);
        assert_eq!(motion.tab_duration, nearby);
        motion.observe(Page::Home, 0, false);
        assert_eq!(motion.tab_duration, nearby);
        motion.observe(Page::Settings, 0, false);
        assert_eq!(motion.tab_duration, design::NAV_TRAVEL_MAX_TIME);
    }

    #[test]
    fn keyboard_navigation_cancels_travel_without_replaying_it_on_hover() {
        let mut motion = Motion::default();
        let mut offsets = [0.; 10];
        offsets[Page::Home as usize] = 50.;
        offsets[Page::Tasks as usize] = 210.;
        offsets[Page::Calendar as usize] = 315.;
        motion.tab_offsets.set(offsets);
        motion.observe(Page::Calendar, 0, false);
        motion.last.set(motion.start.frame(0.35));
        motion.observe(Page::Tasks, 0, true);
        assert_eq!(motion.start, Marker::default());
        assert_eq!(motion.last.get(), Marker::default());
        motion.observe(Page::Tasks, 0, false);
        assert_eq!(motion.direction, 0.);
        motion.observe(Page::Home, 0, false);
        assert_eq!(motion.start.offset, 160.);
        assert_eq!(motion.direction, -1.);
    }

    #[test]
    fn interrupted_navigation_keeps_the_visible_marker_position_and_width() {
        let mut motion = Motion::default();
        let mut x = [0.; 10];
        x[Page::Home as usize] = 50.;
        x[Page::Settings as usize] = 810.;
        x[Page::Tasks as usize] = 235.;
        motion.tab_offsets.set(x);
        motion.observe(Page::Settings, 0, false);
        let half = motion.start.frame(0.5);
        motion.last.set(half);
        motion.observe(Page::Tasks, 0, false);
        let frame = motion.start.frame(0.);
        assert_eq!(frame.offset + 235., half.offset + 810.);
        assert_eq!(frame.extra, half.extra);
        assert_eq!(motion.start.frame(1.), Marker::default());
        let seq = motion.sequence;
        motion.observe(Page::Tasks, 0, false);
        assert_eq!(motion.sequence, seq);
    }
}
