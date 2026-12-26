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

pub fn scroll_dialog_body(scroll: &gpui::ScrollHandle, key: &str) -> bool {
    let mut offset = scroll.offset();
    let Some(y) = dialog_offset(
        key,
        offset.y,
        scroll.max_offset().y,
        scroll.bounds().size.height,
    ) else {
        return false;
    };
    offset.y = y;
    scroll.set_offset(offset);
    true
}

fn dialog_offset(
    key: &str,
    offset: gpui::Pixels,
    limit: gpui::Pixels,
    height: gpui::Pixels,
) -> Option<gpui::Pixels> {
    let line = px(design::BODY + design::LEADING);
    let page = (height - line).max(line);
    let y = match key {
        "up" => offset + line,
        "down" => offset - line,
        "pageup" => offset + page,
        "pagedown" => offset - page,
        "home" => px(0.),
        "end" => -limit,
        _ => return None,
    };
    Some(y.clamp(-limit, px(0.)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_confirmation_scroll_reaches_the_last_line_and_stops_at_both_ends() {
        let scroll = |key, offset| dialog_offset(key, offset, px(72.), px(243.)).unwrap();
        let bottom = scroll("pagedown", px(0.));
        assert_eq!(bottom, px(-72.));
        assert_eq!(scroll("down", bottom), bottom);
        assert_eq!(scroll("pageup", bottom), px(0.));
        assert_eq!(scroll("end", px(0.)), bottom);
        assert_eq!(scroll("home", bottom), px(0.));
    }

    #[test]
    fn reading_keys_overlap_one_line_and_leave_modal_controls_alone() {
        let scroll = |key, offset| dialog_offset(key, offset, px(820.), px(250.));
        let next = scroll("pagedown", px(0.)).unwrap();
        assert_eq!(scroll("down", next), Some(px(-250.)));
        assert_eq!(scroll("pageup", next), Some(px(0.)));
        for key in ["enter", "space", "escape", "tab", "left", "right"] {
            assert_eq!(scroll(key, next), None);
        }
    }
}
