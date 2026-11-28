use super::lan_actions_server::DisplacedPlayer;
use crate::game::ServerGame;
use sunrise_gameplay_common::{
    game::{
        Dim, FallingBlock,
        boats_common::Boat,
        commands_common::OtherEntity,
        dragon_common::{Breath, Crystal, Dragon},
        entity_memory::EntityMemory,
        entity_store::EntityStore,
        fangs_common::Fangs,
        fireworks::Rocket,
        fishing_common::Hook,
        general::GeneralRow,
        lightning_common::Bolt,
        minecarts::Minecart,
        native_lifecycle_common::NativeLifecycle,
        ominous_item_spawner_common::OminousItemSpawner,
        tnt_common::PrimedTnt,
        transactions::OpenTransactions,
    },
    leash_knot::Knot,
};
use sunrise_level::world::World;
use sunrise_sim::{
    entities::{ArmorStand, Cushion, ExperienceOrb, ItemEntity, ItemFrame, Painting},
    join_seq::{
        ResidentList,
        residency::table::{
            MembershipAddress, MembershipAvailability, MembershipRecord, MembershipSnapshot,
            MembershipSourceError, MembershipView,
        },
    },
    lan::guest::Guest,
    mobs::Mob,
    motion::PlayerMotion,
    projectiles::Projectile,
    thrown_trident::ThrownTrident,
    ticket_levels::ChunkTickets,
};

/// Shared level sources and game-wide transaction/admission records for one projection.
pub(in crate::game) struct MembershipSources<'game> {
    pub(in crate::game) entities: &'game EntityStore,
    pub(in crate::game) others: &'game ResidentList<OtherEntity>,
    pub(in crate::game) persist: &'game EntityMemory,
    pub(in crate::game) world: &'game World,
    pub(in crate::game) tickets: &'game ChunkTickets,
    pub(in crate::game) transactions: &'game OpenTransactions,
    pub(in crate::game) native_lifecycle: &'game NativeLifecycle,
}

/// A value descriptor with source-derived qualifiers, effective routes and physical availability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game) struct WalkEntry {
    pub(in crate::game) member: MembershipRecord,
    pub(in crate::game) availability: MembershipAvailability,
}

/// The ordered walk requires a loaded level, a shared table borrow and valid numbered sources.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game) enum WalkError {
    TableBusy,
    AbsentDimension(Dim),
    Unjoined(MembershipAddress),
    Source {
        address: MembershipAddress,
        error: MembershipSourceError,
    },
}

/// Whether to project current membership or use the recorder's historical source and visibility predicates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game) enum ProjectionMode {
    Walk,
    Recorder,
}

/// Body references passed only to a projection visitor, including the actor frame that owns a player.
pub(in crate::game) enum MembershipBody<'body> {
    Mob(&'body Mob),
    Item(&'body ItemEntity),
    Orb(&'body ExperienceOrb),
    Projectile(&'body Projectile),
    Stand(&'body ArmorStand),
    Frame(&'body ItemFrame),
    Painting(&'body Painting),
    Boat(&'body Boat),
    Cart(&'body Minecart),
    Other(&'body OtherEntity),
    Fangs(&'body Fangs),
    Crystal(&'body Crystal),
    Dragon(&'body Dragon),
    Tnt(&'body PrimedTnt),
    Falling(&'body FallingBlock),
    Rocket(&'body Rocket),
    Trident(&'body ThrownTrident),
    Spawner(&'body OminousItemSpawner),
    Cloud(&'body Breath),
    Bolt(&'body Bolt),
    Cushion(&'body Cushion),
    Knot(&'body Knot),
    General(&'body GeneralRow),
    InPlacePlayer(&'body PlayerMotion),
    Guest(&'body Guest),
    DisplacedPlayer(&'body DisplacedPlayer),
    Hook(&'body Hook),
}

/// A passive visit to a validated present body whose borrow ends with that call.
pub(in crate::game) type MembershipVisitor<'visit> =
    dyn for<'body> FnMut(WalkEntry, MembershipBody<'body>) + 'visit;

/// Owns the prepared point view and source/ordered descriptors for one read phase.
#[derive(Default)]
pub(in crate::game) struct MembershipScratch {
    snapshot: MembershipSnapshot,
    projected: Vec<WalkEntry>,
    ordered: Vec<WalkEntry>,
}

impl MembershipScratch {
    /// Borrow the last prepared point view from scratch until refresh, independently of the game's borrows.
    #[inline(always)]
    pub(in crate::game) fn view(&self) -> &MembershipView {
        self.snapshot.view()
    }

    /// Share the last ordered result and point view until refresh without borrowing the game.
    #[inline(always)]
    pub(in crate::game) fn ordered_rows(&self) -> &[WalkEntry] {
        &self.ordered
    }

    /// Borrow present physical descriptors from scratch until refresh, independently of the game's borrows.
    #[inline(always)]
    pub(in crate::game) fn physical_rows(&self) -> impl Iterator<Item = &WalkEntry> + '_ {
        self.projected
            .iter()
            .filter(|entry| entry.availability == MembershipAvailability::Present)
    }
}

/// Use shared game reads after releasing the snapshot's table borrow; only scratch remains borrowed by the join-ordered result.
#[inline(always)]
pub(in crate::game) fn walk_all<'scratch>(
    _game: &ServerGame<'_>,
    _dim: Dim,
    _scratch: &'scratch mut MembershipScratch,
) -> Result<&'scratch [WalkEntry], WalkError> {
    unimplemented!()
}

/// Use shared game reads after releasing the table borrow, visit present bodies within each call, and return unsorted descriptors borrowed only from scratch.
#[inline(always)]
pub(in crate::game) fn project_membership_sources<'scratch>(
    _game: &ServerGame<'_>,
    _dim: Dim,
    _mode: ProjectionMode,
    _scratch: &'scratch mut MembershipScratch,
    _visit: &mut MembershipVisitor<'_>,
) -> Result<&'scratch [WalkEntry], WalkError> {
    unimplemented!()
}
