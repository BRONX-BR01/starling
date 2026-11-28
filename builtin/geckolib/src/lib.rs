//! Built-in GeckoLib 26.3 animation library mod for Sunrise.
//!
//! Ported from GeckoLib 26.3 (MIT License, Copyright (c) 2026 GeckoLib) onto Sunrise's typed mod
//! API, reusing Sunrise's rendering, texture, component, and `Wire` payload systems.

pub mod animatable;
pub mod animation;
pub mod cache;
pub mod loading;
pub mod math;
pub mod model;
pub mod network;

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
    BakedGeoModel, FaceDirection, GeoBone, GeoCube, GeoLocator, GeoQuad, GeoVertex,
    ModelProperties,
};
pub use loading::{
    AnimationLoadError, GeometryLoadError, parse_animations_json, parse_geometry_json,
};
pub use math::{MathParser, MathValue, MolangContext, MolangError};
pub use model::{DefaultedGeoModel, GeoModel};

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

/// Mod ID matching `builtin/geckolib/sunrise-mod.toml`.
pub const MOD_ID: &str = "geckolib";
/// Mod version matching `builtin/geckolib/sunrise-mod.toml`.
pub const MOD_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Mod side matching `builtin/geckolib/sunrise-mod.toml`.
pub const MOD_SIDE: mod_api::Side = mod_api::Side::Both;

/// Process-wide GeckoLib runtime shared by the built-in mod and any dependent native mod.
pub struct GeckoLibRuntime {
    cache: GeckoLibCache,
    registrations: AtomicU64,
}

impl GeckoLibRuntime {
    fn new() -> Self {
        Self {
            cache: GeckoLibCache::new(),
            registrations: AtomicU64::new(0),
        }
    }

    /// The shared baked model and animation cache.
    pub fn cache(&self) -> &GeckoLibCache {
        &self.cache
    }

    /// Number of times `GeckoLibMod::register` has executed on this runtime instance.
    pub fn registration_count(&self) -> u64 {
        self.registrations.load(Ordering::Acquire)
    }

    /// Memory address of this runtime singleton, useful for verifying cross-dylib identity.
    pub fn instance_addr(&self) -> usize {
        std::ptr::from_ref(self) as usize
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
    fn register(&self, _registrar: &mut dyn mod_api::Registrar, _ctx: &mod_api::RegistrationContext) {
        runtime().registrations.fetch_add(1, Ordering::AcqRel);
    }

    fn component_types(
        &self,
        _ctx: &mod_api::RegistrationContext,
        event: &mut mod_api::ComponentTypesEvent<'_>,
    ) {
        event.register(STACK_ANIMATABLE_ID.to_owned());
    }
}

/// Hook entry point registered in `sunrise_official::BUILTINS`.
pub fn mod_hooks() -> Box<dyn mod_api::Hooks> {
    Box::new(GeckoLibMod)
}
