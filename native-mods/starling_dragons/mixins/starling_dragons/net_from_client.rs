// native_hooks::Game::native_net_from_client (a hook point, server): a rider's fire request.
fn starling_dragons_net_from_client(player: u128, channel: &str, data: &[u8]) {
    crate::game::starling_dragons::from_client(player, channel, data);
}
