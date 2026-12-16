// native_hooks::Game::native_key (a hook point, client): the fire key.
fn starling_dragons_key(game: &mut crate::game::Game<'_>, key: &str, pressed: bool) {
    crate::game::starling_dragons::key(game, key, pressed);
}
