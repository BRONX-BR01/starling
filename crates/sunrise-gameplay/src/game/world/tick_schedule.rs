use super::{Result, ServerGame};
use std::collections::VecDeque;
use sunrise_sim::{join_seq::JoinSeq, mobs::Mob, tick_schedule::StandCut};

#[inline(always)]
pub(in crate::game) fn stand_cut_before_mob(
    stands: &VecDeque<JoinSeq>,
    mob: &Mob,
) -> Option<StandCut> {
    stands
        .front()
        .filter(|&&join| join < mob.join)
        .map(|_| StandCut { before: mob.join })
}

#[inline(always)]
pub(in crate::game) fn drain_ordered_cut(game: &mut ServerGame<'_>, cut: StandCut) -> Result<()> {
    game.tick_armor_stands_before(cut.before)
}
