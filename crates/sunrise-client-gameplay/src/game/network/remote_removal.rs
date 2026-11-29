//! Removing entities a server dropped (`RemoveEntities`), out of remote.rs,
//! which may not grow.
use crate::game::ClientGame;

impl ClientGame<'_> {
    pub fn remove_entity(&mut self, id: i32) {
        self.remove_entities(&[id]);
    }

    /// `ClientboundRemoveEntitiesPacket`: a packet's ids go together, the big
    /// entity lists filtered once (#13007), each id's own cleanup in order.
    pub(in crate::game::client_side) fn remove_entities(&mut self, ids: &[i32]) {
        let removed: sunrise_level::fast_hash::FxHashSet<u32> =
            ids.iter().map(|&id| id as u32).collect();
        let mut vehicles = sunrise_level::fast_hash::FxHashSet::default();
        let mut include = |id| {
            if removed.contains(&id) {
                vehicles.insert(id);
            }
        };
        if let Some(r) = &self.client.remote {
            for seat in r.passenger_vehicles.values() {
                include(seat.vehicle);
            }
        }
        // Shared/server riding paths can also set these links without a
        // SetPassengers entry. Preserve their cleanup, scanning once per packet.
        for m in &self.common.entities.mobs {
            if let Some(id) = m.extra.mount {
                include(id);
            }
            if m.extra.rider.is_some() {
                include(m.id);
            }
        }
        for id in self
            .client
            .text_displays
            .0
            .values()
            .filter_map(|d| d.vehicle)
            .chain(
                self.common
                    .entities
                    .armor_stands
                    .iter()
                    .filter_map(|a| a.vehicle),
            )
            .chain(self.client.interactions.values().filter_map(|i| i.vehicle))
            .chain(
                self.common
                    .entities
                    .boats
                    .iter()
                    .filter(|b| b.paddle_controller)
                    .map(|b| b.id),
            )
            .chain(self.common.riding)
        {
            include(id);
        }
        // Retain removed camera entity snapshot until SetCamera replaces it (vanilla 26.3).
        self.detach_camera_if_matching(|cam_id| removed.contains(&(cam_id as u32)));
        let notify_leave = mod_api::__private::listened(mod_api::HookId::EntityLeaveLevel);
        let mut left: Vec<(u32, String)> = Vec::new();
        // Snapshot before removing passenger keys: a removed passenger can
        // precede its vehicle, whose other seat state still needs clearing.
        for &id in ids {
            self.detach_remote_tracking_entity(id);
            self.client.audio.0.remove_sound_entity(id as u32);
            // Entity.setRemoved detaches every passenger, even when no empty
            // SetPassengers packet preceded the vehicle's removal. Otherwise
            // mobs and other players keep their passenger pose after it is gone.
            if vehicles.contains(&(id as u32)) {
                self.remote_clear_passengers(id);
            }
            // Before the crystals go: the dragon's beam index follows them.
            self.remove_remote_dragon(id);
            self.common.entities.crystals.retain(|c| c.id != id as u32);
            self.remove_remote_object(id as u32);
            self.remove_remote_small_projectiles(id as u32);
            self.common.persist.uuids.remove(&(id as u32));
            if let Some(r) = self.client.remote.as_mut() {
                Self::forget_remote_general(r, id);
                if let Some(old_uuid) = r.level_entity_uuids.remove(&id)
                    && r.level_uuids.get(&old_uuid) == Some(&id)
                {
                    r.level_uuids.remove(&old_uuid);
                }
                r.glowing.remove(&id);
                if let Some(tracked) = r.entities.remove(&id)
                    && notify_leave
                {
                    left.push((id as u32, tracked.kind));
                }
                r.synced_attributes.remove(&id);
                r.passenger_vehicles.remove(&(id as u32));
                r.lerps.remove(&id);
                r.cart_lerps.remove(&id);
                r.stepped.remove(&id);
                r.head_lerps.remove(&id);
                r.pending_items.remove(&id);
            }
        }
        let keep = |id: u32| {
            if ids.len() > 1 {
                !removed.contains(&id)
            } else {
                ids.first().is_none_or(|&removed| id != removed as u32)
            }
        };
        self.common.entities.mobs.retain(|m| keep(m.id));
        self.common.entities.orbs.retain(|o| keep(o.id));
        self.common.entities.dropped.retain(|d| keep(d.id));
        self.common.entities.falling.retain(|f| keep(f.id));
        self.common.entities.tnts.retain(|t| keep(t.id));
        if let Some(r) = self.client.remote.as_mut() {
            r.passenger_vehicles.retain(|_, seat| keep(seat.vehicle));
        }
        if !left.is_empty() {
            let dimension = self
                .client
                .remote
                .as_ref()
                .and_then(|r| r.heard_level.clone())
                .unwrap_or_else(|| self.common.dim.id().to_owned());
            for (id, kind) in left {
                self.native_entity_leave_level(&dimension, id, &kind);
            }
        }
    }

    /// Fire client-side `entity_leave_level` for every tracked remote entity being dropped with
    /// `dimension` (after clearing `r.entities`), in ascending entity ID order.
    pub(in crate::game::client_side) fn notify_all_remote_entities_leave(
        &mut self,
        dimension: &str,
    ) {
        if !mod_api::__private::listened(mod_api::HookId::EntityLeaveLevel) {
            if let Some(r) = self.client.remote.as_mut() {
                r.entities.clear();
            }
            return;
        }
        let mut left: Vec<(u32, String)> = self
            .client
            .remote
            .as_mut()
            .map(|r| {
                r.entities
                    .drain()
                    .map(|(id, tracked)| (id as u32, tracked.kind))
                    .collect()
            })
            .unwrap_or_default();
        left.sort_unstable_by_key(|(id, _)| *id);
        for (id, kind) in left {
            self.native_entity_leave_level(dimension, id, &kind);
        }
    }
}

#[cfg(test)]
mod client_entity_leave_level_tests {
    use crate::game::client_side::native_client_session::tests::logged_client;
    use crate::game::client_side::native_entity_refs::tests::with_client_game;
    use mod_api::{EntityLeaveLevelEvent, Hooks, HostSide, ModEntry};
    use std::sync::{Arc, Mutex};
    use sunrise_protocol::packets::play::{self, Clientbound as C};

    struct LeaveRecorder(Arc<Mutex<Vec<(bool, String, u32, String)>>>);

    #[mod_api::__subscriptions]
    impl Hooks for LeaveRecorder {
        fn entity_leave_level(&self, host: HostSide<'_>, event: &mut EntityLeaveLevelEvent<'_>) {
            let is_client = matches!(host, HostSide::Client(_));
            self.0.lock().unwrap().push((
                is_client,
                event.dimension.to_owned(),
                event.entity,
                event.kind.to_owned(),
            ));
        }
    }

    #[test]
    #[ignore = "daily"]
    fn client_remove_entities_and_level_unload_fire_entity_leave_level_on_client_side() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mods: mod_api::Mods = vec![ModEntry::new(
            "leave_recorder",
            Box::new(LeaveRecorder(Arc::clone(&log))),
        )]
        .into();
        mod_platform::testing::with_mods(mods, || {
            with_client_game(|game| {
                let _server = logged_client(game);
                let zombie_type = game
                    .client
                    .remote
                    .as_ref()
                    .unwrap()
                    .builtin
                    .get("minecraft:entity_type")
                    .and_then(|t| t.id("minecraft:zombie"))
                    .unwrap();
                let cow_type = game
                    .client
                    .remote
                    .as_ref()
                    .unwrap()
                    .builtin
                    .get("minecraft:entity_type")
                    .and_then(|t| t.id("minecraft:cow"))
                    .unwrap();
                for (id, kind_id) in [(41, zombie_type), (42, cow_type)] {
                    game.handle_packet(C::AddEntity(play::AddEntity {
                        id,
                        uuid: id as u128,
                        kind: kind_id,
                        position: [0.0, 64.0, 0.0],
                        velocity: [0.0; 3],
                        pitch: 0,
                        yaw: 0,
                        head_yaw: 0,
                        data: 0,
                    }))
                    .unwrap();
                }

                // 1. RemoveEntities fires client-side entity_leave_level after removing id 41.
                game.handle_packet(C::RemoveEntities(play::RemoveEntities { ids: vec![41] }))
                    .unwrap();
                assert!(
                    !game
                        .client
                        .remote
                        .as_ref()
                        .unwrap()
                        .entities
                        .contains_key(&41),
                    "removed entity must be gone before entity_leave_level runs"
                );
                assert_eq!(
                    *log.lock().unwrap(),
                    vec![(
                        true,
                        "minecraft:overworld".to_owned(),
                        41,
                        "minecraft:zombie".to_owned()
                    )]
                );

                // 2. Unloading the client level fires client-side entity_leave_level for remaining
                //    tracked entities (id 42).
                log.lock().unwrap().clear();
                game.notify_all_remote_entities_leave("minecraft:overworld");
                assert_eq!(
                    *log.lock().unwrap(),
                    vec![(
                        true,
                        "minecraft:overworld".to_owned(),
                        42,
                        "minecraft:cow".to_owned()
                    )]
                );
            });
        });
    }
}
