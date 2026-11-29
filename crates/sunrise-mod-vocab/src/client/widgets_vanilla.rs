//! The small vanilla and NeoForge controls a mod screen adds one at a time: `Checkbox`,
//! `CycleButton`, `ImageWidget`, NeoForge's `ResizableTextureImageWidget`, `SpriteIconButton`
//! and `SolidColorWidget`. Mount each with [`ScreenWidgets::add_widget`]
//! (crate::ScreenWidgets::add_widget).

use super::{ScreenWidget, WidgetTooltip};
use crate::{ClientHost, DrawContext, Text};

/// Vanilla's checkbox sprite edge (`DialogScreen.BOX`, 17 GUI pixels).
const CHECKBOX_SIZE: f32 = 17.0;
/// The gap between the checkbox and its label (`Checkbox` uses 4).
const CHECKBOX_LABEL_GAP: f32 = 4.0;

fn button_sprite(active: bool, lit: bool) -> &'static str {
    match (active, lit) {
        (false, _) => "widget/button_disabled",
        (true, true) => "widget/button_highlighted",
        (true, false) => "widget/button",
    }
}

fn inside(rect: [f32; 4], mouse: [f32; 2]) -> bool {
    let [x, y, w, h] = rect;
    w > 0.0 && h > 0.0 && mouse[0] >= x && mouse[1] >= y && mouse[0] < x + w && mouse[1] < y + h
}

/// `Checkbox`: a square toggle followed by a label.
///
/// A left click anywhere in its rectangle, or Space/Enter while focused, flips it and runs the
/// [`on_change`](Self::on_change) callback. `checked()` and [`set_checked`](Self::set_checked) edit
/// it without running the callback. The square uses vanilla's `widget/checkbox` sprites; the label
/// scrolls when too wide.
// no wire: owns the in-process change callback.
#[non_exhaustive]
pub struct Checkbox {
    rect: [f32; 4],
    label: Text,
    checked: bool,
    active: bool,
    visible: bool,
    tooltip: Option<WidgetTooltip>,
    on_change: Option<Box<dyn FnMut(bool, &mut dyn ClientHost) + Send>>,
}

impl Checkbox {
    /// A checked or unchecked checkbox labelled `label`.
    pub fn new(rect: [f32; 4], label: impl Into<Text>, checked: bool) -> Self {
        Self {
            rect,
            label: label.into(),
            checked,
            active: true,
            visible: true,
            tooltip: None,
            on_change: None,
        }
    }

    /// Whether it is checked.
    pub fn checked(&self) -> bool {
        self.checked
    }

    /// Check or uncheck it without running the change callback. Returns whether the state changed.
    pub fn set_checked(&mut self, checked: bool) -> bool {
        let changed = self.checked != checked;
        self.checked = checked;
        changed
    }

    /// The label.
    pub fn label(&self) -> &Text {
        &self.label
    }

    /// Replace the label.
    pub fn set_label(&mut self, label: impl Into<Text>) {
        self.label = label.into();
    }

    /// Set whether it accepts clicks and Tab focus.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Set whether it is drawn and interactive.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Attach a tooltip shown on hover or keyboard focus.
    pub fn tooltip(mut self, tooltip: WidgetTooltip) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Run `callback` after a click or key flips the checkbox.
    pub fn on_change(
        mut self,
        callback: impl FnMut(bool, &mut dyn ClientHost) + Send + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(callback));
        self
    }

    fn toggle(&mut self, host: &mut dyn ClientHost) -> bool {
        self.checked = !self.checked;
        if let Some(callback) = &mut self.on_change {
            callback(self.checked, host);
        }
        true
    }
}

impl std::fmt::Debug for Checkbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checkbox")
            .field("rect", &self.rect)
            .field("label", &self.label)
            .field("checked", &self.checked)
            .field("active", &self.active)
            .field("visible", &self.visible)
            .field("has_on_change", &self.on_change.is_some())
            .finish()
    }
}

impl ScreenWidget for Checkbox {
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
        hovered: bool,
        _focused: bool,
        _partial_tick: f32,
    ) {
        if !self.visible {
            return;
        }
        let [x, y, w, h] = self.rect;
        let size = CHECKBOX_SIZE.min(w).min(h);
        if size <= 0.0 {
            return;
        }
        let lit = self.active && hovered;
        let sprite = match (self.checked, lit) {
            (true, true) => "widget/checkbox_selected_highlighted",
            (true, false) => "widget/checkbox_selected",
            (false, true) => "widget/checkbox_highlighted",
            (false, false) => "widget/checkbox",
        };
        draw.sprite(
            sprite,
            [0.0, 0.0, CHECKBOX_SIZE, CHECKBOX_SIZE],
            [x, y, size, size],
            None,
        );
        let color = if self.active {
            0xFFE0_E0E0
        } else {
            0xFFA0_A0A0
        };
        let label_x = x + size + CHECKBOX_LABEL_GAP;
        let label_w = (x + w - label_x).max(0.0);
        if label_w > 0.0 {
            let _ = draw.scrolling_text(&self.label, [label_x, y, label_w, h], color);
        }
    }

    fn mouse_clicked(
        &mut self,
        host: &mut dyn ClientHost,
        mouse: [f32; 2],
        button: i32,
        _modifiers: u32,
        _double_click: bool,
    ) -> bool {
        if button != 0 || !self.active || !self.visible || !inside(self.rect, mouse) {
            return false;
        }
        self.toggle(host)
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
        match key {
            "key.keyboard.space" | "key.keyboard.enter" => self.toggle(host),
            _ => false,
        }
    }

    fn tooltip(&self) -> Option<WidgetTooltip> {
        self.tooltip.clone()
    }
}

/// `CycleButton`: a push button that steps through a list of values, wrapping at the end.
///
/// A left click, or Space/Enter while focused, moves to the next value and runs
/// [`on_change`](Self::on_change) with its index. The current value is drawn as the button label
/// (scrolling when too wide) over vanilla's button sprites.
// no wire: owns the in-process change callback.
#[non_exhaustive]
pub struct CycleButton {
    rect: [f32; 4],
    values: Vec<Text>,
    index: usize,
    active: bool,
    visible: bool,
    tooltip: Option<WidgetTooltip>,
    on_change: Option<Box<dyn FnMut(usize, &mut dyn ClientHost) + Send>>,
}

impl CycleButton {
    /// A button over `values`, starting at the first.
    pub fn new(rect: [f32; 4], values: Vec<Text>) -> Self {
        Self {
            rect,
            values,
            index: 0,
            active: true,
            visible: true,
            tooltip: None,
            on_change: None,
        }
    }

    /// The values.
    pub fn values(&self) -> &[Text] {
        &self.values
    }

    /// Replace the values, keeping the current index where it still exists.
    pub fn set_values(&mut self, values: Vec<Text>) {
        self.values = values;
        if self.values.is_empty() {
            self.index = 0;
        } else if self.index >= self.values.len() {
            self.index = self.values.len() - 1;
        }
    }

    /// The index of the shown value.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The shown value, or `None` when the button has no values.
    pub fn value(&self) -> Option<&Text> {
        self.values.get(self.index)
    }

    /// Show the value at `index` without running the change callback. An out-of-range index is
    /// ignored.
    pub fn set_index(&mut self, index: usize) -> bool {
        if index >= self.values.len() || index == self.index {
            return false;
        }
        self.index = index;
        true
    }

    /// Set whether it accepts clicks and Tab focus.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Set whether it is drawn and interactive.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Attach a tooltip shown on hover or keyboard focus.
    pub fn tooltip(mut self, tooltip: WidgetTooltip) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    /// Run `callback` after a click or key moves to another value.
    pub fn on_change(
        mut self,
        callback: impl FnMut(usize, &mut dyn ClientHost) + Send + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(callback));
        self
    }

    fn advance(&mut self, host: &mut dyn ClientHost) -> bool {
        if self.values.is_empty() {
            return false;
        }
        self.index = (self.index + 1) % self.values.len();
        if let Some(callback) = &mut self.on_change {
            callback(self.index, host);
        }
        true
    }
}

impl std::fmt::Debug for CycleButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CycleButton")
            .field("rect", &self.rect)
            .field("values", &self.values)
            .field("index", &self.index)
            .field("active", &self.active)
            .field("visible", &self.visible)
            .field("has_on_change", &self.on_change.is_some())
            .finish()
    }
}

impl ScreenWidget for CycleButton {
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
        hovered: bool,
        _focused: bool,
        _partial_tick: f32,
    ) {
        if !self.visible {
            return;
        }
        let lit = self.active && hovered;
        draw.gui_nine_slice(button_sprite(self.active, lit), self.rect, 0xFFFF_FFFF);
        if let Some(value) = self.values.get(self.index) {
            let [x, y, w, h] = self.rect;
            let _ = draw.scrolling_text(value, [x + 2.0, y, (w - 4.0).max(0.0), h], 0xFFFF_FFFF);
        }
    }

    fn mouse_clicked(
        &mut self,
        host: &mut dyn ClientHost,
        mouse: [f32; 2],
        button: i32,
        _modifiers: u32,
        _double_click: bool,
    ) -> bool {
        if button != 0 || !self.active || !self.visible || !inside(self.rect, mouse) {
            return false;
        }
        self.advance(host)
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
        match key {
            "key.keyboard.space" | "key.keyboard.enter" => self.advance(host),
            _ => false,
        }
    }

    fn tooltip(&self) -> Option<WidgetTooltip> {
        self.tooltip.clone()
    }
}

/// `ImageWidget`: a GUI sprite fitted at its aspect ratio inside its rectangle, centred.
///
/// It is decoration: it takes no focus and no input. Mount it with
/// [`ScreenWidgets::add_widget`](crate::ScreenWidgets::add_widget).
#[non_exhaustive]
pub struct ImageWidget {
    rect: [f32; 4],
    sprite: String,
    visible: bool,
}

impl ImageWidget {
    /// An image of `sprite` (a GUI atlas id, `mymod:icons/star`) inside `rect`.
    pub fn new(rect: [f32; 4], sprite: impl Into<String>) -> Self {
        Self {
            rect,
            sprite: sprite.into(),
            visible: true,
        }
    }

    /// The sprite id.
    pub fn sprite(&self) -> &str {
        &self.sprite
    }

    /// Replace the sprite.
    pub fn set_sprite(&mut self, sprite: impl Into<String>) {
        self.sprite = sprite.into();
    }

    /// Set whether it is drawn.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
}

impl std::fmt::Debug for ImageWidget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageWidget")
            .field("rect", &self.rect)
            .field("sprite", &self.sprite)
            .field("visible", &self.visible)
            .finish()
    }
}

impl ScreenWidget for ImageWidget {
    fn bounds(&self) -> [f32; 4] {
        self.rect
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn active(&self) -> bool {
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
            draw.sprite_inscribed(&self.sprite, self.rect);
        }
    }
}

/// NeoForge's `ResizableTextureImageWidget`: the whole sprite stretched to its rectangle.
///
/// Unlike [`ImageWidget`] it does not keep the aspect ratio, so it fits a texture into any panel.
/// It is decoration: it takes no focus and no input.
#[non_exhaustive]
pub struct ResizableImageWidget {
    rect: [f32; 4],
    sprite: Option<String>,
    tint: Option<u32>,
    visible: bool,
}

impl ResizableImageWidget {
    /// A stretchable image of `sprite` filling `rect`.
    pub fn new(rect: [f32; 4], sprite: impl Into<String>) -> Self {
        Self {
            rect,
            sprite: Some(sprite.into()),
            tint: None,
            visible: true,
        }
    }

    /// The sprite id, if one is set.
    pub fn sprite(&self) -> Option<&str> {
        self.sprite.as_deref()
    }

    /// Replace the sprite.
    pub fn set_sprite(&mut self, sprite: impl Into<String>) {
        self.sprite = Some(sprite.into());
    }

    /// Drop the sprite, drawing nothing.
    pub fn clear_sprite(&mut self) {
        self.sprite = None;
    }

    /// Multiply every texel by ARGB `tint`.
    pub fn tint(mut self, argb: u32) -> Self {
        self.tint = Some(argb);
        self
    }

    /// Set whether it is drawn.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
}

impl std::fmt::Debug for ResizableImageWidget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResizableImageWidget")
            .field("rect", &self.rect)
            .field("sprite", &self.sprite)
            .field("tint", &self.tint)
            .field("visible", &self.visible)
            .finish()
    }
}

impl ScreenWidget for ResizableImageWidget {
    fn bounds(&self) -> [f32; 4] {
        self.rect
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn active(&self) -> bool {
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
        if let Some(sprite) = &self.sprite {
            draw.sprite_whole(sprite, self.rect, self.tint);
        }
    }
}

/// `SpriteIconButton`: a button with a sprite icon and an optional label.
///
/// A left click, or Space/Enter while focused, runs the press callback. The button art is
/// nine-sliced; the icon keeps its aspect ratio, and the label scrolls when too wide.
// no wire: owns the in-process press callback.
#[non_exhaustive]
pub struct SpriteIconButton {
    rect: [f32; 4],
    icon: String,
    label: Option<Text>,
    active: bool,
    visible: bool,
    tooltip: Option<WidgetTooltip>,
    on_press: Option<Box<dyn FnMut(&mut dyn ClientHost) + Send>>,
}

impl SpriteIconButton {
    /// A button of `icon` and `label` that runs `on_press`.
    pub fn new(
        rect: [f32; 4],
        icon: impl Into<String>,
        label: impl Into<Text>,
        on_press: impl FnMut(&mut dyn ClientHost) + Send + 'static,
    ) -> Self {
        Self {
            rect,
            icon: icon.into(),
            label: Some(label.into()),
            active: true,
            visible: true,
            tooltip: None,
            on_press: Some(Box::new(on_press)),
        }
    }

    /// A button of `icon` alone (no label) that runs `on_press`.
    pub fn icon_only(
        rect: [f32; 4],
        icon: impl Into<String>,
        on_press: impl FnMut(&mut dyn ClientHost) + Send + 'static,
    ) -> Self {
        let mut button = Self::new(rect, icon, Text::literal(""), on_press);
        button.label = None;
        button
    }

    /// The icon sprite id.
    pub fn icon(&self) -> &str {
        &self.icon
    }

    /// The label, `None` for an icon-only button.
    pub fn label(&self) -> Option<&Text> {
        self.label.as_ref()
    }

    /// Set whether it accepts clicks and Tab focus.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// Set whether it is drawn and interactive.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Attach a tooltip shown on hover or keyboard focus.
    pub fn tooltip(mut self, tooltip: WidgetTooltip) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    fn press(&mut self, host: &mut dyn ClientHost) -> bool {
        if let Some(callback) = &mut self.on_press {
            callback(host);
        }
        true
    }
}

impl std::fmt::Debug for SpriteIconButton {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpriteIconButton")
            .field("rect", &self.rect)
            .field("icon", &self.icon)
            .field("label", &self.label)
            .field("active", &self.active)
            .field("visible", &self.visible)
            .field("has_on_press", &self.on_press.is_some())
            .finish()
    }
}

impl ScreenWidget for SpriteIconButton {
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
        hovered: bool,
        _focused: bool,
        _partial_tick: f32,
    ) {
        if !self.visible {
            return;
        }
        let lit = self.active && hovered;
        draw.gui_nine_slice(button_sprite(self.active, lit), self.rect, 0xFFFF_FFFF);
        let [x, y, w, h] = self.rect;
        let side = (h - 4.0).max(0.0).min((w - 4.0).max(0.0));
        if side <= 0.0 {
            return;
        }
        let icon_rect = [x + 2.0, y + (h - side) / 2.0, side, side];
        draw.sprite_inscribed(&self.icon, icon_rect);
        if let Some(label) = &self.label {
            let text_x = icon_rect[0] + side + 4.0;
            let text_w = (x + w - 2.0 - text_x).max(0.0);
            if text_w > 0.0 {
                let _ = draw.scrolling_text(label, [text_x, y, text_w, h], 0xFFFF_FFFF);
            }
        }
    }

    fn mouse_clicked(
        &mut self,
        host: &mut dyn ClientHost,
        mouse: [f32; 2],
        button: i32,
        _modifiers: u32,
        _double_click: bool,
    ) -> bool {
        if button != 0 || !self.active || !self.visible || !inside(self.rect, mouse) {
            return false;
        }
        self.press(host)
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
        match key {
            "key.keyboard.space" | "key.keyboard.enter" => self.press(host),
            _ => false,
        }
    }

    fn tooltip(&self) -> Option<WidgetTooltip> {
        self.tooltip.clone()
    }
}

/// NeoForge's `SolidColorWidget`: a plain ARGB fill, drawn as given.
///
/// It is decoration: it takes no focus and no input.
#[non_exhaustive]
pub struct SolidColorWidget {
    rect: [f32; 4],
    argb: u32,
    visible: bool,
}

impl SolidColorWidget {
    /// A fill of `argb` (`0xAARRGGBB`) over `rect`.
    pub fn new(rect: [f32; 4], argb: u32) -> Self {
        Self {
            rect,
            argb,
            visible: true,
        }
    }

    /// The fill colour.
    pub fn argb(&self) -> u32 {
        self.argb
    }

    /// Replace the fill colour.
    pub fn set_argb(&mut self, argb: u32) {
        self.argb = argb;
    }

    /// Set whether it is drawn.
    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }
}

impl std::fmt::Debug for SolidColorWidget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SolidColorWidget")
            .field("rect", &self.rect)
            .field("argb", &format_args!("{:#010X}", self.argb))
            .field("visible", &self.visible)
            .finish()
    }
}

impl ScreenWidget for SolidColorWidget {
    fn bounds(&self) -> [f32; 4] {
        self.rect
    }

    fn visible(&self) -> bool {
        self.visible
    }

    fn active(&self) -> bool {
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
            draw.fill(self.rect, self.argb);
        }
    }
}
