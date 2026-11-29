//! Synced animation trigger/stop payloads using Sunrise's `#[derive(mod_api::Wire)]`,
//! replacing GeckoLib's custom Netty codecs without duplication.

use crate::animatable::AnimatableManager;
use mod_api::{PayloadId, Registrar};
use std::collections::HashMap;
use std::sync::Mutex;

/// Payload ID for [`EntityAnimTriggerPayload`].
pub const ENTITY_ANIM_TRIGGER_ID: &str = "geckolib:entity_anim_trigger";
/// Payload ID for [`StopTriggeredEntityAnimPayload`].
pub const STOP_TRIGGERED_ENTITY_ANIM_ID: &str = "geckolib:stop_triggered_entity_anim";
/// Payload ID for [`BlockEntityAnimTriggerPayload`].
pub const BLOCK_ENTITY_ANIM_TRIGGER_ID: &str = "geckolib:block_entity_anim_trigger";
/// Payload ID for [`StopTriggeredBlockEntityAnimPayload`].
pub const STOP_TRIGGERED_BLOCK_ENTITY_ANIM_ID: &str = "geckolib:stop_triggered_block_entity_anim";
/// Payload ID for [`SingletonAnimTriggerPayload`].
pub const SINGLETON_ANIM_TRIGGER_ID: &str = "geckolib:singleton_anim_trigger";
/// Payload ID for [`StopTriggeredSingletonAnimPayload`].
pub const STOP_TRIGGERED_SINGLETON_ANIM_ID: &str = "geckolib:stop_triggered_singleton_anim";

/// Trigger a named animation on an entity's `AnimationController`.
#[derive(Clone, Debug, PartialEq, Eq, mod_api::Wire)]
pub struct EntityAnimTriggerPayload {
    pub entity_id: u32,
    pub controller_name: Option<String>,
    pub anim_name: String,
}

/// Stop a triggered animation on an entity's `AnimationController`.
#[derive(Clone, Debug, PartialEq, Eq, mod_api::Wire)]
pub struct StopTriggeredEntityAnimPayload {
    pub entity_id: u32,
    pub controller_name: Option<String>,
}

/// Trigger a named animation on a block entity's `AnimationController`.
#[derive(Clone, Debug, PartialEq, Eq, mod_api::Wire)]
pub struct BlockEntityAnimTriggerPayload {
    pub pos: [i32; 3],
    pub controller_name: Option<String>,
    pub anim_name: String,
}

/// Stop a triggered animation on a block entity's `AnimationController`.
#[derive(Clone, Debug, PartialEq, Eq, mod_api::Wire)]
pub struct StopTriggeredBlockEntityAnimPayload {
    pub pos: [i32; 3],
    pub controller_name: Option<String>,
}

/// Trigger a named animation on a singleton animatable (such as a `GeoItem` stack).
#[derive(Clone, Debug, PartialEq, Eq, mod_api::Wire)]
pub struct SingletonAnimTriggerPayload {
    pub syncable_id: String,
    pub instance_id: i64,
    pub controller_name: Option<String>,
    pub anim_name: String,
}

/// Stop a triggered animation on a singleton animatable.
#[derive(Clone, Debug, PartialEq, Eq, mod_api::Wire)]
pub struct StopTriggeredSingletonAnimPayload {
    pub syncable_id: String,
    pub instance_id: i64,
    pub controller_name: Option<String>,
}

/// Pending trigger or stop command received from the server for a client-side animatable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingAnimCommand {
    Trigger {
        controller_name: Option<String>,
        anim_name: String,
    },
    Stop {
        controller_name: Option<String>,
    },
}

/// Thread-safe queue of synced animation trigger/stop commands received from server payloads,
/// drained by renderers when driving each [`AnimatableManager`].
#[derive(Default)]
pub struct TriggerQueue {
    entities: Mutex<HashMap<u32, Vec<PendingAnimCommand>>>,
    block_entities: Mutex<HashMap<[i32; 3], Vec<PendingAnimCommand>>>,
    singletons: Mutex<HashMap<(String, i64), Vec<PendingAnimCommand>>>,
}

impl TriggerQueue {
    /// Create an empty trigger queue.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enqueue a trigger or stop command for an entity.
    pub fn push_entity(&self, entity_id: u32, cmd: PendingAnimCommand) {
        if let Ok(mut map) = self.entities.lock() {
            map.entry(entity_id).or_default().push(cmd);
        }
    }

    /// Enqueue a trigger or stop command for a block entity.
    pub fn push_block_entity(&self, pos: [i32; 3], cmd: PendingAnimCommand) {
        if let Ok(mut map) = self.block_entities.lock() {
            map.entry(pos).or_default().push(cmd);
        }
    }

    /// Enqueue a trigger or stop command for a singleton animatable (e.g. a `GeoItem` stack).
    pub fn push_singleton(&self, syncable_id: String, instance_id: i64, cmd: PendingAnimCommand) {
        if let Ok(mut map) = self.singletons.lock() {
            map.entry((syncable_id, instance_id)).or_default().push(cmd);
        }
    }

    /// Drain and apply any queued commands for `entity_id` onto `manager`.
    pub fn drain_entity(&self, entity_id: u32, manager: &mut AnimatableManager, current_tick: f64) {
        let cmds = self
            .entities
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&entity_id));
        if let Some(cmds) = cmds {
            apply_commands(manager, cmds, current_tick);
        }
    }

    /// Drain and apply any queued commands for `pos` onto `manager`.
    pub fn drain_block_entity(
        &self,
        pos: [i32; 3],
        manager: &mut AnimatableManager,
        current_tick: f64,
    ) {
        let cmds = self
            .block_entities
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&pos));
        if let Some(cmds) = cmds {
            apply_commands(manager, cmds, current_tick);
        }
    }

    /// Drain and apply any queued commands for `entity_id` that target a controller owned by
    /// `manager` (or unnamed broadcasts). Commands addressed to another controller name stay
    /// queued so multiple armour/feature layers on the same entity do not starve each other.
    pub fn drain_entity_matching(
        &self,
        entity_id: u32,
        manager: &mut AnimatableManager,
        current_tick: f64,
    ) {
        let matched = {
            let mut map = self
                .entities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(queue) = map.get_mut(&entity_id) else {
                return;
            };
            let mut take = Vec::new();
            let mut keep = Vec::new();
            for cmd in queue.drain(..) {
                let target_name = match &cmd {
                    PendingAnimCommand::Trigger {
                        controller_name, ..
                    }
                    | PendingAnimCommand::Stop { controller_name } => controller_name.as_deref(),
                };
                if target_name.is_none_or(|name| manager.has_controller(name)) {
                    take.push(cmd);
                } else {
                    keep.push(cmd);
                }
            }
            if keep.is_empty() {
                map.remove(&entity_id);
            } else {
                *queue = keep;
            }
            take
        };
        if !matched.is_empty() {
            apply_commands(manager, matched, current_tick);
        }
    }

    /// Drain and apply any queued commands for `(syncable_id, instance_id)` onto `manager`.
    pub fn drain_singleton(
        &self,
        syncable_id: &str,
        instance_id: i64,
        manager: &mut AnimatableManager,
        current_tick: f64,
    ) {
        let cmds = self
            .singletons
            .lock()
            .ok()
            .and_then(|mut map| map.remove(&(syncable_id.to_owned(), instance_id)));
        if let Some(cmds) = cmds {
            apply_commands(manager, cmds, current_tick);
        }
    }

    /// Clear all queued commands (called on client resource reload / disconnect).
    pub fn clear(&self) {
        if let Ok(mut m) = self.entities.lock() {
            m.clear();
        }
        if let Ok(mut m) = self.block_entities.lock() {
            m.clear();
        }
        if let Ok(mut m) = self.singletons.lock() {
            m.clear();
        }
    }
}

fn apply_commands(
    manager: &mut AnimatableManager,
    cmds: Vec<PendingAnimCommand>,
    current_tick: f64,
) {
    for cmd in cmds {
        match cmd {
            PendingAnimCommand::Trigger {
                controller_name,
                anim_name,
            } => {
                manager.trigger_anim(controller_name.as_deref(), &anim_name, current_tick);
            }
            PendingAnimCommand::Stop { controller_name } => {
                manager.stop_triggered_anim(controller_name.as_deref());
            }
        }
    }
}

/// Register all GeckoLib client-bound animation trigger/stop payloads on `registrar`.
pub(crate) fn register_payloads(registrar: &mut dyn Registrar) {
    let mut payloads = registrar.payload_handlers();
    let mut view = payloads.registrar("1");
    view.play_to_client_typed::<EntityAnimTriggerPayload>(
        PayloadId(ENTITY_ANIM_TRIGGER_ID.into()),
        |payload, _cx| {
            crate::runtime().triggers().push_entity(
                payload.entity_id,
                PendingAnimCommand::Trigger {
                    controller_name: payload.controller_name,
                    anim_name: payload.anim_name,
                },
            );
            Ok(())
        },
    );
    view.play_to_client_typed::<StopTriggeredEntityAnimPayload>(
        PayloadId(STOP_TRIGGERED_ENTITY_ANIM_ID.into()),
        |payload, _cx| {
            crate::runtime().triggers().push_entity(
                payload.entity_id,
                PendingAnimCommand::Stop {
                    controller_name: payload.controller_name,
                },
            );
            Ok(())
        },
    );
    view.play_to_client_typed::<BlockEntityAnimTriggerPayload>(
        PayloadId(BLOCK_ENTITY_ANIM_TRIGGER_ID.into()),
        |payload, _cx| {
            crate::runtime().triggers().push_block_entity(
                payload.pos,
                PendingAnimCommand::Trigger {
                    controller_name: payload.controller_name,
                    anim_name: payload.anim_name,
                },
            );
            Ok(())
        },
    );
    view.play_to_client_typed::<StopTriggeredBlockEntityAnimPayload>(
        PayloadId(STOP_TRIGGERED_BLOCK_ENTITY_ANIM_ID.into()),
        |payload, _cx| {
            crate::runtime().triggers().push_block_entity(
                payload.pos,
                PendingAnimCommand::Stop {
                    controller_name: payload.controller_name,
                },
            );
            Ok(())
        },
    );
    view.play_to_client_typed::<SingletonAnimTriggerPayload>(
        PayloadId(SINGLETON_ANIM_TRIGGER_ID.into()),
        |payload, _cx| {
            crate::runtime().triggers().push_singleton(
                payload.syncable_id,
                payload.instance_id,
                PendingAnimCommand::Trigger {
                    controller_name: payload.controller_name,
                    anim_name: payload.anim_name,
                },
            );
            Ok(())
        },
    );
    view.play_to_client_typed::<StopTriggeredSingletonAnimPayload>(
        PayloadId(STOP_TRIGGERED_SINGLETON_ANIM_ID.into()),
        |payload, _cx| {
            crate::runtime().triggers().push_singleton(
                payload.syncable_id,
                payload.instance_id,
                PendingAnimCommand::Stop {
                    controller_name: payload.controller_name,
                },
            );
            Ok(())
        },
    );
}
