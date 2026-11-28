//! Typed `Wire` payloads for JEI client-server communication (cheat mode & server transfer).
//!
//! Mirrors `mezz.jei.common.network.packets.*`:
//! - `RequestCheatPermission` (C2S) / `CheatPermission` (S2C)
//! - `GiveItemStack` (C2S)
//! - `SetHotbarItemStack` (C2S)
//! - `DeletePlayerItem` (C2S)

use mod_api::{ItemStack, PayloadId, Wire};

/// Payload channel IDs under the `jei:` namespace.
pub const REQUEST_CHEAT_PERMISSION_ID: &str = "jei:request_cheat_permission";
pub const CHEAT_PERMISSION_ID: &str = "jei:cheat_permission";
pub const GIVE_ITEM_STACK_ID: &str = "jei:give_item_stack";
pub const SET_HOTBAR_ITEM_STACK_ID: &str = "jei:set_hotbar_item_stack";
pub const DELETE_PLAYER_ITEM_ID: &str = "jei:delete_player_item";

/// C2S: client asks whether it has server permission to use JEI cheat mode.
#[derive(Clone, Debug, PartialEq, Eq, Wire)]
pub struct RequestCheatPermission;

/// S2C: server tells the client whether JEI cheat mode is permitted.
#[derive(Clone, Debug, PartialEq, Eq, Wire)]
pub struct CheatPermission {
    pub has_permission: bool,
}

/// C2S: client requests giving `stack` to the player (only honoured when permitted).
#[derive(Clone, Debug, PartialEq, Wire)]
pub struct GiveItemStack {
    pub stack: ItemStack,
}

/// C2S: client requests setting hotbar slot `0..9` to `stack` (only honoured when permitted).
#[derive(Clone, Debug, PartialEq, Wire)]
pub struct SetHotbarItemStack {
    pub slot: u32,
    pub stack: ItemStack,
}

/// C2S: client requests deleting the carried cursor item (only honoured when permitted).
#[derive(Clone, Debug, PartialEq, Eq, Wire)]
pub struct DeletePlayerItem;

/// Build a JEI payload channel ID.
pub fn payload_id(raw: &str) -> PayloadId {
    PayloadId(raw.to_owned())
}
