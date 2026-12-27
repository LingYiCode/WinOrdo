//! A single clock keeps the artwork, pager and content in sync. Retarget
//! from the last rendered frame so a quick Back never snaps to an endpoint.
use super::{Goal, Guide, design};
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub weights: [f32; 3],
    pub visibility: f32,
    pub sweep: f32,
}

impl Frame {
    pub fn position(self) -> f32 {
        self.weights[1] + 2. * self.weights[2]
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Open,
    Move,
    Preview,
    Close,
    Still,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AdminChoice {
    Unchanged,
    Save(bool),
    RequestNow,
}

pub(in crate::ui) struct Tour {
    pub step: Guide,
    pub(super) choice: Option<Goal>,
    pub(super) destination: Option<Goal>,
    pub(super) administrator: Option<bool>,
    pub(super) ordinary_launch: bool,
    phase: Phase,
    started: Option<Instant>,
    from: Frame,
    pub(super) frame: Frame,
}

impl Tour {
    pub fn new() -> Self {
        let frame = Frame {
            weights: [1., 0., 0.],
            visibility: 0.,
            sweep: 0.,
        };
        Self {
            step: Guide::Welcome,
            choice: None,
            destination: None,
            administrator: None,
            ordinary_launch: winordo::native::elevation::ordinary_launch(),
            phase: Phase::Open,
            started: None,
            from: frame,
            frame,
        }
    }

    fn begin(&mut self, phase: Phase) {
        self.from = self.frame;
        self.started = None;
        self.phase = phase;
    }

    pub fn go(&mut self, step: Guide) {
        if step != self.step && !self.closing() {
            self.step = step;
            self.begin(Phase::Move);
        }
    }

    pub fn preview(&mut self) {
        if !self.closing() {
            self.begin(Phase::Preview);
        }
    }

    pub(super) fn choose(&mut self, goal: Goal) {
        if self.step == Guide::Explore && !self.closing() {
            self.choice = (self.choice != Some(goal)).then_some(goal);
            self.preview();
        }
    }

    // F1 may replay the guide after a cancelled startup prompt. Only changing
    // the switch and explicitly finishing can authorize another request.
    pub(super) fn admin_choice(&self, saved: bool, elevated: Option<bool>) -> AdminChoice {
        if self.step != Guide::Safety || self.closing() {
            return AdminChoice::Unchanged;
        }
        match self.administrator.filter(|value| *value != saved) {
            Some(true) if self.ordinary_launch && elevated == Some(false) => {
                AdminChoice::RequestNow
            }
            Some(value) => AdminChoice::Save(value),
            None => AdminChoice::Unchanged,
        }
    }

    pub(super) fn finish(&mut self) {
        if self.step == Guide::Safety && !self.closing() {
            self.destination = self.choice;
            self.close();
        }
    }

    pub fn close(&mut self) {
        if !self.closing() {
            self.begin(Phase::Close);
        }
    }

    pub fn closing(&self) -> bool {
        self.phase == Phase::Close
    }

    pub(super) fn controls_visible(&self) -> bool {
        !self.closing() && self.frame.visibility > 0.
    }

    // Both slides can be mounted at once. Only the destination may join
    // the tab order, once it is fully in place. Artwork previews stay live.
    pub(in crate::ui) fn body_ready(&self) -> bool {
        self.controls_visible() && self.frame.weights[self.step as usize] == 1.
    }

    pub(in crate::ui) fn control_key(&self, key: &str, child_focused: bool) -> bool {
        self.controls_visible()
            && (key == "tab" || child_focused && matches!(key, "enter" | "space"))
    }

    /// Return whether another frame is needed. Time starts on the first
    /// render, not during application initialization or inventory loading.
    pub fn advance(&mut self, now: Instant, reduced: bool) -> bool {
        let duration = match self.phase {
            Phase::Open => 0.36,
            Phase::Move => design::GUIDE_TIME as f32 / 1000.,
            Phase::Preview => 0.46,
            Phase::Close => 0.16,
            Phase::Still => return false,
        };
        #[cfg(feature = "frame-metrics")]
        let first = self.started.is_none();
        let start = *self.started.get_or_insert(now);
        let t = if reduced {
            1.
        } else {
            (now.duration_since(start).as_secs_f32() / duration).min(1.)
        };
        #[cfg(feature = "frame-metrics")]
        crate::ui::metrics::guide(first, t);
        let p = match self.phase {
            Phase::Open => super::motion::ease(t),
            Phase::Close => t * t,
            _ => t * t * (3. - 2. * t),
        };
        let mix = |a: f32, b: f32| a * (1. - p) + b * p;
        let from = self.from;
        if self.closing() {
            // A dismissal during a transition fades its current composition.
            self.frame.visibility = mix(from.visibility, 0.);
        } else {
            self.frame.visibility = mix(from.visibility, 1.);
            // A second Next can arrive before the first finishes. Advance
            // through the intermediate panel rather than leaving a blank gap.
            let position = mix(from.position(), self.step as usize as f32);
            self.frame.weights =
                std::array::from_fn(|i| (1. - (i as f32 - position).abs()).max(0.));
            let sweep = match self.phase {
                Phase::Open | Phase::Preview => from.sweep.floor() + 1.,
                _ => from.sweep.ceil(),
            };
            self.frame.sweep = mix(from.sweep, sweep);
        }
        if t >= 1. && !self.closing() {
            self.phase = Phase::Still;
        }
        t < 1.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn guide_controls_handle_activation_only_with_focus_and_leave_shortcuts_to_the_tour() {
        let now = Instant::now();
        let mut tour = Tour::new();
        assert!(!tour.body_ready());
        tour.advance(now, true);
        assert!(tour.body_ready());
        for focused in [false, true] {
            assert!(tour.control_key("tab", focused));
            for key in ["enter", "space"] {
                assert_eq!(tour.control_key(key, focused), focused);
            }
            for key in ["left", "right", "1", "2", "3", "escape"] {
                assert!(!tour.control_key(key, focused));
            }
        }
        tour.go(Guide::Explore);
        assert!(!tour.body_ready());
        tour.advance(now, true);
        tour.choose(Goal::Slow);
        assert!(tour.body_ready());
        tour.close();
        assert!(!tour.body_ready());
        for key in ["tab", "enter", "space"] {
            assert!(!tour.control_key(key, true));
        }
    }

    #[test]
    fn the_tour_reverses_from_its_visible_position_and_stops_at_rest() {
        let now = Instant::now();
        let mut tour = Tour::new();
        assert!(tour.advance(now, false));
        assert_eq!(tour.frame.visibility, 0.);
        assert!(!tour.advance(now + Duration::from_secs(1), false));
        let now = now + Duration::from_secs(2);
        tour.go(Guide::Explore);
        assert!(tour.advance(now, false));
        let halfway = now + Duration::from_millis(design::GUIDE_TIME) / 2;
        assert!(tour.advance(halfway, false));
        let before = tour.frame.position();
        assert!((0.45..0.55).contains(&before));
        tour.go(Guide::Welcome);
        assert!(tour.advance(halfway, false));
        assert_eq!(tour.frame.position(), before);
        assert!(!tour.advance(halfway + Duration::from_millis(design::GUIDE_TIME), false));
        assert_eq!(tour.frame.position(), 0.);
        assert!(!tour.advance(halfway + Duration::from_secs(1), false));
    }

    #[test]
    fn reduced_motion_finishes_every_phase_in_one_frame() {
        let now = Instant::now();
        let mut tour = Tour::new();
        assert!(!tour.advance(now, true));
        assert_eq!(tour.frame.visibility, 1.);
        tour.go(Guide::Explore);
        assert!(!tour.advance(now, true));
        assert_eq!(tour.frame.weights, [0., 1., 0.]);
        tour.preview();
        assert!(tour.advance(now, false));
        assert!(!tour.advance(now, true));
        tour.close();
        assert!(!tour.advance(now, true));
        assert_eq!(tour.frame.visibility, 0.);
    }

    #[test]
    fn dismissing_mid_step_stops_navigation_and_fades_the_current_scene() {
        let now = Instant::now();
        let mut tour = Tour::new();
        tour.advance(now, true);
        tour.go(Guide::Explore);
        tour.advance(now, false);
        let at = now + Duration::from_millis(100);
        tour.advance(at, false);
        let visible = tour.frame.weights;
        tour.close();
        tour.go(Guide::Safety);
        assert!(tour.advance(at, false));
        assert!(tour.advance(at + Duration::from_millis(80), false));
        assert!(tour.frame.visibility < 1.);
        assert_eq!(tour.frame.weights, visible);
        assert!(!tour.advance(at + Duration::from_millis(180), false));
        assert_eq!(tour.frame.visibility, 0.);
    }

    #[test]
    fn skipping_ahead_never_leaves_a_gap_between_pages() {
        let now = Instant::now();
        let mut tour = Tour::new();
        tour.advance(now, true);
        tour.go(Guide::Explore);
        tour.go(Guide::Safety);
        let duration = Duration::from_millis(design::GUIDE_TIME);
        for tick in 0..=300 {
            tour.advance(now + duration * tick / 300, false);
            let weights = tour.frame.weights;
            assert!((weights.iter().sum::<f32>() - 1.).abs() < 0.0001);
            assert!(weights.iter().any(|&p| p >= 0.5));
            if tick == 150 {
                assert_eq!(weights, [0., 1., 0.]);
                assert!(!tour.body_ready());
            }
        }
        assert_eq!(tour.frame.position(), 2.);
        assert!(tour.body_ready());
    }

    #[test]
    fn only_finishing_commits_the_chosen_page_and_skipping_cancels_it() {
        for goal in Goal::ALL {
            let mut t = Tour::new();
            t.go(Guide::Explore);
            t.choose(goal);
            t.go(Guide::Safety);
            t.close();
            t.finish();
            assert_eq!(t.destination, None);
            let mut t = Tour::new();
            t.go(Guide::Explore);
            t.choose(goal);
            t.choose(goal);
            assert_eq!(t.choice, None);
            t.choose(goal);
            t.finish();
            assert!(!t.closing());
            t.go(Guide::Safety);
            t.finish();
            assert!(t.closing());
            assert_eq!(t.destination, Some(goal));
        }
    }
}
