// native_hooks::Game::native_left_click_block (a hook point, server): hitting the egg in survival doesn't teleport it.
fn starling_dragons_left_click_block(game: &mut crate::game::Game<'_>, pos: [i32; 3], canceled: &mut bool) {
    crate::game::starling_dragons::left_click(game, pos, canceled);
}
