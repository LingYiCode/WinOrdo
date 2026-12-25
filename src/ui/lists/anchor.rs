//! A refresh can prepend event records or reorder findings. Numeric indices
//! are valid for one inventory only. Keep at most two identities, never a
//! second list or full copy of the inventory.
use super::*;

enum Item {
    Event(Event),
    Finding(Finding),
}

impl Item {
    fn capture(shell: &Shell, index: usize) -> Option<Self> {
        match *shell.rows.get(index)? {
            Row::Event(i) => Some(Self::Event(shell.data.events.get(i)?.clone())),
            Row::Issue(i) => Some(Self::Finding(shell.index.findings.get(i)?.clone())),
            _ => None,
        }
    }

    fn locate(&self, rows: &[Row], events: &[Event], findings: &[Finding]) -> Option<usize> {
        // Record IDs belong to individual channels, and inferred task runs
        // may all have ID zero. Match the full record, including its source.
        let mut hits = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| match (self, row) {
                (Self::Event(old), Row::Event(i)) => events.get(*i) == Some(old),
                (Self::Finding(old), Row::Issue(i)) => findings
                    .get(*i)
                    .is_some_and(|new| new.target == old.target && new.issue == old.issue),
                _ => false,
            });
        let (index, _) = hits.next()?;
        hits.next().is_none().then_some(index)
    }
}

#[derive(Default)]
pub(in crate::ui) struct ReadingPosition {
    selected: Option<Item>,
    first: Option<(usize, Item)>,
}

fn top_index(offset: f32, height: f32, selected: bool) -> Option<usize> {
    // Leave an unselected feed at the top following the latest activity.
    (offset < 0. || selected).then(|| (-offset / height).floor() as usize)
}

fn restore_offset(offset: f32, height: f32, before: usize, after: usize) -> f32 {
    (offset + (before as f32 - after as f32) * height).min(0.)
}

impl ReadingPosition {
    pub(in crate::ui) fn capture(shell: &Shell) -> Self {
        if !matches!(shell.page, Page::Timeline | Page::Optimizer) {
            return Self::default();
        }
        let selected = shell.list_cursor.and_then(|i| Item::capture(shell, i));
        let scroll = shell.scroll.0.borrow();
        let offset = f32::from(scroll.base_handle.offset().y);
        let first = top_index(offset, shell.inventory_row_height(), selected.is_some())
            .and_then(|i| Item::capture(shell, i).map(|item| (i, item)));
        Self { selected, first }
    }

    pub(in crate::ui) fn restore(self, shell: &mut Shell) {
        let lookup =
            |item: &Item| item.locate(&shell.rows, &shell.data.events, &shell.index.findings);
        if let Some(selected) = self.selected {
            shell.list_cursor = lookup(&selected);
        }
        if let Some((before, first)) = self.first
            && let Some(after) = lookup(&first)
            && before != after
        {
            // Preserve fractional rows. GPUI clamps the new offset to the
            // content bounds during layout, including when the list shrinks.
            let scroll = shell.scroll.0.borrow();
            if scroll.deferred_scroll_to_item.is_none() {
                let mut offset = scroll.base_handle.offset();
                offset.y = px(restore_offset(
                    f32::from(offset.y),
                    shell.inventory_row_height(),
                    before,
                    after,
                ));
                scroll.base_handle.set_offset(offset);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: i64, task_log: bool) -> Event {
        Event {
            at,
            task_log,
            label: "service".into(),
            target: None,
            kind: EventKind::Started,
            detail: String::new(),
            event_id: 0,
            record_id: 0,
            instance: None,
            code: None,
            process_id: None,
            image: None,
        }
    }

    #[test]
    fn a_newer_event_does_not_take_the_highlight_after_refresh() {
        let record = Item::Event(event(10, true));
        let data = [event(11, true), event(10, false), event(10, true)];
        assert_eq!(
            record.locate(&[Row::Event(0), Row::Event(2)], &data, &[]),
            Some(1)
        );
        assert_eq!(record.locate(&[Row::Event(1)], &data, &[]), None);
        let ambiguous = [event(10, true), event(10, true)];
        assert_eq!(
            record.locate(&[Row::Event(0), Row::Event(1)], &ambiguous, &[]),
            None
        );
    }

    #[test]
    fn a_finding_is_not_interchangeable_with_another_for_the_same_service() {
        let entry = Finding {
            target: Target::Service("clock".into()),
            issue: Issue::ThirdPartyAuto,
        };
        let other = Finding {
            target: entry.target.clone(),
            issue: Issue::MissingFile("clock.exe".into()),
        };
        let selected = Item::Finding(entry.clone());
        let findings = [other, entry];
        assert_eq!(
            selected.locate(&[Row::Issue(0), Row::Issue(1)], &[], &findings),
            Some(1)
        );
        assert_eq!(selected.locate(&[Row::Issue(0)], &[], &findings), None);
    }

    #[test]
    fn reading_keeps_partial_rows_while_an_unselected_top_tracks_new_events() {
        assert_eq!(top_index(0., 55., false), None);
        assert_eq!(top_index(0., 55., true), Some(0));
        for height in [45., 55.] {
            let old = -height * 3. - 7.5;
            assert_eq!(top_index(old, height, false), Some(3));
            assert_eq!(restore_offset(old, height, 3, 5), -height * 5. - 7.5);
        }
        assert_eq!(restore_offset(-10., 55., 2, 0), 0.);
    }
}
