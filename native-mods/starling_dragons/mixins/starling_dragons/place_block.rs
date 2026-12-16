// native_hooks::Game::native_place_block (a hook point, server): an egg placed starts counting down.
fn starling_dragons_place_block(
    game: &mut crate::game::Game<'_>,
    stack: &horizon_client::items::ItemStack,
    pos: [i32; 3],
) {
    crate::game::starling_dragons::placed(game, stack, pos);
}
