//! Typed render-state data attached after vanilla extraction and read during host-less
//! submission (NeoForge's `RegisterRenderStateModifiersEvent` and `ContextKey<T>`).
use crate::{ClientHost, EntityRef, EntityRenderState, Identifier, LayerTarget};
use std::{
    any::Any,
    collections::BTreeMap,
    fmt,
    marker::PhantomData,
    sync::Arc,
};

// no wire: process-local typed key for render-state data.
/// A typed key for data attached to an [`EntityRenderState`] during extraction and read during
/// host-less rendering (`EntityRenderer::submit` or `EntityRenderLayer::submit`).
///
/// Mirrors NeoForge's `ContextKey<T>`. Keys are identified by a namespaced [`Identifier`] and
/// enforce type safety at both write and read sites.
pub struct RenderDataKey<T: Send + Sync + 'static> {
    id: Identifier,
    marker: PhantomData<fn() -> T>,
}

impl<T: Send + Sync + 'static> RenderDataKey<T> {
    /// Create a typed render-data key for `id` (`mymod:anim_state`).
    pub fn new(id: Identifier) -> Self {
        Self {
            id,
            marker: PhantomData,
        }
    }

    /// The namespaced identifier of this key.
    pub fn id(&self) -> &Identifier {
        &self.id
    }
}

impl<T: Send + Sync + 'static> Clone for RenderDataKey<T> {
    fn clone(&self) -> Self {
        Self {
            id: self.id.clone(),
            marker: PhantomData,
        }
    }
}

impl<T: Send + Sync + 'static> fmt::Debug for RenderDataKey<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("RenderDataKey").field(&self.id).finish()
    }
}

impl<T: Send + Sync + 'static> PartialEq for RenderDataKey<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl<T: Send + Sync + 'static> Eq for RenderDataKey<T> {}

// no wire: process-local per-frame typed data map attached to `EntityRenderState`.
/// Typed render data attached to a single [`EntityRenderState`] for the duration of one draw.
///
/// Allocates nothing when empty (when no modifier attaches data). Values are dropped as soon as
/// the draw's [`EntityRenderState`] is dropped at the end of the frame — never shared across
/// entities or carried across frames.
#[derive(Clone, Default)]
pub struct RenderStateData {
    entries: Option<BTreeMap<Identifier, Arc<dyn Any + Send + Sync>>>,
}

impl RenderStateData {
    /// Returns `true` when no render data has been attached to this state.
    pub fn is_empty(&self) -> bool {
        self.entries.as_ref().is_none_or(BTreeMap::is_empty)
    }

    /// Look up the typed value stored under `key`, if present and matching `T`.
    pub fn get<T: Send + Sync + 'static>(&self, key: &RenderDataKey<T>) -> Option<&T> {
        self.entries
            .as_ref()?
            .get(&key.id)?
            .downcast_ref::<T>()
    }

    /// Returns `true` if a value of type `T` is stored under `key`.
    pub fn contains<T: Send + Sync + 'static>(&self, key: &RenderDataKey<T>) -> bool {
        self.get(key).is_some()
    }

    /// Store `value` under `key`, replacing any earlier value for that key on this render state.
    pub fn insert<T: Send + Sync + 'static>(&mut self, key: &RenderDataKey<T>, value: T) {
        self.entries
            .get_or_insert_with(BTreeMap::new)
            .insert(key.id.clone(), Arc::new(value));
    }

    /// Remove any value stored under `key`, returning whether an entry was present.
    pub fn remove<T: Send + Sync + 'static>(&mut self, key: &RenderDataKey<T>) -> bool {
        self.entries
            .as_mut()
            .and_then(|map| map.remove(&key.id))
            .is_some()
    }
}

impl fmt::Debug for RenderStateData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut list = f.debug_list();
        if let Some(entries) = &self.entries {
            for key in entries.keys() {
                list.entry(key);
            }
        }
        list.finish()
    }
}

impl PartialEq for RenderStateData {
    fn eq(&self, other: &Self) -> bool {
        match (&self.entries, &other.entries) {
            (None, None) => true,
            (None, Some(b)) => b.is_empty(),
            (Some(a), None) => a.is_empty(),
            (Some(a), Some(b)) => {
                a.len() == b.len()
                    && a.iter()
                        .zip(b.iter())
                        .all(|((ka, va), (kb, vb))| ka == kb && Arc::ptr_eq(va, vb))
            }
        }
    }
}

/// A modifier that attaches typed data to an [`EntityRenderState`] right after vanilla extraction,
/// before host-less submission (`EntityRenderer::submit` or `EntityRenderLayer::submit`).
///
/// Mirrors NeoForge's `RegisterRenderStateModifiersEvent` callback. Never retain a live entity
/// reference across frames: copy or compute the frame's render inputs into `state` via
/// [`EntityRenderState::set_render_data`].
pub trait EntityRenderStateModifier: Send + Sync + 'static {
    /// Inspect the read-only `host` and optional live `entity` handle (`None` for synthetic
    /// previews without a world entity), and attach any frame data onto `state`.
    fn modify(
        &self,
        host: &dyn ClientHost,
        entity: Option<EntityRef>,
        state: &mut EntityRenderState,
    );
}

/// The modifier registry handed to `Hooks::register_render_state_modifiers`
/// (NeoForge's `RegisterRenderStateModifiersEvent`).
pub trait RenderStateModifiers {
    /// Register `modifier` to run after vanilla extraction for every entity matching `target`
    /// (reusing [`LayerTarget`]: `LayerTarget::Entity(id)` or `LayerTarget::Player(model)`).
    ///
    /// Modifiers run in registration order. Refuses an unknown entity type or `minecraft:player`
    /// (use `LayerTarget::Player(PlayerModel::Wide | Slim)` instead). Registrations do not carry
    /// over across resource reloads; register them again on each load.
    fn register(
        &mut self,
        target: LayerTarget,
        modifier: Arc<dyn EntityRenderStateModifier>,
    ) -> Result<(), String>;
}
