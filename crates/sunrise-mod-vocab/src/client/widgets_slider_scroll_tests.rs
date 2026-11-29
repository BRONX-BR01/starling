use super::widget_test_support::{FakeHost, Recorder};
use super::*;

#[test]
fn a_slider_snaps_clicks_and_left_right_keys_to_its_step() {
    let mut host = FakeHost::default();
    let mut slider = Slider::new(
        [0.0, 0.0, 100.0, 20.0],
        0.0,
        10.0,
        1.0,
        0.0,
        Text::literal("FOV"),
    );
    assert!(slider.mouse_clicked(&mut host, [54.0, 10.0], 0, 0, false));
    assert_eq!(slider.value(), 5.0);
    assert!(slider.key_pressed(&mut host, "key.keyboard.right", false, 0));
    assert_eq!(slider.value(), 6.0);
    assert!(slider.key_pressed(&mut host, "key.keyboard.left", false, 0));
    assert_eq!(slider.value(), 5.0);
    // Vanilla AbstractSliderButton does not consume Up/Down/Home/End.
    assert!(!slider.key_pressed(&mut host, "key.keyboard.up", false, 0));
    assert!(!slider.key_pressed(&mut host, "key.keyboard.down", false, 0));
    assert!(!slider.key_pressed(&mut host, "key.keyboard.home", false, 0));
    assert!(!slider.key_pressed(&mut host, "key.keyboard.end", false, 0));
    assert_eq!(slider.value(), 5.0);
    slider.set_value(10.0);
    assert!(slider.key_pressed(&mut host, "key.keyboard.right", false, 0));
    assert_eq!(slider.value(), 10.0, "steps clamp at the maximum");
}

#[test]
fn a_slider_drag_clamps_and_reports_each_change() {
    let mut host = FakeHost::default();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let mut slider = Slider::new(
        [0.0, 0.0, 100.0, 20.0],
        0.0,
        10.0,
        1.0,
        0.0,
        Text::literal("FOV"),
    )
    .on_change(move |value, _| log.lock().unwrap().push(value));
    assert!(slider.mouse_clicked(&mut host, [50.0, 10.0], 0, 0, false));
    assert!(slider.mouse_dragged(&mut host, [500.0, 10.0], 0, [496.0, 0.0], 0));
    assert_eq!(slider.value(), 10.0);
    assert!(slider.mouse_released(&mut host, [500.0, 10.0], 0, 0));
    assert!(!slider.mouse_dragged(&mut host, [20.0, 10.0], 0, [0.0, 0.0], 0));
    assert_eq!(*seen.lock().unwrap(), [5.0, 10.0]);
}

#[test]
fn a_slider_snaps_to_multiples_of_the_step_magnitude() {
    let mut offset = Slider::new(
        [0.0, 0.0, 100.0, 20.0],
        1.0,
        10.0,
        3.0,
        3.0,
        Text::literal("N"),
    );
    assert_eq!(offset.value(), 3.0);
    offset.set_value(4.0);
    assert_eq!(offset.value(), 3.0);
    offset.set_value(6.0);
    assert_eq!(offset.value(), 6.0);
    let negative = Slider::new(
        [0.0, 0.0, 100.0, 20.0],
        0.0,
        10.0,
        -2.0,
        3.0,
        Text::literal("N"),
    );
    assert_eq!(negative.value(), 4.0);
    let mut fractional = Slider::new(
        [0.0, 0.0, 100.0, 20.0],
        0.0,
        1.0,
        0.25,
        0.3,
        Text::literal("N"),
    );
    assert_eq!(fractional.value(), 0.25);
    fractional.set_value(0.4);
    assert_eq!(fractional.value(), 0.5);
}

#[test]
fn a_slider_edits_while_focused_and_keeps_a_cached_label() {
    let mut host = FakeHost::default();
    let mut slider = Slider::new(
        [0.0, 0.0, 100.0, 20.0],
        0.0,
        10.0,
        1.0,
        0.0,
        Text::literal("FOV"),
    )
    .label_format(|value| Text::literal(format!("{value} px")));
    assert_eq!(slider.message(), &Text::literal("0 px"));
    slider.set_focused(true);
    assert!(slider.key_pressed(&mut host, "key.keyboard.right", false, 0));
    assert_eq!(slider.value(), 1.0);
    assert_eq!(slider.message(), &Text::literal("1 px"));
    assert!(slider.key_pressed(&mut host, "key.keyboard.enter", false, 0));
    assert!(!slider.key_pressed(&mut host, "key.keyboard.right", false, 0));
    assert_eq!(slider.value(), 1.0);
}

#[test]
fn a_slider_draws_its_track_handle_and_label() {
    let host = FakeHost::default();
    let mut record = Recorder::default();
    let mut slider = Slider::new(
        [10.0, 10.0, 100.0, 20.0],
        0.0,
        10.0,
        1.0,
        5.0,
        Text::literal("FOV"),
    );
    slider.set_focused(true);
    slider.render(&host, &mut record, [0.0, 0.0], true, true, 0.0);
    assert_eq!(
        record.slices,
        [
            ("widget/slider".to_owned(), [10.0, 10.0, 100.0, 20.0]),
            (
                "widget/slider_handle_highlighted".to_owned(),
                [56.0, 10.0, 8.0, 20.0]
            ),
        ]
    );
    assert_eq!(record.labels.len(), 1);
    assert_eq!(
        record.labels[0].0,
        Text::translate(
            "options.generic_value",
            vec![Text::literal("FOV"), Text::literal("5")]
        )
    );
    assert_eq!(record.labels[0].1, [12.0, 10.0, 96.0, 20.0]);
}

#[test]
fn a_scroll_panel_clamps_wheel_and_non_finite_scroll_values() {
    let mut host = FakeHost::default();
    let mut panel = ScrollPanel::new([0.0, 0.0, 100.0, 100.0], 500.0);
    assert_eq!(panel.max_scroll(), 400.0);
    assert!(panel.mouse_scrolled(&mut host, [50.0, 50.0], [0.0, -3.0], 0));
    assert_eq!(panel.scroll(), 60.0);
    assert!(panel.mouse_scrolled(&mut host, [50.0, 50.0], [0.0, -100.0], 0));
    assert_eq!(panel.scroll(), 400.0);
    assert!(panel.mouse_scrolled(&mut host, [50.0, 50.0], [0.0, 100.0], 0));
    assert_eq!(panel.scroll(), 0.0);
    // +inf clamps to max_scroll, -inf / NaN clamp to 0.
    panel.set_scroll(f32::INFINITY);
    assert_eq!(panel.scroll(), 400.0);
    panel.set_scroll(f32::NEG_INFINITY);
    assert_eq!(panel.scroll(), 0.0);
    panel.set_scroll(f32::NAN);
    assert_eq!(panel.scroll(), 0.0);
    // Infinite content height in constructor collapses to 0.
    let bad = ScrollPanel::new([0.0, 0.0, 100.0, 100.0], f32::INFINITY);
    assert_eq!(bad.content_height(), 0.0);
    assert!(!panel.mouse_scrolled(&mut host, [500.0, 50.0], [0.0, -1.0], 0));
    assert!(!panel.mouse_scrolled(&mut host, [50.0, 50.0], [1.0, 0.0], 0));
}

#[test]
fn a_scroll_panel_thumb_drags_within_its_track() {
    let mut host = FakeHost::default();
    let mut panel = ScrollPanel::new([0.0, 0.0, 100.0, 100.0], 500.0);
    let thumb = panel.thumb().unwrap();
    assert!(panel.mouse_clicked(&mut host, [thumb[0] + 1.0, thumb[1] + 1.0], 0, 0, false));
    assert!(panel.mouse_dragged(&mut host, [thumb[0] + 1.0, 500.0], 0, [0.0, 500.0], 0));
    assert_eq!(panel.scroll(), 400.0);
    assert!(panel.mouse_released(&mut host, [thumb[0], 500.0], 0, 0));
    assert!(panel.thumb().is_some());
}

#[test]
fn a_short_scroll_panel_thumb_still_travels() {
    let mut host = FakeHost::default();
    let mut panel = ScrollPanel::new([0.0, 0.0, 100.0, 30.0], 500.0);
    let thumb = panel.thumb().unwrap();
    // Full track height 30 -> tallest = 30 - 8 = 22.
    assert_eq!(
        thumb[3], 22.0,
        "a short thumb leaves eight pixels of travel"
    );
    assert!(panel.mouse_clicked(&mut host, [thumb[0] + 1.0, thumb[1] + 1.0], 0, 0, false));
    assert!(panel.mouse_dragged(&mut host, [thumb[0] + 1.0, 500.0], 0, [0.0, 500.0], 0));
    assert_eq!(panel.scroll(), panel.max_scroll());
}

#[test]
fn a_scroll_panel_clips_and_offsets_its_content() {
    let host = FakeHost::default();
    let mut record = Recorder::default();
    let mut panel = ScrollPanel::new([10.0, 20.0, 100.0, 100.0], 500.0)
        .content(|draw, viewport| draw.fill(viewport, 0xFFFF_FFFF));
    panel.set_scroll(30.0);
    panel.render(&host, &mut record, [0.0, 0.0], false, false, 0.0);
    // Standalone ScrollPanel viewport excludes 6 px scrollbar -> width 94.
    assert_eq!(record.scissors, [[10.0, 20.0, 94.0, 100.0]]);
    assert_eq!(record.fills[1], ([10.0, -10.0, 94.0, 500.0], 0xFFFF_FFFF));
    assert_eq!(record.fills[0], ([10.0, 20.0, 100.0, 100.0], 0x8000_0000));
}
