//! Compile-time design data shared with the CSS source. No runtime file I/O.
use super::{Accent, Colors};
use gpui::{Font, FontFallbacks, FontFeatures};
use std::sync::{Arc, LazyLock};

include!("../../frontend/generated.rs");

pub(super) struct Layout {
    pub compact: bool,
    pub short: bool,
    pub wide: bool,
    pub collapse_labels: bool,
}

pub(super) fn layout(width: f32, height: f32, english: bool) -> Layout {
    let (icons, compact) = if english {
        (NAV_ICONS_BELOW_EN, COMPACT_BELOW_EN)
    } else {
        (NAV_ICONS_BELOW, COMPACT_BELOW)
    };
    Layout {
        compact: width < compact,
        short: height < SHORT_BELOW,
        wide: width >= WIDE_FROM,
        collapse_labels: width < icons,
    }
}

/// Shared by the page and the graph's estimate before its first layout.
pub(super) struct PageSpacing {
    pub gap: f32,
    pub side: f32,
    pub top: f32,
}

pub(super) fn page_spacing(compact: bool, short: bool) -> PageSpacing {
    PageSpacing {
        gap: if short { PAGE_SHORT_GAP } else { PAGE_GAP },
        side: if compact {
            PAGE_COMPACT_PADDING_X
        } else {
            PAGE_PADDING_X
        },
        top: if short {
            PAGE_SHORT_PADDING_TOP
        } else {
            PAGE_PADDING_TOP
        },
    }
}

pub(super) fn font() -> Font {
    static FONT: LazyLock<Font> = LazyLock::new(|| Font {
        fallbacks: Some(FontFallbacks(Arc::new(vec![FONT_CJK.to_owned()]))),
        ..gpui::font(FONT_UI)
    });
    FONT.clone()
}

pub(super) fn tabular() -> FontFeatures {
    static FEATURES: LazyLock<FontFeatures> =
        LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
    FEATURES.clone()
}

pub(super) fn ease(progress: f32) -> f32 {
    let last = EASE_OUT.len() - 1;
    let index = progress.clamp(0., 1.) * last as f32;
    let i = (index as usize).min(last - 1);
    let a = f32::from(EASE_OUT[i]);
    let b = f32::from(EASE_OUT[i + 1]);
    (a + (b - a) * (index - i as f32)) / 65535.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_and_navigation_switch_at_the_localized_width_boundaries() {
        for (english, icons, compact) in [
            (true, NAV_ICONS_BELOW_EN, COMPACT_BELOW_EN),
            (false, NAV_ICONS_BELOW, COMPACT_BELOW),
        ] {
            let narrow = layout(icons - 0.5, SHORT_BELOW - 0.5, english);
            assert!(narrow.collapse_labels && narrow.compact && narrow.short);
            let labeled = layout(icons, SHORT_BELOW, english);
            assert!(!labeled.collapse_labels && labeled.compact && !labeled.short);
            assert!(layout(compact - 0.5, SHORT_BELOW, english).compact);
            assert!(!layout(compact, SHORT_BELOW, english).compact);
            assert!(!layout(WIDE_FROM - 0.5, SHORT_BELOW, english).wide);
            assert!(layout(WIDE_FROM, SHORT_BELOW, english).wide);
        }
    }

    #[test]
    fn motion_stays_bounded_at_the_first_and_last_frame() {
        assert_eq!(super::ease(-0.1), 0.);
        assert_eq!(super::ease(1.), 1.);
        assert_eq!(super::ease(1.1), 1.);
        let values = (0..=256).map(|i| super::ease(i as f32 / 256.));
        assert!(values.clone().zip(values.skip(1)).all(|(a, b)| b >= a));
    }
}
