use super::*;
use crate::prelude::*;
use crate::text::TextContent;
use crate::{DrawContext, GuiClipRefusal, Host, TextFormError};
use std::cell::Cell;

/// A client host with nothing but the clock the widgets may read.
#[derive(Default)]
struct Fake {
    now: Cell<u64>,
}
impl Host for Fake {}
crate::impl_host_areas!(Fake);
impl ClientHost for Fake {}
crate::impl_client_host_areas!(Fake, except(client_input, effects));
impl ClientInputClientHost for Fake {
    fn millis(&self) -> u64 {
        self.now.get()
    }
}
impl EffectsClientHost for Fake {}

/// What the widgets drew and the colours they used.
#[derive(Default)]
struct Recorder {
    fills: Vec<([f32; 4], u32)>,
    slices: Vec<(String, [f32; 4])>,
    sprites: Vec<(String, [f32; 4])>,
    inscribed: Vec<(String, [f32; 4])>,
    whole: Vec<(String, [f32; 4], Option<u32>)>,
    labels: Vec<(Text, [f32; 4], u32)>,
    scissors: Vec<[f32; 4]>,
}

impl DrawContext for Recorder {
    fn fill(&mut self, rect: [f32; 4], argb: u32) {
        self.fills.push((rect, argb));
    }
    fn gui_nine_slice(&mut self, sprite: &str, rect: [f32; 4], _: u32) {
        self.slices.push((sprite.to_owned(), rect));
    }
    fn sprite(&mut self, name: &str, _: [f32; 4], dst: [f32; 4], _: Option<u32>) -> bool {
        self.sprites.push((name.to_owned(), dst));
        true
    }
    fn sprite_inscribed(&mut self, name: &str, rect: [f32; 4]) -> bool {
        self.inscribed.push((name.to_owned(), rect));
        true
    }
    fn sprite_whole(&mut self, name: &str, dst: [f32; 4], tint: Option<u32>) -> bool {
        self.whole.push((name.to_owned(), dst, tint));
        true
    }
    fn scrolling_text(
        &mut self,
        text: &Text,
        rect: [f32; 4],
        argb: u32,
    ) -> Result<(), TextFormError> {
        self.labels.push((text.clone(), rect, argb));
        Ok(())
    }
    fn text_width(&self, text: &str) -> f32 {
        text.chars().count() as f32 * 5.0
    }
    fn wrap_text(&self, text: &Text, width: f32) -> Result<Vec<Text>, TextFormError> {
        let mut lines = Vec::new();
        let mut line = String::new();
        let TextContent::Literal(source) = &text.content else {
            return Ok(vec![text.clone()]);
        };
        for word in source.split_whitespace() {
            let candidate = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if self.text_width(&candidate) > width && !line.is_empty() {
                lines.push(Text::literal(line));
                line = word.to_owned();
            } else {
                line = candidate;
            }
        }
        if !line.is_empty() {
            lines.push(Text::literal(line));
        }
        Ok(lines)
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
}

#[test]
fn a_checkbox_toggles_from_a_click_and_a_key_and_draws_its_state() {
    let mut host = Fake::default();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let mut boxed = Checkbox::new([0.0, 0.0, 100.0, 17.0], Text::literal("Erase"), false)
        .on_change(move |checked, _| log.lock().unwrap().push(checked));
    assert!(!boxed.checked());
    assert!(boxed.mouse_clicked(&mut host, [50.0, 8.0], 0, 0, false));
    assert!(boxed.checked());
    assert!(!boxed.mouse_clicked(&mut host, [500.0, 8.0], 0, 0, false));
    assert!(boxed.key_pressed(&mut host, "key.keyboard.space", false, 0));
    assert!(!boxed.checked());
    assert_eq!(*seen.lock().unwrap(), [true, false]);
    // `set_checked` edits silently.
    assert!(boxed.set_checked(true));
    assert!(!boxed.set_checked(true));
    assert_eq!(*seen.lock().unwrap(), [true, false]);

    let host = Fake::default();
    let mut record = Recorder::default();
    boxed.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.sprites[0].0, "widget/checkbox_selected");
    assert_eq!(record.sprites[0].1, [0.0, 0.0, 17.0, 17.0]);
    assert_eq!(record.labels[0].2, 0xFFE0_E0E0, "ARGB label colour kept");
    assert_eq!(record.labels[0].1, [21.0, 0.0, 79.0, 17.0]);
}

#[test]
fn a_cycle_button_steps_and_wraps_with_clicks_and_keys() {
    let mut host = Fake::default();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let mut cycle = CycleButton::new(
        [0.0, 0.0, 100.0, 20.0],
        vec![
            Text::literal("Low"),
            Text::literal("Medium"),
            Text::literal("High"),
        ],
    )
    .on_change(move |index, _| log.lock().unwrap().push(index));
    assert_eq!(cycle.value(), Some(&Text::literal("Low")));
    assert!(cycle.mouse_clicked(&mut host, [50.0, 10.0], 0, 0, false));
    assert_eq!(cycle.index(), 1);
    assert!(cycle.key_pressed(&mut host, "key.keyboard.enter", false, 0));
    assert_eq!(cycle.index(), 2);
    assert!(cycle.mouse_clicked(&mut host, [50.0, 10.0], 0, 0, false));
    assert_eq!(cycle.index(), 0, "the last value wraps to the first");
    assert_eq!(*seen.lock().unwrap(), [1, 2, 0]);
    assert!(!cycle.set_index(9), "an out-of-range index is ignored");
    assert!(cycle.set_index(2));
    assert!(!cycle.mouse_clicked(&mut host, [500.0, 10.0], 0, 0, false));

    let host = Fake::default();
    let mut record = Recorder::default();
    cycle.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.slices[0].0, "widget/button");
    assert_eq!(record.labels[0].0, Text::literal("High"));
}

#[test]
fn a_selection_list_selects_rows_hits_only_the_viewport_and_keys() {
    let mut host = Fake::default();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    let activated = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let activate_log = activated.clone();
    let entries = (0..10)
        .map(|index| Text::literal(format!("Row {index}")))
        .collect();
    let mut list = SelectionList::new([0.0, 0.0, 100.0, 60.0], entries)
        .on_select(move |index, _| log.lock().unwrap().push(index))
        .on_activate(move |index, _| activate_log.lock().unwrap().push(index));
    assert_eq!(list.max_scroll(), 140.0);
    assert!(list.mouse_clicked(&mut host, [10.0, 25.0], 0, 0, false));
    assert_eq!(list.selected(), Some(1));
    // A click outside the list is not a row hit.
    assert!(!list.mouse_clicked(&mut host, [150.0, 25.0], 0, 0, false));
    // A click in the scrollbar column is tracked, not a row hit.
    assert!(list.mouse_clicked(&mut host, [97.0, 25.0], 0, 0, false));
    assert_eq!(list.selected(), Some(1));
    assert_eq!(*seen.lock().unwrap(), [1]);

    assert!(list.mouse_scrolled(&mut host, [50.0, 50.0], [0.0, -3.0], 0));
    assert_eq!(list.scroll(), 60.0);
    assert!(!list.mouse_scrolled(&mut host, [50.0, 50.0], [1.0, 0.0], 0));
    assert!(list.key_pressed(&mut host, "key.keyboard.end", false, 0));
    assert_eq!(list.selected(), Some(9));
    assert_eq!(list.scroll(), 140.0);
    assert!(list.key_pressed(&mut host, "key.keyboard.home", false, 0));
    assert_eq!(list.selected(), Some(0));
    assert_eq!(list.scroll(), 0.0);
    assert!(list.key_pressed(&mut host, "key.keyboard.enter", false, 0));
    assert_eq!(*activated.lock().unwrap(), [0]);
    assert_eq!(*seen.lock().unwrap(), [1, 9, 0]);

    let host = Fake::default();
    let mut record = Recorder::default();
    list.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.scissors, [[0.0, 0.0, 92.0, 60.0]]);
    assert_eq!(record.labels.len(), 3, "the fourth row is clipped");
    assert_eq!(record.fills[0], ([0.0, 0.0, 92.0, 20.0], 0x66FF_FFFF));
}

#[test]
fn an_image_widget_fits_and_a_resizable_one_stretches_with_its_tint() {
    let host = Fake::default();
    let mut record = Recorder::default();
    let mut image = ImageWidget::new([4.0, 6.0, 32.0, 32.0], "mymod:icons/star");
    assert!(!image.active());
    image.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(
        record.inscribed,
        [("mymod:icons/star".to_owned(), [4.0, 6.0, 32.0, 32.0])]
    );

    let mut resizable =
        ResizableImageWidget::new([1.0, 2.0, 40.0, 10.0], "mymod:art/panel").tint(0x8033_66CC);
    assert!(!resizable.active());
    resizable.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(
        record.whole,
        [(
            "mymod:art/panel".to_owned(),
            [1.0, 2.0, 40.0, 10.0],
            Some(0x8033_66CC)
        )]
    );
    resizable.clear_sprite();
    resizable.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.whole.len(), 1, "a cleared sprite draws nothing");
}

#[test]
fn a_sprite_icon_button_draws_nine_sliced_art_and_presses() {
    let mut host = Fake::default();
    let presses = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = presses.clone();
    let mut button = SpriteIconButton::new(
        [0.0, 0.0, 100.0, 20.0],
        "mymod:icons/gear",
        Text::literal("Options"),
        move |_| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        },
    );
    assert!(button.mouse_clicked(&mut host, [10.0, 10.0], 0, 0, false));
    assert!(button.key_pressed(&mut host, "key.keyboard.space", false, 0));
    assert_eq!(presses.load(std::sync::atomic::Ordering::Relaxed), 2);
    assert!(!button.mouse_clicked(&mut host, [500.0, 10.0], 0, 0, false));

    let mut host = Fake::default();
    let mut record = Recorder::default();
    button.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.slices[0].0, "widget/button");
    assert_eq!(record.inscribed[0].0, "mymod:icons/gear");
    assert_eq!(record.labels[0].0, Text::literal("Options"));

    let mut disabled =
        SpriteIconButton::icon_only([0.0, 0.0, 20.0, 20.0], "mymod:x", |_| {}).active(false);
    assert!(!disabled.mouse_clicked(&mut host, [10.0, 10.0], 0, 0, false));
    disabled.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.slices[1].0, "widget/button_disabled");
}

#[test]
fn a_multi_line_label_wraps_within_its_width_and_keeps_its_colour() {
    let host = Fake::default();
    let mut record = Recorder::default();
    let mut label = MultiLineTextWidget::new([0.0, 0.0, 35.0, 40.0], Text::literal("hello world"))
        .color(0xFF33_66CC);
    assert_eq!(
        label.lines(&record, 35.0).unwrap(),
        [Text::literal("hello"), Text::literal("world")]
    );
    label.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.labels.len(), 2);
    assert_eq!(record.labels[0].0, Text::literal("hello"));
    assert_eq!(record.labels[0].1, [0.0, 0.0, 35.0, 9.0]);
    assert_eq!(record.labels[1].1, [0.0, 9.0, 35.0, 9.0]);
    assert_eq!(record.labels[0].2, 0xFF33_66CC, "ARGB colour forwarded");

    let mut single =
        StringWidget::new([0.0, 0.0, 100.0, 9.0], Text::literal("A title")).color(0xFFFF_0000);
    single.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.labels[2].1, [0.0, 0.0, 100.0, 9.0]);
    assert_eq!(record.labels[2].2, 0xFFFF_0000);
}

#[test]
fn a_solid_colour_widget_fills_its_argb() {
    let host = Fake::default();
    let mut record = Recorder::default();
    let mut solid = SolidColorWidget::new([1.0, 2.0, 30.0, 40.0], 0x8033_66CC);
    assert!(!solid.active());
    assert_eq!(solid.argb(), 0x8033_66CC);
    solid.render(&host, &mut record, [0.0; 2], false, false, 0.0);
    assert_eq!(record.fills, [([1.0, 2.0, 30.0, 40.0], 0x8033_66CC)]);
}
