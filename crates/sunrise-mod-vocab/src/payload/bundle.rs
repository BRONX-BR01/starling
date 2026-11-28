//! Reusable builder for bundled clientbound play payloads (`ClientboundBundlePacket`).
use super::{
    PayloadAccepted, PayloadBytes, PayloadDirection, PayloadId, PayloadSendError, PayloadToken,
    ToClient,
};
use crate::wire::Wire;
use crate::{ChunkRef, EntityRef, LevelRef, PlayerRef, ServerHost};

/// Vanilla's per-bundle packet limit (`BundlerInfo.BUNDLE_SIZE_LIMIT`).
pub const PAYLOAD_BUNDLE_LIMIT: usize = 4096;

/// Who receives a server-to-client [`PayloadBundle`] send
/// ([`ServerHost::send_bundled_payloads`]), mirroring NeoForge's `PacketDistributor` targets.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
// no wire: a server-side recipient selector borrowing caller handles, not wire payload data.
pub enum PayloadTarget<'a> {
    /// Each player in the slice, in order; a player listed twice is sent to twice.
    Players(&'a [PlayerRef]),
    /// Every online player on the server (`Players::server_players`).
    All,
    /// Every online player in `level` (`LevelRef::visit_online_players`).
    InLevel(LevelRef),
    /// Players in `level`, other than `except`, strictly inside `radius` of `pos`.
    Near {
        level: LevelRef,
        pos: [f64; 3],
        radius: f64,
        except: Option<PlayerRef>,
    },
    /// Players watching `chunk` (`ChunkRef::visit_watchers`).
    TrackingChunk(ChunkRef),
    /// Players tracking `entity` (`EntityRef::visit_trackers`), plus `entity` itself when
    /// `and_self` is set and it is a player.
    TrackingEntity { entity: EntityRef, and_self: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BundledEntry {
    id: PayloadId,
    bytes: PayloadBytes,
    token: Option<PayloadToken>,
}

/// A reusable list of clientbound play payloads sent together as one vanilla bundle
/// (`ClientboundBundlePacket`), mirroring NeoForge's `IServerGamePacketListenerExtension.sendBundled`
/// and `PacketDistributor`'s multi-payload sends.
///
/// Build a bundle with [`Self::new`], [`Self::push`] (typed [`ToClient`] payloads) and
/// [`Self::push_raw`] (raw channels), then send it to one player ([`Self::send`] or
/// [`PlayerRef::send_bundled_payloads`]) or any of [`ToClient`]'s player groups
/// (`send_to_all`, `send_in_level`, `send_near`, `send_tracking_chunk`, `send_tracking_entity`).
///
/// Vanilla guarantees that the receiving client handles the entries in order inside one bundle.
/// An empty bundle is allowed and sent as an empty vanilla bundle. A bundle with more than
/// [`PAYLOAD_BUNDLE_LIMIT`] entries returns [`PayloadSendError::BundleTooLarge`]; sends outside
/// play return [`PayloadSendError::WrongProtocol`]; `Droppable` channels return
/// [`PayloadSendError::DroppableInBundle`]. A bundle is never sent in part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
// no wire: a reusable server-to-client send builder, not wire payload data.
pub struct PayloadBundle {
    entries: Vec<BundledEntry>,
}

impl PayloadBundle {
    /// Start an empty payload bundle.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many payloads have been pushed into this bundle.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether this bundle has no payloads yet.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Encode `value` for the clientbound typed channel `token` and append it to this bundle.
    ///
    /// Checks `token`'s direction and schema and encodes `value` once immediately, returning
    /// [`PayloadSendError::StaleToken`] or [`PayloadSendError::EncodeFailed`] without modifying
    /// the bundle on failure. The token is checked again against the host's frozen table when the
    /// bundle is sent.
    ///
    /// A serverbound token cannot be pushed into a bundle:
    /// ```compile_fail
    /// # use mod_api::*;
    /// fn wrong(token: &ToServer<i32>, bundle: &mut PayloadBundle) {
    ///     let _ = bundle.push(token, &7);
    /// }
    /// ```
    pub fn push<T: Wire>(
        &mut self,
        token: &ToClient<T>,
        value: &T,
    ) -> Result<&mut Self, PayloadSendError> {
        token
            .token()
            .claims(token.value_schema(), PayloadDirection::ToClient)?;
        let bytes = token.token().body(value)?;
        self.entries.push(BundledEntry {
            id: token.token().id.clone(),
            bytes,
            token: Some(token.token().clone()),
        });
        Ok(self)
    }

    /// Append raw application bytes for channel `id` to this bundle, mirroring
    /// [`PlayerRef::send_payload`]. Channel declaration, negotiation, direction, delivery and size
    /// checks run when the bundle is sent.
    pub fn push_raw(&mut self, id: &PayloadId, bytes: PayloadBytes) -> &mut Self {
        self.entries.push(BundledEntry {
            id: id.clone(),
            bytes,
            token: None,
        });
        self
    }

    /// Queue this bundle to `player` through [`PlayerRef::send_bundled_payloads`].
    pub fn send(
        &self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
    ) -> Result<PayloadAccepted, PayloadSendError> {
        player.send_bundled_payloads(host, self)
    }

    /// Send this bundle to every player on the server ([`PayloadTarget::All`]),
    /// mirroring [`ToClient::send_to_all`]. Returns how many players accepted the bundle.
    ///
    /// The bundle size limit, droppable-channel check, and all typed tokens are validated once
    /// at the engine boundary before any recipient lookup runs; a refusal returns `Err` without
    /// looking up recipients or sending to anyone. Each player is then checked atomically for
    /// every entry: a player who fails any entry is skipped for the whole bundle and not counted.
    pub fn send_to_all(&self, host: &mut dyn ServerHost) -> Result<u32, PayloadSendError> {
        host.send_bundled_payloads(PayloadTarget::All, self)
    }

    /// Send this bundle to the players visited by [`LevelRef::visit_online_players`]
    /// ([`PayloadTarget::InLevel`]), mirroring [`ToClient::send_in_level`]. Returns how many
    /// players accepted the bundle; a stale or unavailable level returns `Ok(0)` after
    /// up-front validation succeeds.
    pub fn send_in_level(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
    ) -> Result<u32, PayloadSendError> {
        host.send_bundled_payloads(PayloadTarget::InLevel(level), self)
    }

    /// Send this bundle to the players in `level`, other than `except`, strictly inside `radius`
    /// of `pos` ([`PayloadTarget::Near`]), mirroring [`ToClient::send_near`]. Returns how many
    /// players accepted the bundle; no matches or a stale or unavailable level returns `Ok(0)`
    /// after up-front validation.
    pub fn send_near(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        pos: [f64; 3],
        radius: f64,
        except: Option<PlayerRef>,
    ) -> Result<u32, PayloadSendError> {
        host.send_bundled_payloads(
            PayloadTarget::Near {
                level,
                pos,
                radius,
                except,
            },
            self,
        )
    }

    /// Send this bundle to the players watching `chunk` ([`PayloadTarget::TrackingChunk`]),
    /// mirroring [`ToClient::send_tracking_chunk`]. Returns how many players accepted the bundle;
    /// a stale chunk returns `Ok(0)`, and an unavailable watcher read returns
    /// [`PayloadSendError::Unavailable`].
    pub fn send_tracking_chunk(
        &self,
        host: &mut dyn ServerHost,
        chunk: ChunkRef,
    ) -> Result<u32, PayloadSendError> {
        host.send_bundled_payloads(PayloadTarget::TrackingChunk(chunk), self)
    }

    /// Send this bundle to the players tracking `entity` ([`PayloadTarget::TrackingEntity`]),
    /// and to `entity` itself when it is a player and `and_self` is set, mirroring
    /// [`ToClient::send_tracking_entity`]. Returns how many players accepted the bundle; a stale
    /// entity returns `Ok(0)`, and an unavailable tracker read returns
    /// [`PayloadSendError::Unavailable`].
    pub fn send_tracking_entity(
        &self,
        host: &mut dyn ServerHost,
        entity: EntityRef,
        and_self: bool,
    ) -> Result<u32, PayloadSendError> {
        host.send_bundled_payloads(PayloadTarget::TrackingEntity { entity, and_self }, self)
    }
}

/// Borrow the staged entries of a [`PayloadBundle`] for the engine transport.
pub fn bundled_payloads(
    bundle: &PayloadBundle,
) -> impl ExactSizeIterator<Item = (&PayloadId, &[u8], Option<&PayloadToken>)> {
    bundle
        .entries
        .iter()
        .map(|entry| (&entry.id, entry.bytes.0.as_slice(), entry.token.as_ref()))
}
