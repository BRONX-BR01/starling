//! Reading past the data components Sunrise doesn't interpret: each
//! function consumes exactly what its vanilla StreamCodec writes
//! (DataComponents' `networkSynchronized` codecs; a component without one
//! goes as its persistent Codec's NBT, `ByteBufCodecs.fromCodecWithRegistries`).
//! Item data has no length prefix, so a component read short or long makes
//! everything after it unreadable.
use super::{Component, Nested, Template, component as kind};
use crate::{
    Error, Result,
    buf::{Codec, Reader},
};

type Read = fn(&mut Reader) -> Result<()>;

/// Reads past a component `Component::read` doesn't decode itself.
pub(super) fn component(kind: i32, r: &mut Reader) -> Result<()> {
    match kind {
        // Unit.STREAM_CODEC.
        kind::GLIDER | kind::WAXED => Ok(()),
        // Components without a network codec go as their NBT.
        kind::INTANGIBLE_PROJECTILE
        | kind::MAP_DECORATIONS
        | kind::DEBUG_STICK_STATE
        | kind::RECIPES
        | kind::LOCK
        | kind::CONTAINER_LOOT => nbt(r),
        // A VarInt: VAR_INT, an idMapper, a registry or holderRegistry id.
        kind::DAMAGE_TYPE
        | kind::ENCHANTABLE
        | kind::ADDITIONAL_TRADE_COST
        | kind::BLOCK_TRANSFORMER
        | kind::VILLAGER_FOOD
        | kind::DYE
        | kind::OMINOUS_BOTTLE_AMPLIFIER
        | kind::BASE_COLOR
        | kind::VILLAGER_VARIANT
        | kind::WOLF_VARIANT
        | kind::WOLF_SOUND_VARIANT
        | kind::WOLF_COLLAR
        | kind::FOX_VARIANT
        | kind::SALMON_SIZE
        | kind::PARROT_VARIANT
        | kind::TROPICAL_FISH_PATTERN
        | kind::TROPICAL_FISH_BASE_COLOR
        | kind::TROPICAL_FISH_PATTERN_COLOR
        | kind::MOOSHROOM_VARIANT
        | kind::RABBIT_VARIANT
        | kind::PIG_VARIANT
        | kind::PIG_SOUND_VARIANT
        | kind::COW_VARIANT
        | kind::COW_SOUND_VARIANT
        | kind::CHICKEN_VARIANT
        | kind::CHICKEN_SOUND_VARIANT
        | kind::ZOMBIE_NAUTILUS_VARIANT
        | kind::FROG_VARIANT
        | kind::HORSE_VARIANT
        | kind::LLAMA_VARIANT
        | kind::AXOLOTL_VARIANT
        | kind::CAT_VARIANT
        | kind::CAT_SOUND_VARIANT
        | kind::CAT_COLLAR
        | kind::SHEEP_COLOR
        | kind::SHULKER_COLOR
        | kind::PROVIDES_POTTERY_PATTERN
        | kind::CUSHION_COLOR => varint(r),
        // FLOAT.
        kind::MINIMUM_ATTACK_CHARGE | kind::POTION_DURATION_SCALE => f32(r),
        // Identifier.STREAM_CODEC.
        kind::NOTE_BLOCK_SOUND => ident(r),
        // UseEffects: canSprint, interactVibrations, speedMultiplier.
        kind::USE_EFFECTS => {
            r.bool()?;
            r.bool()?;
            f32(r)
        }
        // AdventureModePredicate: the blocks an adventure player may place on or break.
        kind::CAN_PLACE_ON | kind::CAN_BREAK => list(r, block_predicate),
        // ItemAttributeModifiers: a list of entries.
        kind::ATTRIBUTE_MODIFIERS => list(r, attribute_modifier),
        // FoodProperties.DIRECT_STREAM_CODEC: nutrition, saturation, canAlwaysEat.
        kind::FOOD => {
            varint(r)?;
            f32(r)?;
            boolean(r)
        }
        // Consumable.STREAM_CODEC: consumeSeconds, animation, sound, hasConsumeParticles, onConsumeEffects.
        kind::CONSUMABLE => {
            f32(r)?;
            varint(r)?;
            sound(r)?;
            boolean(r)?;
            list(r, consume_effect)
        }
        // UseRemainder, SulfurCubeContent: one template.
        kind::USE_REMAINDER | kind::SULFUR_CUBE_CONTENT => template(r),
        // UseCooldown: seconds, cooldownGroup.
        kind::USE_COOLDOWN => {
            f32(r)?;
            optional(r, ident)
        }
        // DamageResistant, Repairable, provides_banner_patterns: a holder set.
        kind::DAMAGE_RESISTANT | kind::REPAIRABLE | kind::PROVIDES_BANNER_PATTERNS => holder_set(r),
        kind::TOOL => tool(r),
        // Weapon: itemDamagePerAttack, disableBlockingForSeconds.
        kind::WEAPON => {
            varint(r)?;
            f32(r)
        }
        kind::EQUIPPABLE => equippable(r),
        // DeathProtection: deathEffects, the effects a stack runs when it saves its holder.
        kind::DEATH_PROTECTION => list(r, consume_effect),
        kind::BLOCKS_ATTACKS => blocks_attacks(r),
        // PiercingWeapon: dealsKnockback, dismounts, sound, hitSound.
        kind::PIERCING_WEAPON => {
            boolean(r)?;
            boolean(r)?;
            optional(r, sound)?;
            optional(r, sound)
        }
        kind::KINETIC_WEAPON => kinetic_weapon(r),
        // SwingAnimation: type, duration.
        kind::ATTACK_ANIMATION | kind::INTERACT_ANIMATION => {
            varint(r)?;
            varint(r)
        }
        // BundleContents: templates.
        kind::BUNDLE_CONTENTS => list(r, template),
        // SuspiciousStewEffects: effect, duration.
        kind::SUSPICIOUS_STEW_EFFECTS => list(r, |r| {
            varint(r)?;
            varint(r)
        }),
        // ArmorTrim: material, then Holder<TrimPattern> (assetId, description, decal).
        kind::TRIM => {
            trim_material(r)?;
            holder(r, |r| {
                ident(r)?;
                nbt(r)?;
                boolean(r)
            })
        }
        // TypedEntityData: the type id, then a compound.
        kind::ENTITY_DATA | kind::BLOCK_ENTITY_DATA => {
            varint(r)?;
            nbt(r)
        }
        // CustomData.
        kind::BUCKET_ENTITY_DATA => nbt(r),
        // InstrumentComponent: Holder<Instrument> (soundEvent, useDuration, range,
        // durabilityDamage, description).
        kind::INSTRUMENT => holder(r, |r| {
            sound(r)?;
            f32(r)?;
            f32(r)?;
            varint(r)?;
            nbt(r)
        }),
        kind::PROVIDES_TRIM_MATERIAL => trim_material(r),
        // JukeboxPlayable: Holder<JukeboxSong> (soundEvent, description, lengthInSeconds,
        // comparatorOutput).
        kind::JUKEBOX_PLAYABLE => holder(r, |r| {
            sound(r)?;
            nbt(r)?;
            f32(r)?;
            varint(r)
        }),
        // LodestoneTracker: target (GlobalPos: dimension, BlockPos), tracked.
        kind::LODESTONE_TRACKER => {
            optional(r, |r| {
                ident(r)?;
                r.i64().map(drop)
            })?;
            boolean(r)
        }
        kind::FIREWORK_EXPLOSION => firework_explosion(r),
        // Fireworks: flightDuration, explosions.
        kind::FIREWORKS => {
            varint(r)?;
            list(r, firework_explosion)
        }
        // BannerPatternLayers: Holder<BannerPattern> (assetId, translationKey), colour.
        kind::BANNER_PATTERNS => list(r, |r| {
            holder(r, |r| {
                ident(r)?;
                string(r)
            })?;
            varint(r)
        }),
        // PotDecorations: back, left, right, front.
        kind::POT_DECORATIONS => (0..4).try_for_each(|_| optional(r, template)),
        // ItemContainerContents: optional templates.
        kind::CONTAINER => list(r, |r| optional(r, template)),
        // BlockItemStateProperties: a string to string map.
        kind::BLOCK_STATE => list(r, |r| {
            string(r)?;
            string(r)
        }),
        // Bees: Occupant (entity type and data, ticksInHive, minTicksInHive).
        kind::BEES => list(r, |r| {
            varint(r)?;
            nbt(r)?;
            varint(r)?;
            varint(r)
        }),
        kind::BREAK_SOUND => sound(r),
        // Compostable: layers.
        kind::COMPOSTABLE => resolvable(r, i32),
        // CookingFuel (burnTime, speedMultiplier), BrewingFuel (uses, speedMultiplier).
        kind::COOKING_FUEL | kind::BREWING_FUEL => {
            resolvable(r, i32)?;
            resolvable(r, f32)
        }
        // MobVisibility: targetingEntityTypes, visibility.
        kind::MOB_VISIBILITY => {
            holder_set(r)?;
            f32(r)
        }
        // Holder<PaintingVariant>: width, height, assetId, title, author.
        kind::PAINTING_VARIANT => holder(r, |r| {
            varint(r)?;
            varint(r)?;
            ident(r)?;
            optional(r, nbt)?;
            optional(r, nbt)
        }),
        // SignText.STREAM_CODEC, one side's text: four messages, four optional filtered ones, colour, glowing.
        kind::SIGN_TEXT_FRONT | kind::SIGN_TEXT_BACK => {
            (0..4).try_for_each(|_| nbt(r))?;
            optional(r, |r| (0..4).try_for_each(|_| nbt(r)))?;
            varint(r)?;
            boolean(r)
        }
        other => Err(Error::new(format!("unsupported item component {other}"))),
    }
}

fn boolean(r: &mut Reader) -> Result<()> {
    r.bool().map(drop)
}
fn varint(r: &mut Reader) -> Result<()> {
    r.varint().map(drop)
}
fn f32(r: &mut Reader) -> Result<()> {
    r.f32().map(drop)
}
fn i32(r: &mut Reader) -> Result<()> {
    r.i32().map(drop)
}
/// ByteBufCodecs.STRING_UTF8.
fn string(r: &mut Reader) -> Result<()> {
    r.string(32767).map(drop)
}
/// Identifier.STREAM_CODEC, ResourceKey.streamCodec.
fn ident(r: &mut Reader) -> Result<()> {
    string(r)
}
/// A text component or compound (fromCodecWithRegistries, COMPOUND_TAG).
fn nbt(r: &mut Reader) -> Result<()> {
    r.nbt().map(drop)
}
fn template(r: &mut Reader) -> Result<()> {
    Template::read(r).map(drop)
}
/// ByteBufCodecs.optional: a flag, then the value.
fn optional(r: &mut Reader, value: Read) -> Result<()> {
    if r.bool()? { value(r) } else { Ok(()) }
}
/// ByteBufCodecs.list and map: a VarInt count, then the elements (a map's
/// key and value each). Every element is at least a byte, so the count
/// can't pass what is left.
fn list(r: &mut Reader, element: Read) -> Result<()> {
    let n = r.count(r.remaining())?;
    (0..n).try_for_each(|_| element(r))
}
/// ByteBufCodecs.holder: 0 and the value itself, or the registry id plus one.
/// Vanilla looks the id up with `byIdOrThrow(id - 1)`, which refuses a negative one.
fn holder(r: &mut Reader, direct: Read) -> Result<()> {
    match r.varint()? {
        0 => direct(r),
        ..0 => Err(Error::new("negative holder id")),
        _ => Ok(()),
    }
}
/// ByteBufCodecs.holderSet: 0 and a tag id, or the size plus one and the ids.
/// Vanilla's `new ArrayList(size)` refuses a negative size.
fn holder_set(r: &mut Reader) -> Result<()> {
    match r.varint()? {
        0 => ident(r),
        n => {
            let n = usize::try_from(n).map_err(|_| Error::new("negative holder set size"))? - 1;
            if n > r.remaining() {
                return Err(Error::new("holder set past the end"));
            }
            (0..n).try_for_each(|_| varint(r))
        }
    }
}
/// SoundEvent.STREAM_CODEC: a holder of a location and an optional fixed range.
fn sound(r: &mut Reader) -> Result<()> {
    holder(r, |r| {
        ident(r)?;
        optional(r, f32)
    })
}
/// ResolvableInt, ResolvableFloat: Either a constant (true) or a context provider's key.
fn resolvable(r: &mut Reader, constant: Read) -> Result<()> {
    if r.bool()? { constant(r) } else { ident(r) }
}
/// TrimMaterial.STREAM_CODEC: a holder of a palette id and a description.
fn trim_material(r: &mut Reader) -> Result<()> {
    holder(r, |r| {
        ident(r)?;
        nbt(r)
    })
}
/// MobEffectInstance: the effect id, then its Details.
fn mob_effect(r: &mut Reader) -> Result<()> {
    varint(r)?;
    effect_details(r)
}
/// MobEffectInstance.Details: amplifier, duration, ambient, showParticles, showIcon, then the
/// hidden effect's Details, recursively.
fn effect_details(r: &mut Reader) -> Result<()> {
    let _nested = Nested::enter()?;
    varint(r)?;
    varint(r)?;
    boolean(r)?;
    boolean(r)?;
    boolean(r)?;
    optional(r, effect_details)
}
/// ConsumeEffect.STREAM_CODEC: the consume_effect_type id, then that type's fields.
fn consume_effect(r: &mut Reader) -> Result<()> {
    use super::consume_effects::{Kind, read_kind, skip_native};
    match read_kind(r)? {
        // apply_effects: effects, probability.
        Kind::Builtin(0) => {
            list(r, mob_effect)?;
            f32(r)
        }
        // remove_effects: a mob effect holder set.
        Kind::Builtin(1) => holder_set(r),
        // clear_all_effects.
        Kind::Builtin(2) => Ok(()),
        // teleport_randomly: diameter, directionalParticles.
        Kind::Builtin(3) => {
            f32(r)?;
            boolean(r)
        }
        // play_sound.
        Kind::Builtin(4) => sound(r),
        Kind::Builtin(_) => unreachable!("built-in consume-effect type"),
        Kind::Native(_, ty) => skip_native(ty, r),
    }
}
/// BlockPredicate: blocks, properties, nbt, then DataComponentMatchers (exact, partial).
fn block_predicate(r: &mut Reader) -> Result<()> {
    optional(r, holder_set)?;
    block_properties_and_nbt(r)?;
    component_matchers(r)
}
fn block_properties_and_nbt(r: &mut Reader) -> Result<()> {
    // StatePropertiesPredicate: PropertyMatchers, each a name and an
    // Either<ExactMatcher (value), RangedMatcher (min, max)>.
    optional(r, |r| {
        list(r, |r| {
            string(r)?;
            if r.bool()? {
                string(r)
            } else {
                optional(r, string)?;
                optional(r, string)
            }
        })
    })?;
    optional(r, nbt)
}
fn component_matchers(r: &mut Reader) -> Result<()> {
    // DataComponentExactPredicate: TypedDataComponents, a component type id and its value.
    list(r, |r| {
        let _nested = Nested::enter()?;
        let kind = r.varint()?;
        Component::read(kind, r).map(drop)
    })?;
    // DataComponentPredicate.STREAM_CODEC: an Either of a predicate type id or a component
    // type id, then the predicate as NBT (fromCodecWithRegistries).
    list(r, |r| {
        boolean(r)?;
        varint(r)?;
        nbt(r)
    })
}
/// ItemAttributeModifiers.Entry: attribute, modifier (id, amount, operation), slot, and since 1.21.6 a display.
fn attribute_modifier(r: &mut Reader) -> Result<()> {
    varint(r)?;
    ident(r)?;
    r.f64()?;
    varint(r)?;
    varint(r)?;
    // Display.Type: default, hidden, or override and its text.
    match r.varint()? {
        0 | 1 => Ok(()),
        2 => nbt(r),
        other => Err(Error::new(format!(
            "unknown attribute modifier display {other}"
        ))),
    }
}
/// Tool: rules (blocks, speed, correctForDrops), default speed, damagePerBlock, canDestroyBlocksInCreative.
fn tool(r: &mut Reader) -> Result<()> {
    list(r, |r| {
        holder_set(r)?;
        optional(r, f32)?;
        optional(r, boolean)
    })?;
    f32(r)?;
    varint(r)?;
    boolean(r)
}
/// Equippable: slot, equipSound, assetId, cameraOverlay, allowedEntities, dispensable,
/// swappable, damageOnHurt, equipOnInteract, canBeSheared, shearingSound.
fn equippable(r: &mut Reader) -> Result<()> {
    varint(r)?;
    sound(r)?;
    optional(r, ident)?;
    optional(r, ident)?;
    optional(r, holder_set)?;
    (0..5).try_for_each(|_| boolean(r))?;
    sound(r)
}
/// BlocksAttacks: blockDelaySeconds, disableCooldownScale, damageReductions (angle, type,
/// base, factor), itemDamage (threshold, base, factor), bypassedBy, blockSound, disableSound.
fn blocks_attacks(r: &mut Reader) -> Result<()> {
    f32(r)?;
    f32(r)?;
    list(r, |r| {
        f32(r)?;
        optional(r, holder_set)?;
        f32(r)?;
        f32(r)
    })?;
    (0..3).try_for_each(|_| f32(r))?;
    optional(r, holder_set)?;
    optional(r, sound)?;
    optional(r, sound)
}
/// KineticWeapon: contactCooldownTicks, delayTicks, the dismount, knockback and damage
/// conditions (maxDurationTicks, minSpeed, minRelativeSpeed), forwardMovement,
/// damageMultiplier, sound, hitSound.
fn kinetic_weapon(r: &mut Reader) -> Result<()> {
    varint(r)?;
    varint(r)?;
    (0..3).try_for_each(|_| {
        optional(r, |r| {
            varint(r)?;
            f32(r)?;
            f32(r)
        })
    })?;
    f32(r)?;
    f32(r)?;
    optional(r, sound)?;
    optional(r, sound)
}
/// PotionContents' customEffects and customName (`Component::read` reads
/// the potion and colour before them).
pub(super) fn potion_effects_and_name(r: &mut Reader) -> Result<()> {
    list(r, mob_effect)?;
    optional(r, string)
}
/// FireworkExplosion: shape, colors, fadeColors, hasTrail, hasTwinkle.
fn firework_explosion(r: &mut Reader) -> Result<()> {
    varint(r)?;
    list(r, i32)?;
    list(r, i32)?;
    boolean(r)?;
    boolean(r)
}
