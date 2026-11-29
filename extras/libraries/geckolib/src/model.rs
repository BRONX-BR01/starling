//! `GeoModel` and defaulted asset-path helpers matching GeckoLib 26.3's `GeoModel`,
//! `DefaultedGeoModel`, `DefaultedEntityGeoModel`, `DefaultedBlockGeoModel`, and
//! `DefaultedItemGeoModel`.

use crate::cache::GeckoLibCache;
use crate::cache::animation::Animation;
use crate::cache::model::BakedGeoModel;
use std::sync::Arc;

/// Resolves the geometry, texture, and animation resource IDs for a GeckoLib animatable.
pub trait GeoModel: Send + Sync + 'static {
    /// Resource ID of the `.geo.json` model (e.g. `"mymod:geo/entity/dragon.geo.json"`).
    fn model_resource(&self) -> String;

    /// Resource ID of the texture sprite (e.g. `"mymod:entity/dragon"`).
    ///
    /// Textures outside standard atlas directories (e.g. `textures/armor/` or `textures/geo/`)
    /// must be added via a `single` or `directory` entry in `assets/minecraft/atlases/blocks.json`
    /// (see the crate root docs for an example).
    fn texture_resource(&self) -> String;

    /// Resource ID of the `.animation.json` file (e.g. `"mymod:animations/entity/dragon.animation.json"`).
    fn animation_resource(&self) -> String;

    /// Look up the baked [`BakedGeoModel`] from `cache`.
    fn baked_model(&self, cache: &GeckoLibCache) -> Option<Arc<BakedGeoModel>> {
        cache.get_model(&self.model_resource())
    }

    /// Look up a named [`Animation`] from `cache`.
    fn baked_animation(&self, cache: &GeckoLibCache, name: &str) -> Option<Arc<Animation>> {
        cache.get_animation(&self.animation_resource(), name)
    }
}

/// Convention-based [`GeoModel`] following GeckoLib's standard asset layout:
/// - `geo/<subtype>/<path>.geo.json`
/// - `animations/<subtype>/<path>.animation.json`
/// - `<ns>:<subtype>/<path>` (or custom texture override)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultedGeoModel {
    model_path: String,
    texture_path: String,
    animations_path: String,
}

impl DefaultedGeoModel {
    /// Build a defaulted model from `"namespace:path"` and a subtype (`"entity"`, `"block"`,
    /// `"item"`, `"armor"`).
    pub fn new(asset_id: &str, subtype: &str) -> Self {
        let (ns, path) = asset_id.split_once(':').unwrap_or(("minecraft", asset_id));
        Self {
            model_path: format!("{ns}:geo/{subtype}/{path}.geo.json"),
            texture_path: format!("{ns}:{subtype}/{path}"),
            animations_path: format!("{ns}:animations/{subtype}/{path}.animation.json"),
        }
    }

    /// Convenience constructor for entities (`subtype = "entity"`).
    pub fn entity(asset_id: &str) -> Self {
        Self::new(asset_id, "entity")
    }

    /// Convenience constructor for block entities (`subtype = "block"`).
    pub fn block(asset_id: &str) -> Self {
        Self::new(asset_id, "block")
    }

    /// Convenience constructor for items (`subtype = "item"`).
    pub fn item(asset_id: &str) -> Self {
        Self::new(asset_id, "item")
    }

    /// Convenience constructor for armor (`subtype = "armor"`).
    pub fn armor(asset_id: &str) -> Self {
        Self::new(asset_id, "armor")
    }

    /// Override the model resource path.
    pub fn with_alt_model(mut self, path: impl Into<String>) -> Self {
        self.model_path = path.into();
        self
    }

    /// Override the texture sprite path.
    pub fn with_alt_texture(mut self, path: impl Into<String>) -> Self {
        self.texture_path = path.into();
        self
    }

    /// Override the animations resource path.
    pub fn with_alt_animations(mut self, path: impl Into<String>) -> Self {
        self.animations_path = path.into();
        self
    }
}

impl GeoModel for DefaultedGeoModel {
    fn model_resource(&self) -> String {
        self.model_path.clone()
    }

    fn texture_resource(&self) -> String {
        self.texture_path.clone()
    }

    fn animation_resource(&self) -> String {
        self.animations_path.clone()
    }
}
