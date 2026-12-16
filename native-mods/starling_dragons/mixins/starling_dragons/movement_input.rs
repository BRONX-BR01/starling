// native_hooks::Game::native_movement_input (a hook point, client): Sneak sinks a flying dragon.
fn starling_dragons_movement_input(game: &crate::game::Game<'_>, forward: f32, strafe: f32, sneak: &mut bool) {
    crate::game::starling_dragons::movement(game, forward, strafe, sneak);
}
