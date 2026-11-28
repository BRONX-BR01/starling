#!/usr/bin/env python3
"""Extract vanilla keyboard focus navigation into neutral engine modules.

Separates neutral focus geometry (`focus_nav.rs` in `sunrise-client-input`) and
neutral keyboard focus runtime (`menu_focus.rs` in `sunrise-client-gameplay`)
out of the controller modules (`gamepad.rs` and `pad_menu.rs`), with no
behaviour change so keyboard focus runs independently of `poll_pads` and
`controller.enabled`.

Usage:
    python3 tools/extract_keyboard_focus.py
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def write(rel: str, text: str) -> None:
    path = ROOT / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def replace_once(text: str, old: str, new: str, label: str) -> str:
    count = text.count(old)
    if count != 1:
        raise SystemExit(f"expected 1 match for {label}, found {count}")
    return text.replace(old, new, 1)


def extract_between(text: str, start_marker: str, end_marker: str, label: str) -> tuple[str, int, int]:
    s = text.find(start_marker)
    if s < 0:
        raise SystemExit(f"start marker not found for {label}: {start_marker!r}")
    e = text.find(end_marker, s)
    if e < 0:
        raise SystemExit(f"end marker not found for {label}: {end_marker!r}")
    return text[s:e], s, e


def extract_item_block(text: str, start_marker: str, next_marker: str, label: str) -> tuple[str, str]:
    block, s, e = extract_between(text, start_marker, next_marker, label)
    return block, text[:s] + text[e:]


def extract_focus_nav() -> None:
    src = read("crates/sunrise-client-input/src/gamepad.rs")

    # 1. Extract `Rect` type alias from gamepad.rs.
    rect_block, src = extract_item_block(
        src,
        "/// A rectangle `[x, y, w, h]` in GUI pixels.\npub type Rect = [f32; 4];\n\n",
        "/// The D-pad direction a stick points to",
        "gamepad::Rect",
    )

    # 2. Extract `ScrollArea` + `list_step`.
    scroll_and_list, src = extract_item_block(
        src,
        "/// A list drawn with a scrollbar (`ui::scrollbar`)",
        "/// The farthest centres of two neighbouring slots",
        "gamepad::ScrollArea+list_step",
    )

    # 3. Extract `focus_step_rect`, `direction`, `focus_step_strict`, `focus_step_vague`,
    #    `scroll_shift`, `shift_votes`, `follow_scroll`, `refind_resized`, `rescaled`, `refind`.
    focus_core, src = extract_item_block(
        src,
        "/// Arrow-key focus navigation as vanilla does it",
        "/// The next tab after a bumper among tab targets",
        "gamepad::focus_step_rect..refind",
    )

    # 4. Extract `slider_x`.
    slider_x_block, src = extract_item_block(
        src,
        "/// A slider nudge: the pointer x that sets `value`",
        "/// Pixels a held left/right moves a slider handle per step",
        "gamepad::slider_x",
    )

    # 5. Extract `nearest`.
    nearest_block, src = extract_item_block(
        src,
        "/// The target within `radius` of `at`, nearest first",
        "/// Damage taken, from the player's health between polls",
        "gamepad::nearest",
    )

    # 6. Extract neutral unit tests from gamepad.rs into focus_nav.rs.
    test_arrow, src = extract_item_block(
        src,
        "    #[test]\n    fn focus_follows_vanilla_arrow_navigation()",
        "    #[test]\n    fn refind_tabs_sliders_and_stick_steps()",
        "gamepad::tests::arrow+follow_scroll",
    )
    test_list, src = extract_item_block(
        src,
        "    #[test]\n    fn a_list_step_scrolls_rather_than_leave_a_list_that_can()",
        "    #[test]\n    fn a_stick_holds_its_direction_until_it_lets_go_or_turns()",
        "gamepad::tests::list_step",
    )
    test_resize, src = extract_item_block(
        src,
        "    #[test]\n    fn a_resize_keeps_the_same_widget()",
        "    #[test]\n    fn styles_resolve_and_conflicts()",
        "gamepad::tests::resize",
    )

    # Convert extracted code from `Button` to neutral `FocusDir`.
    scroll_and_list_neutral = scroll_and_list
    scroll_and_list_neutral = replace_once(
        scroll_and_list_neutral,
        "pub fn list_step(\n    from: Rect,\n    button: Button,\n    targets: &[Rect],\n    areas: &[ScrollArea],\n) -> Option<usize> {\n    let step = focus_step_strict(from, button, targets)?;\n    let can_scroll = |a: &ScrollArea| {\n        if button == Button::DPadUp {\n            a.up\n        } else {\n            a.down\n        }\n    };",
        "pub fn list_step(\n    from: Rect,\n    dir: FocusDir,\n    targets: &[Rect],\n    areas: &[ScrollArea],\n) -> Option<usize> {\n    let step = focus_step_strict(from, dir, targets)?;\n    let can_scroll = |a: &ScrollArea| {\n        if dir == FocusDir::Up { a.up } else { a.down }\n    };",
        "focus_nav::list_step signature",
    )

    focus_core_neutral = focus_core
    focus_core_neutral = replace_once(
        focus_core_neutral,
        "pub fn focus_step_rect(from: Rect, button: Button, targets: &[Rect]) -> Option<usize> {\n    focus_step_strict(from, button, targets).or_else(|| focus_step_vague(from, button, targets))\n}\n\n/// The direction as (axis: 0 = x, 1 = y; positive).\nfn direction(button: Button) -> Option<(usize, bool)> {\n    match button {\n        Button::DPadUp => Some((1, false)),\n        Button::DPadDown => Some((1, true)),\n        Button::DPadLeft => Some((0, false)),\n        Button::DPadRight => Some((0, true)),\n        _ => None,\n    }\n}\n\n/// The first pass of [`focus_step_rect`]: targets overlapping the focused\n/// one on the other axis (a row, a column).\npub fn focus_step_strict(from: Rect, button: Button, targets: &[Rect]) -> Option<usize> {\n    let (axis, positive) = direction(button)?;",
        "pub fn focus_step_rect(from: Rect, dir: FocusDir, targets: &[Rect]) -> Option<usize> {\n    focus_step_strict(from, dir, targets).or_else(|| focus_step_vague(from, dir, targets))\n}\n\n/// The first pass of [`focus_step_rect`]: targets overlapping the focused\n/// one on the other axis (a row, a column).\npub fn focus_step_strict(from: Rect, dir: FocusDir, targets: &[Rect]) -> Option<usize> {\n    let (axis, positive) = dir.axis_positive();",
        "focus_nav::focus_step_strict signature",
    )
    focus_core_neutral = replace_once(
        focus_core_neutral,
        "pub fn focus_step_vague(from: Rect, button: Button, targets: &[Rect]) -> Option<usize> {\n    let (axis, positive) = direction(button)?;",
        "pub fn focus_step_vague(from: Rect, dir: FocusDir, targets: &[Rect]) -> Option<usize> {\n    let (axis, positive) = dir.axis_positive();",
        "focus_nav::focus_step_vague signature",
    )

    # Convert extracted unit tests from `Button::DPad*` to `FocusDir::*`.
    test_arrow_neutral = (
        test_arrow.replace("Button::DPadUp", "FocusDir::Up")
        .replace("Button::DPadDown", "FocusDir::Down")
        .replace("Button::DPadLeft", "FocusDir::Left")
        .replace("Button::DPadRight", "FocusDir::Right")
        .replace(
            "        assert_eq!(\n            focus_step_rect(rects[0], FocusDir::Right, &rects),\n            Some(1)\n        );",
            "        assert_eq!(focus_step_rect(rects[0], FocusDir::Right, &rects), Some(1));",
        )
        .replace(
            "        assert_eq!(focus_step_rect(grid[0], Button::South, &grid), None);\n",
            "",
        )
    )
    test_list_neutral = (
        test_list.replace("Button::DPadUp", "FocusDir::Up")
        .replace("Button::DPadDown", "FocusDir::Down")
        .replace("Button::DPadLeft", "FocusDir::Left")
        .replace("Button::DPadRight", "FocusDir::Right")
    )

    focus_nav_rs = f"""//! Vanilla-style 2D rectangle focus navigation geometry (`ScreenRectangle` /
//! `ContainerEventHandler.nextFocusPathInDirection`, 26.3), scroll-area
//! stepping, resize refinding, and slider track math.
//!
//! Neutral engine geometry shared by keyboard focus navigation (`key_focus`,
//! `menu_focus`, `startup_menu`), widgets (`widgets::ScrollArea`), and any
//! input device that walks focus targets.

{rect_block}/// A cardinal focus navigation direction (`ScreenDirection`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FocusDir {{
    Up,
    Down,
    Left,
    Right,
}}

impl FocusDir {{
    /// The direction as `(axis: 0 = x, 1 = y; positive)`.
    pub fn axis_positive(self) -> (usize, bool) {{
        match self {{
            Self::Up => (1, false),
            Self::Down => (1, true),
            Self::Left => (0, false),
            Self::Right => (0, true),
        }}
    }}

    pub fn is_horizontal(self) -> bool {{
        matches!(self, Self::Left | Self::Right)
    }}

    pub fn is_vertical(self) -> bool {{
        matches!(self, Self::Up | Self::Down)
    }}
}}

{scroll_and_list_neutral}{focus_core_neutral}{slider_x_block}{nearest_block}#[cfg(test)]
mod tests {{
    use super::*;

{test_arrow_neutral}{test_list_neutral}{test_resize}    #[test]
    fn refind_scroll_shift_slider_x_and_nearest() {{
        let rects: Vec<Rect> = vec![[0.0, 0.0, 10.0, 10.0], [0.0, 20.0, 10.0, 10.0]];
        assert_eq!(refind([0.0, 20.0, 10.0, 10.0], &rects, 8.0), Some(1));
        assert_eq!(refind([0.0, 24.0, 10.0, 10.0], &rects, 8.0), Some(1));
        assert_eq!(refind([90.0, 90.0, 10.0, 10.0], &rects, 8.0), None);
        let before: Vec<Rect> = (0..5)
            .map(|i| [10.0, 40.0 + 24.0 * i as f32, 100.0, 20.0])
            .chain([[10.0, 200.0, 50.0, 20.0]])
            .collect();
        let after: Vec<Rect> = (0..5)
            .map(|i| [10.0, 16.0 + 24.0 * i as f32, 100.0, 20.0])
            .chain([[10.0, 200.0, 50.0, 20.0]])
            .collect();
        assert_eq!(scroll_shift(&before, &after, true), Some(-24.0));
        assert_eq!(scroll_shift(&before, &after, false), Some(24.0));
        assert_eq!(scroll_shift(&before, &before, true), None);
        assert_eq!(slider_x([14.0, 142.0], 0.0), 14.0);
        assert_eq!(slider_x([14.0, 142.0], 1.0), 156.0);
        let points = [(8.0, 8.0), (26.0, 8.0)];
        assert_eq!(nearest((12.0, 10.0), &points, 9.0), Some(0));
        assert_eq!(nearest((100.0, 100.0), &points, 9.0), None);
    }}
}}
"""
    write("crates/sunrise-client-input/src/focus_nav.rs", focus_nav_rs)

    # Re-export neutral items & keep thin D-pad adapters in gamepad.rs.
    gamepad_reexports = """pub use crate::focus_nav::{
    FocusDir, Rect, ScrollArea, follow_scroll, nearest, refind, refind_resized, rescaled,
    scroll_shift, slider_x,
};
use crate::mouse::SmoothDouble;"""
    src = replace_once(
        src,
        "use crate::mouse::SmoothDouble;",
        gamepad_reexports,
        "gamepad::reexports",
    )

    dpad_wrappers = """/// Map a D-pad button to a neutral cardinal focus direction.
pub fn dpad_dir(button: Button) -> Option<FocusDir> {
    match button {
        Button::DPadUp => Some(FocusDir::Up),
        Button::DPadDown => Some(FocusDir::Down),
        Button::DPadLeft => Some(FocusDir::Left),
        Button::DPadRight => Some(FocusDir::Right),
        _ => None,
    }
}

/// The direction as (axis: 0 = x, 1 = y; positive).
fn direction(button: Button) -> Option<(usize, bool)> {
    dpad_dir(button).map(FocusDir::axis_positive)
}

/// D-pad adapter over [`crate::focus_nav::list_step`].
pub fn list_step(
    from: Rect,
    button: Button,
    targets: &[Rect],
    areas: &[ScrollArea],
) -> Option<usize> {
    crate::focus_nav::list_step(from, dpad_dir(button)?, targets, areas)
}

/// D-pad adapter over [`crate::focus_nav::focus_step_rect`].
pub fn focus_step_rect(from: Rect, button: Button, targets: &[Rect]) -> Option<usize> {
    crate::focus_nav::focus_step_rect(from, dpad_dir(button)?, targets)
}

/// D-pad adapter over [`crate::focus_nav::focus_step_strict`].
pub fn focus_step_strict(from: Rect, button: Button, targets: &[Rect]) -> Option<usize> {
    crate::focus_nav::focus_step_strict(from, dpad_dir(button)?, targets)
}

/// D-pad adapter over [`crate::focus_nav::focus_step_vague`].
pub fn focus_step_vague(from: Rect, button: Button, targets: &[Rect]) -> Option<usize> {
    crate::focus_nav::focus_step_vague(from, dpad_dir(button)?, targets)
}

/// The farthest centres of two neighbouring slots"""
    src = replace_once(
        src,
        "/// The farthest centres of two neighbouring slots",
        dpad_wrappers,
        "gamepad::dpad_wrappers",
    )

    # Keep a focused D-pad adapter check in gamepad tests.
    src = replace_once(
        src,
        "    #[test]\n    fn refind_tabs_sliders_and_stick_steps() {",
        "    #[test]\n    fn dpad_wrappers_reject_non_directional_buttons() {\n        let grid: Vec<Rect> = vec![[10.0, 10.0, 16.0, 16.0], [28.0, 10.0, 16.0, 16.0]];\n        assert_eq!(focus_step_rect(grid[0], Button::DPadRight, &grid), Some(1));\n        assert_eq!(focus_step_rect(grid[0], Button::South, &grid), None);\n    }\n\n    #[test]\n    fn refind_tabs_sliders_and_stick_steps() {",
        "gamepad::tests::dpad_wrapper_check",
    )

    write("crates/sunrise-client-input/src/gamepad.rs", src)

    # Export focus_nav in sunrise-client-input, sunrise-client-render, and sunrise-client.
    input_lib = read("crates/sunrise-client-input/src/lib.rs")
    input_lib = replace_once(
        input_lib,
        "pub mod clipboard;\npub mod gamepad;",
        "pub mod clipboard;\npub mod focus_nav;\npub mod gamepad;",
        "sunrise-client-input/src/lib.rs",
    )
    write("crates/sunrise-client-input/src/lib.rs", input_lib)

    render_lib = read("crates/sunrise-client-render/src/lib.rs")
    render_lib = replace_once(
        render_lib,
        "pub use sunrise_client_input::clipboard;\npub use sunrise_client_input::gamepad;",
        "pub use sunrise_client_input::clipboard;\npub use sunrise_client_input::focus_nav;\npub use sunrise_client_input::gamepad;",
        "sunrise-client-render/src/lib.rs",
    )
    write("crates/sunrise-client-render/src/lib.rs", render_lib)

    client_lib = read("crates/sunrise-client/src/client_lib.rs")
    client_lib = replace_once(
        client_lib,
        "pub use sunrise_client_input::clipboard;\npub use sunrise_client_input::gamepad;",
        "pub use sunrise_client_input::clipboard;\npub use sunrise_client_input::focus_nav;\npub use sunrise_client_input::gamepad;",
        "sunrise-client/src/client_lib.rs",
    )
    write("crates/sunrise-client/src/client_lib.rs", client_lib)

    # Update widgets.rs to import ScrollArea from focus_nav.
    widgets = read("crates/sunrise-client-render/src/widgets.rs")
    widgets = replace_once(
        widgets,
        "use crate::gamepad::ScrollArea;",
        "use crate::focus_nav::ScrollArea;",
        "widgets::ScrollArea import",
    )
    write("crates/sunrise-client-render/src/widgets.rs", widgets)

    # Update key_focus.rs to use FocusDir instead of gamepad::Button.
    kf = read("crates/sunrise-client-gameplay/src/game/interface/key_focus.rs")
    kf = replace_once(
        kf,
        "//! rules. `pad_menu.rs` applies it in the game (it shares the controller's\n//! focus), `startup_menu.rs` on the title shown while resources load.\nuse sunrise_client::{\n    gamepad::{self, Button, Rect},",
        "//! rules. `menu_focus.rs` applies it in the game, `startup_menu.rs` on\n//! the title shown while resources load.\nuse sunrise_client::{\n    focus_nav::{self, FocusDir, Rect},",
        "key_focus header",
    )
    kf = replace_once(
        kf,
        "    /// An arrow (`ArrowNavigation`), as the D-pad direction it steps.\n    Arrow(Button),",
        "    /// An arrow (`ArrowNavigation`), as the cardinal direction it steps.\n    Arrow(FocusDir),",
        "key_focus::Nav::Arrow",
    )
    kf = replace_once(
        kf,
        "    /// Move the focus that way (the controller's step, which scrolls lists).\n    Step(Button),",
        "    /// Move the focus that way (spatial step, scrolling lists when needed).\n    Step(FocusDir),",
        "key_focus::Act::Step",
    )
    kf = replace_once(
        kf,
        "fn horizontal(button: Button) -> bool {\n    matches!(button, Button::DPadLeft | Button::DPadRight)\n}",
        "fn horizontal(dir: FocusDir) -> bool {\n    dir.is_horizontal()\n}",
        "key_focus::horizontal",
    )
    kf = replace_once(
        kf,
        "/// The strip just outside the screen on the side an arrow comes from.\nfn edge((w, h): (f32, f32), button: Button) -> Rect {\n    match button {\n        Button::DPadUp => [0.0, h, w, 1.0],\n        Button::DPadLeft => [w, 0.0, 1.0, h],\n        Button::DPadRight => [-1.0, 0.0, 1.0, h],\n        _ => [0.0, -1.0, w, 1.0],\n    }\n}",
        "/// The strip just outside the screen on the side an arrow comes from.\nfn edge((w, h): (f32, f32), dir: FocusDir) -> Rect {\n    match dir {\n        FocusDir::Up => [0.0, h, w, 1.0],\n        FocusDir::Left => [w, 0.0, 1.0, h],\n        FocusDir::Right => [-1.0, 0.0, 1.0, h],\n        FocusDir::Down => [0.0, -1.0, w, 1.0],\n    }\n}",
        "key_focus::edge",
    )
    kf = (
        kf.replace("gamepad::focus_step_rect", "focus_nav::focus_step_rect")
        .replace("gamepad::refind", "focus_nav::refind")
        .replace("Button::DPadUp", "FocusDir::Up")
        .replace("Button::DPadDown", "FocusDir::Down")
        .replace("Button::DPadLeft", "FocusDir::Left")
        .replace("Button::DPadRight", "FocusDir::Right")
    )
    write("crates/sunrise-client-gameplay/src/game/interface/key_focus.rs", kf)

    # Update startup_menu.rs to use focus_nav + menu_focus::another_screen_is_front.
    sm = read("crates/sunrise-client-gameplay/src/game/interface/startup_menu.rs")
    sm = replace_once(
        sm,
        "            (Act::Step(button), Some(focus)) => {\n                let rects: Vec<[f32; 4]> = targets.iter().map(|t| t.rect).collect();\n                if let Some(i) =\n                    sunrise_client::gamepad::focus_step_rect(focus.rect, button, &rects)\n                {\n                    self.menu_key_focus_on(event_loop, targets[i]);\n                }\n            }",
        "            (Act::Step(dir), Some(focus)) => {\n                let rects: Vec<[f32; 4]> = targets.iter().map(|t| t.rect).collect();\n                if let Some(i) = sunrise_client::focus_nav::focus_step_rect(focus.rect, dir, &rects)\n                {\n                    self.menu_key_focus_on(event_loop, targets[i]);\n                }\n            }",
        "startup_menu focus_step_rect",
    )
    sm = replace_once(
        sm,
        "sunrise_client::gamepad::slider_x(track, value)",
        "sunrise_client::focus_nav::slider_x(track, value)",
        "startup_menu slider_x",
    )
    sm = replace_once(
        sm,
        "super::pad_menu::another_screen_is_front(&mut self.menu.focus_screen, screen)",
        "super::menu_focus::another_screen_is_front(&mut self.menu.focus_screen, screen)",
        "startup_menu another_screen_is_front",
    )
    write("crates/sunrise-client-gameplay/src/game/interface/startup_menu.rs", sm)


def extract_menu_focus() -> None:
    src = read("crates/sunrise-client-gameplay/src/game/interface/pad_menu.rs")

    # 1. Extract neutral pure helpers from pad_menu.rs.
    constants_and_reveal, src = extract_item_block(
        src,
        "/// Scrolls a step may try to reveal the next row of a list.\n",
        "/// A focus step that ran off the visible part of a list",
        "pad_menu::reveal_pending",
    )
    named_and_list_helpers, src = extract_item_block(
        src,
        "/// The target of the one widget called `name` (`widgets::slug`).",
        "/// The target nearest `rect` on its line, for a focus that lost it.",
        "pad_menu::named_target..list_shift",
    )

    # 2. Extract neutral screen / target / click-focus methods from pad_menu.rs.
    key_focus_screen_fn, src = extract_item_block(
        src,
        "    /// A screen the keyboard's focus can drive is open.",
        "    /// Which prompt is up: another one starts the controller's focus again.",
        "pad_menu::key_focus_screen",
    )
    prompt_key_fn, src = extract_item_block(
        src,
        "    /// Which prompt is up: another one starts the controller's focus again.",
        "    /// B or Start on a prompt: as Escape, the top one first.",
        "pad_menu::pad_prompt_key",
    )
    gui_batch_fn, src = extract_item_block(
        src,
        "    pub fn gui_batch(&self) -> Option<HudBatch> {\n",
        "    /// Focus drives the open screen:",
        "pad_menu::gui_batch",
    )
    target_gather_fns, src = extract_item_block(
        src,
        "    /// The targets the keyboard reaches: no slots, no inventory tabs.\n",
        "    /// Where focus starts when a menu opens:",
        "pad_menu::key_targets..pad_all_targets",
    )
    with_modifier_fn, src = extract_item_block(
        src,
        "    /// Run `f` with `key` held as a keyboard holds it",
        "    /// Focus mode with something to focus on this screen.",
        "pad_menu::pad_with_modifier",
    )
    clear_drop_click_focus_fns, src = extract_item_block(
        src,
        "    /// Vanilla's arrow navigation moves a screen's focus off the widget a\n",
        "    /// The controller's focus ring in focus mode, for the screen's narration:",
        "pad_menu::clear_screen_click_focus+drop_left_screen_focus",
    )

    # 3. Extract the entire keyboard-focus section from pad_menu.rs.
    key_focus_section, src = extract_item_block(
        src,
        "    /// The keyboard drives the open menu's focus.\n",
        "    // ---- text fields ----\n",
        "pad_menu::key_focus_driving..key_focus_adopt",
    )

    # 4. Extract `another_screen_is_front` and neutral tests from pad_menu.rs.
    another_screen_fn, src = extract_item_block(
        src,
        "/// Whether `front` is another screen than the one `shown` names yet",
        "#[cfg(test)]\nmod tests {",
        "pad_menu::another_screen_is_front",
    )
    test_named_and_list, src = extract_item_block(
        src,
        "    fn labelled(label: &str, rect: Rect) -> widgets::Widget {\n",
        "    #[test]\n    fn armed_button_clicks_only_while_still_focused() {",
        "pad_menu::tests::named+another_screen+list_shift",
    )

    # Promote shared helper visibility so pad_menu.rs reuses the single definition.
    constants_and_reveal_pub = (
        constants_and_reveal.replace("const SCROLL_TRIES", "pub(in crate::game::client_side) const SCROLL_TRIES")
        .replace("const STALE_FRAMES", "pub(in crate::game::client_side) const STALE_FRAMES")
        .replace("fn reveal_pending", "pub(in crate::game::client_side) fn reveal_pending")
    )
    named_and_list_helpers_pub = (
        named_and_list_helpers.replace(
            "fn named_target(name: &str, labelled: &[widgets::Widget], rects: &[Rect]) -> Option<usize> {",
            "pub(in crate::game::client_side) fn named_target(\n    name: &str,\n    labelled: &[widgets::Widget],\n    rects: &[Rect],\n) -> Option<usize> {",
        )
        .replace(
            "fn list_amount(areas: &[gamepad::ScrollArea], rect: &Rect) -> Option<f32> {",
            "pub(in crate::game::client_side) fn list_amount(\n    areas: &[focus_nav::ScrollArea],\n    rect: &Rect,\n) -> Option<f32> {",
        )
        .replace(
            "fn list_shift(was: Option<f32>, now: Option<f32>) -> Option<Option<f32>> {",
            "pub(in crate::game::client_side) fn list_shift(\n    was: Option<f32>,\n    now: Option<f32>,\n) -> Option<Option<f32>> {",
        )
    )

    key_focus_screen_pub = replace_once(
        key_focus_screen_fn,
        "    fn key_focus_screen(&self) -> bool {",
        "    pub(in crate::game::client_side) fn key_focus_screen(&self) -> bool {",
        "menu_focus::key_focus_screen vis",
    )
    prompt_key_pub = replace_once(
        prompt_key_fn,
        "    fn pad_prompt_key(&self) -> Option<u64> {",
        "    pub(in crate::game::client_side) fn prompt_key(&self) -> Option<u64> {",
        "menu_focus::prompt_key vis",
    )
    target_gather_pub = (
        target_gather_fns.replace(
            "    fn key_targets(&self) -> Vec<Target> {",
            "    pub(in crate::game::client_side) fn key_targets(&self) -> Vec<Target> {",
        )
        .replace(
            "    fn pad_visible_targets(&self) -> Vec<Target> {",
            "    pub(in crate::game::client_side) fn visible_focus_targets(&self) -> Vec<Target> {",
        )
        .replace("self.pad_visible_targets()", "self.visible_focus_targets()")
        .replace(
            "    fn pad_all_targets(&self) -> Vec<Target> {",
            "    fn all_focus_targets(&self) -> Vec<Target> {",
        )
        .replace("self.pad_all_targets()", "self.all_focus_targets()")
    )
    with_modifier_pub = replace_once(
        with_modifier_fn,
        "    fn pad_with_modifier<T>(&mut self, key: KeyCode, f: impl FnOnce(&mut Self) -> T) -> T {",
        "    pub(in crate::game::client_side) fn with_synthetic_modifier<T>(\n        &mut self,\n        key: KeyCode,\n        f: impl FnOnce(&mut Self) -> T,\n    ) -> T {",
        "menu_focus::with_synthetic_modifier",
    )

    # Adapt the extracted keyboard focus section to read/write `self.client.menu_focus`.
    kf_sec = key_focus_section
    kf_sec = replace_once(
        kf_sec,
        "    pub(in crate::game::client_side) fn key_focus_driving(&self) -> bool {\n        self.client.pad.0.menu.keyboard && self.key_focus_screen()\n    }\n\n    /// A pointer event the keyboard sends (a press, the hidden pointer on\n    /// the focused widget) is being handled: the screen's narration doesn't\n    /// take it for the mouse (`InputType` stays the keyboard's).\n    pub(in crate::game::client_side) fn key_focus_quiet(&self) -> bool {\n        self.client.pad.0.menu.synthetic && self.client.pad.0.menu.keyboard\n    }",
        "    pub(in crate::game::client_side) fn key_focus_driving(&self) -> bool {\n        self.client.menu_focus.active && self.key_focus_screen()\n    }\n\n    /// A pointer event the keyboard sends (a press, the hidden pointer on\n    /// the focused widget) is being handled: the screen's narration doesn't\n    /// take it for the mouse (`InputType` stays the keyboard's).\n    pub(in crate::game::client_side) fn key_focus_quiet(&self) -> bool {\n        self.client.menu_focus.synthetic && self.client.menu_focus.active\n    }",
        "menu_focus::driving+quiet",
    )
    kf_sec = replace_once(
        kf_sec,
        "    pub fn pad_clear_focus(&mut self) {\n        self.client.pad.0.menu.clear_focus();\n    }",
        "    pub fn clear_menu_focus(&mut self) {\n        self.client.menu_focus.clear_focus();\n    }\n\n    pub fn pad_clear_focus(&mut self) {\n        self.client.menu_focus.clear_focus();\n        self.client.pad.0.menu.clear_focus();\n    }",
        "menu_focus::pad_clear_focus",
    )
    kf_sec = replace_once(
        kf_sec,
        "        // The focus: the keyboard's or the controller's, else what a click\n        // focused (a slider a click focused changes with the arrows).\n        let mut slider_edit = self.client.pad.0.menu.slider_edit;\n        let mut focus = if let Some(id) = mounted {\n            targets\n                .iter()\n                .copied()\n                .find(|t| matches!(t.kind, Kind::Mounted { id: candidate, .. } if candidate == id))\n        } else {\n            self.client\n                .pad\n                .0\n                .menu\n                .focus\n                .filter(|_| self.pad_focus_mode())\n                .and_then(|focus| targets.iter().copied().find(|t| t.same_focus_target(focus)))\n        };",
        "        // The focus: the keyboard's or the controller's, else what a click\n        // focused (a slider a click focused changes with the arrows).\n        let mut slider_edit = self.client.menu_focus.slider_edit;\n        let mut focus = if let Some(id) = mounted {\n            targets\n                .iter()\n                .copied()\n                .find(|t| matches!(t.kind, Kind::Mounted { id: candidate, .. } if candidate == id))\n        } else {\n            self.client\n                .menu_focus\n                .focus\n                .filter(|_| self.client.menu_focus.active)\n                .or_else(|| self.pad_only_focus())\n                .and_then(|focus| targets.iter().copied().find(|t| t.same_focus_target(focus)))\n        };",
        "menu_focus::key_focus_key initial focus",
    )
    kf_sec = replace_once(
        kf_sec,
        "        if focus.is_none()\n            && let Some(origin) = self.client.pad.0.menu.origin",
        "        if focus.is_none()\n            && let Some(origin) = self.client.menu_focus.origin",
        "menu_focus::key_focus_key origin",
    )
    kf_sec = replace_once(
        kf_sec,
        "        if !self.client.pad.0.menu.keyboard {\n            self.client.pad.0.menu.key_screen = self.key_screen();\n            self.client.pad.0.menu.key_restart = None;\n        }\n        let menu = &mut self.client.pad.0.menu;\n        menu.keyboard = true;\n        menu.origin = None;\n        menu.focus = focus;\n        menu.slider_edit = slider_edit;\n        if menu.pos.is_none() {\n            menu.pos = Some(self.client.cursor);\n        }\n        let mut handled = !key_focus::moves_focus(act);\n        match (act, focus) {\n            (Act::Focus(i), _) => {\n                self.pad_focus_on(event_loop, targets[i]);\n                self.client.pad.0.menu.slider_edit = key_focus::slider_edit_on_focus(nav);\n            }\n            (Act::Step(button), Some(focus)) => {\n                handled = !matches!(focus.kind, Kind::Mounted { .. })\n                    && self.pad_step_value(event_loop, button, focus);\n                if !handled {\n                    self.pad_focus_move(event_loop, button, focus, &targets);\n                }\n            }\n            (Act::Press, Some(focus)) => {\n                let focus = self.pad_reveal(focus);\n                self.client.pad.0.menu.focus = Some(focus);\n                // AbstractButton.keyPressed: onPress, with its click sound.\n                self.pad_click_at(event_loop, focus.center(), false);\n            }\n            (Act::ToggleSlider, _) => self.client.pad.0.menu.slider_edit = !slider_edit,\n            (Act::Nudge(sign), Some(focus)) => self.pad_nudge(event_loop, focus, sign),\n            _ => {}\n        }\n        // The narration reads a focused slider's `canChangeValue` from the\n        // input type (Tab: it can, an arrow: it can't); keep them in step\n        // after Enter flipped it or a click let it.\n        if let Some(Target {\n            kind: Kind::Slider { .. },\n            ..\n        }) = self.client.pad.0.menu.focus\n        {\n            self.client\n                .narration\n                .set_input(if self.client.pad.0.menu.slider_edit {",
        "        self.clear_pad_focus_for_keyboard();\n        if !self.client.menu_focus.active {\n            self.client.menu_focus.key_screen = self.key_screen();\n            self.client.menu_focus.key_restart = None;\n        }\n        let menu = &mut self.client.menu_focus;\n        menu.active = true;\n        menu.origin = None;\n        menu.focus = focus;\n        menu.slider_edit = slider_edit;\n        if menu.pointer.is_none() {\n            menu.pointer = Some(self.client.cursor);\n        }\n        let mut handled = !key_focus::moves_focus(act);\n        match (act, focus) {\n            (Act::Focus(i), _) => {\n                self.menu_focus_on(event_loop, targets[i]);\n                self.client.menu_focus.slider_edit = key_focus::slider_edit_on_focus(nav);\n            }\n            (Act::Step(dir), Some(focus)) => {\n                handled = !matches!(focus.kind, Kind::Mounted { .. })\n                    && self.menu_focus_step_value(event_loop, dir, focus);\n                if !handled {\n                    self.menu_focus_move(event_loop, dir, focus, &targets);\n                }\n            }\n            (Act::Press, Some(focus)) => {\n                let focus = self.menu_focus_reveal(focus);\n                self.client.menu_focus.focus = Some(focus);\n                // AbstractButton.keyPressed: onPress, with its click sound.\n                self.menu_click_at(event_loop, focus.center(), false);\n            }\n            (Act::ToggleSlider, _) => self.client.menu_focus.slider_edit = !slider_edit,\n            (Act::Nudge(sign), Some(focus)) => self.menu_focus_nudge(event_loop, focus, sign),\n            _ => {}\n        }\n        // The narration reads a focused slider's `canChangeValue` from the\n        // input type (Tab: it can, an arrow: it can't); keep them in step\n        // after Enter flipped it or a click let it.\n        if let Some(Target {\n            kind: Kind::Slider { .. },\n            ..\n        }) = self.client.menu_focus.focus\n        {\n            self.client\n                .narration\n                .set_input(if self.client.menu_focus.slider_edit {",
        "menu_focus::key_focus_key body",
    )
    kf_sec = replace_once(
        kf_sec,
        "        self.pad_prompt_key().hash(&mut hasher);",
        "        self.prompt_key().hash(&mut hasher);",
        "menu_focus::key_screen prompt_key",
    )
    kf_sec = replace_once(
        kf_sec,
        "    fn key_focus_restart(&mut self, event_loop: &dyn EventLoopCtl, targets: &[Target]) -> bool {\n        if !self.client.pad.0.menu.keyboard {\n            return false;\n        }\n        let screen = self.key_screen();\n        if screen != self.client.pad.0.menu.key_screen {\n            self.client.pad.0.menu.key_screen = screen;\n            self.client.pad.0.menu.key_restart = Some(widgets::generation());\n            self.client.pad.0.menu.pending = None;\n        }\n        let Some(changed_at) = self.client.pad.0.menu.key_restart else {\n            return false;\n        };\n        // Two frames on: the first may have been drawn before the click.\n        if widgets::generation() > changed_at + 1 {\n            self.client.pad.0.menu.key_restart = None;\n            self.client.pad.0.menu.focus = None;\n            if let Some(first) = self.pad_first_target(targets) {\n                self.pad_focus_on(event_loop, first);\n            }\n        }\n        true\n    }",
        "    fn key_focus_restart(&mut self, event_loop: &dyn EventLoopCtl, targets: &[Target]) -> bool {\n        if !self.client.menu_focus.active {\n            return false;\n        }\n        let screen = self.key_screen();\n        if screen != self.client.menu_focus.key_screen {\n            self.client.menu_focus.key_screen = screen;\n            self.client.menu_focus.key_restart = Some(widgets::generation());\n            self.client.menu_focus.pending = None;\n        }\n        let Some(changed_at) = self.client.menu_focus.key_restart else {\n            return false;\n        };\n        // Two frames on: the first may have been drawn before the click.\n        if widgets::generation() > changed_at + 1 {\n            self.client.menu_focus.key_restart = None;\n            self.client.menu_focus.focus = None;\n            if let Some(first) = key_focus::tab_step(targets, None, true).map(|i| targets[i]) {\n                self.menu_focus_on(event_loop, first);\n            }\n        }\n        true\n    }",
        "menu_focus::key_focus_restart",
    )
    kf_sec = replace_once(
        kf_sec,
        "        self.client.pad.0.menu.slider_edit = false;",
        "        self.client.menu_focus.slider_edit = false;",
        "menu_focus::key_focus_landed slider_edit",
    )
    kf_sec = replace_once(
        kf_sec,
        "                self.pad_click_at(event_loop, key_focus::field_click(target.rect), false);",
        "                self.menu_click_at(event_loop, key_focus::field_click(target.rect), false);",
        "menu_focus::key_focus_landed click",
    )
    kf_sec = replace_once(
        kf_sec,
        "        if self.client.pad.0.menu.synthetic {\n            return;\n        }\n        let takeover = match event {\n            // Not while the pad holds the radial menu open: as for raw mouse motion in play\n            // (`device_event`), a cursor that moved is a bumped mouse.\n            WindowEvent::CursorMoved { .. } => {\n                self.client\n                    .pad\n                    .0\n                    .menu\n                    .real_pointer\n                    .map(PointerSample::screen_position)\n                    != sample.map(PointerSample::screen_position)\n                    && !self.pad_radial_captures()\n            }\n            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,\n            WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,\n            WindowEvent::MouseWheel { .. } => true,\n            _ => false,\n        };\n        if takeover {\n            self.pad_yield_input(event_loop);\n        }\n        match event {\n            WindowEvent::CursorMoved { .. } => self.client.pad.0.menu.real_pointer = sample,",
        "        if self.pad_synthetic_input() {\n            return;\n        }\n        let takeover = match event {\n            // Not while the pad holds the radial menu open: as for raw mouse motion in play\n            // (`device_event`), a cursor that moved is a bumped mouse.\n            WindowEvent::CursorMoved { .. } => {\n                self.client\n                    .menu_focus\n                    .real_pointer\n                    .map(PointerSample::screen_position)\n                    != sample.map(PointerSample::screen_position)\n                    && !self.pad_radial_captures()\n            }\n            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,\n            WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,\n            WindowEvent::MouseWheel { .. } => true,\n            _ => false,\n        };\n        if takeover {\n            self.pad_yield_input(event_loop);\n        }\n        match event {\n            WindowEvent::CursorMoved { .. } => self.client.menu_focus.real_pointer = sample,",
        "menu_focus::key_focus_mouse",
    )
    kf_sec = replace_once(
        kf_sec,
        "    pub(in crate::game::client_side) fn focus_native_pointer_child(&mut self, child: Target) {\n        if !self.client.pad.0.menu.synthetic && self.key_focus_screen() {\n            self.clear_mounted_widget_focus();\n            self.client.pad.0.menu.origin = Some(child.rect);\n        }\n    }",
        "    pub(in crate::game::client_side) fn focus_native_pointer_child(&mut self, child: Target) {\n        if !self.pad_synthetic_input() && self.key_focus_screen() {\n            self.clear_mounted_widget_focus();\n            self.client.menu_focus.origin = Some(child.rect);\n        }\n    }",
        "menu_focus::focus_native_pointer_child",
    )
    kf_sec = replace_once(
        kf_sec,
        "        self.client\n            .pad\n            .0\n            .menu\n            .real_pointer",
        "        self.client\n            .menu_focus\n            .real_pointer",
        "menu_focus::widget_tooltip_cursor",
    )
    kf_sec = replace_once(
        kf_sec,
        "    fn key_focus_to_mouse(&mut self, event_loop: &dyn EventLoopCtl) {\n        if !std::mem::take(&mut self.client.pad.0.menu.keyboard) {\n            return;\n        }\n        let menu = &mut self.client.pad.0.menu;\n        menu.origin = menu.focus.take().map(|t| t.rect);\n        menu.pos = None;\n        menu.pending = None;\n        menu.nudge = None;\n        let real = menu.real_pointer;\n        if let (Some(sample), Some(id)) = (real, self.client.window.0.as_ref().map(|w| w.id())) {\n            self.pad_synthetic_event(",
        "    fn key_focus_to_mouse(&mut self, event_loop: &dyn EventLoopCtl) {\n        if !std::mem::take(&mut self.client.menu_focus.active) {\n            return;\n        }\n        let menu = &mut self.client.menu_focus;\n        menu.origin = menu.focus.take().map(|t| t.rect);\n        menu.pointer = None;\n        menu.pending = None;\n        menu.nudge = None;\n        menu.layout = None;\n        let real = menu.real_pointer;\n        if let (Some(sample), Some(id)) = (real, self.client.window.0.as_ref().map(|w| w.id())) {\n            self.menu_synthetic_event(",
        "menu_focus::key_focus_to_mouse",
    )
    kf_sec = replace_once(
        kf_sec,
        "    fn key_focus_frame(&mut self) {\n        let Some(origin) = self.client.pad.0.menu.origin else {\n            return;\n        };\n        let there = self.key_focus_screen()\n            && self\n                .key_targets()\n                .iter()\n                .any(|t| t.rect.iter().zip(origin).all(|(a, b)| (a - b).abs() < 0.5));\n        if !there {\n            self.client.pad.0.menu.origin = None;\n        }\n    }\n\n    /// The keyboard focus the title had while resources loaded\n    /// (`StartupMenu`), carried into the game's.\n    pub(in crate::game::client_side) fn key_focus_adopt(\n        &mut self,\n        focus: Target,\n        slider_edit: bool,\n    ) {\n        let screen = self.key_screen();\n        let menu = &mut self.client.pad.0.menu;\n        menu.key_screen = screen;\n        menu.key_restart = None;\n        menu.keyboard = true;\n        menu.focus = Some(focus);\n        menu.slider_edit = slider_edit;\n        menu.pos = Some(self.client.cursor);\n    }",
        "    fn key_focus_frame(&mut self) {\n        let Some(origin) = self.client.menu_focus.origin else {\n            return;\n        };\n        let there = self.key_focus_screen()\n            && self\n                .key_targets()\n                .iter()\n                .any(|t| t.rect.iter().zip(origin).all(|(a, b)| (a - b).abs() < 0.5));\n        if !there {\n            self.client.menu_focus.origin = None;\n        }\n    }\n\n    /// The keyboard focus the title had while resources loaded\n    /// (`StartupMenu`), carried into the game's.\n    pub(in crate::game::client_side) fn key_focus_adopt(\n        &mut self,\n        focus: Target,\n        slider_edit: bool,\n    ) {\n        let screen = self.key_screen();\n        let menu = &mut self.client.menu_focus;\n        menu.key_screen = screen;\n        menu.key_restart = None;\n        menu.active = true;\n        menu.focus = Some(focus);\n        menu.slider_edit = slider_edit;\n        menu.pointer = Some(self.client.cursor);\n    }",
        "menu_focus::key_focus_frame+adopt",
    )

    menu_focus_rs = f"""//! Vanilla keyboard focus navigation runtime (`Screen.keyPressed`,
//! `ContainerEventHandler.nextFocusPath`, `AbstractSliderButton`, 26.3).
//!
//! Neutral engine runtime extracted from `pad_menu.rs` so keyboard menu focus
//! runs independently of controllers (`poll_pads`, `controller.enabled`).

use super::Screen;
use super::event_loop::EventLoopCtl;
use crate::game::client_side::key_focus::{{self, Act, Nav}};
use sunrise_client::{{
    creative::Creative,
    focus_nav::{{self, FocusDir, Rect}},
    hud::HudBatch,
    screen_narrator::InputType,
    widgets::{{self, Kind, Target}},
    window::PointerSample,
}};
use winit::{{
    event::{{DeviceId, ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent}},
    keyboard::KeyCode,
    window::WindowId,
}};

{constants_and_reveal_pub}/// A keyboard focus step that ran off the visible part of a list: the list was
/// scrolled and the step runs again once a new frame is drawn.
#[derive(Clone)]
struct FocusPending {{
    dir: FocusDir,
    from: Rect,
    generation: u64,
    tries: u8,
    before: Vec<Rect>,
    /// How far the list was scrolled, when it has a scrollbar.
    amount: Option<f32>,
}}

/// The targets at the screen size they were drawn for, to carry keyboard focus
/// over when that changes (a window resize, the GUI scale).
struct FocusLayout {{
    screen: u64,
    size: (f32, f32),
    rects: Vec<Rect>,
    /// What the focused widget is called (`widgets::slug`): how many rows fit
    /// changes with the size, so the same place in the draw order can be another widget.
    focus_name: Option<String>,
    /// The size last seen, once it's not `size`, and the frame drawn when it
    /// changed: the new targets come with a later frame.
    resized: Option<((f32, f32), u64)>,
}}

/// Keyboard focus state in Sunrise's menus, independent of controller state.
#[derive(Default)]
pub struct MenuFocus {{
    /// The keyboard drives the focus (`key_focus`: Tab, the arrows, Enter).
    pub(in crate::game) active: bool,
    /// The focused target as last drawn.
    pub focus: Option<Target>,
    /// Where keyboard focus parked the virtual pointer (GUI pixels); `None`
    /// while the real mouse has it.
    pub(in crate::game) pointer: Option<(f32, f32)>,
    /// The focused slider's arrows change its value (`canChangeValue`).
    slider_edit: bool,
    /// What the last click landed on: vanilla focuses it, so the next Tab
    /// or arrow goes on from there (`ContainerEventHandler.mouseClicked`).
    pub(in crate::game) origin: Option<Rect>,
    /// The focused slider being nudged and where keyboard focus put its handle.
    nudge: Option<(Rect, f32)>,
    pending: Option<FocusPending>,
    /// The frame count when `menu_focus_reveal` scrolled the focused row into view.
    revealed: Option<u64>,
    /// A pointer event the keyboard focus sent is being handled.
    pub synthetic: bool,
    /// The wheel event being handled is a keyboard focus step past a list's edge.
    step_scroll: bool,
    /// The real mouse's last sample, independent of the keyboard's virtual pointer.
    real_pointer: Option<PointerSample>,
    /// The screen the keyboard's focus is on (`ClientGame::key_screen`), and the
    /// frame drawn when another one opened.
    key_screen: u64,
    key_restart: Option<u64>,
    layout: Option<FocusLayout>,
}}

impl MenuFocus {{
    #[cfg(any(test, feature = "test-support"))]
    pub fn test_active(&self) -> bool {{
        self.active
    }}

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_origin(&self) -> Option<Rect> {{
        self.origin
    }}

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_slider_edit(&self) -> bool {{
        self.slider_edit
    }}

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_nudge(&self) -> Option<(Rect, f32)> {{
        self.nudge
    }}

    /// `Screen.clearFocus`: nothing is focused any more, and no click focus
    /// is kept for the next Tab (`ComponentPath.applyFocus(false)`).
    pub(in crate::game::client_side) fn clear_focus(&mut self) {{
        self.focus = None;
        self.origin = None;
        self.slider_edit = false;
        self.pending = None;
    }}

    fn clear_for_screen_exit(&mut self) {{
        self.active = false;
        self.slider_edit = false;
        self.pointer = None;
        self.focus = None;
        self.pending = None;
        self.layout = None;
        self.nudge = None;
        self.revealed = None;
        self.key_restart = None;
    }}

    /// Hand active keyboard focus over to another input device (e.g. a controller).
    pub(in crate::game::client_side) fn take_for_other_device(
        &mut self,
    ) -> Option<(Option<Target>, Option<(f32, f32)>)> {{
        if !self.active {{
            return None;
        }}
        self.active = false;
        self.slider_edit = false;
        self.origin = None;
        self.pending = None;
        self.nudge = None;
        self.layout = None;
        self.revealed = None;
        self.key_restart = None;
        Some((self.focus.take(), self.pointer.take()))
    }}
}}

{named_and_list_helpers_pub}impl crate::game::ClientGame<'_> {{
{key_focus_screen_pub}{prompt_key_pub}{gui_batch_fn}{target_gather_pub}    /// Send the window a pointer move to `at` (GUI pixels), as the mouse would.
    fn menu_pointer_to(&mut self, event_loop: &dyn EventLoopCtl, at: (f32, f32)) {{
        let (Some(window), Some(projection)) = (
            self.client.window.0.as_ref(),
            self.renderer_pointer_projection(),
        ) else {{
            return;
        }};
        let id = window.id();
        let at = (
            at.0.clamp(0.0, projection.gui.size[0] as f32 - 1.0),
            at.1.clamp(0.0, projection.gui.size[1] as f32 - 1.0),
        );
        let position = projection.window_pointer(at);
        self.menu_synthetic_event(
            event_loop,
            id,
            WindowEvent::CursorMoved {{
                device_id: DeviceId::dummy(),
                position,
            }},
            None,
        );
        // Read back what the window made of it, so a real mouse move shows.
        self.client.menu_focus.pointer = Some(self.client.cursor);
    }}

    fn menu_pointer_button(&mut self, event_loop: &dyn EventLoopCtl, right: bool, pressed: bool) {{
        let Some(id) = self.client.window.0.as_ref().map(|w| w.id()) else {{
            return;
        }};
        let button = if right {{
            MouseButton::Right
        }} else {{
            MouseButton::Left
        }};
        let state = if pressed {{
            ElementState::Pressed
        }} else {{
            ElementState::Released
        }};
        self.menu_synthetic_event(
            event_loop,
            id,
            WindowEvent::MouseInput {{
                device_id: DeviceId::dummy(),
                state,
                button,
            }},
            None,
        );
    }}

    /// A pointer event keyboard focus sends, as the window would send it
    /// (marked, so it isn't taken for the real mouse).
    fn menu_synthetic_event(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        id: WindowId,
        event: WindowEvent,
        retained_sample: Option<PointerSample>,
    ) {{
        let was = std::mem::replace(&mut self.client.menu_focus.synthetic, true);
        self.handle_window_event_with_sample(
            event_loop,
            id,
            event,
            super::input_trace::InputOrigin::Game,
            retained_sample,
        );
        self.client.menu_focus.synthetic = was;
    }}

    /// The event being handled is one the keyboard's focus or the pad made up,
    /// not the window's. A synthetic click is not the mouse, so native mods'
    /// mouse hooks skip it.
    pub fn pad_synthetic_input(&self) -> bool {{
        self.client.menu_focus.synthetic || self.client.pad.0.menu.synthetic
    }}

    fn menu_click_at(&mut self, event_loop: &dyn EventLoopCtl, at: (f32, f32), right: bool) {{
        self.menu_pointer_to(event_loop, at);
        self.menu_pointer_button(event_loop, right, true);
        self.menu_pointer_button(event_loop, right, false);
    }}

    /// The wheel event being handled came from a focus step, so the pointer
    /// still decides what scrolls.
    pub(in crate::game::client_side) fn pad_step_scroll(&self) -> bool {{
        self.client.menu_focus.step_scroll || self.client.pad.0.menu.step_scroll
    }}

    fn menu_step_wheel(&mut self, event_loop: &dyn EventLoopCtl, dir: FocusDir) {{
        let y = if dir == FocusDir::Up {{ 1.0 }} else {{ -1.0 }};
        self.client.menu_focus.step_scroll = true;
        self.menu_wheel(event_loop, 0.0, y);
        self.client.menu_focus.step_scroll = false;
    }}

    fn menu_wheel(&mut self, event_loop: &dyn EventLoopCtl, x: f32, y: f32) {{
        let Some(id) = self.client.window.0.as_ref().map(|w| w.id()) else {{
            return;
        }};
        self.menu_synthetic_event(
            event_loop,
            id,
            WindowEvent::MouseWheel {{
                device_id: DeviceId::dummy(),
                delta: MouseScrollDelta::LineDelta(x, y),
                phase: TouchPhase::Moved,
            }},
            None,
        );
    }}

{with_modifier_pub}    /// `AbstractSelectionList.setSelected`: a settings row the focus lands on,
    /// or presses, while its list hides part of it scrolls all into view first.
    /// Returns the adjusted target and whether the list scrolled.
    pub(in crate::game::client_side) fn reveal_options_target(
        &mut self,
        target: Target,
    ) -> (Target, bool) {{
        if self.client.screen != Screen::Options || matches!(target.kind, Kind::Mounted {{ .. }}) {{
            return (target, false);
        }}
        let size = self.gui_size();
        let mut moved = target;
        if let Some(dy) =
            self.client
                .chat_ui
                .options
                .reveal(&self.client.settings, size, target.rect)
        {{
            moved.rect[1] += dy;
            return (moved, true);
        }}
        (moved, false)
    }}

    fn menu_focus_reveal(&mut self, target: Target) -> Target {{
        let (moved, scrolled) = self.reveal_options_target(target);
        if scrolled {{
            self.client.menu_focus.revealed = Some(widgets::generation());
        }}
        moved
    }}

    /// Left or right on a focused value the screen steps with them
    /// (`widgets::steps_value`: the settings shell's choices): Right presses it,
    /// Left presses it with Shift, the screen's own step back.
    fn menu_focus_step_value(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        dir: FocusDir,
        focus: Target,
    ) -> bool {{
        if !dir.is_horizontal() || !widgets::last_steps_value(focus.rect) {{
            return false;
        }}
        let focus = self.menu_focus_reveal(focus);
        self.client.menu_focus.focus = Some(focus);
        // A step, not a press: a radial slot's press opens its list.
        self.client.chat_ui.options.pad_clicks_step(true);
        if dir == FocusDir::Left {{
            self.with_synthetic_modifier(KeyCode::ShiftLeft, |game| {{
                game.menu_click_at(event_loop, focus.center(), false)
            }});
        }} else {{
            self.menu_click_at(event_loop, focus.center(), false);
        }}
        self.client.chat_ui.options.pad_clicks_step(false);
        true
    }}

    /// Move a focused slider's handle by `by` GUI pixels (one pixel is
    /// vanilla's arrow-key step, `value + 1 / (width - 8)`), as a click there.
    fn menu_focus_nudge(&mut self, event_loop: &dyn EventLoopCtl, focus: Target, by: f32) {{
        let Kind::Slider {{ value, track }} = focus.kind else {{
            return;
        }};
        let from = match self.client.menu_focus.nudge {{
            Some((rect, x)) if rect == focus.rect => x,
            _ => focus_nav::slider_x(track, value),
        }};
        let x = (from + by).clamp(track[0], track[0] + track[1]);
        self.client.menu_focus.nudge = Some((focus.rect, x));
        self.menu_click_at(event_loop, (x, focus.center().1), false);
    }}

    /// Step keyboard focus in `dir`: vanilla's arrow-key navigation; a step out
    /// of a list that can still scroll that way (`focus_nav::list_step`) scrolls
    /// it and goes on once the next frame is drawn.
    fn menu_focus_move(
        &mut self,
        event_loop: &dyn EventLoopCtl,
        dir: FocusDir,
        focus: Target,
        targets: &[Target],
    ) {{
        if self.client.menu_focus.pending.is_some() {{
            return;
        }}
        if reveal_pending(self.client.menu_focus.revealed, widgets::generation()) {{
            return;
        }}
        let rects: Vec<Rect> = targets.iter().map(|t| t.rect).collect();
        let vertical = dir.is_vertical();
        // A step the screen declared comes first (`widgets::focus_link`).
        let linked = vertical
            .then(|| widgets::linked_step(focus.rect, dir == FocusDir::Down))
            .flatten()
            .and_then(|to| focus_nav::refind(to, &rects, 0.0));
        if let Some(i) = linked {{
            self.menu_focus_on(event_loop, targets[i]);
            return;
        }}
        let areas = widgets::last_scroll_areas();
        let step = if vertical {{
            focus_nav::list_step(focus.rect, dir, &rects, &areas)
        }} else {{
            focus_nav::focus_step_rect(focus.rect, dir, &rects)
        }};
        // Outside the list a screen has, a step scrolls nothing (Back, Done).
        let outside = !areas.is_empty() && !areas.iter().any(|a| a.holds(&focus.rect));
        match step {{
            Some(i) => self.menu_focus_on(event_loop, targets[i]),
            None if vertical && outside => {{
                if let Some(i) = focus_nav::focus_step_vague(focus.rect, dir, &rects) {{
                    self.menu_focus_on(event_loop, targets[i]);
                }}
            }}
            None if vertical => {{
                // Off the visible rows of a list: scroll it and try again on the next frame.
                self.menu_step_wheel(event_loop, dir);
                self.client.menu_focus.pending = Some(FocusPending {{
                    dir,
                    from: focus.rect,
                    generation: widgets::generation(),
                    tries: 1,
                    before: rects,
                    amount: list_amount(&areas, &focus.rect),
                }});
            }}
            None => {{}}
        }}
    }}

    fn menu_focus_on(&mut self, event_loop: &dyn EventLoopCtl, target: Target) {{
        let target = self.menu_focus_reveal(target);
        let left = self.client.menu_focus.focus.replace(target);
        if left.is_some_and(|l| !l.same_focus_target(target)) {{
            self.clear_screen_click_focus();
        }}
        self.sync_mounted_focus(target);
        self.client.menu_focus.pending = None;
        self.client.menu_focus.nudge = None;
        self.menu_pointer_to(event_loop, target.center());
        // The key itself was narrated (`narrate_input`).
        self.key_focus_landed(event_loop, left, target);
    }}

    fn menu_focus_name(&self) -> Option<String> {{
        let [x, y, w, h] = self.client.menu_focus.focus?.rect;
        widgets::last_labelled()
            .iter()
            .find(|l| {{
                (l.x - x).abs() < 0.5
                    && (l.y - y).abs() < 0.5
                    && (l.w - w).abs() < 0.5
                    && (l.h - h).abs() < 0.5
            }})
            .map(|l| widgets::slug(&l.label))
            .filter(|name| !name.is_empty())
    }}

    /// Each poll while keyboard focus is active: if the screen's size changed
    /// (window resize or GUI scale), hold off normal focus follow until the new
    /// layout is drawn and re-find the focused widget.
    fn menu_focus_follow_resize(&mut self) -> bool {{
        let Some(batch) = self.gui_batch() else {{
            return false;
        }};
        let (screen, size) = (self.key_screen(), (batch.width, batch.height));
        let Some(mut layout) = self
            .client
            .menu_focus
            .layout
            .take()
            .filter(|l| l.screen == screen)
        else {{
            self.client.menu_focus.layout = Some(FocusLayout {{
                screen,
                size,
                rects: self.key_targets().iter().map(|t| t.rect).collect(),
                focus_name: self.menu_focus_name(),
                resized: None,
            }});
            return false;
        }};
        let generation = widgets::generation();
        if size == layout.size {{
            layout.resized = None;
            layout.rects = self.key_targets().iter().map(|t| t.rect).collect();
            layout.focus_name = self.menu_focus_name();
            self.client.menu_focus.layout = Some(layout);
            return false;
        }}
        if layout.resized.is_none_or(|(seen, _)| seen != size) {{
            layout.resized = Some((size, generation));
        }}
        // Two frames on: the first may have been drawn before the size changed.
        if layout.resized.is_some_and(|(_, at)| generation <= at + 1) {{
            self.client.menu_focus.layout = Some(layout);
            return true;
        }}
        let targets = self.key_targets();
        let rects: Vec<Rect> = targets.iter().map(|t| t.rect).collect();
        let (before, old) = (std::mem::take(&mut layout.rects), layout.size);
        let found = |from: Rect| focus_nav::refind_resized(from, &before, &rects, old, size);
        self.client.menu_focus.pending = None;
        self.client.menu_focus.nudge = None;
        let named = layout
            .focus_name
            .take()
            .and_then(|name| named_target(&name, &widgets::last_labelled(), &rects));
        self.client.menu_focus.focus = named
            .or_else(|| {{
                self.client
                    .menu_focus
                    .focus
                    .and_then(|focus| found(focus.rect))
            }})
            .map(|i| targets[i]);
        self.client.menu_focus.layout = Some(FocusLayout {{
            screen,
            size,
            rects,
            focus_name: None,
            resized: None,
        }});
        false
    }}

    /// Each poll while keyboard focus is active: find the focused widget in the
    /// new frame, finish a step that scrolled a list, and keep the virtual
    /// pointer on the focused widget.
    fn menu_focus_follow(&mut self, event_loop: &dyn EventLoopCtl, targets: &[Target]) {{
        let rects: Vec<Rect> = targets.iter().map(|t| t.rect).collect();
        let ready = self
            .client
            .menu_focus
            .pending
            .as_ref()
            // Two frames on: the first may have been drawn before the scroll.
            .map(|p| widgets::generation() > p.generation + 1);
        if ready == Some(true)
            && let Some(p) = self.client.menu_focus.pending.take()
        {{
            let areas = widgets::last_scroll_areas();
            let shift = list_shift(p.amount, list_amount(&areas, &p.from)).unwrap_or_else(|| {{
                focus_nav::scroll_shift(&p.before, &rects, p.dir == FocusDir::Down)
            }});
            let mut from = p.from;
            let step = if let Some(dy) = shift {{
                from[1] += dy;
                self.client.menu_focus.focus =
                    focus_nav::refind(from, &rects, 2.0).map(|i| targets[i]);
                focus_nav::list_step(from, p.dir, &rects, &areas)
            }} else {{
                focus_nav::focus_step_rect(p.from, p.dir, &rects)
            }};
            match step {{
                Some(i) => self.menu_focus_on(event_loop, targets[i]),
                None if shift.is_some() && p.tries < SCROLL_TRIES => {{
                    self.menu_step_wheel(event_loop, p.dir);
                    self.client.menu_focus.pending = Some(FocusPending {{
                        from,
                        generation: widgets::generation(),
                        tries: p.tries + 1,
                        before: rects.clone(),
                        amount: list_amount(&areas, &from),
                        ..p
                    }});
                }}
                None => {{}}
            }}
        }} else if ready.is_none()
            && !reveal_pending(self.client.menu_focus.revealed, widgets::generation())
        {{
            let opened = (self.client.screen == Screen::Options)
                .then(|| self.client.chat_ui.options.shell_opened_focus())
                .flatten()
                .and_then(|rect| focus_nav::refind(rect, &rects, 2.0));
            if let Some(i) = opened {{
                self.client.chat_ui.options.clear_shell_opened_focus();
                self.client.menu_focus.focus = Some(targets[i]);
            }} else if let Some(focus) = self.client.menu_focus.focus {{
                self.client.menu_focus.focus = if matches!(focus.kind, Kind::Mounted {{ .. }}) {{
                    targets.iter().copied().find(|t| t.same_focus_target(focus))
                }} else {{
                    targets
                        .iter()
                        .copied()
                        .find(|t| t.same_focus_target(focus))
                        .or_else(|| {{
                            focus_nav::refind(focus.rect, &rects, 12.0)
                                .map(|i| targets[i])
                                .filter(|t| !matches!(t.kind, Kind::Mounted {{ .. }}))
                        }})
                }};
                if self.client.menu_focus.focus.is_none()
                    && self.client.menu_focus.pointer.is_some()
                    && let Some(first) =
                        key_focus::tab_step(targets, None, true).map(|i| targets[i])
                {{
                    // Screen.setInitialFocus after a keyboard press.
                    self.menu_focus_on(event_loop, first);
                }}
            }} else if self.client.menu_focus.pointer.is_some() {{
                let centres: Vec<(f32, f32)> = targets.iter().map(Target::center).collect();
                self.client.menu_focus.focus = if self.prompt_open() {{
                    key_focus::tab_step(targets, None, true).map(|i| targets[i])
                }} else {{
                    focus_nav::nearest(self.client.cursor, &centres, f32::INFINITY)
                        .map(|i| targets[i])
                }};
            }}
        }}
        let Some(focus) = self.client.menu_focus.focus else {{
            return;
        }};
        if self.client.menu_focus.pointer.is_none() {{
            return;
        }}
        let at = match self.client.menu_focus.nudge {{
            Some((rect, x)) if rect == focus.rect => (x, focus.center().1),
            _ => focus.center(),
        }};
        // A text field the keyboard focused keeps the pointer where its click
        // put the caret.
        let [x, y, w, h] = focus.rect;
        let inside = (x..x + w).contains(&self.client.cursor.0)
            && (y..y + h).contains(&self.client.cursor.1);
        if matches!(focus.kind, Kind::Field | Kind::Mounted {{ field: true, .. }}) && inside {{
            return;
        }}
        if (at.0 - self.client.cursor.0).abs() > 0.5 || (at.1 - self.client.cursor.1).abs() > 0.5 {{
            self.menu_pointer_to(event_loop, at);
        }}
    }}

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_menu_focus_frame(&mut self, event_loop: &dyn EventLoopCtl) {{
        self.menu_focus_frame(event_loop);
    }}

    /// Once per event-loop iteration: maintain keyboard focus across frames,
    /// independent of controllers (`poll_pads` and `controller.enabled`).
    pub(in crate::game::client_side) fn menu_focus_frame(&mut self, event_loop: &dyn EventLoopCtl) {{
        self.key_focus_frame();
        if !self.key_focus_screen() {{
            self.client.menu_focus.clear_for_screen_exit();
            return;
        }}
        if !self.client.menu_focus.active {{
            return;
        }}
        // A real mouse move hands the pointer back. The keyboard's focus
        // stays where the next Tab or arrow goes on from.
        if let Some(at) = self.client.menu_focus.pointer
            && ((at.0 - self.client.cursor.0).abs() > 0.5
                || (at.1 - self.client.cursor.1).abs() > 0.5)
        {{
            self.client.menu_focus.pointer = None;
            let focus = self.client.menu_focus.focus.take();
            self.client.menu_focus.active = false;
            self.client.menu_focus.origin = focus.map(|t| t.rect);
            self.client.menu_focus.pending = None;
            self.client.menu_focus.nudge = None;
            self.client.menu_focus.layout = None;
            return;
        }}
        if self.context_menu_open() {{
            return;
        }}
        let targets = self.key_targets();
        let resizing = self.menu_focus_follow_resize();
        if !targets.is_empty() && !resizing && !self.key_focus_restart(event_loop, &targets) {{
            self.menu_focus_follow(event_loop, &targets);
        }}
    }}

    #[cfg(any(test, feature = "test-support"))]
    pub fn test_draw_menu_focus(&self, batch: &mut HudBatch) {{
        self.draw_menu_focus(batch);
    }}

    /// Draw vanilla's keyboard focus outline (white 1px border on focused list
    /// rows and text fields) and publish the active screen key for widget hit
    /// testing, independent of controllers.
    pub(in crate::game::client_side) fn draw_menu_focus(&self, batch: &mut HudBatch) {{
        widgets::set_action_screen(self.key_screen());
        if !self.key_focus_screen() || !self.client.menu_focus.active {{
            return;
        }}
        if self.client.menu_focus.pointer.is_none() {{
            return;
        }}
        if let Some(focus) = self.client.menu_focus.focus {{
            key_focus::draw_outline(&self.client.gui.atlas, batch, focus);
        }}
    }}

    /// The keyboard's currently focused target, if keyboard focus is active.
    pub fn menu_focus_target(&self) -> Option<Target> {{
        self.client
            .menu_focus
            .focus
            .filter(|_| self.client.menu_focus.active && self.key_focus_screen())
    }}

    /// The keyboard's currently focused rectangle, if keyboard focus is active.
    pub fn menu_focus_rect(&self) -> Option<[f32; 4]> {{
        self.menu_focus_target().map(|t| t.rect)
    }}

    /// The focused widget rectangle for narration and screen widgets: keyboard
    /// focus first, else controller focus.
    pub(in crate::game::client_side) fn pad_focus_rect(&self) -> Option<[f32; 4]> {{
        self.menu_focus_rect()
            .or_else(|| self.pad_only_focus_rect())
    }}

{clear_drop_click_focus_fns}{kf_sec.rstrip()}
}}

{another_screen_fn}#[cfg(test)]
mod tests {{
    use super::*;

{test_named_and_list}    #[test]
    fn menu_focus_clear_leaves_nothing_focused() {{
        let mut menu = MenuFocus {{
            active: true,
            focus: Some(Target {{
                rect: [229.0, 98.0, 20.0, 18.0],
                kind: Kind::Button,
            }}),
            origin: Some([229.0, 98.0, 20.0, 18.0]),
            slider_edit: true,
            ..MenuFocus::default()
        }};
        menu.clear_focus();
        assert!(menu.focus.is_none());
        assert!(menu.origin.is_none());
        assert!(!menu.slider_edit);
    }}
}}
"""
    write("crates/sunrise-client-gameplay/src/game/interface/menu_focus.rs", menu_focus_rs)

    # Now update pad_menu.rs to remove keyboard-focus state/branches and reuse menu_focus.
    src = replace_once(
        src,
        "use crate::game::client_side::key_focus::{self, Act, Nav};\n",
        "use crate::game::client_side::key_focus;\nuse crate::game::client_side::menu_focus::{\n    SCROLL_TRIES, list_amount, list_shift, named_target, reveal_pending,\n};\n",
        "pad_menu imports",
    )
    src = replace_once(
        src,
        "use sunrise_client::{\n    creative::Creative,\n    gamepad::{self, Button, Rect},\n    hud::HudBatch,\n    options_ui::{Event, Page},\n    osk::{self, Keyboard},\n    screen_narrator::InputType,\n    widgets::{self, Kind, Target},\n    window::PointerSample,\n};",
        "use sunrise_client::{\n    gamepad::{self, Button, Rect},\n    hud::HudBatch,\n    options_ui::{Event, Page},\n    osk::{self, Keyboard},\n    screen_narrator::InputType,\n    widgets::{self, Kind, Target},\n    window::PointerSample,\n};",
        "pad_menu remove unused Creative import",
    )
    src = replace_once(
        src,
        "    /// The wheel event being handled is a focus step past a list's edge: it\n    /// scrolls what the pointer is over, and changes no value.\n    step_scroll: bool,",
        "    /// The wheel event being handled is a focus step past a list's edge: it\n    /// scrolls what the pointer is over, and changes no value.\n    pub(in crate::game::client_side) step_scroll: bool,",
        "pad_menu::step_scroll visibility",
    )
    src = replace_once(
        src,
        "    /// The keyboard drives the focus (`key_focus`: Tab, the arrows, Enter):\n    /// focus mode whatever the screen, the OS pointer shown.\n    pub(in crate::game) keyboard: bool,\n    /// The focused slider's arrows change its value (`canChangeValue`).\n    slider_edit: bool,\n    /// The slider A took hold of for left and right to move, and the screen it's on.\n    pub(in crate::game) slider_hold: Option<(u64, Rect)>,\n    /// What the last click landed on: vanilla focuses it, so the next Tab\n    /// or arrow goes on from there (`ContainerEventHandler.mouseClicked`).\n    pub(in crate::game) origin: Option<Rect>,\n    /// A shortcut put the focus here: not where the screen reopens.\n    shortcut_focus: Option<Rect>,\n    /// A pointer event the pad or the keyboard sends is being handled.\n    pub synthetic: bool,\n    /// The real mouse's last sample, independent of the keyboard's virtual pointer.\n    real_pointer: Option<PointerSample>,\n    /// The screen the keyboard's focus is on (`Game::key_screen`), and the\n    /// frame drawn when another one opened: the focus starts again on the\n    /// new screen's first drawn frame.\n    key_screen: u64,\n    key_restart: Option<u64>,",
        "    /// The slider A took hold of for left and right to move, and the screen it's on.\n    pub(in crate::game) slider_hold: Option<(u64, Rect)>,\n    /// A shortcut put the focus here: not where the screen reopens.\n    shortcut_focus: Option<Rect>,\n    /// A pointer event the pad sends is being handled.\n    pub synthetic: bool,",
        "pad_menu::MenuCursor fields",
    )
    src = replace_once(
        src,
        "    /// `Screen.clearFocus`: nothing is focused any more, and no click focus\n    /// is kept for the next Tab (`ComponentPath.applyFocus(false)`).\n    fn clear_focus(&mut self) {\n        self.focus = None;\n        self.origin = None;\n        self.slider_edit = false;\n        self.pending = None;\n        self.armed = None;\n    }",
        "    /// Clear controller menu focus state (`Screen.clearFocus`).\n    pub(in crate::game::client_side) fn clear_focus(&mut self) {\n        self.focus = None;\n        self.pending = None;\n        self.armed = None;\n    }",
        "pad_menu::MenuCursor::clear_focus",
    )
    src = replace_once(
        src,
        "    pub(in crate::game::client_side) fn pad_focus_mode(&self) -> bool {\n        self.client.pad.0.menu.keyboard || self.pad_navigation_mode()\n    }\n\n    /// Where focus can land: buttons drawn last frame, every registered\n    /// target (sliders, fields, rows, keyboard keys), and the slots\n    /// and tabs of inventories (GUI pixels), on screen. The keyboard's\n    /// focus skips what vanilla's keyboard can't reach (`key_targets`).\n    pub fn pad_targets(&self) -> Vec<Target> {\n        if self.client.pad.0.menu.keyboard {\n            self.key_targets()\n        } else {\n            self.pad_visible_targets()\n        }\n    }",
        "    pub(in crate::game::client_side) fn pad_focus_mode(&self) -> bool {\n        self.pad_navigation_mode()\n    }\n\n    /// Where focus can land: buttons drawn last frame, every registered\n    /// target (sliders, fields, rows, keyboard keys), and the slots\n    /// and tabs of inventories (GUI pixels), on screen. When keyboard focus is\n    /// active, returns keyboard-reachable targets (`key_targets`).\n    pub fn pad_targets(&self) -> Vec<Target> {\n        if self.client.menu_focus.active {\n            self.key_targets()\n        } else {\n            self.visible_focus_targets()\n        }\n    }\n\n    /// Controller-owned focus target, if in focus navigation mode.\n    pub(in crate::game::client_side) fn pad_only_focus(&self) -> Option<Target> {\n        self.client\n            .pad\n            .0\n            .menu\n            .focus\n            .filter(|_| self.pad_navigation_mode())\n    }\n\n    /// Clear controller focus when keyboard focus takes over.\n    pub(in crate::game::client_side) fn clear_pad_focus_for_keyboard(&mut self) {\n        self.client.pad.0.menu.clear_focus();\n        self.client.pad.0.menu.pos = None;\n        self.client.pad.0.menu.nudge = None;\n    }\n\n    /// Hand active keyboard focus over to the controller when a pad input acts.\n    fn pad_take_focus_from_keyboard(&mut self) {\n        if let Some((focus, pointer)) = self.client.menu_focus.take_for_other_device()\n            && self.pad_navigation_mode()\n        {\n            if let Some(focus) = focus {\n                self.client.pad.0.menu.focus = Some(focus);\n            }\n            if pointer.is_some() {\n                self.client.pad.0.menu.pos = pointer;\n            }\n        }\n    }",
        "pad_menu::pad_focus_mode+handover",
    )
    src = replace_once(
        src,
        "    fn pad_first_target(&self, targets: &[Target]) -> Option<Target> {\n        if self.client.pad.0.menu.keyboard {\n            // Screen.setInitialFocus: a forward Tab from nothing.\n            return key_focus::tab_step(targets, None, true).map(|i| targets[i]);\n        }\n        if self.prompt_open() {",
        "    fn pad_first_target(&self, targets: &[Target]) -> Option<Target> {\n        if self.prompt_open() {",
        "pad_menu::pad_first_target",
    )
    src = replace_once(
        src,
        "    /// The event being handled is one the pad or the keyboard's focus made\n    /// up (`pad_synthetic_event`), not the window's. A controller's click or\n    /// a focused widget's is not the mouse, so the native mods' mouse hooks\n    /// skip it.\n    pub fn pad_synthetic_input(&self) -> bool {\n        self.client.pad.0.menu.synthetic\n    }\n\n    fn pad_click_at(&mut self, event_loop: &dyn EventLoopCtl, at: (f32, f32), right: bool) {\n        self.pad_pointer_to(event_loop, at);\n        self.pad_pointer_button(event_loop, right, true);\n        self.pad_pointer_button(event_loop, right, false);\n    }\n\n    /// The wheel event being handled only scrolls (`MenuCursor::stick_scroll`).\n    pub(in crate::game::client_side) fn pad_stick_scroll(&self) -> bool {\n        self.client.pad.0.menu.stick_scroll || self.client.pad.0.menu.step_scroll\n    }\n\n    /// It came from a focus step, so the pointer still decides what scrolls.\n    pub(in crate::game::client_side) fn pad_step_scroll(&self) -> bool {\n        self.client.pad.0.menu.step_scroll\n    }",
        "    fn pad_click_at(&mut self, event_loop: &dyn EventLoopCtl, at: (f32, f32), right: bool) {\n        self.pad_pointer_to(event_loop, at);\n        self.pad_pointer_button(event_loop, right, true);\n        self.pad_pointer_button(event_loop, right, false);\n    }\n\n    /// The wheel event being handled only scrolls (`MenuCursor::stick_scroll`).\n    pub(in crate::game::client_side) fn pad_stick_scroll(&self) -> bool {\n        self.client.pad.0.menu.stick_scroll || self.pad_step_scroll()\n    }",
        "pad_menu::pad_stick_scroll",
    )
    src = replace_once(
        src,
        "        // The pad takes the focus back from the keyboard.\n        self.client.pad.0.menu.keyboard = false;",
        "        // The pad takes the focus back from the keyboard.\n        self.pad_take_focus_from_keyboard();",
        "pad_menu::pad_menu_button handover",
    )
    src = src.replace("self.pad_with_modifier(", "self.with_synthetic_modifier(")
    src = replace_once(
        src,
        "    fn pad_holding_slider(&self) -> bool {\n        let menu = &self.client.pad.0.menu;\n        !menu.keyboard\n            && self.pad_focus_mode()",
        "    fn pad_holding_slider(&self) -> bool {\n        let menu = &self.client.pad.0.menu;\n        !self.client.menu_focus.active\n            && self.pad_focus_mode()",
        "pad_menu::pad_holding_slider",
    )
    src = replace_once(
        src,
        "    /// `AbstractSelectionList.setSelected`: a settings row the focus lands on, or presses, while\n    /// its list hides part of it scrolls all into view first. Where it is now.\n    fn pad_reveal(&mut self, target: Target) -> Target {\n        if self.client.screen != Screen::Options || matches!(target.kind, Kind::Mounted { .. }) {\n            return target;\n        }\n        let size = self.gui_size();\n        let mut moved = target;\n        if let Some(dy) =\n            self.client\n                .chat_ui\n                .options\n                .reveal(&self.client.settings, size, target.rect)\n        {\n            moved.rect[1] += dy;\n            self.client.pad.0.menu.revealed = Some(widgets::generation());\n        }\n        moved\n    }",
        "    /// `AbstractSelectionList.setSelected`: a settings row the focus lands on, or presses, while\n    /// its list hides part of it scrolls all into view first. Where it is now.\n    fn pad_reveal(&mut self, target: Target) -> Target {\n        let (moved, scrolled) = self.reveal_options_target(target);\n        if scrolled {\n            self.client.pad.0.menu.revealed = Some(widgets::generation());\n        }\n        moved\n    }",
        "pad_menu::pad_reveal delegate",
    )
    src = replace_once(
        src,
        "        if self.client.pad.0.menu.keyboard {\n            // The key itself was narrated (`narrate_input`).\n            self.key_focus_landed(event_loop, left, target);\n            return;\n        }\n        if left.is_none_or(|l| !l.same_focus_target(target)) {",
        "        if left.is_none_or(|l| !l.same_focus_target(target)) {",
        "pad_menu::pad_focus_on remove keyboard branch",
    )
    src = replace_once(
        src,
        "    /// The controller's focus ring in focus mode, for the screen's narration:\n    /// the focused widget.\n    pub(in crate::game::client_side) fn pad_focus_rect(&self) -> Option<[f32; 4]> {\n        let focus = self\n            .client\n            .pad\n            .0\n            .menu\n            .focus\n            .filter(|_| self.pad_in_menu() && self.pad_focus_mode());\n        focus.map(|t| t.rect)\n    }",
        "    /// The controller's focus ring in focus mode, for the screen's narration:\n    /// the focused widget.\n    pub(in crate::game::client_side) fn pad_only_focus_rect(&self) -> Option<[f32; 4]> {\n        self.pad_only_focus()\n            .filter(|_| self.pad_in_menu())\n            .map(|t| t.rect)\n    }",
        "pad_menu::pad_only_focus_rect",
    )
    src = replace_once(
        src,
        "        self.key_focus_frame();\n        let in_menu = self.pad_in_menu()\n            && (self.client.settings.controller.enabled || self.client.pad.0.menu.keyboard);\n        if !in_menu {\n            let menu = &mut self.client.pad.0.menu;\n            menu.keyboard = false;\n            menu.slider_edit = false;\n            menu.open_polls = 0;",
        "        let in_menu = self.pad_in_menu() && self.client.settings.controller.enabled;\n        if !in_menu {\n            let menu = &mut self.client.pad.0.menu;\n            menu.open_polls = 0;",
        "pad_menu::pad_menu_frame in_menu",
    )
    src = replace_once(
        src,
        "        // A real mouse move hands the pointer back. The keyboard's focus\n        // stays where the next Tab or arrow goes on from.\n        if let Some(at) = self.client.pad.0.menu.pos\n            && ((at.0 - self.client.cursor.0).abs() > 0.5\n                || (at.1 - self.client.cursor.1).abs() > 0.5)\n        {\n            self.client.pad.0.menu.pos = None;\n            let focus = self.client.pad.0.menu.focus.take();\n            if std::mem::take(&mut self.client.pad.0.menu.keyboard) {\n                self.client.pad.0.menu.origin = focus.map(|t| t.rect);\n            }\n            self.pad_yield_input(event_loop);\n        }",
        "        // A real mouse move hands the pointer back.\n        if let Some(at) = self.client.pad.0.menu.pos\n            && ((at.0 - self.client.cursor.0).abs() > 0.5\n                || (at.1 - self.client.cursor.1).abs() > 0.5)\n        {\n            self.client.pad.0.menu.pos = None;\n            self.client.pad.0.menu.focus = None;\n            self.pad_yield_input(event_loop);\n        }",
        "pad_menu::pad_menu_frame mouse takeover",
    )
    src = replace_once(
        src,
        "        if !self.client.pad.0.in_use && !self.client.pad.0.menu.keyboard {\n            self.pad_show_os_pointer(true);\n            return;\n        }\n        let focus_mode = self.pad_focus_mode();\n        let targets = if focus_mode {\n            self.pad_targets()\n        } else {\n            Vec::new()\n        };\n        if !self.context_menu_pad_active() {\n            self.pad_menu_frame_as::<false>(event_loop, now, seconds, focus_mode, &targets);\n        } else {\n            self.pad_menu_frame_as::<true>(event_loop, now, seconds, focus_mode, &targets);\n        }\n        // Vanilla's keyboard focus leaves the mouse pointer alone.\n        self.pad_show_os_pointer(\n            self.client.pad.0.menu.pos.is_none() || self.client.pad.0.menu.keyboard,\n        );",
        "        if !self.client.pad.0.in_use {\n            self.pad_show_os_pointer(true);\n            return;\n        }\n        let focus_mode = self.pad_focus_mode();\n        let targets = if focus_mode {\n            self.visible_focus_targets()\n        } else {\n            Vec::new()\n        };\n        if !self.context_menu_pad_active() {\n            self.pad_menu_frame_as::<false>(event_loop, now, seconds, focus_mode, &targets);\n        } else {\n            self.pad_menu_frame_as::<true>(event_loop, now, seconds, focus_mode, &targets);\n        }\n        self.pad_show_os_pointer(self.client.pad.0.menu.pos.is_none());",
        "pad_menu::pad_menu_frame os pointer",
    )
    src = replace_once(
        src,
        "        if focusing\n            && !context_menu\n            && !resizing\n            && !restarting\n            && !self.key_focus_restart(event_loop, targets)\n        {\n            self.pad_follow_focus(event_loop, targets);\n        }",
        "        if focusing && !context_menu && !resizing && !restarting {\n            self.pad_follow_focus(event_loop, targets);\n        }",
        "pad_menu::pad_menu_frame_as follow",
    )
    src = replace_once(
        src,
        "                self.client.pad.0.menu.stick = dir;\n                if let Some(button) = dir {\n                    if self.client.pad.0.menu.pos.is_none()",
        "                self.client.pad.0.menu.stick = dir;\n                if let Some(button) = dir {\n                    self.pad_take_focus_from_keyboard();\n                    if self.client.pad.0.menu.pos.is_none()",
        "pad_menu::stick step handover",
    )
    src = replace_once(
        src,
        "            let (dx, dy) = gamepad::cursor_delta(state.left, move_deadzone, speed);\n            if dx != 0.0 || dy != 0.0 {\n                self.client.pad.0.menu.glide = None;",
        "            let (dx, dy) = gamepad::cursor_delta(state.left, move_deadzone, speed);\n            if dx != 0.0 || dy != 0.0 {\n                self.pad_take_focus_from_keyboard();\n                self.client.pad.0.menu.glide = None;",
        "pad_menu::stick pointer handover",
    )
    src = replace_once(
        src,
        "    fn pad_prompt_frame(&mut self, targets: &[Target]) -> bool {\n        let prompt = self.pad_prompt_key();\n        if prompt != self.client.pad.0.menu.prompt {\n            let pointer_screen = self.pad_pointer_screen();\n            let (screen, cursor) = (self.client.screen, self.client.cursor);\n            let menu = &mut self.client.pad.0.menu;\n            let opened = menu.prompt.is_none();\n            menu.prompt = prompt;\n            if menu.osk.take().is_some() && opened {\n                menu.osk_dismissed = false;\n            }\n            if menu.keyboard {\n                menu.prompt_crosshair = None;\n            } else {\n                if opened && pointer_screen && menu.pos.is_some() && menu.prompt_crosshair.is_none()\n                {\n                    let at = menu.glide.map_or(cursor, |(_, to, _)| to);\n                    menu.prompt_crosshair = Some((screen, at));\n                }\n                menu.focus = None;\n                menu.armed = None;\n                menu.pending = None;\n                menu.nudge = None;\n                menu.stick_scrolled = None;\n                menu.prompt_restart = Some(widgets::generation());\n            }\n        }",
        "    fn pad_prompt_frame(&mut self, targets: &[Target]) -> bool {\n        let prompt = self.prompt_key();\n        if prompt != self.client.pad.0.menu.prompt {\n            let pointer_screen = self.pad_pointer_screen();\n            let (screen, cursor) = (self.client.screen, self.client.cursor);\n            let menu = &mut self.client.pad.0.menu;\n            let opened = menu.prompt.is_none();\n            menu.prompt = prompt;\n            if menu.osk.take().is_some() && opened {\n                menu.osk_dismissed = false;\n            }\n            if opened && pointer_screen && menu.pos.is_some() && menu.prompt_crosshair.is_none() {\n                let at = menu.glide.map_or(cursor, |(_, to, _)| to);\n                menu.prompt_crosshair = Some((screen, at));\n            }\n            menu.focus = None;\n            menu.armed = None;\n            menu.pending = None;\n            menu.nudge = None;\n            menu.stick_scrolled = None;\n            menu.prompt_restart = Some(widgets::generation());\n        }",
        "pad_menu::pad_prompt_frame",
    )
    src = replace_once(
        src,
        "    /// The focused widget where its name says it is now, on the screen and from the focus the\n    /// name was read from. The keyboard's focus keeps to the rectangles it always followed.\n    fn pad_named_focus(&self, focus: Target, rects: &[Rect]) -> Option<usize> {\n        let named = self.client.pad.0.menu.focus_name.as_ref().filter(|n| {\n            !self.client.pad.0.menu.keyboard\n                && n.rect == focus.rect\n                && n.screen == self.key_screen()\n        })?;\n        named_target(&named.name, &widgets::last_labelled(), rects)\n    }",
        "    /// The focused widget where its name says it is now, on the screen and from the focus the\n    /// name was read from.\n    fn pad_named_focus(&self, focus: Target, rects: &[Rect]) -> Option<usize> {\n        let named = self\n            .client\n            .pad\n            .0\n            .menu\n            .focus_name\n            .as_ref()\n            .filter(|n| n.rect == focus.rect && n.screen == self.key_screen())?;\n        named_target(&named.name, &widgets::last_labelled(), rects)\n    }",
        "pad_menu::pad_named_focus",
    )
    src = replace_once(
        src,
        "                    // The widget went away on this screen (a Reset or an Undo took itself away\n                    // when pressed): what's beside it. Two frames on, as the first may have been\n                    // drawn before the screen changed.\n                    let next_to = (!self.client.pad.0.menu.keyboard\n                        && widgets::generation() > self.client.pad.0.menu.left_screen + 1)\n                        .then(|| beside(focus.rect, &rects))\n                        .flatten();\n                    // Else a page changed: start again.\n                    let first = match next_to {\n                        Some(i) => Some(targets[i]),\n                        None => self.pad_first_target(targets),\n                    };\n                    if self.client.pad.0.menu.keyboard\n                        && let Some(first) = first\n                    {\n                        // Screen.setInitialFocus after a keyboard press.\n                        self.pad_focus_on(event_loop, first);\n                    } else {\n                        self.client.pad.0.menu.focus = first;\n                    }",
        "                    // The widget went away on this screen (a Reset or an Undo took itself away\n                    // when pressed): what's beside it. Two frames on, as the first may have been\n                    // drawn before the screen changed.\n                    let next_to = (widgets::generation() > self.client.pad.0.menu.left_screen + 1)\n                        .then(|| beside(focus.rect, &rects))\n                        .flatten();\n                    // Else a page changed: start again.\n                    let first = match next_to {\n                        Some(i) => Some(targets[i]),\n                        None => self.pad_first_target(targets),\n                    };\n                    self.client.pad.0.menu.focus = first;",
        "pad_menu::pad_follow_focus next_to",
    )
    src = replace_once(
        src,
        "        // Includes focus restored or followed directly above, not only explicit\n        // pad_focus_on landings. The pad now owns the screen's focus mark.\n        if !self.client.pad.0.menu.keyboard\n            && let Some(title) = self.client.title.0.as_mut()\n        {\n            title.missing_mods_pad_focus();\n        }\n        if self.client.pad.0.menu.pos.is_none() || self.client.pad.0.menu.held.iter().any(|h| *h) {\n            return;\n        }\n        let at = match self.client.pad.0.menu.nudge {\n            Some((rect, x)) if rect == focus.rect => (x, focus.center().1),\n            _ => focus.center(),\n        };\n        // A text field the keyboard focused keeps the pointer where its\n        // click put the caret.\n        let [x, y, w, h] = focus.rect;\n        let inside = (x..x + w).contains(&self.client.cursor.0)\n            && (y..y + h).contains(&self.client.cursor.1);\n        if self.client.pad.0.menu.keyboard\n            && matches!(focus.kind, Kind::Field | Kind::Mounted { field: true, .. })\n            && inside\n        {\n            return;\n        }",
        "        // Includes focus restored or followed directly above, not only explicit\n        // pad_focus_on landings. The pad now owns the screen's focus mark.\n        if let Some(title) = self.client.title.0.as_mut() {\n            title.missing_mods_pad_focus();\n        }\n        if self.client.pad.0.menu.pos.is_none() || self.client.pad.0.menu.held.iter().any(|h| *h) {\n            return;\n        }\n        let at = match self.client.pad.0.menu.nudge {\n            Some((rect, x)) if rect == focus.rect => (x, focus.center().1),\n            _ => focus.center(),\n        };",
        "pad_menu::pad_follow_focus tail",
    )
    src = replace_once(
        src,
        '        let target = |t: &Target| serde_json::json!({ "rect": t.rect, "kind": kind(t.kind) });\n        serde_json::json!({\n            "mode": if self.pad_focus_mode() { "focus" } else { "pointer" },\n            "focus": self.client.pad.0.menu.focus.as_ref().map(target),\n            "holding_slider": self.pad_holding_slider(),\n            "pointer": self.client.pad.0.menu.pos.map(|_| self.client.cursor),',
        '        let target = |t: &Target| serde_json::json!({ "rect": t.rect, "kind": kind(t.kind) });\n        let keyboard = self.client.menu_focus.active;\n        let focus = if keyboard {\n            self.client.menu_focus.focus\n        } else {\n            self.client.pad.0.menu.focus\n        };\n        let pointer = if keyboard {\n            self.client.menu_focus.pointer\n        } else {\n            self.client.pad.0.menu.pos\n        };\n        serde_json::json!({\n            "mode": if keyboard || self.pad_focus_mode() { "focus" } else { "pointer" },\n            "focus": focus.as_ref().map(target),\n            "holding_slider": self.pad_holding_slider(),\n            "pointer": pointer.map(|_| self.client.cursor),',
        "pad_menu::pad_menu_status",
    )
    src = replace_once(
        src,
        "    // ---- the keyboard: vanilla's focus navigation (`key_focus`) ----\n\n    pub(in crate::game::client_side) fn pad_cancel_menu",
        "    pub(in crate::game::client_side) fn pad_cancel_menu",
        "pad_menu::remove stale section header",
    )
    src = replace_once(
        src,
        "    pub(in crate::game::client_side) fn draw_pad_cursor(&self, batch: &mut HudBatch) {\n        widgets::set_action_glyphs(self.pad_action_glyphs_on());\n        widgets::set_action_screen(self.key_screen());\n        if !self.pad_in_menu() {\n            return;\n        }",
        "    pub(in crate::game::client_side) fn draw_pad_cursor(&self, batch: &mut HudBatch) {\n        widgets::set_action_glyphs(self.pad_action_glyphs_on());\n        if !self.pad_in_menu() {\n            return;\n        }",
        "pad_menu::draw_pad_cursor action_screen",
    )
    src = replace_once(
        src,
        "        if !self.client.pad.0.in_use && !self.client.pad.0.menu.keyboard {\n            return;\n        }",
        "        if !self.client.pad.0.in_use {\n            return;\n        }",
        "pad_menu::draw_pad_cursor in_use",
    )
    src = replace_once(
        src,
        "    #[test]\n    fn clear_focus_leaves_nothing_focused() {\n        let mut menu = MenuCursor {\n            focus: Some(Target {\n                rect: [229.0, 98.0, 20.0, 18.0],\n                kind: Kind::Button,\n            }),\n            origin: Some([229.0, 98.0, 20.0, 18.0]),\n            slider_edit: true,\n            ..MenuCursor::default()\n        };\n        menu.clear_focus();\n        assert!(menu.focus.is_none());\n        assert!(menu.origin.is_none());\n        assert!(!menu.slider_edit);\n    }",
        "    #[test]\n    fn clear_focus_leaves_nothing_focused() {\n        let target = Target {\n            rect: [229.0, 98.0, 20.0, 18.0],\n            kind: Kind::Button,\n        };\n        let mut menu = MenuCursor {\n            focus: Some(target),\n            armed: Some(target),\n            ..MenuCursor::default()\n        };\n        menu.clear_focus();\n        assert!(menu.focus.is_none());\n        assert!(menu.armed.is_none());\n    }",
        "pad_menu::tests::clear_focus",
    )
    write("crates/sunrise-client-gameplay/src/game/interface/pad_menu.rs", src)


def wire_gameplay_and_tests() -> None:
    # 1. client_side.rs: declare menu_focus module and ClientState::menu_focus field.
    cs = read("crates/sunrise-client-gameplay/src/game/client_side.rs")
    cs = replace_once(
        cs,
        "#[cfg(any(test, feature = \"client\"))]\n#[path = \"interface/key_focus.rs\"]\npub(in crate::game) mod key_focus;",
        "#[cfg(any(test, feature = \"client\"))]\n#[path = \"interface/key_focus.rs\"]\npub(in crate::game) mod key_focus;\n\n#[cfg(feature = \"client\")]\n#[path = \"interface/menu_focus.rs\"]\npub(in crate::game) mod menu_focus;",
        "client_side::mod menu_focus",
    )
    cs = replace_once(
        cs,
        "    pub(in crate::game::client_side) focus_screen: u64,",
        "    pub(in crate::game::client_side) focus_screen: u64,\n    /// Vanilla keyboard focus navigation state (`menu_focus`), independent of controllers.\n    pub menu_focus: menu_focus::MenuFocus,",
        "client_side::ClientState::menu_focus field",
    )
    cs = replace_once(
        cs,
        "            focus_screen: 0,",
        "            focus_screen: 0,\n            menu_focus: Default::default(),",
        "client_side::ClientState::build menu_focus init",
    )
    write("crates/sunrise-client-gameplay/src/game/client_side.rs", cs)

    # 2. window_handler.rs: run menu_focus_frame independently before poll_pads.
    wh = read("crates/sunrise-client-gameplay/src/game/runtime/window_handler.rs")
    wh = replace_once(
        wh,
        '        sunrise_level::spans::time("pads", || self.poll_pads(event_loop));',
        '        sunrise_level::spans::time("menu_focus", || self.menu_focus_frame(event_loop));\n        sunrise_level::spans::time("pads", || self.poll_pads(event_loop));',
        "window_handler::menu_focus_frame",
    )
    write("crates/sunrise-client-gameplay/src/game/runtime/window_handler.rs", wh)

    # 3. game_client.rs: draw_menu_focus before draw_pad_over_hud; use pad_synthetic_input().
    gc = read("crates/sunrise-client-gameplay/src/game/game_client.rs")
    gc = replace_once(
        gc,
        "        self.draw_pad_over_hud(&mut batch);",
        "        self.draw_menu_focus(&mut batch);\n        self.draw_pad_over_hud(&mut batch);",
        "game_client::draw_menu_focus",
    )
    gc = replace_once(
        gc,
        "        if pressed && !input.repeat && !self.client.pad.0.menu.synthetic {",
        "        if pressed && !input.repeat && !self.pad_synthetic_input() {",
        "game_client::dispatch_window_key synthetic",
    )
    gc = replace_once(
        gc,
        "        ) && !self.client.pad.0.menu.synthetic\n        {\n            self.pad_radial_cancel();",
        "        ) && !self.pad_synthetic_input()\n        {\n            self.pad_radial_cancel();",
        "game_client::prepare_window_event synthetic",
    )
    write("crates/sunrise-client-gameplay/src/game/game_client.rs", gc)

    # 4. pad/mod.rs: update comment when controllers disabled (keyboard focus is now independent).
    pm = read("crates/sunrise-client-gameplay/src/game/interface/pad/mod.rs")
    pm = replace_once(
        pm,
        "            // The keyboard's menu focus follows its widget all the same.\n            self.pad_menu_frame(event_loop);",
        "            // Clear controller menu state and restore the OS pointer.\n            self.pad_menu_frame(event_loop);",
        "pad/mod.rs disabled comment",
    )
    write("crates/sunrise-client-gameplay/src/game/interface/pad/mod.rs", pm)

    # 5. pad_actions.rs: check menu_focus.active instead of pad.0.menu.keyboard.
    pa = read("crates/sunrise-client-gameplay/src/game/interface/pad_actions.rs")
    pa = replace_once(
        pa,
        "            && !self.client.pad.0.menu.keyboard",
        "            && !self.client.menu_focus.active",
        "pad_actions::pad_action_glyphs_on",
    )
    write("crates/sunrise-client-gameplay/src/game/interface/pad_actions.rs", pa)

    # 6. play_input.rs: delegate input_made_pointer_event to pad_synthetic_input().
    pi = read("crates/sunrise-client-gameplay/src/game/interface/play_input.rs")
    pi = replace_once(
        pi,
        "    pub(in crate::game::client_side) fn input_made_pointer_event(&self) -> bool {\n        self.client.pad.0.menu.synthetic\n    }",
        "    pub(in crate::game::client_side) fn input_made_pointer_event(&self) -> bool {\n        self.pad_synthetic_input()\n    }",
        "play_input::input_made_pointer_event",
    )
    write("crates/sunrise-client-gameplay/src/game/interface/play_input.rs", pi)

    # 7. screen_widgets.rs: write click origin / active keyboard focus to menu_focus.
    sw = read("crates/sunrise-client-gameplay/src/game/interface/screen_widgets.rs")
    sw = replace_once(
        sw,
        "                self.client.pad.0.menu.origin = Some(t.rect);\n                if self.client.pad.0.menu.keyboard {\n                    self.client.pad.0.menu.focus = Some(t);\n                }",
        "                self.client.menu_focus.origin = Some(t.rect);\n                if self.client.menu_focus.active {\n                    self.client.menu_focus.focus = Some(t);\n                }",
        "screen_widgets::menu_focus sync",
    )
    write("crates/sunrise-client-gameplay/src/game/interface/screen_widgets.rs", sw)

    # 8. register_preset_editors.rs: read keyboard focus rect from menu_focus_rect().
    rpe = read("crates/sunrise-client/src/cut_layout/game/native_hooks/register_preset_editors.rs")
    rpe = replace_once(
        rpe,
        "                    assert_eq!(\n                        game.test_pad().menu.focus.map(|t| t.rect),\n                        Some(target.rect)\n                    );",
        "                    assert_eq!(game.menu_focus_rect(), Some(target.rect));",
        "register_preset_editors::menu_focus_rect",
    )
    write("crates/sunrise-client/src/cut_layout/game/native_hooks/register_preset_editors.rs", rpe)


def main() -> int:
    extract_focus_nav()
    extract_menu_focus()
    wire_gameplay_and_tests()
    print("Extracted focus_nav.rs and menu_focus.rs cleanly.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
