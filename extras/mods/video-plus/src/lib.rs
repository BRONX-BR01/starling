//! Sunrise Video+ — built-in typed-API client mod (`sunrise_video_plus`).
//!
//! Augments vanilla 26.3's Video Settings screen with a single `Video+...` button that opens
//! Video+'s tabbed screen (General/Presets, Quality, Performance, Advanced, HDR) built on
//! `ContainerObjectSelectionList` and `Slider`. Keeps vanilla `preferredGraphicsBackend` on
//! vanilla Video Settings, keeps `sunrise-graphics.txt` as the single authoritative store,
//! activates saved overrides once at startup via `register_render_controls`, and adds zero
//! per-frame gameplay or tick hooks (`screen_render_post` early-returns unless Video+ is the
//! active screen).

pub mod presets;
pub mod screen;

use mod_api::client::widgets::Button;
use mod_api::{
    ClientHost, Hooks, RegisterRenderControlsEvent, RegistrationContext, RenderControlsProvider,
    ScreenInitPostEvent, ScreenRenderPostEvent, Text,
};
use screen::ScreenState;
use std::sync::{Arc, Mutex};

/// Mod identifier matching `sunrise-mod.toml`.
pub const MOD_ID: &str = "sunrise_video_plus";

/// Embedded manifest consumed by `sunrise-official`'s built-in discovery.
pub const MANIFEST_TOML: &str = include_str!("../sunrise-mod.toml");

/// Construct the mod's hook listener for `sunrise-official`'s built-in discovery.
pub fn mod_hooks() -> Box<dyn Hooks> {
    Box::new(VideoPlusMod::default())
}

#[derive(Default)]
pub struct VideoPlusMod {
    state: Arc<Mutex<ScreenState>>,
}

#[mod_api::__subscriptions]
impl Hooks for VideoPlusMod {
    fn register_render_controls(
        &self,
        _ctx: &RegistrationContext,
        event: &mut RegisterRenderControlsEvent<'_>,
    ) {
        event.providers.push(RenderControlsProvider::SavedOverrides);
    }

    fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        if event.screen.id == "video_settings" {
            let w = event.screen.rect[2].max(320.0);
            let h = event.screen.rect[3].max(200.0);
            let cx = (w * 0.5).floor();
            // Place Video+... cleanly beside Done in the footer without overlapping vanilla rows.
            let x = (cx + 106.0).min(w - 104.0);
            event.widgets.add_button(Button::new(
                [x, h - 27.0, 98.0, 20.0],
                Text::translate("sunrise_video_plus.button", vec![]),
                |_, host| {
                    let _ = host.mod_screen_open_child(MOD_ID);
                },
            ));
            return;
        }
        if event.screen.mod_screen == Some(MOD_ID) {
            let in_world = host.local_player().is_some();
            screen::mount_from_init(
                host,
                event.widgets,
                &self.state,
                event.screen.rect,
                in_world,
            );
        }
    }

    fn screen_render_post(&self, _host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if event.screen.mod_screen != Some(MOD_ID) {
            return;
        }
        let w = event.screen.rect[2].max(320.0);
        let title = Text::translate("sunrise_video_plus.title", vec![]);
        let _ = event
            .draw
            .scrolling_text(&title, [0.0, 6.0, w, 12.0], 0xFFFF_FFFF);
    }
}
