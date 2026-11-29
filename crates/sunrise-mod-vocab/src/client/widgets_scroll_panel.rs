//! A typed scrolling viewport for mod screens (vanilla `AbstractScrollArea` / NeoForge
//! `ScrollPanel`), mounted with [`ScreenWidgets::add_widget`](crate::ScreenWidgets::add_widget).

use super::{ScreenWidget, WidgetTooltip};
use crate::{ClientHost, DrawContext};

/// Vanilla's list scrollbar is six GUI pixels wide (`AbstractScrollArea.SCROLLBAR_WIDTH`).
const SCROLLBAR_W: f32 = 6.0;
/// The shortest scrollbar thumb vanilla draws (`AbstractScrollArea.MIN_SCROLLER_HEIGHT`).
const MIN_THUMB_H: f32 = 32.0;
/// Default wheel step in GUI pixels for a standalone `ScrollPanel`.
const WHEEL_STEP: f32 = 20.0;

/// A viewport over content taller than its rectangle, with vanilla's scrollbar.
///
/// Give it its content with [`content`](Self::content): the callback draws inside the panel's
/// clip, at the scroll offset the panel owns. The panel handles the wheel and dragging its
/// scrollbar; the scroll always clamps to `0..=content_height - height`, and a content change
/// re-clamps it.
// no wire: owns an in-process content callback.
#[non_exhaustive]
pub struct ScrollPanel {
    rect: [f32; 4],
    content_height: f32,
    scroll: f32,
    wheel_step: f32,
    scrollbar_x: Option<f32>,
    active: bool,
    visible: bool,
    /// `(press_mouse_y, scroll_at_press)` while dragging the scrollbar (`AbstractScrollArea`).
    dragging: Option<(f32, f32)>,
    content: Option<Box<dyn FnMut(&mut dyn DrawContext, [f32; 4]) + Send>>,
    tooltip: Option<WidgetTooltip>,
}

impl ScrollPanel {
    /// An empty, active panel at `rect`, with `content_height` GUI pixels of content scrolled to
    /// the top.
    pub fn new(rect: [f32; 4], content_height: f32) -> Self {
        let content_height = if content_height.is_finite() {
            content_height.max(0.0)
        } else {
            0.0
        };
        Self {
            rect,
            content_height,
            scroll: 0.0,
            wheel_step: WHEEL_STEP,
            scrollbar_x: None,
            active: true,
            visible: true,
            dragging: None,
            content: None,
            tooltip: None,
        }
    }

    /// Override the vertical wheel step in GUI pixels (used by `ContainerObjectSelectionList`
    /// to match vanilla `AbstractSelectionList`'s `row_height / 2.0`).
    pub(crate) fn with_wheel_step(mut self, step: f32) -> Self {
        if step.is_finite() && step > 0.0 {
            self.wheel_step = step;
        }
        self
    }

    /// Override the scrollbar's left x coordinate (used by `ContainerObjectSelectionList` to
    /// match vanilla `AbstractSelectionList.scrollBarX = getRowRight() + 8`).
    pub(crate) fn set_scrollbar_x(&mut self, x: Option<f32>) {
        self.scrollbar_x = x.filter(|v| v.is_finite());
    }

    /// Set the callback that draws the content; `viewport` is the visible part of the panel
    /// (`[x, y, w, h]` in GUI pixels) already scrolled. The callback runs inside the panel's clip.
    pub fn content(
        mut self,
        draw: impl FnMut(&mut dyn DrawContext, [f32; 4]) + Send + 'static,
    ) -> Self {
        self.content = Some(Box::new(draw));
        self
    }

    /// The content height in GUI pixels.
    pub fn content_height(&self) -> f32 {
        self.content_height
    }

    /// Set the content height, keeping the scroll inside the new range.
    pub fn set_content_height(&mut self, content_height: f32) {
        if content_height.is_finite() {
            self.content_height = content_height.max(0.0);
            self.scroll = self.clamp_scroll(self.scroll);
        }
    }

    /// The current scroll, from 0 to [`max_scroll`](Self::max_scroll).
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Scroll to `scroll`, clamped.
    pub fn set_scroll(&mut self, scroll: f32) {
        self.scroll = self.clamp_scroll(scroll);
    }

    /// Scroll by `by` GUI pixels, clamped.
    pub fn scroll_by(&mut self, by: f32) {
        self.set_scroll(self.scroll + by);
    }

    /// The largest scroll: how much taller the content is than the panel.
    pub fn max_scroll(&self) -> f32 {
        (self.content_height - self.rect[3]).max(0.0)
    }

    fn clamp_scroll(&self, scroll: f32) -> f32 {
        if scroll.is_nan() {
            return 0.0;
        }
        if scroll.is_infinite() {
            return if scroll.is_sign_positive() {
                self.max_scroll()
            } else {
                0.0
            };
        }
        scroll.clamp(0.0, self.max_scroll())
    }

    /// Set whether the panel takes input and Tab focus.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Set whether the panel is drawn and interactive.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Attach a tooltip shown on hover or keyboard focus.
    pub fn tooltip(mut self, tooltip: WidgetTooltip) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// The visible part of the content, in GUI pixels.
    pub(crate) fn viewport(&self) -> [f32; 4] {
        let [x, y, w, h] = self.rect;
        if self.scrollbar_x.is_some() {
            [x, y, w.max(0.0), h]
        } else {
            [x, y, (w - SCROLLBAR_W).max(0.0), h]
        }
    }

    /// Whether `mouse` lies inside the panel's outer rectangle.
    pub(crate) fn in_rect(&self, mouse: [f32; 2]) -> bool {
        let [x, y, w, h] = self.rect;
        mouse[0] >= x && mouse[1] >= y && mouse[0] < x + w && mouse[1] < y + h
    }

    /// Whether `mouse` lies inside the clipped content viewport (excluding the scrollbar track).
    pub(crate) fn in_viewport(&self, mouse: [f32; 2]) -> bool {
        let [x, y, w, h] = self.viewport();
        let in_vp = mouse[0] >= x && mouse[1] >= y && mouse[0] < x + w && mouse[1] < y + h;
        if !in_vp {
            return false;
        }
        if self.thumb().is_some() {
            let [tx, ty, tw, th] = self.track();
            if mouse[0] >= tx && mouse[0] < tx + tw && mouse[1] >= ty && mouse[1] < ty + th {
                return false;
            }
        }
        true
    }

    /// Draw the scrollbar track and thumb when the content overflows the viewport.
    pub(crate) fn render_scrollbar(&self, draw: &mut dyn DrawContext) {
        if let Some(thumb) = self.thumb() {
            draw.gui_nine_slice("widget/scroller_background", self.track(), 0xFFFF_FFFF);
            draw.gui_nine_slice("widget/scroller", thumb, 0xFFFF_FFFF);
        }
    }

    /// Handle a primary-button press on the scrollbar track or thumb (vanilla
    /// `AbstractScrollArea.updateScrolling`: starts dragging without jumping).
    pub(crate) fn handle_scrollbar_click(&mut self, mouse: [f32; 2], button: i32) -> bool {
        if button != 0 || !self.active || !self.visible || !self.in_rect(mouse) {
            return false;
        }
        if self.thumb().is_none() {
            return false;
        }
        let [tx, ty, tw, th] = self.track();
        let in_track = mouse[0] >= tx && mouse[0] < tx + tw && mouse[1] >= ty && mouse[1] < ty + th;
        if !in_track {
            return false;
        }
        self.dragging = Some((mouse[1], self.scroll));
        true
    }

    /// Continue an active scrollbar thumb drag (vanilla relative `dy * max / (h - thumb_h)`).
    pub(crate) fn handle_scrollbar_drag(&mut self, mouse: [f32; 2], button: i32) -> bool {
        let Some((start_y, start_scroll)) = self.dragging else {
            return false;
        };
        if button != 0 || !self.active {
            return false;
        }
        let [_, ty, _, th] = self.track();
        let max = self.max_scroll();
        if max <= 0.0 || !mouse[1].is_finite() {
            return true;
        }
        if mouse[1] < ty {
            self.set_scroll(0.0);
        } else if mouse[1] > ty + th {
            self.set_scroll(max);
        } else {
            let thumb_h = self.thumb().map_or(th, |thumb| thumb[3]);
            let travel = (th - thumb_h).max(1.0);
            let dy = mouse[1] - start_y;
            self.set_scroll(start_scroll + dy * max / travel);
        }
        true
    }

    /// End an active scrollbar thumb drag.
    pub(crate) fn handle_scrollbar_release(&mut self, button: i32) -> bool {
        if button != 0 || self.dragging.is_none() {
            return false;
        }
        self.dragging = None;
        true
    }

    /// Apply a vertical mouse-wheel delta when the cursor is inside the panel.
    pub(crate) fn handle_wheel(&mut self, mouse: [f32; 2], scroll: [f64; 2]) -> bool {
        if !self.active || !self.visible || !self.in_rect(mouse) {
            return false;
        }
        // A horizontal-only wheel notch is not this panel's vertical scroll.
        if !scroll[1].is_finite() || scroll[1] == 0.0 {
            return false;
        }
        self.scroll_by(-scroll[1] as f32 * self.wheel_step);
        true
    }

    /// The scrollbar track (vanilla `AbstractScrollArea`: full panel height from `y`).
    fn track(&self) -> [f32; 4] {
        let [x, y, w, h] = self.rect;
        let tx = self.scrollbar_x.unwrap_or(x + w - SCROLLBAR_W);
        [tx, y, SCROLLBAR_W, h.max(0.0)]
    }

    /// The thumb (`AbstractScrollArea.scrollerHeight`: `Mth.clamp((int)(h * h / content), 32, h - 8)`),
    /// guarded for panels shorter than `40` px so it never panics.
    pub(crate) fn thumb(&self) -> Option<[f32; 4]> {
        let max = self.max_scroll();
        if max <= 0.0 {
            return None;
        }
        let [tx, ty, tw, th] = self.track();
        if th <= 0.0 {
            return None;
        }
        let content = self.content_height.max(1.0);
        let tallest = (th - 8.0).max(1.0).min(th);
        let shortest = MIN_THUMB_H.min(tallest);
        let height = (th * th / content).floor().clamp(shortest, tallest);
        let y = ty + (th - height) * (self.scroll / max);
        Some([tx, y, tw, height])
    }
}

impl std::fmt::Debug for ScrollPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScrollPanel")
            .field("rect", &self.rect)
            .field("content_height", &self.content_height)
            .field("scroll", &self.scroll)
            .field("active", &self.active)
            .field("visible", &self.visible)
            .field("has_content", &self.content.is_some())
            .finish()
    }
}

impl ScreenWidget for ScrollPanel {
    fn bounds(&self) -> [f32; 4] {
        self.rect
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn active(&self) -> bool {
        self.active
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
        let viewport = self.viewport();
        draw.fill(self.rect, 0x8000_0000);
        let content_height = self.content_height;
        if let Some(content) = &mut self.content {
            let scroll = self.scroll;
            let mut clipped = |draw: &mut dyn DrawContext| {
                content(
                    draw,
                    [
                        viewport[0],
                        viewport[1] - scroll,
                        viewport[2],
                        content_height,
                    ],
                );
            };
            let _ = draw.with_scissor(viewport, &mut clipped);
        }
        self.render_scrollbar(draw);
    }

    fn mouse_clicked(
        &mut self,
        _host: &mut dyn ClientHost,
        mouse: [f32; 2],
        button: i32,
        _modifiers: u32,
        _double_click: bool,
    ) -> bool {
        self.handle_scrollbar_click(mouse, button)
    }

    fn mouse_dragged(
        &mut self,
        _host: &mut dyn ClientHost,
        mouse: [f32; 2],
        button: i32,
        _delta: [f32; 2],
        _modifiers: u32,
    ) -> bool {
        self.handle_scrollbar_drag(mouse, button)
    }

    fn mouse_released(
        &mut self,
        _host: &mut dyn ClientHost,
        _mouse: [f32; 2],
        button: i32,
        _modifiers: u32,
    ) -> bool {
        self.handle_scrollbar_release(button)
    }

    fn mouse_scrolled(
        &mut self,
        _host: &mut dyn ClientHost,
        mouse: [f32; 2],
        scroll: [f64; 2],
        _modifiers: u32,
    ) -> bool {
        self.handle_wheel(mouse, scroll)
    }

    fn tooltip(&self) -> Option<WidgetTooltip> {
        self.tooltip.clone()
    }
}
