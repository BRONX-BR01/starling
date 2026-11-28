//! Synced animation trigger/stop payloads using Sunrise's `#[derive(mod_api::Wire)]`,
//! replacing GeckoLib's custom Netty codecs without duplication.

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
