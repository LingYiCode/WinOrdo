//! A single cancellable inventory timer. The independent three-second resource
//! sampler is never used as the clock for list updates.
use super::{Cx, Page, Section, Shell};
use chrono::Local;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Period {
    pub(super) due: Instant,
    pub(super) seconds: u64,
}

impl Period {
    fn start(now: Instant, seconds: u64) -> Option<Self> {
        (seconds != 0).then(|| Self {
            due: now + Duration::from_secs(seconds),
            seconds,
        })
    }

    pub(super) fn remaining(self, now: Instant) -> u64 {
        let left = self.due.saturating_duration_since(now);
        left.as_secs() + u64::from(left.subsec_nanos() != 0)
    }

    // Use absolute boundaries so work in a previous frame doesn't accumulate
    // drift. Only the visible countdown needs intermediate wake-ups.
    fn wake_at(self, now: Instant, countdown: bool) -> Instant {
        if countdown {
            self.due - Duration::from_secs(self.remaining(now).saturating_sub(1))
        } else {
            self.due
        }
    }
}

#[derive(Default)]
pub(in crate::ui) struct AutoRefresh {
    pub(super) period: Option<Period>,
    wake: Option<(Instant, gpui::Task<()>)>,
    pub(in crate::ui) completed: Option<i64>,
    pub(in crate::ui) failed: bool,
}

impl AutoRefresh {
    pub(in crate::ui) fn begin(&mut self) {
        self.wake = None;
        self.period = None;
    }

    pub(super) fn restart(&mut self, seconds: u64) {
        self.wake = None;
        self.period = Period::start(Instant::now(), seconds);
    }

    pub(in crate::ui) fn complete(&mut self, seconds: u64, success: bool) {
        if success {
            self.completed = Some(Local::now().timestamp());
        }
        self.failed = !success;
        // A failed read must not turn an expired deadline into a retry loop.
        self.restart(seconds);
    }
}

impl Shell {
    fn allows_auto_refresh(&self) -> bool {
        self.visible
            && !self.busy
            && !self.loading
            && self.dialog.is_none()
            && self.guide.is_none()
            && self.quick.is_none()
    }

    pub(in crate::ui) fn sync_refresh_timer(&mut self, cx: &Cx) {
        if !self.allows_auto_refresh() {
            // Preserve the original due time. On resume we run at most once.
            self.auto_refresh.wake = None;
            return;
        }
        let Some(period) = self.auto_refresh.period else {
            return;
        };
        let now = Instant::now();
        let watching = self.page == Page::Settings && self.preferences.active == Section::Refresh;
        let at = period.wake_at(now, watching);
        if self
            .auto_refresh
            .wake
            .as_ref()
            .is_some_and(|(scheduled, _)| *scheduled == at)
        {
            return;
        }
        let timer = cx
            .background_executor()
            .timer(at.saturating_duration_since(now));
        let job = cx.spawn(async move |weak, cx| {
            timer.await;
            let _ = weak.update(cx, |s, cx| {
                if s.auto_refresh.period != Some(period) {
                    return;
                }
                s.auto_refresh.wake = None;
                if s.allows_auto_refresh() && Instant::now() >= period.due {
                    s.refresh(cx);
                } else {
                    cx.notify();
                }
            });
        });
        self.auto_refresh.wake = Some((at, job));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_mode_cancels_a_pending_read() {
        let mut refresh = AutoRefresh::default();
        refresh.complete(15, true);
        assert!(refresh.period.is_some());
        refresh.restart(0);
        assert!(refresh.period.is_none());
        refresh.complete(0, true);
        assert!(refresh.period.is_none());
    }

    #[test]
    fn countdown_rounds_up_and_wakes_only_on_boundaries_when_visible() {
        let start = Instant::now();
        let period = Period::start(start, 30).unwrap();
        let now = start + Duration::from_millis(14150);
        assert_eq!(period.remaining(now), 16);
        assert_eq!(period.wake_at(now, true), start + Duration::from_secs(15));
        assert_eq!(period.wake_at(now, false), period.due);
        assert_eq!(period.remaining(period.due - Duration::from_millis(1)), 1);
        assert_eq!(period.remaining(period.due), 0);
        let late = period.due + Duration::from_secs(600);
        assert_eq!(period.wake_at(late, true), period.due);
        assert_eq!(period.remaining(late), 0);
    }

    #[test]
    fn a_new_interval_starts_at_selection_and_completion_rearms_after_a_slow_read() {
        let mut refresh = AutoRefresh::default();
        refresh.complete(120, true);
        let first = refresh.period.unwrap();
        let changed = Instant::now();
        refresh.restart(15);
        let second = refresh.period.unwrap();
        assert!(second.due >= changed + Duration::from_secs(15));
        assert!(second.due < first.due);
        refresh.begin();
        assert_eq!(refresh.period, None);
        let last = refresh.completed;
        let failed = Instant::now();
        refresh.complete(30, false);
        assert!(refresh.failed);
        assert_eq!(refresh.completed, last);
        assert!(refresh.period.unwrap().due >= failed + Duration::from_secs(30));
    }
}
