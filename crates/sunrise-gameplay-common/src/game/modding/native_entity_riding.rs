#[cfg(test)]
#[allow(dead_code)]
pub mod tests {
    use super::super::Game;
    use mod_api::{self, EntityRef, EntityUnleashEvent, Flow, Hooks, ServerHost};
    use std::sync::{Arc, Mutex};
    use sunrise_core::geometry::Vec3;
    use sunrise_sim::mobs::Mob;

    pub(in crate::game) struct UnleashObserver(pub(in crate::game) Arc<Mutex<u32>>);
    #[mod_api::__subscriptions]
    impl Hooks for UnleashObserver {
        fn entity_unleash(&self, _: &mut dyn ServerHost, _: &mut EntityUnleashEvent<'_>) {
            *self.0.lock().unwrap() += 1;
        }
    }

    pub fn add_mob<S: crate::game::Side>(
        game: &mut Game<'_, S>,
        id: u32,
        name: &str,
        at: Vec3,
    ) -> EntityRef
    where
        for<'__g> crate::game::Game<'__g, S>: ::mod_api::Host,
    {
        let kind = game.res.mob_types().get(name).unwrap().clone();
        game.mobs.push(Mob::new(id, kind, at, 0.0));
        game.entity(id).unwrap()
    }
    pub fn take_one_lead<S: crate::game::Side>(game: &mut Game<'_, S>, at: Vec3)
    where
        for<'__g> crate::game::Game<'__g, S>: ::mod_api::Host,
    {
        assert_eq!(game.dropped.len(), 1);
        let item = game.dropped.iter().next().unwrap();
        assert_eq!(&*item.stack.item, "minecraft:lead");
        assert_eq!(item.stack.count, 1);
        assert_eq!(item.position, at);
        game.dropped.clear();
    }
}
