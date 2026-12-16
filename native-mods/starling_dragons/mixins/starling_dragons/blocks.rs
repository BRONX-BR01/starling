// native_hooks::Game::native_blocks (a hook point): the dragon egg, declared in code.
fn starling_dragons_blocks(blocks: &mut Vec<horizon_mods::content::Block>) {
    crate::game::starling_dragons::blocks(blocks);
}
