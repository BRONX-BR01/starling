// native_hooks::Game::native_tick (a hook point, client): fire, sinking and the boost while riding.
fn starling_dragons_tick(game: &mut crate::game::Game<'_>) {
    crate::game::starling_dragons::tick(game);
}
