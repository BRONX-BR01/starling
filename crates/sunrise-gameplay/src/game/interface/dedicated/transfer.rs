//! A proxy's requests on the control endpoint, for a player it moves between two servers:
//! `player-expect <uuid> [seconds]` (the target is told who is coming; its login is held),
//! `player-drop <uuid>` (the target forgets it, and lets a held player go),
//! `player-export <uuid> [freeze]` (the source answers with the player's record) and
//! `player-release <uuid> <hand-over> moved [announce] | abort` (the source lets the player go),
//! `player-import <uuid> <json>` and `player-confirm <uuid> <hand-over>` (the target takes the
//! record and lets the held player in), and `transfer-status` (the counts a proxy reads before
//! it sends players here). They run
//! between two ticks, on the server thread, so the player is never caught half-way through a
//! tick. The rules are `lan/arrivals.rs`'s. All of them are refused while `server.toml`'s
//! `[transfer]` is off, and those that bring a player in once the server has begun to stop.
use serde_json::{Value, json};
use std::time::Instant;
use sunrise_gameplay_common::game::Dim;
use sunrise_protocol::packets::play::{self, Clientbound as C};
use sunrise_sim::lan::arrivals;

impl crate::game::ServerGame<'_> {
    /// A proxy's `player-*` request; the reply is one JSON line, `{"ok": true, ...}` or
    /// `{"error": "..."}`. Each request writes one line to the log with what became of it
    /// (`arrivals::request_log`): a hand-over that failed leaves a trace.
    pub(super) fn player_request(&mut self, verb: &str, args: &str) -> Value {
        // The name is read before the request runs: a release or a drop takes the player away.
        let name = args
            .split_whitespace()
            .next()
            .and_then(arrivals::parse_uuid)
            .and_then(|uuid| {
                self.server
                    .lan
                    .as_ref()?
                    .hub
                    .guests
                    .iter()
                    .find(|g| g.uuid == uuid)
                    .map(|g| g.name.clone())
            });
        let reply = self.run_player_request(verb, args);
        let (level, line) = arrivals::request_log(verb, name.as_deref(), args, &reply);
        super::log(level, &line);
        reply
    }

    /// Once a stop has begun (`/stop` from the console, a player or the control endpoint, or a stop
    /// signal), the transfers know it before the next request is answered: what would bring a player
    /// in is refused from then on, and the ways out stay open (`arrivals::Transfers::stopping`).
    pub(super) fn note_stopping(&mut self, stop: bool) {
        let stopping = stop || sunrise_threads::stop_requests() > 0;
        if let Some(transfers) = self
            .server
            .lan
            .as_mut()
            .and_then(|h| h.hub.transfers.as_mut())
        {
            transfers.stopping |= stopping;
        }
    }

    /// Whether the tick loop ends now. A stop (`/stop`, a stop signal) ends it at once, unless
    /// `[transfer]` is on and players are here: the stop then waits for a proxy to move them out
    /// (`arrivals::StopWait`), every login refused, the server ticking on. A second `stop` ends the
    /// wait; a second signal ends the process (`sunrise_threads::catch_stop_signals`).
    pub(super) fn stop_now(&mut self, state: &super::ServerState) -> bool {
        let asked = std::mem::take(&mut state.lists.lock().unwrap().stop);
        let stop = asked || sunrise_threads::stop_requests() > 0;
        let Some(host) = self.server.lan.as_mut() else {
            return stop;
        };
        let waiting = host
            .hub
            .transfers
            .as_ref()
            .is_some_and(|t| t.stop_wait.is_some());
        if !stop && !waiting {
            return false;
        }
        let (placed, frozen) = arrivals::placed_and_frozen(&host.hub);
        let Some(transfers) = host.hub.transfers.as_mut() else {
            return stop;
        };
        let now = Instant::now();
        // A freeze lasts ticks: how long one takes now, for `check_freeze`.
        let period = arrivals::tick_period(self.common.clock.tick_duration(), state.transfer_tps());
        match &mut transfers.stop_wait {
            None => {
                transfers.stopping = true;
                let wait = arrivals::StopWait::start(&transfers.settings, now, period);
                let Some(wait) = wait.filter(|_| placed > 0) else {
                    return true;
                };
                transfers.stop_wait = Some(wait);
                host.hub.lan.shared.refuse_logins();
                super::log(
                    "INFO",
                    &arrivals::stop_wait_line(transfers.settings.stop_wait),
                );
                false
            }
            Some(_) if asked => {
                super::log("INFO", "A second stop: stopping now");
                true
            }
            Some(wait) => {
                wait.period = period;
                let over = wait.over(now, placed, frozen);
                if over && frozen > 0 {
                    super::log(
                        "WARN",
                        &format!(
                            "Stopping with {frozen} hand-over(s) still frozen: their players are saved here"
                        ),
                    );
                }
                over
            }
        }
    }

    /// `transfer-status`: the counts a proxy reads before it sends players here
    /// (`arrivals::status_request`). A proxy asks it every few seconds, so it writes nothing to
    /// the log.
    pub(super) fn transfer_status(&self) -> Value {
        match self.server.lan.as_ref() {
            Some(host) => arrivals::status_request(&host.hub, Instant::now()),
            None => json!({ "error": "the server is not open to players" }),
        }
    }

    fn run_player_request(&mut self, verb: &str, args: &str) -> Value {
        let Some(host) = self.server.lan.as_ref() else {
            return json!({ "error": "the server is not open to players" });
        };
        if host.hub.transfers.is_none() {
            return json!({ "error": arrivals::OFF });
        }
        match verb {
            "player-expect" => match self.server.lan.as_mut() {
                Some(host) => arrivals::expect_request(&mut host.hub, args, Instant::now()),
                None => json!({ "error": "the server is not open to players" }),
            },
            "player-drop" => match self.server.lan.as_mut() {
                Some(host) => arrivals::drop_request(&mut host.hub, args),
                None => json!({ "error": "the server is not open to players" }),
            },
            "player-export" => self.player_export(args),
            "player-import" => self.player_import(args),
            "player-confirm" => self.player_confirm(args),
            "player-release" => match self.server.lan.as_mut() {
                Some(host) => arrivals::release_request(&mut host.hub, args),
                None => json!({ "error": "the server is not open to players" }),
            },
            other => json!({ "error": format!("unknown request {other:?}") }),
        }
    }

    /// `player-export <uuid> [freeze]`: closes the player's menus as vanilla does when a menu closes
    /// (the cursor stack and the crafting grids go back into the inventory), then answers with the
    /// player's record (`arrivals::export_record`). With `freeze`, a hand-over starts: the player's
    /// own inputs stop being acted on until it ends, and a later export answers with the same record.
    fn player_export(&mut self, args: &str) -> Value {
        let mut parts = args.split_whitespace();
        let Some(uuid) = parts.next().and_then(arrivals::parse_uuid) else {
            return json!({ "error": "player-export needs the player's unique id" });
        };
        let freeze = match parts.next() {
            None => false,
            Some("freeze") => true,
            Some(_) => return json!({ "error": "the only option of player-export is freeze" }),
        };
        if parts.next().is_some() {
            return json!({ "error": "player-export takes a unique id and at most freeze" });
        }
        self.export_from(uuid, freeze)
    }

    /// `player-import <uuid> <json>`: applies a record to the held player (`lan/import.rs`), with
    /// its advancements and statistics, which need the game's tree and counters, and the mods'
    /// attachments. Unless the request says `"place": false`, it then places the player as
    /// `player-confirm` does, its file written first.
    fn player_import(&mut self, args: &str) -> Value {
        let Some((id, request)) = args.trim().split_once(char::is_whitespace) else {
            return json!({ "error": "player-import needs a unique id and a request" });
        };
        let Some(uuid) = arrivals::parse_uuid(id) else {
            return json!({ "error": "player-import needs the player's unique id" });
        };
        let request: Value = match serde_json::from_str(request.trim()) {
            Ok(v) => v,
            Err(e) => return json!({ "error": format!("the request is not JSON: {e}") }),
        };
        // The held player's level, which a recentring import asks readiness against: the level in
        // place, or the parked one it is held in (the server swaps the levels between ticks).
        let Some(hub) = self.server.lan.as_ref().map(|host| &host.hub) else {
            return json!({ "error": "the server is not open to players" });
        };
        let dimension = (hub.guests.iter())
            .find(|g| g.uuid == uuid && g.held && !g.placed)
            .map_or_else(|| hub.config.dimension.clone(), |g| g.dimension.clone());
        let parked = (dimension != hub.config.dimension)
            .then(|| self.server.levels.0.parked.get(&Dim::from_id(&dimension)))
            .flatten();
        let ticking = parked.map_or_else(|| self.server.tickets.0.levels(), |p| p.ticket_levels());
        let world: &sunrise_level::world::World = match parked {
            Some(p) => &p.world,
            None => &self.common.world,
        };
        let streaming: &sunrise_level::chunk_streamer::ChunkState = match parked {
            Some(p) => &p.streaming,
            None => &self.server.streaming,
        };
        let in_place = parked.is_some() || dimension == hub.config.dimension;
        let Some(host) = self.server.lan.as_mut() else {
            return json!({ "error": "the server is not open to players" });
        };
        // A retry after the commit, whose reply was lost: the player is placed from this
        // hand-over already, and the answer is the same.
        let retried = request["record"]["handover"]
            .as_str()
            .and_then(arrivals::parse_handover)
            .and_then(|id| host.hub.placed_arrival(uuid, id).map(|g| (id, g)));
        if let Some((id, i)) = retried {
            return json!({
                "ok": true,
                "handover": arrivals::handover_text(id),
                "placed": true,
                "announced": host.hub.guests[i].arrival_announce,
                "recentered": host.hub.guests[i].arrival_recentered,
                "retried": true,
            });
        }
        let level = in_place.then(|| sunrise_sim::lan::hub::LevelNow {
            dimension: &dimension,
            world,
            streaming: Some(streaming),
            ticking: Some(&ticking),
        });
        let result = sunrise_sim::lan::import::import_player(
            &mut host.hub,
            self.common.motion.attributes(),
            uuid,
            &request,
            level,
        );
        match result {
            Ok(done) => {
                self.take_arrival_records(uuid, &done);
                self.sync_replaced_book_settings(uuid);
                let handover = arrivals::handover_text(done.handover);
                let placed = if done.place {
                    self.place_arrival(uuid, done.handover)
                } else {
                    Ok(false)
                };
                match placed {
                    Ok(placed) => json!({
                        "ok": true,
                        "handover": handover,
                        "parts": done.parts,
                        "placed": placed,
                        "announced": done.announce,
                        "recentered": done.recentered,
                    }),
                    Err(e) => json!({ "error": e }),
                }
            }
            Err(e) => json!({ "error": e }),
        }
    }

    /// What an import brought that the game keeps itself: the advancements (`PlayerAdvancements
    /// .applyFrom` drops those this server lacks) and the statistics.
    fn take_arrival_records(&mut self, uuid: u128, done: &sunrise_sim::lan::import::Imported) {
        let tree = self.advancement_tree();
        let host = self.server.lan.as_mut().expect("server host is present");
        let Some(index) = host.hub.guests.iter().position(|g| g.uuid == uuid) else {
            return;
        };
        host.hub.guests.update(index, |g| {
            if let Some(saved) = &done.advancements {
                let mut progress = sunrise_sim::advancements::Progress::from_json(saved);
                progress
                    .criteria
                    .retain(|id, _| tree.by_id.contains_key(id));
                g.advancements = progress;
                g.advancements_loaded = true;
            }
            if let Some(stats) = &done.stats {
                let play = host.play.entry(g.conn).or_default();
                play.stats = crate::game::stats::Stats::from_json(stats);
                play.stats.mark_all_dirty();
            }
        });
    }

    /// `player-confirm <uuid> <hand-over>`: places a held player whose record of that hand-over was
    /// imported without placing it.
    fn player_confirm(&mut self, args: &str) -> Value {
        let Some(host) = self.server.lan.as_ref() else {
            return json!({ "error": "the server is not open to players" });
        };
        match arrivals::confirm_args(&host.hub, args) {
            // A retry after the commit, whose reply was lost: the same answer.
            Ok((uuid, id)) if host.hub.placed_arrival(uuid, id).is_some() => {
                let i = host.hub.placed_arrival(uuid, id).unwrap_or_default();
                json!({
                    "ok": true,
                    "placed": true,
                    "announced": host.hub.guests[i].arrival_announce,
                    "retried": true,
                })
            }
            Ok((uuid, id)) => match self.place_arrival(uuid, id) {
                Ok(_) => {
                    let announced = self
                        .server
                        .lan
                        .as_ref()
                        .expect("server host is present")
                        .hub
                        .guests
                        .iter()
                        .find(|g| g.uuid == uuid)
                        .is_some_and(|g| g.arrival_announce);
                    json!({ "ok": true, "placed": true, "announced": announced })
                }
                Err(e) => json!({ "error": e }),
            },
            Err(e) => json!({ "error": e }),
        }
    }

    /// The hand-over's commit point on the target: the arrival's player file, advancements and
    /// statistics are written, synchronously, then it is placed. Only then does the reply say
    /// `ok`, so a proxy that sends `player-release moved` to the source after it knows a copy of
    /// the player is on disk here. When the file cannot be written the player stays held and
    /// imported: the proxy can confirm again or drop it.
    fn place_arrival(&mut self, uuid: u128, id: u128) -> Result<bool, String> {
        self.server
            .lan
            .as_ref()
            .expect("server host is present")
            .hub
            .imported_arrival(uuid, id)?;
        // An autosave of this player still in flight must not land after this write.
        // Its completion fires save hooks, so the Host must still see the server.
        let _ = self.finish_player_autosaves(true);
        let host = self.server.lan.as_mut().expect("server host is present");
        let i = host.hub.imported_arrival(uuid, id)?;
        let g = host.hub.guests.take_for_save(i);
        let written = sunrise_sim::lan::playerdata::save_now(
            &g,
            &self.server.world_root,
            self.common.res.items(),
        )
        .and_then(|()| {
            self.write_arrival_records(
                self.server.lan.as_ref().expect("server host is present"),
                &g,
            )
        });
        let name = g.name.clone();
        let host = self.server.lan.as_mut().expect("server host is present");
        host.hub.guests.insert(i, g);
        written?;
        let announced = host.hub.confirm_arrival(uuid, id)?;
        let directory = sunrise_sim::lan::playerdata::directory(&self.server.world_root);
        self.native_player_save_to_file(uuid, &name, &directory);
        self.arrival_placed(uuid, &name, announced);
        Ok(true)
    }

    /// What the game does once a held player is placed: the log's lines, and the mods' "logged
    /// in" (`native_player_logged_in`), which a held login did not send, so a placed arrival
    /// is heard of as any login and its leaving later is not the mods' first word of it.
    fn arrival_placed(&mut self, uuid: u128, name: &str, announced: bool) {
        super::log("INFO", &arrivals::placed_line(name));
        if announced {
            super::log("INFO", &format!("System chat: {name} joined the game"));
        }
        self.announce_login(uuid, name);
    }

    fn export_from(&mut self, uuid: u128, freeze: bool) -> Value {
        let host = self.server.lan.as_ref().expect("server host is present");
        let i = match arrivals::check_exportable(&host.hub, uuid) {
            Ok(i) => i,
            Err(why) => return json!({ "error": why }),
        };
        if host.hub.guests[i].is_fake() {
            return json!({ "error": "fake players cannot be exported" });
        }
        if freeze && let Err(why) = arrivals::check_freeze(&host.hub, i, Instant::now()) {
            return json!({ "error": why });
        }
        // A repeat while the hand-over lasts: the same record, and nothing touched.
        if let Some(h) = &host.hub.guests[i].handover {
            return arrivals::export_reply(&host.hub, i, h.record.clone());
        }
        let conn = host.hub.guests[i].conn;
        let window = host.hub.guests[i].menu.as_ref().map(|m| m.window);
        // The menu closes in the player's own level, as when it leaves (`game/network/lan/mod.rs`'s close of
        // every guest): a chest's lid, a villager's trade and a dropped cursor stack belong there.
        let back = self.common.dim;
        let level = Dim::from_id(&host.hub.guests[i].dimension);
        if let Err(e) = self.enter_level(level) {
            return json!({ "error": format!("the player's level could not be opened: {e}") });
        }
        let hold = self.guest_close_menus_for_save(conn);
        if let Err(e) = self.enter_level(back) {
            log::error!("could not reopen {}: {e}", back.id());
        }
        let host = self.server.lan.as_mut().expect("server host is present");
        let Some(i) = host.hub.guests.iter().position(|g| g.conn == conn) else {
            self.resume_menu_opens(hold);
            return json!({ "error": "that player is not connected to this server" });
        };
        // The player may stay (a hand-over that does not finish): its client closes the menu too
        // and shows the inventory as it now is.
        if let Some(container) = window {
            host.hub
                .send_to(conn, &C::ContainerClose(play::ContainerClose { container }));
        }
        host.hub.send_inventory(i);
        let advancements = if self.common.adv.tree.list.is_empty() {
            Value::Null
        } else {
            host.hub.guests[i]
                .advancements
                .to_json(&self.common.adv.tree, sunrise_world::DATA_VERSION)
        };
        let stats = host
            .play
            .get(&conn)
            .map_or(Value::Null, |p| p.stats.to_json());
        let records = arrivals::Records {
            advancements,
            stats,
        };
        match arrivals::export_record(&mut host.hub, i, freeze, records) {
            Ok(record) => {
                let reply = arrivals::export_reply(&host.hub, i, record);
                // The player leaves with the record: a menu the close asked for never opens.
                self.discard_menu_opens(hold);
                reply
            }
            Err(e) => {
                self.resume_menu_opens(hold);
                json!({ "error": e })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use std::sync::{
        Arc,
        atomic::{AtomicI32, AtomicUsize},
        mpsc::{Receiver, channel},
    };
    use sunrise_gameplay_common::game::Dim;
    use sunrise_protocol::packets::configuration::ClientInformation;
    use sunrise_protocol::packets::play::Clientbound as C;
    use sunrise_sim::lan::{Joined, Out, PlayerSender, arrivals, guest::Guest};

    const NETHER: &str = "minecraft:the_nether";
    const UUID: u128 = 0x123e4567_e89b_12d3_a456_426614174000;

    /// The centre and forget packets waiting in a guest's channel, in order, as the kit cases
    /// write them.
    fn centres_and_forgets(rx: &Receiver<Out>) -> Vec<String> {
        let mut out = Vec::new();
        let mut one = |body: &[u8]| {
            let mut r = sunrise_protocol::buf::Reader::new(body);
            let id = r.varint().unwrap();
            match C::decode(id, r.rest()) {
                Ok(C::SetChunkCacheCenter(p)) => out.push(format!("center {} {}", p.x, p.z)),
                Ok(C::ForgetLevelChunk(p)) => out.push(format!("forget {} {}", p.pos[0], p.pos[1])),
                _ => {}
            }
        };
        while let Ok(o) = rx.try_recv() {
            match o {
                Out::Packet(b) => one(&b),
                Out::Packets(bs) => bs.iter().for_each(|b| one(b)),
                _ => {}
            }
        }
        out
    }

    /// `player-import` for a player held in a parked level (the Nether, the Overworld in place, as
    /// between two levels' ticks) asks the held player's own level's readiness before its view
    /// follows the record: what became ready there since its last poll lands against the old view,
    /// as a vanilla move's `updateChunkTracking` does after the executor's readiness. The centre
    /// and forgets are the JVM kit's case `ready_before_a_view_exit`: (0, 0) sent, (2, 0) ready just
    /// before a move from (0, 0) to (7, 0), which drops it silently and forgets the rest of the old
    /// view.
    #[test]
    #[ignore = "daily"]
    fn a_held_players_import_in_a_parked_level_forgets_as_a_vanilla_move_does() {
        let cases: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../sunrise-sim/src/lan/hub/chunk_send_cases.json"
        ))
        .unwrap();
        let case = (cases.as_array().unwrap().iter())
            .find(|c| c["name"] == "ready_before_a_view_exit")
            .unwrap();
        let vanilla: Vec<&str> = (case["vanilla"].as_array().unwrap().iter())
            .map(|l| l.as_str().unwrap())
            .skip_while(|l| *l != "tick 2")
            .skip(1)
            .take_while(|l| !l.starts_with("tick "))
            .filter(|l| l.starts_with("center ") || l.starts_with("forget "))
            .collect();
        assert_eq!(vanilla.first(), Some(&"center 7 0"));

        crate::game::native_guest_turn_tests::with_guests(|game| {
            // The Nether parked, the Overworld in place.
            game.enter_level(Dim::Nether).unwrap();
            game.enter_level(Dim::Overworld).unwrap();
            assert_eq!(game.dim, Dim::Overworld);
            let hub = &mut game.server.lan.as_mut().unwrap().hub;
            assert_eq!(hub.config.dimension, "minecraft:overworld");
            hub.transfers = Some(arrivals::Transfers::new(arrivals::Settings::default()));

            // The record: a fixture guest's, in the Nether at chunk (7, 0) (x 120.5 is block 120),
            // exported under the arriving player's unique id.
            let source = hub.guests.iter().position(|g| g.uuid == 13).unwrap();
            hub.guests.update(source, |g| {
                g.uuid = UUID;
                g.position = [120.5, 64.0, 8.5];
                g.dimension = NETHER.into();
            });
            let record = arrivals::export_record(hub, source, true, Default::default()).unwrap();
            hub.guests.update(source, |g| {
                g.uuid = 13;
                g.dimension = "minecraft:overworld".into();
            });

            // The arrival: expected, then held in the Nether, unplaced, viewing (0, 0) at distance 2
            // with (0, 0) sent.
            let args = format!("{UUID:032x}");
            assert_eq!(
                arrivals::expect_request(hub, &args, std::time::Instant::now())["ok"],
                true
            );
            let (tx, rx) = channel();
            let mut held = Guest::new(
                Joined {
                    conn: 20,
                    uuid: UUID,
                    name: "Alex".into(),
                    properties: Vec::new(),
                    info: ClientInformation::new(2),
                    brand: "vanilla".into(),
                    sender: PlayerSender::new(tx, Arc::new(AtomicUsize::new(0))),
                    latency: Arc::new(AtomicI32::new(0)),
                    address: "127.0.0.1:25565".parse().unwrap(),
                    expected: true,
                },
                20,
                [8.5, 64.0, 8.5],
                2,
            );
            held.dimension = NETHER.into();
            held.held = true;
            held.placed = false;
            held.center = Some((0, 0));
            held.tracked_view = Some(((0, 0), 2));
            held.sent_chunks = [(0, 0)].into_iter().collect();
            hub.guests.push(held);

            // In the parked Nether: (2, 0)'s 3×3 lit and resident, and (0, 0); then, between ticks
            // just before the import, (2, 0) becomes ready against the view at (0, 0).
            let lit = |world: &mut sunrise_level::world::World, (x, z): (i32, i32)| {
                let mut chunk = sunrise_level::chunk::Chunk::empty(x, z);
                chunk.lit = true;
                world.chunks.insert((x, z), Arc::new(chunk));
            };
            let nether = game.server.levels.0.parked_world_mut_of(NETHER).unwrap();
            lit(nether, (0, 0));
            for x in 1..=3 {
                for z in -1..=1 {
                    if (x, z) != (2, 0) {
                        lit(nether, (x, z));
                    }
                }
            }
            nether.chunks.track_send_ready(true);
            let _ = nether.chunks.take_send_ready();
            lit(nether, (2, 0));

            let request = json!({ "record": record, "place": false });
            let reply = game.run_player_request("player-import", &format!("{args} {request}"));
            assert_eq!(reply["ok"], true, "{reply}");
            assert_eq!(reply["recentered"], true, "{reply}");
            assert_eq!(
                centres_and_forgets(&rx),
                vanilla,
                "the import's centre and forgets are vanilla's move's"
            );
            let hub = &game.server.lan.as_ref().unwrap().hub;
            assert_eq!(hub.config.dimension, "minecraft:overworld");
        });
    }
}
