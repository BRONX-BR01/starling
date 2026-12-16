// native_hooks::Game::native_interact_entity (a hook point, server): meat or fish grows a young dragon up.
fn starling_dragons_interact_entity(
    game: &mut crate::game::Game<'_>,
    entity: i32,
    stack: Option<&horizon_client::items::ItemStack>,
    claimed: &mut bool,
) {
    crate::game::starling_dragons::interact(game, entity, stack, claimed);
}
