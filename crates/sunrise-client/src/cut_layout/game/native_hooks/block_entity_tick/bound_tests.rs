//! A mod's block entity tickers as `block_entities.tick` binds them (`BoundModTick`): read once
//! per visit, they tick as vanilla's `LevelChunk.BoundTickingBlockEntity.tick` does, in the
//! ticker list's order, only in block-ticking chunks, never once removed, with the block state
//! checked on every visit, and not while their mod is off or after their tick panicked.
use mod_api::{BlockEntityPart, BlockEntityTickEvent, Hooks, ModEntry, Registrar};
use std::sync::{Arc, Mutex};
use sunrise_core::geometry::Vec3;
use sunrise_gameplay::game::block_entity_ticks::{BlockEntityTick, BlockEntityTickSlot};
use sunrise_gameplay::game::native_entity_refs::tests::{
    fixture_root, run_fresh_cases, with_game_at,
};
use sunrise_gameplay_common::game::GameGameExt1;
use sunrise_gameplay_common::game::published_loops::LoopFlow;
use sunrise_level::block_entities::Pos;
use sunrise_level::chunk::Chunk;
use sunrise_level::containers::{BlockEntity, ModBlockEntity, ModBlockEntityFields};

const MACHINE: &str = "bound_tick:machine";
const KIND: &str = "bound_tick:ticker";
const A: Pos = (1, 64, 1);
const B: Pos = (3, 64, 1);
const C: Pos = (5, 64, 9);

/// The mod: its ticker notes the first data slot of each block entity it ticks.
#[derive(Clone, Default)]
struct Ticker {
    /// The first data slot of each block entity ticked, in order.
    seen: Arc<Mutex<Vec<i32>>>,
    /// The first data slot whose tick panics.
    panics_on: Arc<Mutex<Option<i32>>>,
}

#[mod_api::sunrise_part]
impl BlockEntityPart for Ticker {
    fn block_entity_tick(&self, event: &mut BlockEntityTickEvent<'_>) {
        let Some(id) = event.subject.with_view(|view| view.data_slots()[0]) else {
            return;
        };
        self.seen.lock().unwrap().push(id);
        let panics = *self.panics_on.lock().unwrap() == Some(id);
        if panics {
            panic!("bound_tick: the tick of {id} panics");
        }
    }
}

#[mod_api::__subscriptions]
impl Hooks for Ticker {
    fn register(&self, r: &mut dyn Registrar, _: &mod_api::RegistrationContext) {
        let kind = r.block_entity_type("ticker").blocks(&[MACHINE]).build();
        r.block_entity_part(&kind, self.clone()).unwrap();
    }

    fn blocks(&self, _: &mod_api::RegistrationContext, event: &mut mod_api::BlocksEvent<'_>) {
        event
            .register(mod_api::Block::new(MACHINE, "minecraft:furnace").with_item(false))
            .unwrap();
    }
}

/// Notes each block entity whose tick ran, after it.
#[derive(Default)]
struct After(Vec<Pos>);

impl BlockEntityTickSlot for After {
    fn after(&mut self, tick: &mut BlockEntityTick<'_, '_>) {
        self.0.push(tick.pos);
    }
}

/// Once, when the loop is about to tick the block entity at `at`, does `act` to the game.
struct Before {
    at: Pos,
    act: Option<fn(&mut sunrise_gameplay::game::ServerGame<'_>)>,
}

impl BlockEntityTickSlot for Before {
    fn before(&mut self, tick: &mut BlockEntityTick<'_, '_>) -> LoopFlow {
        if tick.pos == self.at
            && let Some(act) = self.act.take()
        {
            act(tick.game);
        }
        LoopFlow::Continue
    }
}

fn row(id: i32) -> BlockEntity {
    BlockEntity::Mod(Box::new(ModBlockEntity::new(
        KIND.into(),
        ModBlockEntityFields {
            data: vec![id],
            ..Default::default()
        },
    )))
}

/// The mod's block at `pos`, with its block entity whose first data slot is `id`.
fn place(game: &mut sunrise_gameplay::game::ServerGame<'_>, pos: Pos, id: i32) {
    let state = game.pack.assets.registry.default_state(MACHINE).unwrap();
    game.world.set(pos.0, pos.1, pos.2, state).unwrap();
    game.world.block_entities.insert(pos, row(id));
}

/// The mod installed and a game on the prepared resources with a player over chunk (0, 0), whose
/// blocks tick.
fn with_bound(test: impl FnOnce(&mut sunrise_gameplay::game::ServerGame<'_>, &Ticker)) {
    let ticker = Ticker::default();
    let mods: mod_api::Mods = vec![ModEntry::new("bound_tick", Box::new(ticker.clone()))].into();
    mod_platform::testing::with_mods(mods.clone(), || {
        sunrise_gameplay_common::game::api_values::install_parts(&mods).unwrap();
        mod_api::__private::mark_game_thread();
        let root =
            sunrise_gameplay_common::game::mods::content_root(&fixture_root(), &Default::default())
                .unwrap();
        with_game_at(root.prepared().to_owned(), |game| {
            game.options.dedicated = Some(Vec::new());
            game.world
                .chunks
                .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
            game.player = Some(sunrise_sim::motion::PlayerMotion::new(
                game.motion,
                Vec3::new(8.5, 65.0, 8.5),
            ));
            game.update_chunk_tickets();
            test(game, &ticker);
        });
    });
}

fn seen(ticker: &Ticker) -> Vec<i32> {
    ticker.seen.lock().unwrap().clone()
}

#[test]
#[ignore = "daily"]
fn mod_block_entities_tick_in_ticker_order_only_in_block_ticking_chunks() {
    const NAME: &str = "cut_layout::game::server_side::native_hooks_server::block_entity_tick::bound_tests::mod_block_entities_tick_in_ticker_order_only_in_block_ticking_chunks";
    if run_fresh_cases(NAME, "SUNRISE_BOUND_TICK_ORDER", &["run"]) {
        return;
    }
    with_bound(|game, ticker| {
        // Loaded, but far beyond the player's simulation distance.
        let far = (64 * 16 + 1, 64, 1);
        game.world
            .chunks
            .insert((64, 0), Arc::new(Chunk::empty(64, 0)));
        for (pos, id) in [(C, 3), (A, 1), (far, 4), (B, 2)] {
            place(game, pos, id);
        }
        let ticking = game.block_ticking_area();
        assert!(ticking(A.0, A.2) && !ticking(far.0, far.2));
        let mut after = After::default();
        game.tick_block_entities_with(&mut after).unwrap();
        game.tick_block_entities_with(&mut ()).unwrap();
        assert_eq!(seen(ticker), [3, 1, 2, 3, 1, 2]);
        assert_eq!(after.0, [C, A, B]);
    });
}

#[test]
#[ignore = "daily"]
fn a_removed_or_replaced_mod_block_entity_ticks_no_more_as_the_old_one() {
    const NAME: &str = "cut_layout::game::server_side::native_hooks_server::block_entity_tick::bound_tests::a_removed_or_replaced_mod_block_entity_ticks_no_more_as_the_old_one";
    if run_fresh_cases(NAME, "SUNRISE_BOUND_TICK_REMOVAL", &["run"]) {
        return;
    }
    with_bound(|game, ticker| {
        for (pos, id) in [(A, 1), (B, 2), (C, 3)] {
            place(game, pos, id);
        }
        // Removed by a slot while the pass visits A: B, later in the list, is passed over.
        let mut remove_b = Before {
            at: A,
            act: Some(|game| {
                game.world.block_entities.remove(&B);
            }),
        };
        game.tick_block_entities_with(&mut remove_b).unwrap();
        assert_eq!(seen(ticker), [1, 3]);
        // Removed between passes, with the game's own loop.
        game.world.block_entities.remove(&C);
        game.tick_block_entities_with(&mut ()).unwrap();
        assert_eq!(seen(ticker), [1, 3, 1]);
        // Replaced in place by a new instance of the same type: the slot ticks the new one.
        game.world.block_entities.replace(A, row(10));
        game.tick_block_entities_with(&mut ()).unwrap();
        assert_eq!(seen(ticker), [1, 3, 1, 10]);
        // Replaced by the slot visiting it, just before its tick: the new instance ticks.
        let mut replace_a = Before {
            at: A,
            act: Some(|game| {
                game.world.block_entities.replace(A, row(20));
            }),
        };
        game.tick_block_entities_with(&mut replace_a).unwrap();
        assert_eq!(seen(ticker), [1, 3, 1, 10, 20]);
    });
}

#[test]
#[ignore = "daily"]
fn a_bound_ticker_checks_its_block_state_on_every_visit() {
    const NAME: &str = "cut_layout::game::server_side::native_hooks_server::block_entity_tick::bound_tests::a_bound_ticker_checks_its_block_state_on_every_visit";
    if run_fresh_cases(NAME, "SUNRISE_BOUND_TICK_STATE", &["run"]) {
        return;
    }
    with_bound(|game, ticker| {
        place(game, A, 1);
        let valid = game.world.block(A.0, A.1, A.2);
        let lit = sunrise_gameplay_common::game::native_hooks::with_property(
            game.pack.assets.registry,
            valid,
            "lit",
            "true",
        )
        .unwrap();
        let glass = game
            .pack
            .assets
            .registry
            .default_state("minecraft:glass")
            .unwrap();
        game.tick_block_entities_with(&mut ()).unwrap();
        // Raw writes keep the block entity and its ticker: each visit reads the state again.
        let mut ticks = vec![1];
        for (state, ticked) in [(glass, false), (lit, true), (glass, false), (valid, true)] {
            game.world.set(A.0, A.1, A.2, state).unwrap();
            game.tick_block_entities_with(&mut ()).unwrap();
            if ticked {
                ticks.push(1);
            }
            assert_eq!(seen(ticker), ticks);
        }
    });
}

#[test]
#[ignore = "daily"]
fn a_disabled_mods_ticker_stops_until_the_mod_is_on_again() {
    const NAME: &str = "cut_layout::game::server_side::native_hooks_server::block_entity_tick::bound_tests::a_disabled_mods_ticker_stops_until_the_mod_is_on_again";
    if run_fresh_cases(NAME, "SUNRISE_BOUND_TICK_DISABLED", &["run"]) {
        return;
    }
    with_bound(|game, ticker| {
        place(game, A, 1);
        game.tick_block_entities_with(&mut ()).unwrap();
        assert!(mod_api::__private::set_mod_enabled("bound_tick", false));
        game.tick_block_entities_with(&mut ()).unwrap();
        game.tick_block_entities_with(&mut After::default())
            .unwrap();
        assert_eq!(seen(ticker), [1]);
        assert!(mod_api::__private::set_mod_enabled("bound_tick", true));
        game.tick_block_entities_with(&mut ()).unwrap();
        assert_eq!(seen(ticker), [1, 1]);
    });
}

#[test]
#[ignore = "daily"]
fn a_panicking_ticker_is_isolated_and_the_pass_goes_on() {
    const NAME: &str = "cut_layout::game::server_side::native_hooks_server::block_entity_tick::bound_tests::a_panicking_ticker_is_isolated_and_the_pass_goes_on";
    if run_fresh_cases(NAME, "SUNRISE_BOUND_TICK_PANIC", &["run"]) {
        return;
    }
    with_bound(|game, ticker| {
        for (pos, id) in [(A, 1), (B, 2), (C, 3)] {
            place(game, pos, id);
        }
        *ticker.panics_on.lock().unwrap() = Some(2);
        let mut after = After::default();
        // The panic stays in the mod's call: the pass ends normally and every entry was ticked,
        // but the mod's ticker is off for the session from the one that panicked on.
        game.tick_block_entities_with(&mut after).unwrap();
        assert_eq!(seen(ticker), [1, 2]);
        assert_eq!(after.0, [A, B, C]);
        game.tick_block_entities_with(&mut ()).unwrap();
        assert_eq!(seen(ticker), [1, 2]);
    });
}
