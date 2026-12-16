// native_hooks::Game::native_level_tick_post (a hook point, server): eggs, hatching, harnesses and fireballs.
fn starling_dragons_level_tick_post(game: &mut crate::game::Game<'_>, dimension: &str) {
    crate::game::starling_dragons::level_tick(game, dimension);
}
