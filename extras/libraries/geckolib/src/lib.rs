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

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Embedded `sunrise-mod.toml` manifest, single source of truth for id, version, side, and flags.
pub const MANIFEST_TOML: &str = include_str!("../sunrise-mod.toml");
/// Mod ID matching `extras/libraries/geckolib/sunrise-mod.toml`.
pub const MOD_ID: &str = "geckolib";

/// Process-wide GeckoLib runtime shared by the built-in mod and any dependent native mod.
pub struct GeckoLibRuntime {
    cache: GeckoLibCache,
    triggers: network::TriggerQueue,
    instance_caches: std::sync::Mutex<Vec<std::sync::Weak<AnimatableInstanceCache>>>,
}

impl GeckoLibRuntime {
    fn new() -> Self {
        Self {
            cache: GeckoLibCache::new(),
            triggers: network::TriggerQueue::new(),
            instance_caches: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The shared baked model and animation cache.
    pub fn cache(&self) -> &GeckoLibCache {
        &self.cache
    }

    /// Queue of synced animation trigger/stop commands received from server payloads.
    pub fn triggers(&self) -> &network::TriggerQueue {
        &self.triggers
    }

    /// Track an entity or armour layer's [`AnimatableInstanceCache`] so `client_level_unload`
    /// clears it when the client drops the level (dimension change, disconnect, quit).
    pub fn register_instance_cache(&self, cache: &Arc<AnimatableInstanceCache>) {
        let mut caches = self
            .instance_caches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        caches.retain(|weak| weak.strong_count() > 0);
        caches.push(Arc::downgrade(cache));
    }

    /// Clear every tracked [`AnimatableInstanceCache`] (called on `client_level_unload`).
    pub fn clear_instance_caches(&self) {
        let mut caches = self
            .instance_caches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        caches.retain(|weak| {
            if let Some(cache) = weak.upgrade() {
                cache.clear();
                true
            } else {
                false
            }
        });
    }
}

static RUNTIME: OnceLock<GeckoLibRuntime> = OnceLock::new();

/// Access the process-wide [`GeckoLibRuntime`] singleton.
pub fn runtime() -> &'static GeckoLibRuntime {
    RUNTIME.get_or_init(GeckoLibRuntime::new)
}

/// Prepare baked models from `(id, bytes)` pack entries, logging and skipping invalid files
/// (matching vanilla `SimpleJsonResourceReloadListener`).
pub(crate) fn prepare_models<'a>(
    entries: impl Iterator<Item = (&'a str, &'a [u8])>,
) -> HashMap<String, Arc<BakedGeoModel>> {
    let mut loaded = HashMap::new();
    for (id, bytes) in entries {
        let Ok(text) = std::str::from_utf8(bytes) else {
            log::warn!("geckolib: skipping non-UTF-8 geometry file '{id}'");
            continue;
        };
        match parse_geometry_json(text) {
            Ok(model) => {
                loaded.insert(id.to_owned(), Arc::new(model));
            }
            Err(err) => {
                log::warn!("geckolib: skipping invalid geometry '{id}': {err}");
            }
        }
    }
    loaded
}

/// Prepare baked animations from `(id, bytes)` pack entries, logging and skipping invalid files.
pub(crate) fn prepare_animations<'a>(
    entries: impl Iterator<Item = (&'a str, &'a [u8])>,
) -> HashMap<String, Arc<BakedAnimations>> {
    let mut loaded = HashMap::new();
    for (id, bytes) in entries {
        let Ok(text) = std::str::from_utf8(bytes) else {
            log::warn!("geckolib: skipping non-UTF-8 animation file '{id}'");
            continue;
        };
        match parse_animations_json(text) {
            Ok(anims) => {
                loaded.insert(id.to_owned(), Arc::new(anims));
            }
            Err(err) => {
                log::warn!("geckolib: skipping invalid animation '{id}': {err}");
            }
        }
    }
    loaded
}

struct ModelsReloadListener;

impl mod_api::ClientReloadListener for ModelsReloadListener {
    fn prepare(
        &self,
        context: &mod_api::ClientReloadContext,
    ) -> Result<Box<dyn FnOnce() + Send + 'static>, mod_api::ReloadResourceError> {
        let loaded = prepare_models(
            context
                .list()
                .filter_map(|id| context.read(id).map(|bytes| (id.as_str(), bytes))),
        );
        Ok(Box::new(move || {
            runtime().cache().replace_models(loaded);
            runtime().triggers().clear();
        }))
    }
}

struct AnimationsReloadListener;

impl mod_api::ClientReloadListener for AnimationsReloadListener {
    fn prepare(
        &self,
        context: &mod_api::ClientReloadContext,
    ) -> Result<Box<dyn FnOnce() + Send + 'static>, mod_api::ReloadResourceError> {
        let loaded = prepare_animations(
            context
                .list()
                .filter_map(|id| context.read(id).map(|bytes| (id.as_str(), bytes))),
        );
        Ok(Box::new(move || {
            runtime().cache().replace_animations(loaded);
        }))
    }
}

/// Built-in GeckoLib mod entry point.
#[derive(Default)]
pub struct GeckoLibMod;

#[mod_api::sunrise_mod]
impl mod_api::Hooks for GeckoLibMod {
    fn register(
        &self,
        registrar: &mut dyn mod_api::Registrar,
        _ctx: &mod_api::RegistrationContext,
    ) {
        let _ = runtime();
        network::register_payloads(registrar);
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

    fn add_client_reload_listeners(
        &self,
        _ctx: &dyn mod_api::ClientReloadListenerContext,
        event: &mut mod_api::AddClientReloadListenersEvent<'_>,
    ) {
        let models_id =
            mod_api::Identifier::parse("geckolib:models").expect("valid geckolib listener id");
        if let Err(err) = event.listeners.add_listener(
            models_id,
            mod_api::FileToIdConverter::new("geckolib/models", ".geo.json")
                .expect("valid models converter"),
            Arc::new(ModelsReloadListener),
        ) {
            log::warn!("geckolib: failed to register models reload listener: {err}");
        }
        let anims_id =
            mod_api::Identifier::parse("geckolib:animations").expect("valid geckolib listener id");
        if let Err(err) = event.listeners.add_listener(
            anims_id,
            mod_api::FileToIdConverter::new("geckolib/animations", ".animation.json")
                .expect("valid animations converter"),
            Arc::new(AnimationsReloadListener),
        ) {
            log::warn!("geckolib: failed to register animations reload listener: {err}");
        }
    }

    fn client_level_unload(
        &self,
        _host: &mut dyn mod_api::ClientHost,
        _event: &mut mod_api::ClientLevelUnloadEvent<'_>,
    ) {
        runtime().clear_instance_caches();
        runtime().triggers().clear();
    }
}

/// Hook entry point registered in `sunrise_official::BUILTINS`.
pub fn mod_hooks() -> Box<dyn mod_api::Hooks> {
    Box::new(GeckoLibMod)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::ClientReloadListener;
    use std::collections::BTreeMap;

    fn reload_context(entries: &[(&str, &[u8])]) -> mod_api::ClientReloadContext {
        use mod_api::__private::game::{ReloadContextNew, ReloadFilesNew};
        let files: BTreeMap<mod_api::Identifier, Vec<u8>> = entries
            .iter()
            .map(|(id, bytes)| (mod_api::Identifier::parse(id).unwrap(), bytes.to_vec()))
            .collect();
        mod_api::ClientReloadContext::new(ReloadFilesNew::new(files))
    }

    #[test]
    fn reload_listeners_prepare_and_apply_models_and_animations_into_cache() {
        let geo = br#"{
          "format_version": "1.12.0",
          "minecraft:geometry": [{
            "description": { "identifier": "geometry.drake" },
            "bones": [{ "name": "body", "pivot": [0, 0, 0], "cubes": [] }]
          }]
        }"#;
        let anim = br#"{
          "format_version": "1.8.0",
          "animations": {
            "idle": {
              "loop": true,
              "animation_length": 1.0,
              "bones": { "body": { "position": [4, 0, 0] } }
            }
          }
        }"#;

        let model_ctx = reload_context(&[
            ("mymod:entity/drake", geo.as_slice()),
            ("mymod:entity/broken", b"{not valid json"),
        ]);
        let anim_ctx = reload_context(&[
            ("mymod:entity/drake", anim.as_slice()),
            ("mymod:entity/broken", b"{not valid json"),
        ]);

        // Exercise the real `ClientReloadListener::prepare` -> apply path.
        let apply_models = ModelsReloadListener.prepare(&model_ctx).unwrap();
        let apply_anims = AnimationsReloadListener.prepare(&anim_ctx).unwrap();
        apply_models();
        apply_anims();

        let model_id = DefaultedGeoModel::entity("mymod:drake").model_resource();
        let anim_id = DefaultedGeoModel::entity("mymod:drake").animation_resource();
        assert!(runtime().cache().get_model(&model_id).is_some());
        assert!(runtime().cache().get_animation(&anim_id, "idle").is_some());
        assert!(runtime().cache().get_model("mymod:entity/broken").is_none());

        // Subsequent reload with an empty pack clears prior entries.
        let empty = reload_context(&[]);
        ModelsReloadListener.prepare(&empty).unwrap()();
        AnimationsReloadListener.prepare(&empty).unwrap()();
        assert!(runtime().cache().get_model(&model_id).is_none());
        assert!(runtime().cache().get_animation(&anim_id, "idle").is_none());
    }
}
