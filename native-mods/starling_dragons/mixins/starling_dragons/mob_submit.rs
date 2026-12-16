// native_hooks::Game::native_mob_submit (a hook point, client): the dragon's own model.
fn starling_dragons_mob_submit(
    game: &crate::game::Game<'_>,
    mob: &crate::game::NativeMobRender<'_>,
    draw: &mut crate::game::native_block_entity_draw::BlockEntityDraw,
    drawn: &mut bool,
) {
    crate::game::starling_dragons::draw(game, mob, draw, drawn);
}
