use super::*;
use crate::{DrawContext, GuiClipRefusal, Host};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct FakeHost;
impl Host for FakeHost {}
crate::impl_host_areas!(FakeHost);
impl ClientHost for FakeHost {}
crate::impl_client_host_areas!(FakeHost);

#[derive(Default)]
struct Recorder {
    fills: Vec<([f32; 4], u32)>,
    slices: Vec<(String, [f32; 4])>,
    labels: Vec<(Text, [f32; 4])>,
    scissors: Vec<[f32; 4]>,
}

impl DrawContext for Recorder {
    fn fill(&mut self, rect: [f32; 4], argb: u32) {
        self.fills.push((rect, argb));
    }
    fn gui_nine_slice(&mut self, sprite: &str, rect: [f32; 4], _: u32) {
        self.slices.push((sprite.to_owned(), rect));
    }
    fn scrolling_text(
        &mut self,
        text: &Text,
        rect: [f32; 4],
        _: u32,
    ) -> Result<(), crate::TextFormError> {
        self.labels.push((text.clone(), rect));
        Ok(())
    }
    fn with_scissor(
        &mut self,
        rect: [f32; 4],
        draw: &mut dyn FnMut(&mut dyn DrawContext),
    ) -> Result<(), GuiClipRefusal> {
        self.scissors.push(rect);
        draw(self);
        Ok(())
    }
    fn draw_menu_background(&mut self, rect: [f32; 4], _: bool) {
        self.fills.push((rect, 0xFF11_1111));
    }
}

#[test]
fn container_list_clips_clicks_forwards_slider_drag_and_offsets_render() {
    let mut host = FakeHost;
    let last_val = Arc::new(AtomicUsize::new(0));
    let mut entries = Vec::new();
    for i in 0..8 {
        let sink = Arc::clone(&last_val);
        let slider = Slider::new(
            [0.0, 2.0, 150.0, 20.0],
            0.0,
            100.0,
            1.0,
            10.0 * i as f64,
            Text::literal(format!("Row {i}")),
        )
        .tooltip(WidgetTooltip::new(Text::literal(format!("Tip {i}"))))
        .on_change(move |v, _| {
            sink.store(v.round() as usize, Ordering::Relaxed);
        });
        entries.push(ContainerListEntry::single(slider));
    }
    let mut list = ContainerObjectSelectionList::new([10.0, 20.0, 200.0, 100.0], 25.0)
        .row_width(150.0)
        .entries(entries);
    assert!(list.max_scroll() > 0.0);

    // Click outside the viewport (above y=20) is ignored.
    assert!(!list.mouse_clicked(&mut host, [80.0, 10.0], 0, 0, false));

    // Click on the scrollbar column is consumed by the scrollbar, not a row.
    let track_x = 10.0 + 200.0 - 4.0;
    assert!(list.mouse_clicked(&mut host, [track_x, 90.0], 0, 0, false));
    assert!(list.mouse_released(&mut host, [track_x, 90.0], 0, 0));
    assert!(list.scroll() > 0.0);

    // Reset to top, scroll down by 25 px (one row), then click row 1's slider in the viewport.
    list.set_scroll(25.0);
    // Viewport x=[10..202], row_width=150 -> row_x = 10 + floor((192 - 150) / 2) = 31.
    // Row 1 top = viewport_y(20) + header_padding(4) + 25 - scroll(25) = 24; slider y=[26..46].
    assert!(list.mouse_clicked(&mut host, [31.0 + 75.0, 32.0], 0, 0, false));
    assert_eq!(list.focused_child(), Some((1, 0)));
    assert_eq!(last_val.load(Ordering::Relaxed), 50);

    // Dragging the slider updates it even past the right edge of the row.
    assert!(list.mouse_dragged(&mut host, [31.0 + 150.0, 32.0], 0, [75.0, 0.0], 0));
    assert_eq!(last_val.load(Ordering::Relaxed), 100);
    assert!(list.mouse_released(&mut host, [31.0 + 150.0, 32.0], 0, 0));

    // Rendering clips to viewport and translates visible rows into screen coordinates.
    let mut rec = Recorder::default();
    list.render(&host, &mut rec, [31.0 + 20.0, 32.0], true, true, 0.0);
    assert_eq!(rec.scissors[0], [10.0, 20.0, 192.0, 100.0]);
    assert!(
        rec.slices.iter().any(|(s, r)| s == "widget/slider"
            && (r[0] - 31.0).abs() < 0.01
            && (r[1] - 26.0).abs() < 0.01),
        "expected row 1 slider translated to (31, 26), got {:?}",
        rec.slices
    );
    // Hovered child tooltip is forwarded.
    assert_eq!(
        ScreenWidget::tooltip(&list).map(|t| t.message),
        Some(Text::literal("Tip 1"))
    );
}

#[test]
fn container_list_tab_and_arrow_traversal_scrolls_and_exits_at_bounds() {
    let mut host = FakeHost;
    let mut entries = Vec::new();
    for i in 0..6 {
        let left = Slider::new(
            [0.0, 2.0, 70.0, 20.0],
            0.0,
            10.0,
            1.0,
            0.0,
            Text::literal(format!("L{i}")),
        );
        let right = Slider::new(
            [80.0, 2.0, 70.0, 20.0],
            0.0,
            10.0,
            1.0,
            0.0,
            Text::literal(format!("R{i}")),
        )
        .active(i != 1); // inactive child must be skipped
        entries.push(ContainerListEntry::pair(left, right));
    }
    let mut list =
        ContainerObjectSelectionList::new([0.0, 0.0, 200.0, 60.0], 25.0).entries(entries);

    // Focus entering the list focuses (0, 0).
    list.set_focused(true);
    assert_eq!(list.focused_child(), Some((0, 0)));

    // Tab advances through active children, skipping inactive (1, 1).
    assert!(list.key_pressed(&mut host, "key.keyboard.tab", false, 0));
    assert_eq!(list.focused_child(), Some((0, 1)));
    assert!(list.key_pressed(&mut host, "key.keyboard.tab", false, 0));
    assert_eq!(list.focused_child(), Some((1, 0)));
    assert!(list.key_pressed(&mut host, "key.keyboard.tab", false, 0));
    assert_eq!(list.focused_child(), Some((2, 0)));

    // Stepping down to the bottom row scrolls it into view.
    for _ in 0..7 {
        assert!(list.key_pressed(&mut host, "key.keyboard.tab", false, 0));
    }
    assert_eq!(list.focused_child(), Some((5, 1)));
    assert!(list.scroll() > 0.0);

    // One more Tab past the last child clears child focus and returns false so the screen takes over.
    assert!(!list.key_pressed(&mut host, "key.keyboard.tab", false, 0));
    assert_eq!(list.focused_child(), None);

    // Shift+Tab from cleared focus enters from the end.
    assert!(list.key_pressed(&mut host, "key.keyboard.tab", false, 1));
    assert_eq!(list.focused_child(), Some((5, 1)));
}
