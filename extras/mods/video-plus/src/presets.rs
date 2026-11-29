//! Graphics presets owned by Video+ (moved out of engine `graphics_preset.rs`).
//!
//! Presets write only Video+'s own tier controls (`render_distance`, `opaque_ice`,
//! `resolution_scale`, `antialiasing`, `dither_cutout_mips`), leaving vanilla Video Settings
//! options and all unrelated player tuning untouched.

use mod_api::{
    AntiAliasingMode, ClientHost, RenderControlsChange, RenderControlsState,
    VanillaVideoOptionsChange,
};

/// Graphics preset tiers offered on Video+'s General tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    FullPerformance,
    Performance,
    Balanced,
    Quality,
    Ultra,
    Custom,
}

impl Preset {
    pub const ALL: [Self; 6] = [
        Self::FullPerformance,
        Self::Performance,
        Self::Balanced,
        Self::Quality,
        Self::Ultra,
        Self::Custom,
    ];

    pub const fn lang_key(self) -> &'static str {
        match self {
            Self::FullPerformance => "sunrise_video_plus.preset.full_performance",
            Self::Performance => "sunrise_video_plus.preset.performance",
            Self::Balanced => "sunrise_video_plus.preset.balanced",
            Self::Quality => "sunrise_video_plus.preset.quality",
            Self::Ultra => "sunrise_video_plus.preset.ultra",
            Self::Custom => "sunrise_video_plus.preset.custom",
        }
    }

    /// Next preset in the tier cycle, or `None` for [`Preset::Custom`] so custom tuning is never
    /// overwritten by a stray click.
    pub fn next(self) -> Option<Self> {
        match self {
            Self::FullPerformance => Some(Self::Performance),
            Self::Performance => Some(Self::Balanced),
            Self::Balanced => Some(Self::Quality),
            Self::Quality => Some(Self::Ultra),
            Self::Ultra => Some(Self::FullPerformance),
            Self::Custom => None,
        }
    }
}

struct Table {
    render_distance: u8,
    opaque_ice: bool,
    resolution_scale: u16,
    antialiasing: AntiAliasingMode,
    dither_cutout_mips: bool,
}

fn table(preset: Preset) -> Option<Table> {
    Some(match preset {
        Preset::FullPerformance => Table {
            render_distance: 6,
            opaque_ice: true,
            resolution_scale: 75,
            antialiasing: AntiAliasingMode::Off,
            dither_cutout_mips: false,
        },
        Preset::Performance => Table {
            render_distance: 8,
            opaque_ice: false,
            resolution_scale: 100,
            antialiasing: AntiAliasingMode::Off,
            dither_cutout_mips: false,
        },
        Preset::Balanced => Table {
            render_distance: 12,
            opaque_ice: false,
            resolution_scale: 100,
            antialiasing: AntiAliasingMode::Off,
            dither_cutout_mips: false,
        },
        Preset::Quality => Table {
            render_distance: 16,
            opaque_ice: false,
            resolution_scale: 100,
            antialiasing: AntiAliasingMode::Fxaa,
            dither_cutout_mips: false,
        },
        Preset::Ultra => Table {
            render_distance: 24,
            opaque_ice: false,
            resolution_scale: 100,
            antialiasing: AntiAliasingMode::Fxaa,
            dither_cutout_mips: true,
        },
        Preset::Custom => return None,
    })
}

/// Build the sparse patches for `preset`. Returns `None` for `Preset::Custom`.
pub fn patches_for(preset: Preset) -> Option<(VanillaVideoOptionsChange, RenderControlsChange)> {
    let t = table(preset)?;
    let mut vanilla = VanillaVideoOptionsChange::default();
    vanilla.render_distance = Some(t.render_distance);

    let mut render = RenderControlsChange::default();
    render.opaque_ice = Some(t.opaque_ice);
    render.resolution_scale = Some(t.resolution_scale);
    render.antialiasing = Some(t.antialiasing);
    render.dither_cutout_mips = Some(t.dither_cutout_mips);

    Some((vanilla, render))
}

/// Apply `preset` through the typed sparse-patch host methods.
pub fn apply_preset(preset: Preset, host: &mut dyn ClientHost) {
    if let Some((vanilla, render)) = patches_for(preset) {
        host.apply_vanilla_video_options(&vanilla);
        host.apply_render_controls(&render);
    }
}

/// Infer which preset matches the current state, or [`Preset::Custom`] if none matches.
pub fn detect_preset(render: &RenderControlsState, render_distance: i32) -> Preset {
    for preset in [
        Preset::FullPerformance,
        Preset::Performance,
        Preset::Balanced,
        Preset::Quality,
        Preset::Ultra,
    ] {
        if let Some(t) = table(preset)
            && render_distance == i32::from(t.render_distance)
            && render.opaque_ice == t.opaque_ice
            && render.resolution_scale == t.resolution_scale
            && render.antialiasing == t.antialiasing
            && render.dither_cutout_mips == t.dither_cutout_mips
        {
            return preset;
        }
    }
    Preset::Custom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_patches_touch_only_tier_controls_and_custom_does_not_cycle() {
        for preset in [
            Preset::FullPerformance,
            Preset::Performance,
            Preset::Balanced,
            Preset::Quality,
            Preset::Ultra,
        ] {
            let (vanilla, render) = patches_for(preset).expect("non-custom preset");
            assert!(vanilla.render_distance.is_some());
            assert!(render.opaque_ice.is_some());
            assert!(render.resolution_scale.is_some());
            assert!(render.antialiasing.is_some());
            assert!(render.dither_cutout_mips.is_some());
            // Unrelated controls stay None.
            assert!(render.cave_culling.is_none());
            assert!(render.entity_culling.is_none());
            assert!(render.particle_culling.is_none());
            assert!(render.gpu_culling.is_none());
            assert!(render.leaf_culling.is_none());
            assert!(render.translucent_batching.is_none());
            assert!(render.hdr.is_none());
            assert!(render.workers.is_none());
            assert!(render.present_mode.is_none());
            assert!(render.pacing.is_none());
            assert!(render.battery_mode.is_none());
            assert!(render.animated_textures.is_none());
            assert!(render.sky.is_none());
            assert!(render.fog.is_none());
            assert!(render.weather.is_none());
            assert!(render.dynamic_lights.is_none());
            assert!(render.hide_block_particles.is_none());

            // detect_preset matches every preset faithfully.
            let mut state = RenderControlsState::default();
            state.opaque_ice = render.opaque_ice.unwrap();
            state.resolution_scale = render.resolution_scale.unwrap();
            state.antialiasing = render.antialiasing.unwrap();
            state.dither_cutout_mips = render.dither_cutout_mips.unwrap();
            let rd = i32::from(vanilla.render_distance.unwrap());
            assert_eq!(detect_preset(&state, rd), preset);
        }
        assert!(patches_for(Preset::Custom).is_none());
        assert_eq!(Preset::Custom.next(), None);
    }
}
