//! Built-in GeckoLib 26.3 animation library mod for Sunrise.
//!
//! Ported from GeckoLib 26.3 (MIT License, Copyright (c) 2026 GeckoLib) onto Sunrise's typed mod
//! API, reusing Sunrise's rendering, texture, component, and `Wire` payload systems.
//!
//! ## Textures at nonstandard paths
//!
//! Sunrise resolves GeckoLib model textures from its sprite atlases rather than intercepting
//! standalone `SimpleTexture` loads. Textures stored under standard entity/item/block directories
//! are picked up automatically; textures at nonstandard paths (such as `textures/armor/` or
//! `textures/geo/`) must be declared in your mod's atlas definition (for example
//! `assets/minecraft/atlases/blocks.json`) with a `single` or `directory` source:
//!
//! ```json
//! {
//!   "sources": [
//!     { "type": "minecraft:directory", "source": "armor", "prefix": "armor/" },
//!     { "type": "minecraft:single", "resource": "mymod:geo/boss_skin" }
//!   ]
//! }
//! ```

pub mod animatable;
pub mod animation;
pub mod cache;
pub mod loading;
pub mod math;
pub mod model;
pub mod network;
pub mod renderer;

pub use animatable::{
    AnimatableInstanceCache, AnimatableManager, DataTicket, DataTickets, DefaultAnimations,
    GeoAnimatable, GeoRenderState, STACK_ANIMATABLE_ID, StackAnimatableIdComponent,
    next_stack_animatable_id,
};
pub use animation::{
    AnimationController, AnimationPoint, AnimationProcessor, AnimationTest, AnimationTimeline,
    BoneSnapshot, BoneSnapshots, ControllerState, EasingType, LoopType, PlayState, RawAnimation,
    Stage,
};
pub use cache::GeckoLibCache;
pub use cache::animation::{
    Animation, BakedAnimations, BoneAnimation, CustomInstructionKeyframeData, Keyframe,
    KeyframeMarkers, KeyframeStack, ParticleKeyframeData, SoundKeyframeData,
};
pub use cache::model::{
    BakedGeoModel, FaceDirection, GeoBone, GeoCube, GeoLocator, GeoQuad, GeoVertex, ModelProperties,
};
pub use loading::{
    AnimationLoadError, GeometryLoadError, parse_animations_json, parse_geometry_json,
};
pub use math::{MathParser, MathValue, MolangContext, MolangError};
pub use model::{DefaultedGeoModel, GeoModel};

use std::sync::OnceLock;

/// Embedded `sunrise-mod.toml` manifest, single source of truth for id, version, side, and flags.
pub const MANIFEST_TOML: &str = include_str!("../sunrise-mod.toml");
/// Mod ID matching `extras/libraries/geckolib/sunrise-mod.toml`.
pub const MOD_ID: &str = "geckolib";

/// Process-wide GeckoLib runtime shared by the built-in mod and any dependent native mod.
pub struct GeckoLibRuntime {
    cache: GeckoLibCache,
}

impl GeckoLibRuntime {
    fn new() -> Self {
        Self {
            cache: GeckoLibCache::new(),
        }
    }

    /// The shared baked model and animation cache.
    pub fn cache(&self) -> &GeckoLibCache {
        &self.cache
    }
}

static RUNTIME: OnceLock<GeckoLibRuntime> = OnceLock::new();

/// Access the process-wide [`GeckoLibRuntime`] singleton.
pub fn runtime() -> &'static GeckoLibRuntime {
    RUNTIME.get_or_init(GeckoLibRuntime::new)
}

/// Built-in GeckoLib mod entry point.
#[derive(Default)]
pub struct GeckoLibMod;

#[mod_api::sunrise_mod]
impl mod_api::Hooks for GeckoLibMod {
    fn register(
        &self,
        _registrar: &mut dyn mod_api::Registrar,
        _ctx: &mod_api::RegistrationContext,
    ) {
        let _ = runtime();
    }

    fn component_types(
        &self,
        _ctx: &mod_api::RegistrationContext,
        event: &mut mod_api::ComponentTypesEvent<'_>,
    ) {
        event.register(
            mod_api::ComponentType::new(STACK_ANIMATABLE_ID).per_stack_instance_identity(),
        );
    }
}

/// Hook entry point registered in `sunrise_official::BUILTINS`.
pub fn mod_hooks() -> Box<dyn mod_api::Hooks> {
    Box::new(GeckoLibMod)
}
