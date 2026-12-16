// native_hooks::Game::native_right_click_block (a hook point, server): tapping the egg doesn't teleport it.
fn starling_dragons_right_click_block(game: &mut crate::game::Game<'_>, pos: [i32; 3], canceled: &mut bool) {
    crate::game::starling_dragons::right_click(game, pos, canceled);
}
