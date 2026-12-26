//! A refresh can prepend event records or reorder findings. Numeric indices
//! are valid for one inventory only. Keep at most two identities, never a
//! second list or full copy of the inventory.
use super::*;

enum Item {
    Search(Target),
    Event(Event),
    Finding(Finding),
}

impl Item {
    fn capture(
        index: Option<usize>,
        rows: &[Row],
        data: &Inventory,
        findings: &[Finding],
    ) -> Option<Self> {
        match *rows.get(index?)? {
            Row::Service(i) => Some(Self::Search(Target::Service(
                data.services.get(i)?.name.clone(),
            ))),
            Row::Task(i) => Some(Self::Search(Target::Task(data.tasks.get(i)?.path.clone()))),
            Row::Event(i) => Some(Self::Event(data.events.get(i)?.clone())),
            Row::Issue(i) => Some(Self::Finding(findings.get(i)?.clone())),
            Row::History(_) => None,
        }
    }

    fn locate(&self, rows: &[Row], data: &Inventory, findings: &[Finding]) -> Option<usize> {
        // Record IDs belong to individual channels, and inferred task runs
        // may all have ID zero. Match the full record, including its source.
        let mut hits = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| match (self, row) {
                (Self::Search(Target::Service(name)), Row::Service(i)) => {
                    data.services.get(*i).is_some_and(|s| &s.name == name)
                }
                (Self::Search(Target::Task(path)), Row::Task(i)) => {
                    data.tasks.get(*i).is_some_and(|t| &t.path == path)
                }
                (Self::Event(old), Row::Event(i)) => data.events.get(*i) == Some(old),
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
        if !matches!(shell.page, Page::Timeline | Page::Optimizer | Page::Search) {
            return Self::default();
        }
        let capture = |i| Item::capture(i, &shell.rows, &shell.data, &shell.index.findings);
        let selected = capture(shell.list_cursor);
        // Only an explicit keyboard cursor overrides Enter's default app lookup.
        if shell.page == Page::Search {
            return Self {
                selected,
                first: None,
            };
        }
        let scroll = shell.scroll.0.borrow();
        let offset = f32::from(scroll.base_handle.offset().y);
        let first = top_index(offset, shell.inventory_row_height(), selected.is_some())
            .and_then(|i| capture(Some(i)).map(|item| (i, item)));
        Self { selected, first }
    }

    pub(in crate::ui) fn restore(self, shell: &mut Shell) {
        let lookup = |item: &Item| item.locate(&shell.rows, &shell.data, &shell.index.findings);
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
    fn search_refresh_preserves_only_explicit_service_and_task_choices() {
        let mut data = Inventory {
            services: ["A", "B"]
                .map(|name| Service {
                    name: name.into(),
                    display: "Shared".into(),
                    ..Default::default()
                })
                .into(),
            tasks: [r"\One\Update", r"\Two\Update"]
                .map(|path| Task {
                    path: path.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let rows = [Row::Service(0), Row::Service(1), Row::Task(0), Row::Task(1)];
        assert!(Item::capture(None, &rows, &data, &[]).is_none());
        let service = Item::capture(Some(1), &rows, &data, &[]).unwrap();
        let task = Item::capture(Some(3), &rows, &data, &[]).unwrap();
        data.services.reverse();
        data.tasks.reverse();
        assert_eq!(service.locate(&rows, &data, &[]), Some(0));
        assert_eq!(task.locate(&rows, &data, &[]), Some(2));
        let remaining = [Row::Service(1), Row::Task(1)];
        assert_eq!(service.locate(&remaining, &data, &[]), None);
        assert_eq!(task.locate(&remaining, &data, &[]), None);
    }

    #[test]
    fn a_newer_event_does_not_take_the_highlight_after_refresh() {
        let record = Item::Event(event(10, true));
        let mut data = Inventory {
            events: vec![event(11, true), event(10, false), event(10, true)],
            ..Default::default()
        };
        assert_eq!(
            record.locate(&[Row::Event(0), Row::Event(2)], &data, &[]),
            Some(1)
        );
        assert_eq!(record.locate(&[Row::Event(1)], &data, &[]), None);
        data.events = vec![event(10, true), event(10, true)];
        assert_eq!(
            record.locate(&[Row::Event(0), Row::Event(1)], &data, &[]),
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
        let data = Inventory::default();
        assert_eq!(
            selected.locate(&[Row::Issue(0), Row::Issue(1)], &data, &findings),
            Some(1)
        );
        assert_eq!(selected.locate(&[Row::Issue(0)], &data, &findings), None);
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
