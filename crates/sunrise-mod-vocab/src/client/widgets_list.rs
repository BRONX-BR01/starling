//! A typed scrolling selection list for mod screens (vanilla `AbstractSelectionList` /
//! `ObjectSelectionList`), mounted with [`ScreenWidgets::add_widget`]
//! (crate::ScreenWidgets::add_widget).

use super::{ScreenWidget, WidgetTooltip};
use crate::{ClientHost, DrawContext, Text};

/// Vanilla's list scrollbar: six GUI pixels wide, inset two from the panel's edge.
const SCROLLBAR_W: f32 = 6.0;
const SCROLLBAR_INSET: f32 = 2.0;
/// The shortest scrollbar thumb vanilla draws.
const MIN_THUMB_H: f32 = 32.0;
/// How far one wheel notch scrolls.
const WHEEL_STEP: f32 = 20.0;
/// `ObjectSelectionList`'s default row height.
pub const DEFAULT_ROW_HEIGHT: f32 = 20.0;

/// A clipped list of text rows with one selected row, vanilla's `ObjectSelectionList`.
///
/// The list owns the scroll from `0` to `max_scroll()`. A click on a visible row selects it, a
/// double click also activates it, dragging the scrollbar scrolls, and the wheel scrolls while the
/// pointer is over the list (a horizontal-only notch is ignored). While focused, the arrow keys
/// move the selection, Page Up/Down move it by a viewport, Home/End jump to the first/last row,
/// and Enter or Space activates the selected row. Clicks in the scrollbar column or outside the
/// list are not row hits.
///
/// Rows draw inside the viewport clip, the selected row with a brighter fill and the hovered row
/// with a lighter one; the scrollbar uses vanilla's `widget/scroller` sprites.
// no wire: owns in-process selection and activation callbacks.
#[non_exhaustive]
pub struct SelectionList {
    rect: [f32; 4],
    entries: Vec<Text>,
    selected: Option<usize>,
    scroll: f32,
    row_height: f32,
    active: bool,
    visible: bool,
    dragging: Option<f32>,
    tooltip: Option<WidgetTooltip>,
    on_select: Option<Box<dyn FnMut(usize, &mut dyn ClientHost) + Send>>,
    on_activate: Option<Box<dyn FnMut(usize, &mut dyn ClientHost) + Send>>,
}

impl SelectionList {
    /// An empty, active list over `entries` with no selection and the scroll at the top.
    pub fn new(rect: [f32; 4], entries: Vec<Text>) -> Self {
        Self {
            rect,
            entries,
            selected: None,
            scroll: 0.0,
            row_height: DEFAULT_ROW_HEIGHT,
            active: true,
            visible: true,
            dragging: None,
            tooltip: None,
            on_select: None,
            on_activate: None,
        }
    }

    /// Set the row height in GUI pixels (`ObjectSelectionList.itemHeight`). A non-finite or
    /// non-positive height is ignored.
    pub fn row_height(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0.0 {
            self.row_height = height;
            self.scroll = self.clamp_scroll(self.scroll);
        }
        self
    }

    /// The row height in GUI pixels.
    pub fn row_height_value(&self) -> f32 {
        self.row_height
    }

    /// The rows.
    pub fn entries(&self) -> &[Text] {
        &self.entries
    }

    /// Replace the rows, clearing a selection that no longer exists and re-clamping the scroll.
    pub fn set_entries(&mut self, entries: Vec<Text>) {
        self.entries = entries;
        if let Some(index) = self.selected
            && index >= self.entries.len()
        {
            self.selected = None;
        }
        self.scroll = self.clamp_scroll(self.scroll);
    }

    /// The selected row, if any.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Select `index` without running the selection callback. Returns whether the selection
    /// changed; an out-of-range index clears the selection.
    pub fn set_selected(&mut self, index: Option<usize>) -> bool {
        let index = index.filter(|index| *index < self.entries.len());
        if self.selected == index {
            return false;
        }
        self.selected = index;
        if let Some(index) = index {
            self.ensure_visible(index);
        }
        true
    }

    /// Select `index` and scroll it into view without running the selection callback. Returns
    /// whether the selection changed.
    pub fn select(&mut self, index: usize) -> bool {
        self.set_selected(Some(index))
    }

    /// The current scroll, from 0 to [`max_scroll`](Self::max_scroll).
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Scroll to `scroll`, clamped.
    pub fn set_scroll(&mut self, scroll: f32) {
        self.scroll = self.clamp_scroll(scroll);
    }

    /// The largest scroll: the content taller than the viewport.
    pub fn max_scroll(&self) -> f32 {
        (self.content_height() - self.viewport()[3]).max(0.0)
    }

    /// Set whether the list accepts input and Tab focus.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Set whether the list is drawn and interactive.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Attach a tooltip shown on hover or keyboard focus.
    pub fn tooltip(mut self, tooltip: WidgetTooltip) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Run `callback` when a click or key selects another row.
    pub fn on_select(
        mut self,
        callback: impl FnMut(usize, &mut dyn ClientHost) + Send + 'static,
    ) -> Self {
        self.on_select = Some(Box::new(callback));
        self
    }

    /// Run `callback` on Enter, Space, or a double click on the selected row.
    pub fn on_activate(
        mut self,
        callback: impl FnMut(usize, &mut dyn ClientHost) + Send + 'static,
    ) -> Self {
        self.on_activate = Some(Box::new(callback));
        self
    }

    fn content_height(&self) -> f32 {
        self.entries.len() as f32 * self.row_height
    }

    fn clamp_scroll(&self, scroll: f32) -> f32 {
        if !scroll.is_finite() {
            return 0.0;
        }
        scroll.clamp(0.0, self.max_scroll())
    }

    fn scroll_by(&mut self, by: f32) {
        self.set_scroll(self.scroll + by);
    }

    /// The visible part of the content: the list less the scrollbar column.
    fn viewport(&self) -> [f32; 4] {
        let [x, y, w, h] = self.rect;
        [x, y, (w - SCROLLBAR_W - SCROLLBAR_INSET).max(0.0), h]
    }

    /// The scrollbar track.
    fn track(&self) -> [f32; 4] {
        let [x, y, w, h] = self.rect;
        [
            x + w - SCROLLBAR_W - SCROLLBAR_INSET,
            y + SCROLLBAR_INSET,
            SCROLLBAR_W,
            (h - 2.0 * SCROLLBAR_INSET).max(0.0),
        ]
    }

    /// The thumb: its height follows the visible fraction, with vanilla's minimum and a travel
    /// of at least eight pixels.
    fn thumb(&self) -> Option<[f32; 4]> {
        let max = self.max_scroll();
        if max <= 0.0 {
            return None;
        }
        let [tx, ty, tw, th] = self.track();
        if th <= 0.0 {
            return None;
        }
        let content = self.content_height().max(1.0);
        let tallest = (th - 8.0).max(1.0).min(th);
        let shortest = MIN_THUMB_H.min(tallest);
        let height = (th * th / content).clamp(shortest, tallest);
        let y = ty + (th - height) * (self.scroll / max);
        Some([tx, y, tw, height])
    }

    fn set_from_thumb(&mut self, thumb_top: f32) {
        let [_, ty, _, th] = self.track();
        let thumb_h = self.thumb().map_or(th, |thumb| thumb[3]);
        let travel = th - thumb_h;
        if travel <= 0.0 || !thumb_top.is_finite() {
            return;
        }
        self.set_scroll((thumb_top - ty) / travel * self.max_scroll());
    }

    /// The row under `mouse`, only inside the viewport (not the scrollbar column).
    fn index_at(&self, mouse: [f32; 2]) -> Option<usize> {
        let [vx, vy, vw, vh] = self.viewport();
        if vw <= 0.0
            || vh <= 0.0
            || mouse[0] < vx
            || mouse[0] >= vx + vw
            || mouse[1] < vy
            || mouse[1] >= vy + vh
        {
            return None;
        }
        let offset = mouse[1] - vy + self.scroll;
        if offset < 0.0 {
            return None;
        }
        let index = (offset / self.row_height).floor() as usize;
        (index < self.entries.len()).then_some(index)
    }

    /// Scroll just enough to make row `index` fully visible.
    fn ensure_visible(&mut self, index: usize) {
        let viewport_h = self.viewport()[3];
        let top = index as f32 * self.row_height;
        let bottom = top + self.row_height;
        if top < self.scroll {
            self.set_scroll(top);
        } else if bottom > self.scroll + viewport_h {
            self.set_scroll(bottom - viewport_h);
        }
    }

    fn notify_select(&mut self, index: usize, changed: bool, host: &mut dyn ClientHost) {
        if changed && let Some(callback) = &mut self.on_select {
            callback(index, host);
        }
    }

    fn activate(&mut self, host: &mut dyn ClientHost) -> bool {
        let Some(index) = self.selected else {
            return false;
        };
        if let Some(callback) = &mut self.on_activate {
            callback(index, host);
        }
        true
    }
}

impl std::fmt::Debug for SelectionList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectionList")
            .field("rect", &self.rect)
            .field("entries", &self.entries)
            .field("selected", &self.selected)
            .field("scroll", &self.scroll)
            .field("row_height", &self.row_height)
            .field("active", &self.active)
            .field("visible", &self.visible)
            .field("has_on_select", &self.on_select.is_some())
            .field("has_on_activate", &self.on_activate.is_some())
            .finish()
    }
}

impl ScreenWidget for SelectionList {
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
        mouse: [f32; 2],
        _hovered: bool,
        _focused: bool,
        _partial_tick: f32,
    ) {
        if !self.visible {
            return;
        }
        let viewport = self.viewport();
        if viewport[2] <= 0.0 || viewport[3] <= 0.0 {
            return;
        }
        let hovered = if self.active {
            self.index_at(mouse)
        } else {
            None
        };
        let scroll = self.scroll;
        let row_height = self.row_height;
        let selected = self.selected;
        let entries = &self.entries;
        let mut paint = |draw: &mut dyn DrawContext| {
            for (index, entry) in entries.iter().enumerate() {
                let y = viewport[1] - scroll + index as f32 * row_height;
                if y + row_height <= viewport[1] || y >= viewport[1] + viewport[3] {
                    continue;
                }
                if selected == Some(index) {
                    draw.fill([viewport[0], y, viewport[2], row_height], 0x66FF_FFFF);
                } else if hovered == Some(index) {
                    draw.fill([viewport[0], y, viewport[2], row_height], 0x33FF_FFFF);
                }
                let color = if selected == Some(index) {
                    0xFFFF_FFFF
                } else {
                    0xFFE0_E0E0
                };
                let _ = draw.scrolling_text(
                    entry,
                    [
                        viewport[0] + 4.0,
                        y,
                        (viewport[2] - 8.0).max(0.0),
                        row_height,
                    ],
                    color,
                );
            }
        };
        let _ = draw.with_scissor(viewport, &mut paint);
        if let Some(thumb) = self.thumb() {
            draw.gui_nine_slice("widget/scroller_background", self.track(), 0xFFFF_FFFF);
            draw.gui_nine_slice("widget/scroller", thumb, 0xFFFF_FFFF);
        }
    }

    fn mouse_clicked(
        &mut self,
        host: &mut dyn ClientHost,
        mouse: [f32; 2],
        button: i32,
        _modifiers: u32,
        double_click: bool,
    ) -> bool {
        if button != 0 || !self.active || !self.visible {
            return false;
        }
        let [x, y, w, h] = self.rect;
        if !(w > 0.0
            && h > 0.0
            && mouse[0] >= x
            && mouse[1] >= y
            && mouse[0] < x + w
            && mouse[1] < y + h)
        {
            return false;
        }
        if let Some(thumb) = self.thumb() {
            let [tx, ty, tw, th] = self.track();
            let in_track =
                mouse[0] >= tx && mouse[0] < tx + tw && mouse[1] >= ty && mouse[1] < ty + th;
            if in_track {
                if mouse[1] >= thumb[1] && mouse[1] < thumb[1] + thumb[3] {
                    self.dragging = Some(mouse[1] - thumb[1]);
                } else {
                    self.dragging = Some(thumb[3] / 2.0);
                    self.set_from_thumb(mouse[1] - thumb[3] / 2.0);
                }
                return true;
            }
        }
        let Some(index) = self.index_at(mouse) else {
            return false;
        };
        let changed = self.selected != Some(index);
        self.selected = Some(index);
        self.notify_select(index, changed, host);
        if double_click {
            self.activate(host);
        }
        true
    }

    fn mouse_dragged(
        &mut self,
        _host: &mut dyn ClientHost,
        mouse: [f32; 2],
        button: i32,
        _delta: [f32; 2],
        _modifiers: u32,
    ) -> bool {
        let Some(offset) = self.dragging else {
            return false;
        };
        if button != 0 || !self.active {
            return false;
        }
        self.set_from_thumb(mouse[1] - offset);
        true
    }

    fn mouse_released(
        &mut self,
        _host: &mut dyn ClientHost,
        _mouse: [f32; 2],
        button: i32,
        _modifiers: u32,
    ) -> bool {
        if button != 0 || self.dragging.is_none() {
            return false;
        }
        self.dragging = None;
        true
    }

    fn mouse_scrolled(
        &mut self,
        _host: &mut dyn ClientHost,
        mouse: [f32; 2],
        scroll: [f64; 2],
        _modifiers: u32,
    ) -> bool {
        if !self.active || !self.visible || !self.contains(mouse) {
            return false;
        }
        // A horizontal-only wheel notch is not this list's vertical scroll.
        if !scroll[1].is_finite() || scroll[1] == 0.0 {
            return false;
        }
        self.scroll_by(-scroll[1] as f32 * WHEEL_STEP);
        true
    }

    fn key_pressed(
        &mut self,
        host: &mut dyn ClientHost,
        key: &str,
        _repeat: bool,
        _modifiers: u32,
    ) -> bool {
        if !self.active || !self.visible {
            return false;
        }
        let rows = (self.viewport()[3] / self.row_height).floor().max(1.0) as usize;
        let before = self.selected;
        match key {
            "key.keyboard.up" => {
                let next = match self.selected {
                    Some(index) => index.saturating_sub(1),
                    None => 0,
                };
                self.set_selected(Some(next));
            }
            "key.keyboard.down" => {
                if self.entries.is_empty() {
                    return false;
                }
                let next = match self.selected {
                    Some(index) => (index + 1).min(self.entries.len() - 1),
                    None => 0,
                };
                self.set_selected(Some(next));
            }
            "key.keyboard.page.up" => {
                let next = self.selected.unwrap_or(0).saturating_sub(rows);
                self.set_selected(Some(next));
            }
            "key.keyboard.page.down" => {
                if self.entries.is_empty() {
                    return false;
                }
                let next = (self.selected.unwrap_or(0) + rows).min(self.entries.len() - 1);
                self.set_selected(Some(next));
            }
            "key.keyboard.home" => {
                if self.entries.is_empty() {
                    return false;
                }
                self.set_selected(Some(0));
            }
            "key.keyboard.end" => {
                if self.entries.is_empty() {
                    return false;
                }
                self.set_selected(Some(self.entries.len() - 1));
            }
            "key.keyboard.enter" | "key.keyboard.space" => return self.activate(host),
            _ => return false,
        }
        if let Some(index) = self.selected
            && before != self.selected
        {
            self.notify_select(index, true, host);
        }
        true
    }

    fn tooltip(&self) -> Option<WidgetTooltip> {
        self.tooltip.clone()
    }
}

impl SelectionList {
    fn contains(&self, mouse: [f32; 2]) -> bool {
        let [x, y, w, h] = self.rect;
        w > 0.0 && h > 0.0 && mouse[0] >= x && mouse[1] >= y && mouse[0] < x + w && mouse[1] < y + h
    }
}
