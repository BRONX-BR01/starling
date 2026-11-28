use super::{
    ServerGame,
    creatures_server::BORROWED_MOB_YIELDS,
    native_entity_refs::tests::{prepare_entity_ticking_neighborhood, with_game},
};
use mod_api::{EntityTickPostEvent, EntityTickPreEvent, Flow, Hooks, HostSide};
use std::sync::{Arc, Mutex};
use sunrise_core::{
    nbt::{Tag, parse_snbt},
    position::ChunkPos,
};
use sunrise_gameplay_common::game::{
    Dim,
    commands_common::{Target, target_id},
};
use sunrise_level::spans;

const ROW: &str = "schedule_fixture:row";
const FALLING: &str = r#"{BlockState:{Name:"minecraft:sand"},Time:1}"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Pre(u32),
    Post(u32),
    Spawned(bool),
    Moved([Option<bool>; 4]),
}

struct Birth {
    after: u32,
    kind: &'static str,
    x: f64,
    z: f64,
    nbt: &'static str,
}

#[derive(Default)]
struct Schedule {
    events: Vec<Event>,
    cancel: Option<u32>,
    births: Vec<Birth>,
    samples: Vec<(u32, [u32; 4])>,
}

type Witness = Arc<Mutex<Schedule>>;

struct Listen(Witness);

#[mod_api::__subscriptions]
impl Hooks for Listen {
    fn register(&self, registrar: &mut dyn mod_api::Registrar, _: &mod_api::RegistrationContext) {
        registrar
            .declare_general_entity(
                "row",
                mod_api::GeneralEntityCategory::Misc,
                0.8,
                1.0,
                None,
                mod_api::GeneralSavePolicy::Save,
                true,
                false,
                false,
                None,
                8,
                3,
                1,
                &[],
            )
            .unwrap();
    }

    fn entity_tick_pre(&self, side: HostSide<'_>, event: &mut EntityTickPreEvent<'_>) -> Flow {
        let HostSide::Server(host) = side else {
            return Flow::Continue;
        };
        let mut witness = self.0.lock().unwrap();
        witness.events.push(Event::Pre(event.entity));
        if let Some((_, bodies)) = witness.samples.iter().find(|(at, _)| *at == event.entity) {
            let moved = bodies.map(|id| {
                host.entity(id)
                    .and_then(|entity| entity.position(host))
                    .map(|position| position[1] < 100.0)
            });
            witness.events.push(Event::Moved(moved));
        }
        if witness.cancel == Some(event.entity) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn entity_tick_post(&self, side: HostSide<'_>, event: &mut EntityTickPostEvent<'_>) {
        let HostSide::Server(host) = side else {
            return;
        };
        let births = {
            let mut witness = self.0.lock().unwrap();
            witness.events.push(Event::Post(event.entity));
            witness
                .births
                .extract_if(.., |birth| birth.after == event.entity)
                .collect::<Vec<_>>()
        };
        for birth in births {
            let (Tag::Compound(nbt), _) = parse_snbt(birth.nbt).unwrap() else {
                panic!("spawn data for {}", birth.kind);
            };
            let level = host.level(event.dimension).expect("open level");
            let spawned = level
                .summon(host, birth.kind, [birth.x, 100.0, birth.z], nbt)
                .expect("summon from the tick callback")
                .is_some();
            self.0.lock().unwrap().events.push(Event::Spawned(spawned));
        }
    }
}

fn with_schedule(test: impl FnOnce(&mut ServerGame<'_>, &Witness)) {
    let witness = Witness::default();
    mod_platform::__private::initialize().expect("mod API runtime");
    let _registration = mod_platform::__private::RegistrationGuard::open();
    let entry = mod_api::ModEntry::new("schedule_fixture", Box::new(Listen(witness.clone())));
    mod_platform::testing::with_mods(Arc::from([entry]), || {
        with_game(|game| {
            game.options.dedicated = Some(Vec::new());
            game.native_level_opened(Dim::Overworld);
            game.build_registries();
            game.reset_entity_residency();
            prepare_entity_ticking_neighborhood(game, ChunkPos::new(0, 0));
            game.set_difficulty_forced(2);
            for command in ["forceload add 0 0", "gamerule spawn_mobs false"] {
                assert!(game.as_console(|g| g.run_command(command)), "{command}");
            }
            game.sync_tick_chunks();
            assert!(game.entity_ticking_area()(4, 4));
            game.server.next_entity = 100;
            test(game, &witness);
        });
    });
}

fn summon(game: &mut ServerGame<'_>, kind: &str, x: f64, z: f64, nbt: &str) -> Target {
    game.summon_with_nbt(kind, [x, 100.0, z], nbt)
        .unwrap()
        .unwrap_or_else(|| panic!("summon {kind}"))
}

fn id(target: Target) -> u32 {
    target_id(target).expect("numbered entity")
}

fn marker(game: &mut ServerGame<'_>) -> u32 {
    id(summon(game, "minecraft:marker", 0.5, 0.5, "{}"))
}

fn events(witness: &Witness) -> Vec<Event> {
    std::mem::take(&mut witness.lock().unwrap().events)
}

fn turns(ids: &[u32]) -> Vec<Event> {
    ids.iter()
        .flat_map(|&id| [Event::Pre(id), Event::Post(id)])
        .collect()
}

fn level_phases(game: &mut ServerGame<'_>, running: bool) -> Vec<&'static str> {
    let _frame = spans::record_frame();
    spans::take_raw();
    game.tick_world(running).unwrap();
    spans::take_raw()
        .into_iter()
        .filter(|span| span.depth == 0)
        .map(|span| span.name)
        .collect()
}

#[test]
#[ignore = "daily"]
fn level_batches_keep_their_ordered_cuts_and_resume_interleaved_mobs() {
    with_schedule(|game, witness| {
        let frame = id(summon(
            game,
            "minecraft:item_frame",
            10.0,
            8.0,
            "{Facing:3b}",
        ));
        let painting = id(summon(game, "minecraft:painting", 12.0, 8.0, "{facing:0b}"));
        let before_stands = marker(game);
        let early_stand = id(summon(game, "minecraft:armor_stand", 3.5, 3.5, "{}"));
        let before_boats = marker(game);
        let boat = id(summon(game, "minecraft:oak_boat", 3.5, 8.5, "{}"));
        let before_carts = marker(game);
        let cart = id(summon(game, "minecraft:minecart", 7.5, 8.5, "{}"));
        let before_tridents = marker(game);
        let trident = id(summon(game, "minecraft:trident", 13.5, 13.5, "{}"));
        let before_rockets = marker(game);
        summon(
            game,
            "minecraft:firework_rocket",
            2.5,
            12.5,
            "{LifeTime:100}",
        );
        let before_items = marker(game);
        let item = id(summon(
            game,
            "minecraft:item",
            6.5,
            12.5,
            r#"{Item:{id:"minecraft:stone",count:1},PickupDelay:100s}"#,
        ));
        let before_mobs = marker(game);
        assert!(game.as_console(|g| g.run_command("setblock 9 99 2 minecraft:stone")));
        let shulker = id(summon(game, "minecraft:shulker", 9.5, 2.5, "{NoAI:1b}"));
        let interleaved_stand = id(summon(game, "minecraft:armor_stand", 4.5, 4.5, "{}"));
        let cow = id(summon(game, "minecraft:cow", 12.5, 2.5, "{NoAI:1b}"));
        let before_projectiles = marker(game);
        let arrow = id(summon(game, "minecraft:arrow", 13.5, 5.5, "{}"));
        let before_general = marker(game);
        let general = id(summon(game, ROW, 7.5, 4.5, "{}"));
        let remainder = marker(game);

        witness.lock().unwrap().births.extend([
            Birth {
                after: shulker,
                kind: "minecraft:cow",
                x: 14.5,
                z: 2.5,
                nbt: "{NoAI:1b}",
            },
            Birth {
                after: shulker,
                kind: "minecraft:arrow",
                x: 14.5,
                z: 6.5,
                nbt: "{}",
            },
        ]);
        let yields_before = BORROWED_MOB_YIELDS.get();
        let phases = level_phases(game, true);
        let expected = [
            turns(&[
                painting,
                frame,
                before_stands,
                early_stand,
                before_boats,
                boat,
                before_carts,
                cart,
                before_tridents,
                trident,
                before_rockets,
                before_items,
                item,
                before_mobs,
                shulker,
            ]),
            vec![Event::Spawned(true), Event::Spawned(true)],
            turns(&[
                interleaved_stand,
                cow,
                before_projectiles,
                arrow,
                before_general,
                general,
                remainder,
            ]),
        ]
        .concat();
        assert_eq!(events(witness), expected);
        assert_eq!(game.entities.armor_stands[0].tick_count, 1);
        assert_eq!(game.entities.armor_stands[1].tick_count, 1);
        assert_eq!(game.entities.rockets[0].life, 1);
        assert_eq!(game.entities.dropped[0].ticks, 1);
        assert!(BORROWED_MOB_YIELDS.get() - yields_before >= 5);

        let phase_order = [
            "mods_joins_flush",
            "share_spawn_conditions",
            "tick_effects",
            "tick_using",
            "postprocess_chunks",
            "tick_lan_packets",
            "tick_blocks",
            "mods_joins_flush",
            "lan_mark_synced",
            "ordered_ticks",
            "tick_paintings",
            "tick_item_frames",
            "ordered_ticks",
            "tick_armor_stands",
            "tick_cushions",
            "portal_arrivals",
            "vehicle_portals",
            "ordered_ticks",
            "tick_boats",
            "ordered_ticks",
            "tick_carts",
            "tick_thunder",
            "tick_lecterns",
            "tick_maps",
            "tick_bolts",
            "ordered_ticks",
            "tick_fishing",
            "ordered_ticks",
            "tick_tridents",
            "ordered_ticks",
            "tick_rockets",
            "tick_ominous_item_spawners",
            "entity_portals",
            "ordered_ticks",
            "tick_items",
            "hoppers_catch_items",
            "mods_leaves_flush",
            "mods_joins_flush",
            "touch_arrows",
            "spawn_loaded_entities",
            "ordered_ticks",
            "tick_mobs",
            "mods_leaves_flush",
            "recheck_golem_openers",
            "mod_viewers",
            "ordered_ticks",
            "tick_general",
            "ordered_ticks",
            "tick_experience",
            "mods_leaves_flush",
            "entity_portals",
            "mods_joins_flush",
            "mods_leaves_flush",
            "tick_lan",
            "tick_sleep",
            "sleep_status",
            "sleep_status",
            "tick_end",
            "end_gateways",
            "end_gateways",
            "ordered_ticks",
            "late_wind_pushes",
            "tick_moving_pistons",
            "tick_block_entities",
            "tick_sculk_entities",
            "tick_sculk_blocks",
            "tick_block_entity_servers",
            "settle_hurt_teleports",
            "tick_game_tests",
            "publish_boss_bars",
            "lan_note_joined",
        ];
        assert_eq!(
            phases
                .into_iter()
                .filter(|name| phase_order.contains(name))
                .collect::<Vec<_>>(),
            phase_order,
        );

        let joined_cow = game
            .entities
            .mobs
            .iter()
            .find(|m| m.id != shulker && m.id != cow)
            .unwrap()
            .id;
        let joined_arrow = game
            .entities
            .projectiles
            .iter()
            .find(|p| p.id != arrow)
            .unwrap()
            .id;
        game.tick_world(true).unwrap();
        let resumed: Vec<_> = events(witness).into_iter().filter(|event| {
            matches!(event, Event::Pre(id) | Event::Post(id) if [joined_cow, joined_arrow].contains(id))
        }).collect();
        assert_eq!(resumed, turns(&[joined_cow, joined_arrow]));
    });
}

#[test]
#[ignore = "daily"]
fn general_roots_and_foreign_riders_keep_their_separate_walks_on_cancel() {
    with_schedule(|game, witness| {
        let boat = summon(game, "minecraft:oak_boat", 5.5, 10.5, "{}");
        let foreign_second = summon(game, ROW, 5.5, 10.5, "{}");
        let foreign_first = summon(game, ROW, 5.5, 10.5, "{}");
        let sibling = summon(game, ROW, 2.5, 2.5, "{}");
        let child = summon(game, ROW, 2.5, 2.5, "{}");
        let grandchild = summon(game, ROW, 2.5, 2.5, "{}");
        let root = summon(game, ROW, 2.5, 2.5, "{}");

        for (rider, vehicle) in [
            (foreign_first, boat),
            (foreign_second, boat),
            (child, root),
            (grandchild, child),
            (sibling, root),
        ] {
            assert!(
                game.start_riding_target(rider, vehicle, true),
                "{rider:?} -> {vehicle:?}"
            );
        }
        witness.lock().unwrap().cancel = Some(id(root));
        witness.lock().unwrap().births.push(Birth {
            after: id(child),
            kind: ROW,
            x: 6.5,
            z: 6.5,
            nbt: "{}",
        });

        game.tick_world(true).unwrap();
        assert_eq!(
            events(witness),
            [
                turns(&[id(boat)]),
                vec![Event::Pre(id(root))],
                turns(&[id(child)]),
                vec![Event::Spawned(true)],
                turns(&[
                    id(grandchild),
                    id(sibling),
                    id(foreign_first),
                    id(foreign_second)
                ]),
            ]
            .concat(),
        );
        let rows = &game.entities.general.rows;
        assert_eq!(rows.len(), 7);
        assert_eq!(
            rows.iter().map(|r| r.tick_count).collect::<Vec<_>>(),
            [1, 1, 1, 1, 1, 0, 0]
        );
        let joined = rows.last().unwrap().id;
        witness.lock().unwrap().cancel = None;

        game.tick_world(true).unwrap();
        assert_eq!(
            events(witness),
            turns(&[
                id(boat),
                id(root),
                id(child),
                id(grandchild),
                id(sibling),
                joined,
                id(foreign_first),
                id(foreign_second)
            ]),
        );
    });
}

#[test]
#[ignore = "daily"]
fn boat_cursor_sees_its_append_and_painting_snapshot_defers_its_append() {
    with_schedule(|game, witness| {
        let first = id(summon(game, "minecraft:painting", 12.0, 8.0, "{facing:0b}"));
        let second = id(summon(game, "minecraft:painting", 8.0, 8.0, "{facing:0b}"));
        let boat = id(summon(game, "minecraft:oak_boat", 3.5, 8.5, "{}"));
        witness.lock().unwrap().births.extend([
            Birth {
                after: first,
                kind: "minecraft:painting",
                x: 4.0,
                z: 8.0,
                nbt: "{facing:0b}",
            },
            Birth {
                after: boat,
                kind: "minecraft:oak_boat",
                x: 8.5,
                z: 12.5,
                nbt: "{}",
            },
        ]);
        game.tick_world(true).unwrap();
        let painted = game.entities.paintings[2].id;
        let afloat = game.entities.boats[1].id;
        assert_eq!(
            events(witness),
            [
                turns(&[first]),
                vec![Event::Spawned(true)],
                turns(&[second, boat]),
                vec![Event::Spawned(true)],
                turns(&[afloat]),
            ]
            .concat(),
        );
        assert_eq!(
            game.entities
                .paintings
                .iter()
                .map(|p| p.ticks)
                .collect::<Vec<_>>(),
            [1, 1, 0]
        );

        game.tick_world(true).unwrap();
        assert_eq!(
            events(witness),
            turns(&[first, second, painted, boat, afloat])
        );
        assert_eq!(
            game.entities
                .paintings
                .iter()
                .map(|p| p.ticks)
                .collect::<Vec<_>>(),
            [2, 2, 1]
        );
    });
}

#[test]
#[ignore = "daily"]
fn tnt_and_falling_blocks_wait_for_their_side_of_the_announcement_cut() {
    with_schedule(|game, witness| {
        let old_tnt = id(summon(game, "minecraft:tnt", 2.5, 2.5, "{fuse:80s}"));
        let between_early = marker(game);
        let old_fall = id(summon(game, "minecraft:falling_block", 5.5, 2.5, FALLING));
        let frozen = level_phases(game, false);
        assert!(frozen.contains(&"tick_lan"));
        assert!(!frozen.contains(&"tick_end"));
        assert_eq!(game.entities.tnts[0].fuse, 80);
        assert_eq!(game.entities.falling[0].age, 1);
        assert!(events(witness).is_empty());

        let late_tnt = id(summon(game, "minecraft:tnt", 8.5, 2.5, "{fuse:80s}"));
        let late_fall = id(summon(game, "minecraft:falling_block", 11.5, 2.5, FALLING));
        let after_early = marker(game);
        {
            let mut witness = witness.lock().unwrap();
            let bodies = [old_tnt, old_fall, late_tnt, late_fall];
            witness
                .samples
                .extend([(between_early, bodies), (after_early, bodies)]);
            witness.births.extend([
                Birth {
                    after: after_early,
                    kind: "minecraft:tnt",
                    x: 8.5,
                    z: 8.5,
                    nbt: "{fuse:80s}",
                },
                Birth {
                    after: after_early,
                    kind: "minecraft:falling_block",
                    x: 11.5,
                    z: 8.5,
                    nbt: FALLING,
                },
            ]);
        }

        game.tick_world(true).unwrap();
        assert_eq!(
            events(witness),
            [
                Event::Pre(between_early),
                Event::Moved([Some(true), Some(false), Some(false), Some(false)]),
                Event::Post(between_early),
                Event::Pre(after_early),
                Event::Moved([Some(true), Some(true), Some(false), Some(false)]),
                Event::Post(after_early),
                Event::Spawned(true),
                Event::Spawned(true),
            ],
        );
        assert_eq!(
            game.entities
                .tnts
                .iter()
                .map(|t| t.fuse)
                .collect::<Vec<_>>(),
            [79, 79, 80]
        );
        assert_eq!(
            game.entities
                .falling
                .iter()
                .map(|f| f.age)
                .collect::<Vec<_>>(),
            [2, 2, 1]
        );

        witness.lock().unwrap().samples.clear();
        game.tick_world(true).unwrap();
        assert_eq!(events(witness), turns(&[between_early, after_early]));
        assert_eq!(
            game.entities
                .tnts
                .iter()
                .map(|t| t.fuse)
                .collect::<Vec<_>>(),
            [78, 78, 79]
        );
        assert_eq!(
            game.entities
                .falling
                .iter()
                .map(|f| f.age)
                .collect::<Vec<_>>(),
            [3, 3, 2]
        );
    });
}
