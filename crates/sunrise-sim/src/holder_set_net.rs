//! Network stream codec for holder sets (`ByteBufCodecs.holderSet`, NeoForge
//! `ByteBufCodecs.java.patch:62-89`).
//!
//! Wire format:
//! - Vanilla tag: `VarInt(0)` + `Identifier(tag_name)`
//! - Vanilla direct list of `n` holder IDs: `VarInt(n + 1)` + `n * VarInt(holder_id)`
//! - Custom holder set on `ConnectionType::Sunrise`:
//!   `VarInt(-1 - synced_type_id)` (where `synced_type_id >= 0` is the kind's index in the
//!   synced `neoforge:holder_set_type` registry) followed by:
//!   - `neoforge:any`: 0 bytes
//!   - `neoforge:and` / `neoforge:or`: `VarInt(len)` + child holder sets
//!   - `neoforge:not`: child holder set
//!   - mod-registered kind: `VarInt(wire_len)` + `Wire`-encoded `K::Config` bytes
//! - Custom holder set on `ConnectionType::Other`:
//!   vanilla-readable direct list `VarInt(resolved.len() + 1)` + `resolved * VarInt(holder_id)`.
use mod_api::{HOLDER_SET_TYPES_REGISTRY, Identifier};
use sunrise_core::vanilla_bytes::Writer;
use sunrise_protocol::buf::Reader;
use sunrise_world::holder_set::{
    HolderLookup, HolderSetKinds, json_object_to_datapack_map, resolve_wire_kind,
};

/// Wire representation of a holder set for `ByteBufCodecs.holderSet`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireHolderSet {
    /// Vanilla named tag (`VarInt(0)` + tag identifier).
    Tag(Identifier),
    /// Vanilla direct list of registry IDs (`VarInt(len + 1)` + `len` VarInts).
    Direct(Vec<i32>),
    /// `neoforge:any` custom holder set.
    Any,
    /// `neoforge:and` composite holder set.
    And(Vec<WireHolderSet>),
    /// `neoforge:or` composite holder set.
    Or(Vec<WireHolderSet>),
    /// `neoforge:not` complement holder set.
    Not(Box<WireHolderSet>),
    /// Mod-registered custom holder set kind with its `Wire`-encoded `K::Config` payload.
    Custom {
        kind_id: Identifier,
        payload: Vec<u8>,
    },
}

/// Maps `neoforge:holder_set_type` kind identifiers to/from their connection-synced network IDs.
pub trait HolderSetTypeMap {
    fn type_id(&self, kind_id: &str) -> Option<i32>;
    fn kind_id(&self, type_id: i32) -> Option<Identifier>;
}

impl HolderSetTypeMap for crate::custom_registry_net::SyncedCustomRegistries {
    fn type_id(&self, kind_id: &str) -> Option<i32> {
        self.entries(HOLDER_SET_TYPES_REGISTRY)?
            .iter()
            .position(|id| id.as_str() == kind_id)
            .and_then(|idx| i32::try_from(idx).ok())
    }

    fn kind_id(&self, type_id: i32) -> Option<Identifier> {
        self.entry_id(HOLDER_SET_TYPES_REGISTRY, type_id)
    }
}

/// Build a [`WireHolderSet`] from a JSON holder-set value (for encoding custom sets onto the wire).
pub fn from_json(
    value: &serde_json::Value,
    entry_id: &dyn Fn(&str) -> Result<i32, String>,
    kinds: &HolderSetKinds,
) -> Result<WireHolderSet, String> {
    match value {
        serde_json::Value::String(name) if name.starts_with('#') => {
            let tag = Identifier::parse_namespaced(&qualify(&name[1..]))
                .ok_or_else(|| format!("invalid tag identifier {name:?}"))?;
            Ok(WireHolderSet::Tag(tag))
        }
        serde_json::Value::String(name) => Ok(WireHolderSet::Direct(vec![entry_id(name)?])),
        serde_json::Value::Array(list) => {
            let mut ids = Vec::with_capacity(list.len());
            for item in list {
                let name = item
                    .as_str()
                    .filter(|s| !s.starts_with('#'))
                    .ok_or_else(|| "direct holder set list must contain entry IDs".to_owned())?;
                ids.push(entry_id(name)?);
            }
            Ok(WireHolderSet::Direct(ids))
        }
        serde_json::Value::Object(obj) => {
            let kind = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
            match kind.strip_prefix("neoforge:").unwrap_or(kind) {
                "any" => Ok(WireHolderSet::Any),
                "and" => {
                    let values = obj
                        .get("values")
                        .and_then(|v| v.as_array())
                        .ok_or_else(|| "neoforge:and missing values array".to_owned())?;
                    let children = values
                        .iter()
                        .map(|v| from_json(v, entry_id, kinds))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(WireHolderSet::And(children))
                }
                "or" => {
                    let values = obj
                        .get("values")
                        .and_then(|v| v.as_array())
                        .ok_or_else(|| "neoforge:or missing values array".to_owned())?;
                    let children = values
                        .iter()
                        .map(|v| from_json(v, entry_id, kinds))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(WireHolderSet::Or(children))
                }
                "not" => {
                    let inner = obj
                        .get("value")
                        .ok_or_else(|| "neoforge:not missing value".to_owned())?;
                    Ok(WireHolderSet::Not(Box::new(from_json(
                        inner, entry_id, kinds,
                    )?)))
                }
                _ => {
                    let registered = kinds
                        .get(kind)
                        .ok_or_else(|| format!("unknown holder set type {kind:?}"))?;
                    let data = json_object_to_datapack_map(obj);
                    let payload = registered
                        .encode_wire_from_data(&data)
                        .map_err(|e| format!("{kind}: {e}"))?;
                    Ok(WireHolderSet::Custom {
                        kind_id: registered.id.clone(),
                        payload,
                    })
                }
            }
        }
        _ => Err("holder set must be a string, array, or object".to_owned()),
    }
}

/// Encode `set` using NeoForge's `ByteBufCodecs.holderSet` format.
///
/// - When `sunrise_peer` is `true`, custom sets are encoded with `VarInt(-1 - synced_type_id)`
///   followed by their kind payload.
/// - When `sunrise_peer` is `false` (`ConnectionType::Other`), custom sets are resolved via
///   `resolve_for_other` and encoded as a vanilla direct list of holder IDs.
pub fn encode(
    set: &WireHolderSet,
    sunrise_peer: bool,
    type_map: &dyn HolderSetTypeMap,
    resolve_for_other: &dyn Fn(&WireHolderSet) -> Result<Vec<i32>, String>,
    out: &mut Writer,
) -> Result<(), String> {
    match set {
        WireHolderSet::Tag(tag) => {
            out.varint(0);
            out.string(tag.as_str());
            Ok(())
        }
        WireHolderSet::Direct(ids) => encode_direct(ids, out),
        custom if !sunrise_peer => {
            let resolved = resolve_for_other(custom)?;
            encode_direct(&resolved, out)
        }
        WireHolderSet::Any => {
            let id = type_map
                .type_id("neoforge:any")
                .ok_or_else(|| "missing synced type id for neoforge:any".to_owned())?;
            out.varint(-1 - id);
            Ok(())
        }
        WireHolderSet::And(children) => {
            let id = type_map
                .type_id("neoforge:and")
                .ok_or_else(|| "missing synced type id for neoforge:and".to_owned())?;
            out.varint(-1 - id);
            out.varint(i32::try_from(children.len()).map_err(|_| "holder set too large")?);
            for child in children {
                encode(child, true, type_map, resolve_for_other, out)?;
            }
            Ok(())
        }
        WireHolderSet::Or(children) => {
            let id = type_map
                .type_id("neoforge:or")
                .ok_or_else(|| "missing synced type id for neoforge:or".to_owned())?;
            out.varint(-1 - id);
            out.varint(i32::try_from(children.len()).map_err(|_| "holder set too large")?);
            for child in children {
                encode(child, true, type_map, resolve_for_other, out)?;
            }
            Ok(())
        }
        WireHolderSet::Not(inner) => {
            let id = type_map
                .type_id("neoforge:not")
                .ok_or_else(|| "missing synced type id for neoforge:not".to_owned())?;
            out.varint(-1 - id);
            encode(inner, true, type_map, resolve_for_other, out)
        }
        WireHolderSet::Custom { kind_id, payload } => {
            let id = type_map
                .type_id(kind_id.as_str())
                .ok_or_else(|| format!("missing synced type id for {kind_id}"))?;
            out.varint(-1 - id);
            let len = i32::try_from(payload.len()).map_err(|_| "holder set payload too large")?;
            out.varint(len);
            out.bytes(payload);
            Ok(())
        }
    }
}

/// Decode a holder set from NeoForge's `ByteBufCodecs.holderSet` wire format.
pub fn decode(
    reader: &mut Reader<'_>,
    type_map: &dyn HolderSetTypeMap,
    kinds: &HolderSetKinds,
) -> Result<WireHolderSet, String> {
    let raw = reader.varint().map_err(|e| e.to_string())?;
    let count = raw
        .checked_sub(1)
        .ok_or_else(|| "holder set header underflow".to_owned())?;
    if count < -1 {
        let synced_type_id = (-2i32)
            .checked_sub(count)
            .ok_or_else(|| "holder set type id overflow".to_owned())?;
        let kind_id = type_map
            .kind_id(synced_type_id)
            .ok_or_else(|| format!("unknown synced holder set type id {synced_type_id}"))?;
        return match kind_id.as_str() {
            "neoforge:any" => Ok(WireHolderSet::Any),
            "neoforge:and" => {
                let len = read_count(reader)?;
                let mut children = Vec::with_capacity(len);
                for _ in 0..len {
                    children.push(decode(reader, type_map, kinds)?);
                }
                Ok(WireHolderSet::And(children))
            }
            "neoforge:or" => {
                let len = read_count(reader)?;
                let mut children = Vec::with_capacity(len);
                for _ in 0..len {
                    children.push(decode(reader, type_map, kinds)?);
                }
                Ok(WireHolderSet::Or(children))
            }
            "neoforge:not" => Ok(WireHolderSet::Not(Box::new(decode(
                reader, type_map, kinds,
            )?))),
            other => {
                let registered = kinds
                    .get(other)
                    .ok_or_else(|| format!("unregistered holder set type {other}"))?;
                let len = read_count(reader)?;
                let bytes = reader.bytes(len).map_err(|e| e.to_string())?.to_vec();
                registered
                    .validate_wire(&bytes)
                    .map_err(|e| format!("{other}: {e}"))?;
                Ok(WireHolderSet::Custom {
                    kind_id,
                    payload: bytes,
                })
            }
        };
    }
    if count == -1 {
        let name = reader.string(32767).map_err(|e| e.to_string())?;
        let tag = Identifier::parse_namespaced(&qualify(&name))
            .ok_or_else(|| format!("invalid tag identifier {name:?}"))?;
        return Ok(WireHolderSet::Tag(tag));
    }
    let len = usize::try_from(count).map_err(|_| "negative holder set size".to_owned())?;
    if len > reader.remaining() {
        return Err("holder set larger than packet".to_owned());
    }
    let mut ids = Vec::with_capacity(len);
    for _ in 0..len {
        ids.push(reader.varint().map_err(|e| e.to_string())?);
    }
    Ok(WireHolderSet::Direct(ids))
}

/// Resolve a decoded [`WireHolderSet`] against a registry lookup and `kinds`.
pub fn resolve_wire<L: HolderLookup<String> + ?Sized>(
    set: &WireHolderSet,
    lookup: &L,
    id_to_entry: &dyn Fn(i32) -> Result<L::Id, String>,
    kinds: &HolderSetKinds,
) -> Result<Vec<L::Id>, String> {
    match set {
        WireHolderSet::Tag(tag) => lookup.tag(tag.as_str()),
        WireHolderSet::Direct(ids) => ids.iter().map(|&id| id_to_entry(id)).collect(),
        WireHolderSet::Any => lookup.all(),
        WireHolderSet::Or(children) => {
            let mut out = Vec::new();
            for child in children {
                out.extend(resolve_wire(child, lookup, id_to_entry, kinds)?);
            }
            Ok(dedup_ordered(out))
        }
        WireHolderSet::And(children) => {
            let mut iter = children.iter();
            let Some(first) = iter.next() else {
                return Ok(Vec::new());
            };
            let mut out = dedup_ordered(resolve_wire(first, lookup, id_to_entry, kinds)?);
            for child in iter {
                let set: std::collections::BTreeSet<_> =
                    resolve_wire(child, lookup, id_to_entry, kinds)?
                        .into_iter()
                        .collect();
                out.retain(|id| set.contains(id));
            }
            Ok(out)
        }
        WireHolderSet::Not(inner) => {
            let excluded: std::collections::BTreeSet<_> =
                resolve_wire(inner, lookup, id_to_entry, kinds)?
                    .into_iter()
                    .collect();
            Ok(dedup_ordered(lookup.all()?)
                .into_iter()
                .filter(|id| !excluded.contains(id))
                .collect())
        }
        WireHolderSet::Custom { kind_id, payload } => {
            let registered = kinds
                .get(kind_id.as_str())
                .ok_or_else(|| format!("unregistered holder set type {kind_id}"))?;
            resolve_wire_kind(registered, payload, lookup, kinds)
        }
    }
}

fn encode_direct(ids: &[i32], out: &mut Writer) -> Result<(), String> {
    let header = i32::try_from(ids.len())
        .ok()
        .and_then(|n| n.checked_add(1))
        .ok_or_else(|| "holder set too large".to_owned())?;
    out.varint(header);
    for &id in ids {
        out.varint(id);
    }
    Ok(())
}

fn read_count(reader: &mut Reader<'_>) -> Result<usize, String> {
    let n = reader.varint().map_err(|e| e.to_string())?;
    let n = usize::try_from(n).map_err(|_| "negative length in holder set".to_owned())?;
    if n > reader.remaining() {
        return Err("holder set length exceeds packet".to_owned());
    }
    Ok(n)
}

fn qualify(raw: &str) -> String {
    if raw.contains(':') {
        raw.to_owned()
    } else {
        format!("minecraft:{raw}")
    }
}

fn dedup_ordered<T: Ord + Clone>(items: Vec<T>) -> Vec<T> {
    let mut seen = std::collections::BTreeSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{DatapackValue, HolderSetError, HolderSetKind, HolderSetLookup, Wire};
    use serde_json::json;
    use std::sync::Arc;

    #[derive(Clone, Debug, PartialEq, Eq, Wire)]
    struct TagWithoutCfg {
        tag: Identifier,
        without: Identifier,
    }

    struct TagWithout;
    impl HolderSetKind for TagWithout {
        type Config = TagWithoutCfg;
        fn decode(&self, data: &DatapackValue) -> Result<Self::Config, HolderSetError> {
            let tag = data
                .get("tag")
                .and_then(DatapackValue::as_text)
                .and_then(|s| Identifier::parse_namespaced(s.trim_start_matches('#')))
                .ok_or_else(|| HolderSetError::field("tag", "expected tag"))?;
            let without = data
                .get("without")
                .and_then(DatapackValue::as_text)
                .and_then(Identifier::parse_namespaced)
                .ok_or_else(|| HolderSetError::field("without", "expected entry id"))?;
            Ok(TagWithoutCfg { tag, without })
        }
        fn resolve(
            &self,
            cfg: &Self::Config,
            lookup: &dyn HolderSetLookup,
        ) -> Result<Vec<Identifier>, HolderSetError> {
            Ok(lookup
                .tag(&cfg.tag)?
                .into_iter()
                .filter(|id| id != &cfg.without)
                .collect())
        }
    }

    struct TestTypeMap(Vec<Identifier>);
    impl HolderSetTypeMap for TestTypeMap {
        fn type_id(&self, kind_id: &str) -> Option<i32> {
            self.0
                .iter()
                .position(|id| id.as_str() == kind_id)
                .map(|i| i as i32)
        }
        fn kind_id(&self, type_id: i32) -> Option<Identifier> {
            usize::try_from(type_id)
                .ok()
                .and_then(|i| self.0.get(i).cloned())
        }
    }

    struct ItemLookup;
    impl HolderLookup for ItemLookup {
        type Id = String;
        fn what(&self) -> &str {
            "item"
        }
        fn registry_key(&self) -> Option<&str> {
            Some("minecraft:item")
        }
        fn entry(&self, id: &str) -> Result<Vec<String>, String> {
            Ok(vec![id.to_owned()])
        }
        fn tag(&self, tag: &str) -> Result<Vec<String>, String> {
            match tag {
                "minecraft:swords" => Ok(vec![
                    "minecraft:iron_sword".into(),
                    "minecraft:diamond_sword".into(),
                ]),
                _ => Err(format!("Missing tag: '{tag}' in 'minecraft:item'")),
            }
        }
        fn all(&self) -> Result<Vec<String>, String> {
            Ok(vec![
                "minecraft:iron_sword".into(),
                "minecraft:diamond_sword".into(),
                "minecraft:stick".into(),
            ])
        }
        fn entry_keys(&self) -> Option<Result<Vec<String>, String>> {
            Some(self.all())
        }
        fn defined_tag_keys(&self, tag: &str) -> Option<Result<Vec<String>, String>> {
            match tag {
                "minecraft:swords" => Some(Ok(vec![
                    "minecraft:iron_sword".into(),
                    "minecraft:diamond_sword".into(),
                ])),
                _ => None,
            }
        }
    }

    fn kinds() -> HolderSetKinds {
        struct Erased<K>(K);
        impl<K: HolderSetKind> mod_api::__private::ErasedHolderSetKind for Erased<K> {
            fn resolve_data(
                &self,
                data: &DatapackValue,
                lookup: &dyn HolderSetLookup,
            ) -> Result<Vec<Identifier>, HolderSetError> {
                let cfg = self.0.decode(data)?;
                self.0.resolve(&cfg, lookup)
            }
            fn encode_wire_from_data(
                &self,
                data: &DatapackValue,
            ) -> Result<Vec<u8>, HolderSetError> {
                let cfg = self.0.decode(data)?;
                let mut w = mod_api::wire::Writer::new();
                mod_api::wire::Wire::put(&cfg, &mut w);
                Ok(w.into_bytes())
            }
            fn decode_wire_and_resolve(
                &self,
                wire: &[u8],
                lookup: &dyn HolderSetLookup,
            ) -> Result<Vec<Identifier>, HolderSetError> {
                let cfg = mod_api::wire::Reader::decode::<K::Config>(wire)
                    .map_err(|e| HolderSetError::new(e.to_string()))?;
                self.0.resolve(&cfg, lookup)
            }
            fn validate_wire(&self, wire: &[u8]) -> Result<(), HolderSetError> {
                mod_api::wire::Reader::decode::<K::Config>(wire)
                    .map(|_| ())
                    .map_err(|e| HolderSetError::new(e.to_string()))
            }
        }
        let owner = mod_api::__private::game::CallbackOwner::for_mod("hs_provider");
        HolderSetKinds::from_slice(&[mod_api::__private::RegisteredHolderSetKind::new(
            Identifier::parse_namespaced("hs_provider:tag_without").unwrap(),
            "hs_provider",
            owner,
            Arc::new(Erased(TagWithout)),
        )])
    }

    #[test]
    fn stream_codec_roundtrips_sunrise_custom_and_other_peer_resolved_holders() {
        let kinds = kinds();
        let type_map = TestTypeMap(vec![
            Identifier::parse_namespaced("neoforge:any").unwrap(),
            Identifier::parse_namespaced("neoforge:and").unwrap(),
            Identifier::parse_namespaced("neoforge:or").unwrap(),
            Identifier::parse_namespaced("neoforge:not").unwrap(),
            Identifier::parse_namespaced("hs_provider:tag_without").unwrap(),
        ]);
        let items = [
            "minecraft:iron_sword",
            "minecraft:diamond_sword",
            "minecraft:stick",
        ];
        let entry_id = |name: &str| {
            items
                .iter()
                .position(|&i| i == name)
                .map(|i| i as i32)
                .ok_or_else(|| format!("unknown item {name}"))
        };
        let id_to_entry = |id: i32| {
            usize::try_from(id)
                .ok()
                .and_then(|i| items.get(i).copied())
                .map(str::to_owned)
                .ok_or_else(|| format!("unknown item id {id}"))
        };

        let wire_set = from_json(
            &json!({
                "type": "hs_provider:tag_without",
                "tag": "#minecraft:swords",
                "without": "minecraft:iron_sword"
            }),
            &entry_id,
            &kinds,
        )
        .unwrap();

        // Sunrise peer: VarInt(-1 - 4) = -5 followed by Wire(TagWithoutCfg).
        let mut sunrise_buf = Writer::new();
        encode(
            &wire_set,
            true,
            &type_map,
            &|_| Ok(vec![]),
            &mut sunrise_buf,
        )
        .unwrap();
        let bytes = sunrise_buf.data;
        let mut header_reader = Reader::new(&bytes);
        assert_eq!(header_reader.varint().unwrap(), -5);

        let mut reader = Reader::new(&bytes);
        let decoded = decode(&mut reader, &type_map, &kinds).unwrap();
        assert_eq!(decoded, wire_set);
        let resolved = resolve_wire(&decoded, &ItemLookup, &id_to_entry, &kinds).unwrap();
        assert_eq!(resolved, vec!["minecraft:diamond_sword".to_owned()]);

        // Other (vanilla) peer: encoded as vanilla direct list [1] (VarInt(2), VarInt(1)).
        let mut other_buf = Writer::new();
        encode(
            &wire_set,
            false,
            &type_map,
            &|set| {
                let names = resolve_wire(set, &ItemLookup, &id_to_entry, &kinds)?;
                names.iter().map(|n| entry_id(n)).collect()
            },
            &mut other_buf,
        )
        .unwrap();
        let other_bytes = other_buf.data;
        let mut other_reader = Reader::new(&other_bytes);
        let decoded_other = decode(&mut other_reader, &type_map, &kinds).unwrap();
        assert_eq!(decoded_other, WireHolderSet::Direct(vec![1]));
    }
}
