//! What a server mod reads beyond a command's arguments (NeoForge's
//! `ICommandSourceStackExtension`): where the command executes, a player's game profile and a
//! loaded advancement.
use crate::game::ServerGame;
use mod_api::{
    AdvancementDisplay, AdvancementFrame, AdvancementInfo, AdvancementRewards, CommandArgument,
    CommandInvocation, GameProfile, Identifier, PlayerRef,
};
use sunrise_gameplay_common::game::api_values::TryIntoApi;
use sunrise_sim::advancements::{Advancement, Frame, Tree};

impl ServerGame<'_> {
    /// A parsed native command with the level, position and rotation it executes at (after
    /// `execute in/at/positioned/rotated/facing`, or the console's overworld spawn corner) and
    /// the entity it executes as (after `execute as/on`). The entity is the leaf source's own:
    /// one that no longer resolves is None, never the player in place.
    pub(in crate::game) fn native_invocation(
        &mut self,
        literals: Vec<String>,
        arguments: Vec<CommandArgument>,
    ) -> CommandInvocation {
        let invocation = CommandInvocation::new(
            literals,
            arguments,
            self.native_level_key(),
            self.source_position(),
            self.source_rotation(),
        );
        let Some(target) = self.source_entity() else {
            return invocation;
        };
        if let Some(player) = self.native_command_player_target(target) {
            return invocation.with_player(player);
        }
        match self.native_command_entity_target(target) {
            Some(entity) => invocation.with_entity(entity),
            None => invocation,
        }
    }

    /// `ServerPlayer.getGameProfile`: the name `player_name` reads, and the properties the
    /// player logged in with. None for a stale or unavailable player.
    pub(in crate::game) fn player_profile(&self, player: PlayerRef) -> Option<GameProfile<'_>> {
        let name = self.player_name(player)?;
        let properties = self
            .online_player_record(player)
            .map(|guest| guest.properties.as_slice())
            .unwrap_or_default();
        Some(mod_api::__private::game::game_profile(
            player.uuid(),
            name,
            properties,
        ))
    }

    /// `ServerAdvancementManager.get(id)` over the loaded tree, read once on first use and
    /// replaced by `/reload`.
    pub(in crate::game) fn advancement(&mut self, id: &Identifier) -> Option<AdvancementInfo> {
        let tree = self.advancement_tree();
        let advancement = &tree.list[*tree.by_id.get(&id.to_string())?];
        let loot = self.reward_loot_tables(&advancement.rewards);
        advancement_info(advancement, &loot)
    }
}

/// The advancement `id` in `tree`, with its reward loot as written (a tag left unresolved);
/// None when the tree has no such advancement.
#[cfg(test)]
fn advancement_in(tree: &Tree, id: &Identifier) -> Option<AdvancementInfo> {
    let advancement = &tree.list[*tree.by_id.get(&id.to_string())?];
    advancement_info(advancement, &advancement.rewards.loot)
}

/// A loaded advancement as the API's snapshot, with `loot` the reward tables its grant rolls.
/// None when its id, parent, texts, icon or rewards don't cross, which a tree built from valid
/// files never holds.
fn advancement_info(advancement: &Advancement, loot: &[String]) -> Option<AdvancementInfo> {
    let display = match &advancement.display {
        Some(d) => Some(AdvancementDisplay::new(
            sunrise_game_data::scoreboard::comp_text(&d.title)
                .try_into_api()
                .ok()?,
            sunrise_game_data::scoreboard::comp_text(&d.description)
                .try_into_api()
                .ok()?,
            d.icon.try_into_api().ok()?,
            match d.frame {
                Frame::Task => AdvancementFrame::Task,
                Frame::Goal => AdvancementFrame::Goal,
                Frame::Challenge => AdvancementFrame::Challenge,
            },
            d.show_toast,
            d.announce,
            d.hidden,
        )),
        None => None,
    };
    let parent = match &advancement.parent {
        Some(parent) => Some(Identifier::parse(parent).ok()?),
        None => None,
    };
    let ids = |names: &[String]| -> Option<Vec<Identifier>> {
        names
            .iter()
            .map(|name| Identifier::parse(name).ok())
            .collect()
    };
    let rewards = &advancement.rewards;
    let function = match &rewards.function {
        Some(function) => Some(Identifier::parse(function).ok()?),
        None => None,
    };
    let rewards = AdvancementRewards::new(
        rewards.experience,
        ids(loot)?,
        ids(&rewards.recipes)?,
        function,
    );
    Some(
        AdvancementInfo::new(
            Identifier::parse(&advancement.id).ok()?,
            parent,
            display,
            advancement
                .criteria
                .iter()
                .map(|c| c.name.clone())
                .collect(),
            advancement.requirements.clone(),
        )
        .with_rewards(rewards),
    )
}

use sunrise_gameplay_common::game::native_entity_refs_common::NativeEntityRefsCommonGameExt1 as _;

#[cfg(test)]
mod tests {
    use sunrise_gameplay_common::game::server_side::native_command_reads::tests::mine_stone;

    use super::*;
    #[cfg(test)]
    #[test]
    fn a_loaded_advancement_crosses_with_its_parent_frame_icon_and_criteria() {
        sunrise_gameplay_common::game::api_values::install_parts(&[]).unwrap();
        mod_api::__private::resolve_items(["minecraft:wooden_pickaxe"]).unwrap();
        let info = advancement_info(&mine_stone(), &[]).unwrap();
        assert_eq!(
            info.id,
            Identifier::parse("minecraft:story/mine_stone").unwrap()
        );
        assert_eq!(
            info.parent,
            Some(Identifier::parse("minecraft:story/root").unwrap())
        );
        assert_eq!(info.criteria, ["get_stone", "get_cobbled_deepslate"]);
        assert_eq!(
            info.requirements,
            vec![vec![
                "get_stone".to_owned(),
                "get_cobbled_deepslate".to_owned()
            ]]
        );
        let display = info.display.unwrap();
        assert_eq!(display.frame, AdvancementFrame::Task);
        assert_eq!(
            display.icon.item(),
            mod_api::__private::item_key("minecraft:wooden_pickaxe").unwrap()
        );
        let components = display
            .icon
            .components()
            .expect("the icon keeps its components");
        assert!(
            components
                .as_nbt()
                .keys()
                .any(|key| key.to_string_lossy() == "minecraft:enchantment_glint_override"),
            "{components:?}"
        );
    }

    /// #7323: an advancement's rewards cross as `Advancement.rewards()` holds them: experience,
    /// the recipes it names, the function, and the loot tables the grant rolls (a `#tag` entry
    /// resolved by the caller, here to two tables in order). A definition with no rewards reads
    /// as the default.
    #[test]
    fn an_advancements_rewards_cross_with_its_definition() {
        sunrise_gameplay_common::game::api_values::install_parts(&[]).unwrap();
        mod_api::__private::resolve_items(["minecraft:wooden_pickaxe"]).unwrap();
        let mut advancement = mine_stone();
        advancement.rewards.experience = 7;
        advancement.rewards.recipes = vec!["minecraft:bread".into()];
        advancement.rewards.function = Some("mymod:reward".into());
        advancement.rewards.loot = vec!["#mymod:prizes".into()];
        let resolved = [
            "mymod:gold".to_owned(),
            "minecraft:chests/simple_dungeon".to_owned(),
        ];
        let id = |name: &str| Identifier::parse(name).unwrap();
        let info = advancement_info(&advancement, &resolved).unwrap();
        assert_eq!(
            info.rewards,
            AdvancementRewards::new(
                7,
                vec![id("mymod:gold"), id("minecraft:chests/simple_dungeon")],
                vec![id("minecraft:bread")],
                Some(id("mymod:reward")),
            )
        );
        let plain = advancement_info(&mine_stone(), &[]).unwrap();
        assert_eq!(plain.rewards, AdvancementRewards::default());
    }

    #[test]
    fn an_unknown_advancement_reads_as_none() {
        sunrise_gameplay_common::game::api_values::install_parts(&[]).unwrap();
        mod_api::__private::resolve_items(["minecraft:wooden_pickaxe"]).unwrap();
        let mut tree = Tree::default();
        tree.by_id.insert("minecraft:story/mine_stone".into(), 0);
        tree.list.push(mine_stone());
        let known = Identifier::parse("minecraft:story/mine_stone").unwrap();
        assert_eq!(advancement_in(&tree, &known).map(|a| a.id), Some(known));
        for unknown in ["minecraft:story/no_such", "mymod:story/mine_stone"] {
            assert_eq!(
                advancement_in(&tree, &Identifier::parse(unknown).unwrap()),
                None,
                "{unknown}"
            );
        }
    }
}
