//! Default item model sprites (`ItemModelResolver.updateForTopItem` / `ItemStackRenderState`).
use crate::Identifier;

/// One sprite layer resolved from an item's default model (`ItemStackRenderState.LayerRenderState`).
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: the game builds it with a literal; mods only read it
#[derive(sunrise_mod_api_macros::Wire)]
pub struct ItemSpriteLayer {
    /// Canonical sprite identifier (e.g. `minecraft:item/apple` or `minecraft:block/oak_log`),
    /// mapping to `assets/<namespace>/textures/<path>.png` for [`crate::Host::read_resource_image`].
    pub sprite: Identifier,
    /// Model tint index for this layer (`-1` when untinted), matching [`crate::FaceSprite::tint_index`].
    pub tint_index: i32,
    /// Resolved default tint colour (`0xAARRGGBB`) from the model's `ItemTintSource` for a default
    /// stack when tinted, or `None` when untinted.
    pub default_tint: Option<u32>,
}

/// What an item's default model draws (`ItemModelResolver.updateForTopItem` on a default stack):
/// the item twin of [`crate::BlockSprites`].
#[derive(Clone, Debug, PartialEq, Eq)]
// exhaustive: the game builds it with a literal; mods only read it
#[derive(sunrise_mod_api_macros::Wire)]
pub struct ItemSprites {
    /// Distinct `(sprite, tint_index)` layers in draw order (first occurrence wins).
    /// A block item gives its model's face sprites.
    pub layers: Vec<ItemSpriteLayer>,
    /// The model's particle sprite, if it has one.
    pub particle: Option<Identifier>,
}
