#![cfg(test)]
#[cfg(test)]
mod client_clock_tests {
    #[test]
    #[ignore = "daily"]
    fn client_spawner_clock_advances() {
        sunrise_client_gameplay::game::native_entity_refs::tests::with_client_game(|game| {
            game.add_remote_ominous_item_spawner(701, [1.0, 80.0, 1.0]);
            let mut round = sunrise_gameplay_common::game::native_ticks::TickRound::with_told(
                sunrise_gameplay_common::game::native_ticks::Told::from_subscriptions(),
            );
            let mut visited = sunrise_level::fast_hash::FxHashSet::default();
            game.tick_remote_ominous_item_spawners(&mut round, &mut visited);
            assert_eq!(game.ominous_spawners[0].tick_count, 1);
        });
    }
}
