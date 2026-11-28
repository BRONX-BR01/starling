//! Per-frame entity render-state modifiers (NeoForge's `RegisterRenderStateModifiersEvent`):
//! asked on every resource load, after entity renderers resolve. After vanilla extraction fills an
//! [`EntityRenderState`], matching modifiers run in registration order with a read-only
//! `&dyn ClientHost` and an optional live `EntityRef` to attach typed data (`RenderDataKey<T>`)
//! for host-less submission (`EntityRenderer::submit` and `EntityRenderLayer::submit`).
//!
//! With no modifier registered, a frame checks one `AtomicBool` and allocates nothing.
use super::entity_type_rows::EntityTypeRows;
use crate::game::ClientGame;
use mod_api::{
    __private::game::{CallbackOwner, RegistrationContextNew, discard_registration},
    ClientHost, EntityRef, EntityRenderState, EntityRenderStateModifier, HookId, LayerTarget,
    PlayerModel, RegistrationContext, RenderStateModifiers,
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, LazyLock, Mutex, PoisonError, RwLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use sunrise_level::fast_hash::FxHashMap;

const PLAYER: &str = "minecraft:player";

/// One registered render-state modifier and its session callback owner (if added by a mod).
pub struct RegisteredModifier {
    modifier: Arc<dyn EntityRenderStateModifier>,
    owner: Option<CallbackOwner>,
}

impl RegisteredModifier {
    fn is_enabled(&self) -> bool {
        self.owner.as_ref().is_none_or(CallbackOwner::is_enabled)
    }
}

pub(in crate::game) type Modifiers = Arc<[RegisteredModifier]>;

struct ModifierOwner {
    modifier: Weak<dyn EntityRenderStateModifier>,
    owner: CallbackOwner,
}

type ModifierOwners = HashMap<(&'static str, usize), ModifierOwner>;

static MODIFIER_OWNERS: LazyLock<Mutex<ModifierOwners>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static ANY: AtomicBool = AtomicBool::new(false);

/// Fast check: whether any render-state modifier is registered for this resource load.
#[allow(dead_code)]
pub(in crate::game) fn any_registered() -> bool {
    ANY.load(Ordering::Relaxed)
}

/// Look up enabled render-state modifiers for a single entity kind (or player model).
/// Returns `None` without touching `TABLE` when no modifiers are registered, and `None`
/// for unmodified kinds so they stay on the cached projection path.
pub(in crate::game) fn modifiers_for(
    entity_type: &str,
    player_model: Option<PlayerModel>,
) -> Option<Modifiers> {
    if !ANY.load(Ordering::Relaxed) {
        return None;
    }
    TABLE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|t| t.of(entity_type, player_model))
}

/// Project `cached` through `modifiers`: unmodified kinds (`None`) keep `Cow::Borrowed(cached)`
/// with zero clone; modified kinds (`Some`) clone into `Cow::Owned` and run their modifiers.
fn project_with_modifiers<'a>(
    modifiers: Option<&Modifiers>,
    host: &dyn ClientHost,
    entity: Option<EntityRef>,
    cached: &'a EntityRenderState,
) -> std::borrow::Cow<'a, EntityRenderState> {
    let Some(modifiers) = modifiers else {
        return std::borrow::Cow::Borrowed(cached);
    };
    let mut owned = cached.clone();
    run_modifiers(modifiers, host, entity, &mut owned);
    std::borrow::Cow::Owned(owned)
}
static TABLE: RwLock<Option<ModifierTable>> = RwLock::new(None);

type ModifierEdit = (Option<&'static str>, Arc<dyn EntityRenderStateModifier>);

/// What one `register_render_state_modifiers` round collects.
pub struct ModifierRegistration<'a> {
    rows: &'a EntityTypeRows,
    entity: BTreeMap<String, Vec<ModifierEdit>>,
    wide: Vec<ModifierEdit>,
    slim: Vec<ModifierEdit>,
}

impl<'a> ModifierRegistration<'a> {
    pub fn new(rows: &'a EntityTypeRows) -> Self {
        Self {
            rows,
            entity: BTreeMap::new(),
            wide: Vec::new(),
            slim: Vec::new(),
        }
    }

    pub(in crate::game) fn register_listener(
        &mut self,
        listen: &mut dyn FnMut(&mut dyn RenderStateModifiers) -> bool,
    ) {
        let mut pending = Self::new(self.rows);
        if listen(&mut pending) {
            for (id, modifiers) in pending.entity {
                self.entity.entry(id).or_default().extend(modifiers);
            }
            self.wide.extend(pending.wide);
            self.slim.extend(pending.slim);
        } else {
            for (owner, modifier) in pending
                .entity
                .into_values()
                .flatten()
                .chain(pending.wide)
                .chain(pending.slim)
            {
                discard_registration(
                    (
                        HookId::RegisterRenderStateModifiers,
                        "register_render_state_modifiers",
                    ),
                    owner,
                    modifier,
                );
            }
        }
    }
}

impl RenderStateModifiers for ModifierRegistration<'_> {
    fn register(
        &mut self,
        target: LayerTarget,
        modifier: Arc<dyn EntityRenderStateModifier>,
    ) -> Result<(), String> {
        let list = match target {
            LayerTarget::Player(PlayerModel::Wide) => &mut self.wide,
            LayerTarget::Player(PlayerModel::Slim) => &mut self.slim,
            LayerTarget::Entity(id) => {
                if id == PLAYER {
                    let why = format!(
                        "the render-state modifier for {id} is refused: a player takes modifiers through its model (wide or slim)"
                    );
                    log::warn!("Sunrise: {why}");
                    return Err(why);
                }
                if !self.rows.contains(&id) {
                    let why = format!(
                        "the render-state modifier for {id} is refused: it is no entity type"
                    );
                    log::warn!("Sunrise: {why}");
                    return Err(why);
                }
                self.entity.entry(id).or_default()
            }
        };
        list.push((mod_api::content::crash::current_native_mod(), modifier));
        Ok(())
    }
}

#[derive(Default)]
struct ModifierTable {
    entities: FxHashMap<String, Modifiers>,
    wide: Option<Modifiers>,
    slim: Option<Modifiers>,
}

impl ModifierTable {
    fn resolve(registration: ModifierRegistration<'_>, owners: &Mutex<ModifierOwners>) -> Self {
        let resolve_list = |items: Vec<ModifierEdit>| -> Option<Modifiers> {
            (!items.is_empty()).then(|| {
                items
                    .into_iter()
                    .map(|(mod_id, modifier)| {
                        let owner = mod_id.map(|mod_id| {
                            owners
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .entry((mod_id, Arc::as_ptr(&modifier).cast::<()>() as usize))
                                .or_insert_with(|| ModifierOwner {
                                    modifier: Arc::downgrade(&modifier),
                                    owner: CallbackOwner::for_mod(mod_id),
                                })
                                .owner
                                .clone()
                        });
                        RegisteredModifier { modifier, owner }
                    })
                    .collect()
            })
        };
        let entities = registration
            .entity
            .into_iter()
            .filter_map(|(id, list)| Some((id, resolve_list(list)?)))
            .collect();
        Self {
            entities,
            wide: resolve_list(registration.wide),
            slim: resolve_list(registration.slim),
        }
    }

    fn is_empty(&self) -> bool {
        self.entities.is_empty() && self.wide.is_none() && self.slim.is_none()
    }

    fn of(&self, entity_type: &str, player_model: Option<PlayerModel>) -> Option<Modifiers> {
        let list = if entity_type == PLAYER {
            match player_model {
                Some(PlayerModel::Slim) => self.slim.as_ref(),
                _ => self.wide.as_ref(),
            }
        } else {
            self.entities.get(entity_type)
        };
        list.filter(|items| items.iter().any(RegisteredModifier::is_enabled))
            .cloned()
    }
}

fn run_modifiers(
    modifiers: &Modifiers,
    host: &dyn ClientHost,
    entity: Option<EntityRef>,
    state: &mut EntityRenderState,
) {
    for entry in modifiers.iter() {
        if !entry.is_enabled() {
            continue;
        }
        if let Some(owner) = entry.owner.as_ref() {
            let _ = owner.call(
                "render-state modifier",
                "EntityRenderStateModifier::modify",
                || entry.modifier.modify(host, entity, state),
            );
        } else {
            entry.modifier.modify(host, entity, state);
        }
    }
}

impl ClientGame<'_> {
    /// Collect and resolve all mods' entity render-state modifiers for this resource load.
    pub(in crate::game::client_side) fn resolve_render_state_modifiers(
        &self,
        rows: &EntityTypeRows,
    ) {
        let mut registration = ModifierRegistration::new(rows);
        crate::game::client_side::native_hooks_client::register_render_state_modifiers::native_register_render_state_modifiers(
            &RegistrationContext::new(),
            &mut registration,
        );
        let table = ModifierTable::resolve(registration, &MODIFIER_OWNERS);
        let any = !table.is_empty();
        *TABLE.write().unwrap_or_else(PoisonError::into_inner) = Some(table);
        ANY.store(any, Ordering::Relaxed);
        MODIFIER_OWNERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|_, entry| entry.modifier.strong_count() != 0);
    }

    /// Run registered render-state modifiers right after vanilla extraction for `state`.
    /// Does nothing (one `AtomicBool` check) when no modifiers are registered.
    pub(in crate::game) fn apply_render_state_modifiers(
        &self,
        entity_type: &str,
        player_model: Option<PlayerModel>,
        entity_id: Option<u32>,
        state: &mut EntityRenderState,
    ) {
        let Some(modifiers) = modifiers_for(entity_type, player_model) else {
            return;
        };
        let entity = entity_id.and_then(|id| {
            self.common
                .native_lifecycle
                .epoch()
                .map(|epoch| EntityRef::new(epoch, id))
        });
        run_modifiers(&modifiers, self, entity, state);
    }

    /// Project a cached [`EntityRenderState`] for `entity_type`: unmodified kinds stay on
    /// `Cow::Borrowed(cached)` without cloning; only kinds with registered modifiers clone
    /// and run their modifiers.
    pub(in crate::game) fn project_render_state<'a>(
        &self,
        entity_type: &str,
        player_model: Option<PlayerModel>,
        entity_id: Option<u32>,
        cached: &'a EntityRenderState,
    ) -> std::borrow::Cow<'a, EntityRenderState> {
        let modifiers = modifiers_for(entity_type, player_model);
        let entity = modifiers.as_ref().and_then(|_| {
            entity_id.and_then(|id| {
                self.common
                    .native_lifecycle
                    .epoch()
                    .map(|epoch| EntityRef::new(epoch, id))
            })
        });
        project_with_modifiers(modifiers.as_ref(), self, entity, cached)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{Identifier, RenderDataKey};
    use std::sync::atomic::AtomicU64;

    fn blank_state(id: u32) -> EntityRenderState {
        mod_api::__private::built::EntityRenderState {
            id,
            partial: 0.0,
            age: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            position: [0.0; 3],
            size: [0.6, 1.95],
            eye_height: 1.74,
            distance_to_camera_sq: 0.0,
            living: None,
            tnt_fuse: None,
            orb_value: None,
            painting: None,
            item_frame: None,
            attachments: None,
        }
        .into()
    }

    /// Proves P1's isolation contract across two entities and a following frame:
    /// data attached to entity A never leaks to entity B, and frame 1's data never
    /// persists into frame 2.
    #[test]
    fn render_state_modifiers_do_not_leak_across_entities_or_frames() {
        let key: RenderDataKey<u64> =
            RenderDataKey::new(Identifier::parse("test:anim_token").unwrap());
        let frame = Arc::new(AtomicU64::new(1));

        struct PerEntityModifier {
            key: RenderDataKey<u64>,
            frame: Arc<AtomicU64>,
        }
        impl EntityRenderStateModifier for PerEntityModifier {
            fn modify(
                &self,
                _host: &dyn ClientHost,
                entity: Option<EntityRef>,
                state: &mut EntityRenderState,
            ) {
                let f = self.frame.load(Ordering::Relaxed);
                let eid = entity.map(EntityRef::id).unwrap_or(state.id);
                // Frame 1 attaches to both 101 and 202; frame 2 attaches only to 101.
                if eid == 101 || (eid == 202 && f == 1) {
                    state.set_render_data(&self.key, f * 1000 + u64::from(eid));
                }
            }
        }

        let rows = EntityTypeRows::parse(br#"{"minecraft:zombie":{"attributes":{}}}"#);
        let mut reg = ModifierRegistration::new(&rows);
        assert!(
            reg.register(
                LayerTarget::Entity("minecraft:player".into()),
                Arc::new(PerEntityModifier {
                    key: key.clone(),
                    frame: Arc::clone(&frame),
                }),
            )
            .is_err(),
            "minecraft:player must use LayerTarget::Player"
        );
        reg.register(
            LayerTarget::Entity("minecraft:zombie".into()),
            Arc::new(PerEntityModifier {
                key: key.clone(),
                frame: Arc::clone(&frame),
            }),
        )
        .unwrap();

        let owners = Mutex::default();
        let table = ModifierTable::resolve(reg, &owners);
        let modifiers = table.of("minecraft:zombie", None).unwrap();
        let host = mod_api::testing::FakeHost::new();
        let epoch = mod_api::WorldEpoch::new(1);

        // Frame 1: two distinct entities extract into fresh states.
        let mut a1 = blank_state(101);
        let mut b1 = blank_state(202);
        run_modifiers(&modifiers, &host, Some(EntityRef::new(epoch, 101)), &mut a1);
        run_modifiers(&modifiers, &host, Some(EntityRef::new(epoch, 202)), &mut b1);
        assert_eq!(a1.render_data(&key), Some(&1101));
        assert_eq!(b1.render_data(&key), Some(&1202));

        // Frame 2: fresh extraction; entity 101 updates, entity 202 has no data (no leak from frame 1).
        frame.store(2, Ordering::Relaxed);
        let mut a2 = blank_state(101);
        let mut b2 = blank_state(202);
        run_modifiers(&modifiers, &host, Some(EntityRef::new(epoch, 101)), &mut a2);
        run_modifiers(&modifiers, &host, Some(EntityRef::new(epoch, 202)), &mut b2);
        assert_eq!(a2.render_data(&key), Some(&2101));
        assert_eq!(b2.render_data(&key), None);
        assert!(!b2.has_render_data(&key));
    }

    /// Proves that registering a render-state modifier for one entity kind (`minecraft:zombie`)
    /// leaves unmodified kinds (`minecraft:cow`, `minecraft:player`) on the cached projection
    /// (`Cow::Borrowed`, pointer-identical, zero modifier calls).
    #[test]
    fn unmodified_entity_kind_keeps_cached_projection() {
        let key: RenderDataKey<u32> =
            RenderDataKey::new(Identifier::parse("test:kind_tag").unwrap());
        let calls = Arc::new(AtomicU64::new(0));

        struct CountingModifier {
            key: RenderDataKey<u32>,
            calls: Arc<AtomicU64>,
        }
        impl EntityRenderStateModifier for CountingModifier {
            fn modify(
                &self,
                _host: &dyn ClientHost,
                _entity: Option<EntityRef>,
                state: &mut EntityRenderState,
            ) {
                self.calls.fetch_add(1, Ordering::Relaxed);
                state.set_render_data(&self.key, state.id);
            }
        }

        let rows = EntityTypeRows::parse(
            br#"{"minecraft:zombie":{"attributes":{}},"minecraft:cow":{"attributes":{}}}"#,
        );
        let mut reg = ModifierRegistration::new(&rows);
        reg.register(
            LayerTarget::Entity("minecraft:zombie".into()),
            Arc::new(CountingModifier {
                key: key.clone(),
                calls: Arc::clone(&calls),
            }),
        )
        .unwrap();

        let owners = Mutex::default();
        let table = ModifierTable::resolve(reg, &owners);
        let host = mod_api::testing::FakeHost::new();
        let epoch = mod_api::WorldEpoch::new(1);

        // Unmodified kinds stay on the cached projection without cloning or calling any modifier.
        let cached_cow = blank_state(11);
        let cow_proj = project_with_modifiers(
            table.of("minecraft:cow", None).as_ref(),
            &host,
            Some(EntityRef::new(epoch, 11)),
            &cached_cow,
        );
        assert!(matches!(cow_proj, std::borrow::Cow::Borrowed(_)));
        assert!(std::ptr::eq(cow_proj.as_ref(), &cached_cow));
        assert_eq!(cow_proj.render_data(&key), None);
        assert_eq!(calls.load(Ordering::Relaxed), 0);

        let cached_player = blank_state(12);
        let player_proj = project_with_modifiers(
            table
                .of("minecraft:player", Some(PlayerModel::Wide))
                .as_ref(),
            &host,
            Some(EntityRef::new(epoch, 12)),
            &cached_player,
        );
        assert!(matches!(player_proj, std::borrow::Cow::Borrowed(_)));
        assert!(std::ptr::eq(player_proj.as_ref(), &cached_player));
        assert_eq!(calls.load(Ordering::Relaxed), 0);

        // The modified kind leaves the cached projection and receives its typed render data.
        let cached_zombie = blank_state(13);
        let zombie_proj = project_with_modifiers(
            table.of("minecraft:zombie", None).as_ref(),
            &host,
            Some(EntityRef::new(epoch, 13)),
            &cached_zombie,
        );
        assert!(matches!(zombie_proj, std::borrow::Cow::Owned(_)));
        assert_eq!(zombie_proj.render_data(&key), Some(&13));
        assert_eq!(cached_zombie.render_data(&key), None);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}
