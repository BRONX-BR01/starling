//! Multi-line and single-line labels for mod screens (vanilla `MultiLineTextWidget` /
//! `StringWidget`), mounted with [`ScreenWidgets::add_widget`]
//! (crate::ScreenWidgets::add_widget).

use super::ScreenWidget;
use crate::text::TextContent;
use crate::{ClientHost, DrawContext, Text, TextFormError};

/// Vanilla's font line height (`Font.lineHeight`, 9 GUI pixels).
pub const LINE_HEIGHT: f32 = 9.0;

/// `StringWidget`: one line of text centred in its rectangle.
///
/// A line wider than the rectangle scrolls back and forth on the GUI clock (vanilla
/// `drawScrollingString`). It is decoration: it takes no focus and no input.
// no wire: decoration only; it owns no callback.
#[non_exhaustive]
pub struct StringWidget {
    rect: [f32; 4],
    text: Text,
    color: u32,
    visible: bool,
}

impl StringWidget {
    /// A label of `text` centred in `rect`, in opaque white.
    pub fn new(rect: [f32; 4], text: impl Into<Text>) -> Self {
        Self {
            rect,
            text: text.into(),
            color: 0xFFFF_FFFF,
            visible: true,
        }
    }

    /// Set the label's ARGB colour.
    pub fn color(mut self, argb: u32) -> Self {
        self.color = argb;
        self
    }

    /// The label.
    pub fn text(&self) -> &Text {
        &self.text
    }

    /// Replace the label.
    pub fn set_text(&mut self, text: impl Into<Text>) {
        self.text = text.into();
    }

    /// Set whether it is drawn.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
}

impl std::fmt::Debug for StringWidget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StringWidget")
            .field("rect", &self.rect)
            .field("text", &self.text)
            .field("color", &format_args!("{:#010X}", self.color))
            .field("visible", &self.visible)
            .finish()
    }
}

impl ScreenWidget for StringWidget {
    fn bounds(&self) -> [f32; 4] {
        self.rect
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn active(&self) -> bool {
        false
    }

    fn should_take_focus_after_interaction(&self) -> bool {
        false
    }

    fn render(
        &mut self,
        _host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        _mouse: [f32; 2],
        _hovered: bool,
        _focused: bool,
        _partial_tick: f32,
    ) {
        if self.visible {
            let _ = draw.scrolling_text(&self.text, self.rect, self.color);
        }
    }
}

/// `MultiLineTextWidget`: a label wrapped to its width, one line per row.
///
/// The label is split with [`DrawContext::wrap_text`] on every frame, so it follows a resize and
/// keeps the component styles of each line. Lines are centred in the rectangle by default; a
/// line longer than the available rows are not drawn. It is decoration: it takes no focus and no
/// input.
// no wire: decoration only; it owns no callback.
#[non_exhaustive]
pub struct MultiLineTextWidget {
    rect: [f32; 4],
    text: Text,
    color: u32,
    line_height: f32,
    centered: bool,
    visible: bool,
}

impl MultiLineTextWidget {
    /// A wrapped label of `text` inside `rect`, in opaque white.
    pub fn new(rect: [f32; 4], text: impl Into<Text>) -> Self {
        Self {
            rect,
            text: text.into(),
            color: 0xFFFF_FFFF,
            line_height: LINE_HEIGHT,
            centered: true,
            visible: true,
        }
    }

    /// Set the label's ARGB colour.
    pub fn color(mut self, argb: u32) -> Self {
        self.color = argb;
        self
    }

    /// Set the line height in GUI pixels (vanilla's is 9). A non-finite or non-positive height is
    /// ignored.
    pub fn line_height(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0.0 {
            self.line_height = height;
        }
        self
    }

    /// Centre each line (`true`, the default) or align it to the left edge.
    pub fn centered(mut self, centered: bool) -> Self {
        self.centered = centered;
        self
    }

    /// The label.
    pub fn text(&self) -> &Text {
        &self.text
    }

    /// Replace the label.
    pub fn set_text(&mut self, text: impl Into<Text>) {
        self.text = text.into();
    }

    /// Set whether it is drawn.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// The lines `text` wraps to at `width`, or an empty list when the width has no area.
    ///
    /// The same split the widget draws with, so a layout can put the next element below it.
    /// [`TextFormError`] when the text's component metadata cannot be represented.
    pub fn lines(&self, draw: &dyn DrawContext, width: f32) -> Result<Vec<Text>, TextFormError> {
        if !width.is_finite() || width <= 0.0 {
            return Ok(Vec::new());
        }
        draw.wrap_text(&self.text, width)
    }
}

impl std::fmt::Debug for MultiLineTextWidget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MultiLineTextWidget")
            .field("rect", &self.rect)
            .field("text", &self.text)
            .field("color", &format_args!("{:#010X}", self.color))
            .field("line_height", &self.line_height)
            .field("centered", &self.centered)
            .field("visible", &self.visible)
            .finish()
    }
}

impl ScreenWidget for MultiLineTextWidget {
    fn bounds(&self) -> [f32; 4] {
        self.rect
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn active(&self) -> bool {
        false
    }

    fn should_take_focus_after_interaction(&self) -> bool {
        false
    }

    fn render(
        &mut self,
        _host: &dyn ClientHost,
        draw: &mut dyn DrawContext,
        _mouse: [f32; 2],
        _hovered: bool,
        _focused: bool,
        _partial_tick: f32,
    ) {
        if !self.visible {
            return;
        }
        let [x, y, w, h] = self.rect;
        if w <= 0.0 || h <= 0.0 || self.line_height <= 0.0 {
            return;
        }
        let Ok(lines) = draw.wrap_text(&self.text, w) else {
            return;
        };
        let rows = (h / self.line_height).floor() as usize;
        for (row, line) in lines.iter().take(rows).enumerate() {
            let line_y = y + row as f32 * self.line_height;
            let line_rect = if self.centered {
                [x, line_y, w, self.line_height]
            } else {
                let line_w = literal_width(draw, line).unwrap_or(w).clamp(0.0, w);
                [x, line_y, line_w, self.line_height]
            };
            if line_rect[2] <= 0.0 {
                continue;
            }
            let _ = draw.scrolling_text(line, line_rect, self.color);
        }
    }
}

/// The width of a line built only from literal components, or `None` when it carries a key,
/// selector, score, NBT or inline object the plain painter cannot measure.
fn literal_width(draw: &dyn DrawContext, text: &Text) -> Option<f32> {
    if !text.children.is_empty() {
        return None;
    }
    match &text.content {
        TextContent::Literal(literal) => Some(draw.text_width(literal)),
        _ => None,
    }
}
