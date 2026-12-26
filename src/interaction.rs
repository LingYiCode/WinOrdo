//! Small, platform-independent state machines used by the native interface.
use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{Atom, AtomKind, CaseMatching, Normalization, Pattern},
};
use std::{cmp::Reverse, collections::BinaryHeap};

/// Find literal terms in the two visible lines of an inventory row.
/// The index stores lowercase words, but GPUI needs byte offsets into the
/// original string. Lowercasing can expand a character and combining marks
/// must be painted together with their base.
pub fn inventory_highlights(text: &str, folded_query: &str) -> Vec<std::ops::Range<usize>> {
    use unicode_segmentation::UnicodeSegmentation;
    if text.is_empty() || folded_query.trim().is_empty() {
        return Vec::new();
    }
    let folded = text.to_lowercase();
    let mut ranges = Vec::new();
    for word in folded_query.split_whitespace() {
        ranges.extend(
            folded
                .match_indices(word)
                .map(|(i, word)| i..i + word.len()),
        );
    }
    ranges.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for range in ranges {
        if let Some(last) = merged.last_mut()
            && last.end >= range.start
        {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    if merged.is_empty() || text.is_ascii() {
        return merged;
    }
    let mut matched: Vec<std::ops::Range<usize>> = Vec::new();
    let mut next = merged.iter().peekable();
    let mut offset = 0;
    for (start, cluster) in text.grapheme_indices(true) {
        while next.peek().is_some_and(|r| r.end <= offset) {
            next.next();
        }
        let Some(range) = next.peek() else { break };
        offset += cluster
            .chars()
            .flat_map(char::to_lowercase)
            .map(char::len_utf8)
            .sum::<usize>();
        if range.start < offset {
            let end = start + cluster.len();
            if let Some(last) = matched.last_mut()
                && last.end == start
            {
                last.end = end;
            } else {
                matched.push(start..end);
            }
        }
    }
    matched
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guide {
    #[default]
    Welcome,
    Explore,
    Safety,
}

impl Guide {
    pub fn next(self) -> Option<Self> {
        match self {
            Self::Welcome => Some(Self::Explore),
            Self::Explore => Some(Self::Safety),
            Self::Safety => None,
        }
    }

    pub fn previous(self) -> Self {
        match self {
            Self::Welcome | Self::Explore => Self::Welcome,
            Self::Safety => Self::Explore,
        }
    }
}

/// A visit stores only the view, never a queued modification or a checked
/// batch. A new destination after going back clears the forward branch.
#[derive(Debug)]
pub struct Visits<T> {
    past: Vec<T>,
    future: Vec<T>,
}

impl<T> Default for Visits<T> {
    fn default() -> Self {
        Self {
            past: Vec::new(),
            future: Vec::new(),
        }
    }
}

impl<T> Visits<T> {
    pub fn push(&mut self, view: T) {
        if self.past.len() >= 32 {
            self.past.remove(0);
        }
        self.past.push(view);
        self.future.clear();
    }

    pub fn available(&self, forward: bool) -> bool {
        if forward {
            !self.future.is_empty()
        } else {
            !self.past.is_empty()
        }
    }

    pub fn go(&mut self, current: T, forward: bool) -> Option<T> {
        let (source, dest) = if forward {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let next = source.pop()?;
        dest.push(current);
        Some(next)
    }
}

pub fn move_selection(index: usize, len: usize, delta: isize) -> usize {
    index
        .saturating_add_signed(delta)
        .min(len.saturating_sub(1))
}

/// Suggestions only navigate to a read-only view. Keep them out of the real
/// list filters so searching for a symptom can never select a batch of items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symptom {
    Popup,
    Slowdown,
    Impact,
    Relaunch,
    Startup,
    Failure,
}

impl Symptom {
    pub fn recognize(query: &str) -> Option<Self> {
        let q = query.trim();
        if q.is_empty() || q.len() > 160 || q.contains(['\\', '/', ':']) {
            return None;
        }
        let q = q.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| q.contains(word));
        if has(&[
            "黑窗",
            "黑框",
            "闪窗",
            "弹窗",
            "闪一下",
            "一闪而过",
            "弹出窗口",
            "命令行窗口",
            "black window",
            "popup",
            "pop-up",
            "window flash",
            "flashing window",
        ]) {
            Some(Self::Popup)
        } else if has(&[
            "卡顿",
            "突然卡",
            "电脑卡",
            "变慢",
            "占用",
            "内存高",
            "发热",
            "风扇",
            "峰值",
            "high cpu",
            "high memory",
            "slow pc",
            "cpu spike",
            "memory usage",
            "stutter",
        ]) || matches!(
            q.as_str(),
            "cpu" | "内存" | "memory" | "工作集" | "svchost" | "svchost.exe"
        ) {
            Some(Self::Slowdown)
        } else if has(&[
            "停了会",
            "能不能停",
            "依赖",
            "影响范围",
            "停服影响",
            "depends on",
            "dependents",
            "stop impact",
        ]) {
            Some(Self::Impact)
        } else if has(&[
            "关了又开",
            "关了又启动",
            "自己启动",
            "自己又启动",
            "自动重启程序",
            "反复启动",
            "重复启动",
            "谁启动",
            "谁在启动",
            "启动来源",
            "keeps opening",
            "keeps restarting",
            "opens by itself",
            "what launched",
            "starts again",
        ]) {
            Some(Self::Relaunch)
        } else if has(&[
            "开机",
            "自启动",
            "自动运行",
            "登录时",
            "at startup",
            "at logon",
            "autostart",
        ]) {
            Some(Self::Startup)
        } else if has(&[
            "执行失败",
            "运行失败",
            "出错",
            "错误码",
            "task failed",
            "error code",
        ]) {
            Some(Self::Failure)
        } else {
            None
        }
    }
}

/// Fuzzy matching is only used by quick jump. The main inventory retains
/// its exact multi-term filters, including before any batch operation.
pub struct QuickSearch {
    matcher: Matcher,
    buffer: Vec<char>,
    pattern: Option<Pattern>,
}

impl Default for QuickSearch {
    fn default() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            buffer: vec![],
            pattern: None,
        }
    }
}

fn quick_pattern(query: &str) -> Pattern {
    let (case, normalize, kind) = (CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
    if query.is_ascii() || !query.contains('\\') {
        return Pattern::new(query, case, normalize, kind);
    }
    // nucleo-matcher 0.3.1 doubles literal backslashes in Unicode atoms
    // when parsing escaped spaces. Preserve its word and escaped-space rules,
    // then pass the resulting words to the matcher literally.
    let mut slash = false;
    let words = query.split(|ch| {
        let separator = ch == ' ' && !slash;
        slash = ch == '\\';
        separator
    });
    let mut pattern = Pattern::default();
    for word in words.filter(|word| !word.is_empty()) {
        let unescaped;
        let word = if word.contains("\\ ") {
            unescaped = word.replace("\\ ", " ");
            &unescaped
        } else {
            word
        };
        pattern
            .atoms
            .push(Atom::new(word, case, normalize, kind, false));
    }
    pattern
}

impl QuickSearch {
    pub fn rank<'a>(
        &mut self,
        candidates: impl IntoIterator<Item = (&'a str, &'a str)>,
        query: &str,
        limit: usize,
    ) -> Vec<usize> {
        self.pattern = None;
        let query = query.trim();
        if limit == 0 || query.chars().count() > 256 {
            return vec![];
        }
        let items = candidates.into_iter();
        if query.is_empty() {
            return items.take(limit).enumerate().map(|(i, _)| i).collect();
        }
        let pattern = quick_pattern(query);
        let mut top = BinaryHeap::new();
        for (i, (name, alias)) in items.enumerate() {
            let mut score =
                |s: &str| pattern.score(Utf32Str::new(s, &mut self.buffer), &mut self.matcher);
            let exact = name.eq_ignore_ascii_case(query) || alias.eq_ignore_ascii_case(query);
            let Some(value) = score(name).max(score(alias)) else {
                continue;
            };
            top.push((Reverse(exact), Reverse(value), i));
            if top.len() > limit {
                top.pop();
            }
        }
        self.pattern = Some(pattern);
        top.into_sorted_vec()
            .into_iter()
            .map(|(_, _, i)| i)
            .collect()
    }

    /// Convert nucleo's grapheme positions to the UTF-8 byte ranges used by
    /// GPUI. Only the short list of best matches needs this second pass.
    pub fn highlights(&mut self, text: &str) -> Vec<std::ops::Range<usize>> {
        use unicode_segmentation::UnicodeSegmentation;
        let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
        let Some(pattern) = &self.pattern else {
            return ranges;
        };
        let mut indices = Vec::new();
        if pattern
            .indices(
                Utf32Str::new(text, &mut self.buffer),
                &mut self.matcher,
                &mut indices,
            )
            .is_none()
        {
            return ranges;
        }
        indices.sort_unstable();
        indices.dedup();
        let mut pending = indices.into_iter().peekable();
        for (i, (start, cluster)) in text.grapheme_indices(true).enumerate() {
            if pending.peek().is_none() {
                break;
            }
            if pending.peek() == Some(&(i as u32)) {
                pending.next();
                let end = start + cluster.len();
                if let Some(last) = ranges.last_mut()
                    && last.end == start
                {
                    last.end = end;
                } else {
                    ranges.push(start..end);
                }
            }
        }
        ranges
    }
}
