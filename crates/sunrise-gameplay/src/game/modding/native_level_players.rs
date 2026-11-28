//! Level player visits and chunk/entity tracking queries. The level visit
//! resolves UUIDs from the spawn code's player enumeration so a guest's turn
//! names its player once, excluding anyone who cannot resolve.
use crate::game::ServerGame;
pub use core::ops::ControlFlow;
use mod_api::{
    ChunkRef, EntityReadError, EntityRef, LevelReadError, LevelRef, PayloadBundle,
    PayloadSendError, PayloadTarget, PlayerRef,
};
use sunrise_sim::raw_payloads::ValidatedBundle;

impl ServerGame<'_> {
    /// Validate `bundle` once at the engine boundary, resolve `target`'s recipients, and queue
    /// the bundle atomically on each recipient's connection.
    pub(in crate::game) fn send_bundled_payloads(
        &mut self,
        target: PayloadTarget<'_>,
        bundle: &PayloadBundle,
    ) -> Result<u32, PayloadSendError> {
        let validated = ValidatedBundle::validate(bundle)?;
        match target {
            PayloadTarget::Players(players) => {
                Ok(self.queue_validated_bundle_to_slice(players, &validated))
            }
            PayloadTarget::All => {
                let players = self.native_server_players();
                Ok(self.queue_validated_bundle_to_slice(&players, &validated))
            }
            PayloadTarget::InLevel(level) => {
                let mut players = Vec::new();
                if self
                    .level_visit_online_players(level, &mut |player| {
                        players.push(player);
                        ControlFlow::Continue(())
                    })
                    .is_err()
                {
                    return Ok(0);
                }
                Ok(self.queue_validated_bundle_to_slice(&players, &validated))
            }
            PayloadTarget::Near {
                level,
                pos,
                radius,
                except,
            } => {
                let mut near = Vec::new();
                let radius_squared = radius * radius;
                if self
                    .level_visit_online_players(level, &mut |player| {
                        if Some(player) != except
                            && self.entity_position(player.entity()).is_some_and(|at| {
                                let [dx, dy, dz] = [at[0] - pos[0], at[1] - pos[1], at[2] - pos[2]];
                                dx * dx + dy * dy + dz * dz < radius_squared
                            })
                        {
                            near.push(player);
                        }
                        ControlFlow::Continue(())
                    })
                    .is_err()
                {
                    return Ok(0);
                }
                Ok(self.queue_validated_bundle_to_slice(&near, &validated))
            }
            PayloadTarget::TrackingChunk(chunk) => {
                let mut watchers = Vec::new();
                match self.chunk_visit_watchers(chunk, &mut |player| {
                    watchers.push(player);
                    ControlFlow::Continue(())
                }) {
                    Ok(_) => Ok(self.queue_validated_bundle_to_slice(&watchers, &validated)),
                    Err(LevelReadError::Stale) => Ok(0),
                    Err(LevelReadError::Unavailable) => Err(PayloadSendError::Unavailable),
                }
            }
            PayloadTarget::TrackingEntity { entity, and_self } => {
                let mut players = Vec::new();
                match self.entity_visit_trackers(entity, &mut |player| {
                    players.push(player);
                    ControlFlow::Continue(())
                }) {
                    Ok(_) => (),
                    Err(EntityReadError::Stale) => return Ok(0),
                    Err(EntityReadError::Unavailable) => return Err(PayloadSendError::Unavailable),
                }
                if and_self {
                    let own = self
                        .native_server_players()
                        .into_iter()
                        .find(|player| player.entity() == entity);
                    if let Some(own) = own.filter(|player| !players.contains(player)) {
                        players.push(own);
                    }
                }
                Ok(self.queue_validated_bundle_to_slice(&players, &validated))
            }
            _ => Ok(0),
        }
    }

    fn queue_validated_bundle_to_slice(
        &mut self,
        players: &[PlayerRef],
        validated: &ValidatedBundle<'_>,
    ) -> u32 {
        players
            .iter()
            .filter(|player| {
                self.queue_checked_bundle_to_player(**player, validated)
                    .is_ok()
            })
            .count() as u32
    }
    /// `ServerLevel.players`: the online players of an open server level, each once.
    pub(in crate::game) fn level_visit_online_players(
        &self,
        level: LevelRef,
        visit: &mut dyn FnMut(PlayerRef) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, LevelReadError> {
        self.native_level_world_result(level)?;
        Ok(self
            .level_player_uuids(level.dimension_id())
            .filter_map(|uuid| self.player(uuid))
            .try_for_each(visit))
    }

    /// `ChunkMap.TrackedEntity.seenBy`: the players of the level in place whose tracker holds
    /// the entity, other than the entity itself.
    pub fn entity_visit_trackers(
        &self,
        entity: EntityRef,
        visit: &mut dyn FnMut(PlayerRef) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, EntityReadError> {
        let target = self.native_server_entity_target(entity)?;
        if self.target_level(target).key() != self.common.dim.key() {
            return Err(EntityReadError::Unavailable);
        }
        let id = entity.id() as i32;
        Ok(self
            .server
            .lan
            .iter()
            .flat_map(|h| h.hub.guests.iter().map(move |g| (&h.hub, g)))
            .filter(|(hub, g)| hub.here(g) && g.entity_id != id && g.tracker.is_tracking(id))
            .filter_map(|(_, g)| self.player(g.uuid))
            .try_for_each(visit))
    }

    /// `ChunkMap.getPlayers(pos, false)`: the players the chunk was sent to and is
    /// inside the view of.
    pub(in crate::game) fn chunk_visit_watchers(
        &self,
        chunk: ChunkRef,
        visit: &mut dyn FnMut(PlayerRef) -> ControlFlow<()>,
    ) -> Result<ControlFlow<()>, LevelReadError> {
        self.native_level_world_result(chunk.level())?;
        let dimension = chunk.level().dimension_id();
        let [x, z] = chunk.pos();
        Ok(self
            .server
            .lan
            .iter()
            .flat_map(|h| h.hub.guests.iter())
            .filter(|g| g.tracks_chunk(dimension, (x, z)))
            .filter_map(|g| self.player(g.uuid))
            .try_for_each(visit))
    }
}

use sunrise_gameplay_common::game::native_entity_refs_common::{
    NativeEntityRefsCommonGameExt1 as _, NativeEntityRefsCommonGameExt5 as _,
};

use sunrise_gameplay_common::game::native_level_refs_common::NativeLevelRefsCommonGameExt1 as _;

use sunrise_gameplay_common::game::native_server::NativeServerGameExt1 as _;

use sunrise_gameplay_common::game::payload_transport::PayloadTransportGameExt1 as _;
