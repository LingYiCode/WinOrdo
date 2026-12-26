//! Shared native primitives and color roles for both desktop frontends.
use super::design;
use gpui::{Div, FontWeight, Hsla, SharedString, Svg, div, prelude::*, px, svg};
use gpui_kit::assets::IconName as I;

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: Hsla,
    pub nav: Hsla,
    pub surface: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub subtle: Hsla,
    pub line: Hsla,
    pub hover: Hsla,
    pub accent: Hsla,
    pub tint: Hsla,
    pub primary: Hsla,
    pub primary_hover: Hsla,
    pub highlight: Hsla,
    pub good: Hsla,
    pub warn: Hsla,
    pub bad: Hsla,
    pub violet: Hsla,
}

impl Colors {
    /// Use the same hit treatment in the inventory, host table and graph browser.
    pub fn matched_text(self, value: String, query: &str, font: f32, ink: Hsla) -> Div {
        let ranges = winordo::interaction::inventory_highlights(&value, query);
        if ranges.is_empty() {
            return text(value, font, ink);
        }
        let highlight = gpui::HighlightStyle {
            color: Some(self.text),
            background_color: Some(self.highlight),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        div()
            .text_size(px(font))
            .line_height(px(font + design::LEADING))
            .text_color(ink)
            .child(
                gpui::StyledText::new(value)
                    .with_highlights(ranges.into_iter().map(|r| (r, highlight))),
            )
    }
}

pub fn line() -> Div {
    div().flex().flex_row().items_center().min_w_0()
}
pub fn stack() -> Div {
    div().flex().flex_col().min_w_0().min_h_0()
}
pub fn spacer() -> Div {
    div().flex_1()
}
pub fn icon(name: I, size: f32, color: Hsla) -> Svg {
    svg()
        .path(name.path())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}
pub fn text(value: impl Into<SharedString>, font: f32, color: Hsla) -> Div {
    div()
        .text_size(px(font))
        .line_height(px(font + design::LEADING))
        .text_color(color)
        .child(value.into())
}
pub fn strong(value: impl Into<SharedString>, font: f32, color: Hsla) -> Div {
    text(value, font, color).font_weight(FontWeight::SEMIBOLD)
}
/// Keep distinguishing suffixes on paths and identifiers. GPUI measures the
/// available width, preserving grapheme boundaries and styled search hits.
pub fn truncate_identifier(label: Div) -> Div {
    label
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_middle()
}
pub fn dot(color: Hsla) -> Div {
    div().size(px(7.)).rounded_full().bg(color).flex_shrink_0()
}
pub fn pill(label: impl Into<SharedString>, color: Hsla) -> Div {
    line()
        .flex_shrink_0()
        .gap(px(design::PILL_GAP))
        .px(px(design::PILL_PADDING_X))
        .h(px(design::PILL_HEIGHT))
        .rounded(px(design::RADIUS_CONTROL))
        .bg(color.alpha(design::BADGE_STRENGTH))
        .child(
            div()
                .size(px(design::PILL_DOT_SIZE))
                .rounded_full()
                .bg(color),
        )
        .child(text(label, design::CAPTION, color).whitespace_nowrap())
}
