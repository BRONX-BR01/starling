use super::resident_walk::{
    MembershipSources, MembershipVisitor, ProjectionMode, WalkEntry, WalkError,
};
use crate::game::ServerGame;
use sunrise_gameplay_common::game::Dim;
use sunrise_sim::join_seq::residency::table::MembershipView;

/// Share the game, named level sources and prepared view only for this call; append owned actor descriptors and visit validated bodies without extending any borrow.
#[inline(always)]
pub(in crate::game) fn project_actor_membership(
    _game: &ServerGame<'_>,
    _dim: Dim,
    _sources: &MembershipSources<'_>,
    _mode: ProjectionMode,
    _view: &MembershipView,
    _projected: &mut Vec<WalkEntry>,
    _visit: &mut MembershipVisitor<'_>,
) -> Result<(), WalkError> {
    unimplemented!()
}
