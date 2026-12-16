// native_hooks::Game::native_mods (a hook point): the row in Options > Mods, with the fire key.
fn starling_dragons_mods(mods: &mut Vec<crate::game::native_hooks::NativeMod>) {
    crate::game::starling_dragons::mods(mods);
}
