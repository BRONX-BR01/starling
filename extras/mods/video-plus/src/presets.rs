//! Graphics presets owned by Video+ (moved out of engine `graphics_preset.rs`).
//!
//! Applying a preset emits sparse [`RenderControlsChange`] and [`VanillaVideoOptionsChange`]
//! patches so unrelated settings (such as graphics backend, leaf culling, translucent batching,
//! GPU culling, HDR, workers, present mode, pacing, and battery mode) are never overwritten.

use mod_api::{
    AntiAliasingMode, ClientGraphicsOptions, ClientHost, CloudStatus, EntityCullingOption,
    ParticleCullingOption, RenderControlsChange, RenderControlsState, UpscalingMode,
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

    pub fn next(self) -> Self {
        match self {
            Self::FullPerformance => Self::Performance,
            Self::Performance => Self::Balanced,
            Self::Balanced => Self::Quality,
            Self::Quality => Self::Ultra,
            Self::Ultra | Self::Custom => Self::FullPerformance,
        }
    }
}

struct Table {
    render_distance: u8,
    simulation_distance: u8,
    clouds: CloudStatus,
    particles: u8,
    entity_shadows: bool,
    biome_blend: u8,
    mipmap_levels: u8,
    entity_distance_scaling: f32,
    cutout_leaves: bool,
    weather_radius: u8,
    opaque_ice: bool,
    resolution_scale: u16,
    antialiasing: AntiAliasingMode,
    dither_cutout_mips: bool,
}

fn table(preset: Preset) -> Option<Table> {
    Some(match preset {
        Preset::FullPerformance => Table {
            render_distance: 6,
            simulation_distance: 5,
            clouds: CloudStatus::Off,
            particles: 2,
            entity_shadows: false,
            biome_blend: 0,
            mipmap_levels: 0,
            entity_distance_scaling: 0.5,
            cutout_leaves: false,
            weather_radius: 3,
            opaque_ice: true,
            resolution_scale: 75,
            antialiasing: AntiAliasingMode::Off,
            dither_cutout_mips: false,
        },
        Preset::Performance => Table {
            render_distance: 8,
            simulation_distance: 6,
            clouds: CloudStatus::Off,
            particles: 2,
            entity_shadows: false,
            biome_blend: 0,
            mipmap_levels: 0,
            entity_distance_scaling: 0.5,
            cutout_leaves: false,
            weather_radius: 3,
            opaque_ice: false,
            resolution_scale: 100,
            antialiasing: AntiAliasingMode::Off,
            dither_cutout_mips: false,
        },
        Preset::Balanced => Table {
            render_distance: 12,
            simulation_distance: 8,
            clouds: CloudStatus::Fast,
            particles: 1,
            entity_shadows: true,
            biome_blend: 1,
            mipmap_levels: 2,
            entity_distance_scaling: 0.75,
            cutout_leaves: true,
            weather_radius: 5,
            opaque_ice: false,
            resolution_scale: 100,
            antialiasing: AntiAliasingMode::Off,
            dither_cutout_mips: false,
        },
        Preset::Quality => Table {
            render_distance: 16,
            simulation_distance: 12,
            clouds: CloudStatus::Fancy,
            particles: 0,
            entity_shadows: true,
            biome_blend: 2,
            mipmap_levels: 4,
            entity_distance_scaling: 1.0,
            cutout_leaves: true,
            weather_radius: 10,
            opaque_ice: false,
            resolution_scale: 100,
            antialiasing: AntiAliasingMode::Fxaa,
            dither_cutout_mips: false,
        },
        Preset::Ultra => Table {
            render_distance: 24,
            simulation_distance: 12,
            clouds: CloudStatus::Fancy,
            particles: 0,
            entity_shadows: true,
            biome_blend: 3,
            mipmap_levels: 4,
            entity_distance_scaling: 1.5,
            cutout_leaves: true,
            weather_radius: 10,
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
    vanilla.simulation_distance = Some(t.simulation_distance);
    vanilla.clouds = Some(t.clouds);
    vanilla.particles = Some(t.particles);
    vanilla.entity_shadows = Some(t.entity_shadows);
    vanilla.biome_blend = Some(t.biome_blend);
    vanilla.mipmap_levels = Some(t.mipmap_levels);
    vanilla.entity_distance_scaling = Some(t.entity_distance_scaling);
    vanilla.cutout_leaves = Some(t.cutout_leaves);
    vanilla.weather_radius = Some(t.weather_radius);

    let mut render = RenderControlsChange::default();
    render.cave_culling = Some(true);
    render.entity_culling = Some(EntityCullingOption::Asynchronous);
    render.particle_culling = Some(ParticleCullingOption::Asynchronous);
    render.opaque_ice = Some(t.opaque_ice);
    render.cache_shulker_boxes = Some(true);
    render.cache_signs = Some(true);
    render.cache_decorated_pots = Some(true);
    render.cache_bells = Some(true);
    render.cache_chests = Some(true);
    render.cache_banners = Some(true);
    render.cache_copper_golem_statues = Some(true);
    render.chunk_updates = Some(0);
    render.upload_budget_kib = Some(0);
    render.sky = Some(true);
    render.fog = Some(true);
    render.weather = Some(true);
    render.animated_textures = Some(true);
    render.dither_cutout_mips = Some(t.dither_cutout_mips);
    render.resolution_scale = Some(t.resolution_scale);
    render.dynamic_resolution = Some(false);
    render.antialiasing = Some(t.antialiasing);
    render.upscaling = Some(UpscalingMode::Native);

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
pub fn detect_preset(
    render: &RenderControlsState,
    vanilla: &ClientGraphicsOptions,
    clouds: CloudStatus,
) -> Preset {
    let common_ok = render.cave_culling
        && render.entity_culling == EntityCullingOption::Asynchronous
        && render.particle_culling == ParticleCullingOption::Asynchronous
        && render.cache_shulker_boxes
        && render.cache_signs
        && render.cache_decorated_pots
        && render.cache_bells
        && render.cache_chests
        && render.cache_banners
        && render.cache_copper_golem_statues
        && render.chunk_updates == 0
        && render.upload_budget_kib == 0
        && render.sky
        && render.fog
        && render.weather
        && render.animated_textures
        && !render.dynamic_resolution
        && render.upscaling == UpscalingMode::Native;
    if !common_ok {
        return Preset::Custom;
    }
    for preset in [
        Preset::FullPerformance,
        Preset::Performance,
        Preset::Balanced,
        Preset::Quality,
        Preset::Ultra,
    ] {
        if let Some(t) = table(preset)
            && vanilla.render_distance == i32::from(t.render_distance)
            && vanilla.simulation_distance == i32::from(t.simulation_distance)
            && clouds == t.clouds
            && vanilla.particles == t.particles
            && vanilla.biome_blend == i32::from(t.biome_blend)
            && (vanilla.entity_distance - t.entity_distance_scaling).abs() < 0.01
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
    fn preset_patches_leave_unrelated_settings_untouched() {
        for preset in [
            Preset::FullPerformance,
            Preset::Performance,
            Preset::Balanced,
            Preset::Quality,
            Preset::Ultra,
        ] {
            let (vanilla, render) = patches_for(preset).expect("non-custom preset");
            assert!(vanilla.render_distance.is_some());
            assert!(
                render.gpu_culling.is_none(),
                "{preset:?} must not touch gpu_culling"
            );
            assert!(
                render.leaf_culling.is_none(),
                "{preset:?} must not touch leaf_culling"
            );
            assert!(
                render.translucent_batching.is_none(),
                "{preset:?} must not touch translucent_batching"
            );
            assert!(render.hdr.is_none(), "{preset:?} must not touch hdr");
            assert!(
                render.workers.is_none(),
                "{preset:?} must not touch workers"
            );
            assert!(
                render.present_mode.is_none(),
                "{preset:?} must not touch present_mode"
            );
            assert!(render.pacing.is_none(), "{preset:?} must not touch pacing");
            assert!(
                render.battery_mode.is_none(),
                "{preset:?} must not touch battery_mode"
            );
        }
        assert!(patches_for(Preset::Custom).is_none());
    }
}
