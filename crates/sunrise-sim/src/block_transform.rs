//! The `minecraft:block_transformer` registry (axe, hoe, shovel) that
//! `BlockTransformer.transformBlock` reads: each transform's rule based state
//! provider is evaluated against the clicked block and the block above.
//! `tools/test_block_transformer_parity.py` compares every block state with
//! vanilla.
use crate::items::Items;
use serde_json::Value;
use std::collections::HashMap;
use sunrise_core::identifier::Identifier;
use sunrise_world::{chunk::BlockState, registry::BlockRegistry};

#[derive(Clone)]
enum Predicate {
    Blocks {
        names: Vec<String>,
        offset: [i32; 3],
    },
    Tag {
        tag: String,
        offset: [i32; 3],
    },
    AllOf(Vec<Predicate>),
    AnyOf(Vec<Predicate>),
    Not(Box<Predicate>),
    True,
}

#[derive(Clone)]
enum Provider {
    Rules(Vec<(Predicate, Provider)>),
    State(BlockState),
    /// `CopyPropertiesProvider`: the source with the clicked block's properties.
    Copy(Box<Provider>),
}

/// One `BlockTransformData`.
#[derive(Clone)]
pub struct Transform {
    provider: Provider,
    pub disallowed_faces: Vec<String>,
    pub sound: String,
    pub particle: String,
    pub loot: Option<String>,
    pub drop_strategy: String,
    pub update_from_neighbors: bool,
    pub transform_type: String,
    pub consume_on_use: bool,
    pub damage: u32,
}

#[derive(Clone, Default)]
pub struct Transformers {
    transformers: HashMap<String, Vec<Transform>>,
    extra: HashMap<String, Vec<Transform>>,
}

/// What the transformer reads of the world: the block state at an offset from
/// the clicked position.
pub trait Around {
    fn state(&self, offset: [i32; 3]) -> BlockState;
}

/// How a transform's state objects become block states: with the block registry once the
/// world builds its tables, and as written (names and properties only) when a data pack's
/// file is decoded, before any block registry is at hand.
type States<'a> = &'a dyn Fn(&Value) -> std::result::Result<BlockState, String>;

fn as_written(value: &Value) -> std::result::Result<BlockState, String> {
    let name = value["id"]
        .as_str()
        .or_else(|| value["Name"].as_str())
        .ok_or("a block state needs an id")?;
    let mut state = BlockState {
        name: name.into(),
        properties: Default::default(),
    };
    for (k, v) in value["properties"].as_object().into_iter().flatten() {
        let v = v.as_str().ok_or(format!("property {k}: not a string"))?;
        state.properties.insert(k.clone(), v.to_owned());
    }
    Ok(state)
}

fn resolved<'a>(
    registry: &'a BlockRegistry,
) -> impl Fn(&Value) -> std::result::Result<BlockState, String> + 'a {
    move |value| {
        let written = as_written(value)?;
        let default = registry
            .default_state(&written.name)
            .ok_or(format!("unknown block {}", written.name))?;
        let mut state = registry
            .state(default)
            .ok_or(format!("unknown block {}", written.name))?
            .clone();
        for (k, v) in written.properties {
            state.properties.insert(k, v);
        }
        registry
            .resolve(&state)
            .map_err(|_| format!("{} has no such state", written.name))?;
        Ok(state)
    }
}

fn predicate(
    value: &Value,
    block_exists: &dyn Fn(&str) -> bool,
) -> std::result::Result<Predicate, String> {
    let kind = value["type"].as_str().ok_or("a predicate needs a type")?;
    let offset = |value: &Value| -> std::result::Result<[i32; 3], String> {
        let Some(list) = value.get("offset") else {
            return Ok([0; 3]);
        };
        let list = list.as_array().filter(|l| l.len() == 3);
        let at = |i: usize| {
            list.and_then(|l| l[i].as_i64())
                .and_then(|v| i32::try_from(v).ok())
                .filter(|v| (-16..=16).contains(v))
                .ok_or_else(|| "offset: three ints in -16..=16 are required".to_owned())
        };
        Ok([at(0)?, at(1)?, at(2)?])
    };
    let list = |key: &str| -> std::result::Result<Vec<Predicate>, String> {
        value[key]
            .as_array()
            .ok_or(format!("{kind}: {key} is required"))?
            .iter()
            .map(|entry| predicate(entry, block_exists))
            .collect()
    };
    let check_block = |raw: &str| -> std::result::Result<String, String> {
        if let Some(tag) = raw.strip_prefix('#') {
            let parsed = Identifier::parse(tag)
                .map_err(|e| format!("matching_blocks: invalid tag {raw}: {e}"))?;
            return Ok(format!("#{parsed}"));
        }
        let canon = Identifier::parse(raw)
            .map_err(|e| format!("matching_blocks: invalid block {raw}: {e}"))?
            .to_string();
        if !block_exists(&canon) {
            return Err(format!("matching_blocks: unknown block {canon}"));
        }
        Ok(canon)
    };
    Ok(match kind {
        "minecraft:matching_blocks" => Predicate::Blocks {
            names: match &value["blocks"] {
                Value::String(s) => vec![check_block(s)?],
                Value::Array(a) => a
                    .iter()
                    .map(|b| {
                        let s = b
                            .as_str()
                            .ok_or_else(|| "blocks: not a string".to_owned())?;
                        check_block(s)
                    })
                    .collect::<std::result::Result<_, _>>()?,
                _ => return Err("matching_blocks: blocks is required".into()),
            },
            offset: offset(value)?,
        },
        "minecraft:matching_block_tag" => {
            let raw = value["tag"]
                .as_str()
                .ok_or("matching_block_tag: tag is required")?;
            let tag = Identifier::parse(raw)
                .map_err(|e| format!("matching_block_tag: invalid tag {raw}: {e}"))?
                .to_string();
            Predicate::Tag {
                tag,
                offset: offset(value)?,
            }
        }
        "minecraft:all_of" => Predicate::AllOf(list("predicates")?),
        "minecraft:any_of" => Predicate::AnyOf(list("predicates")?),
        "minecraft:not" => Predicate::Not(Box::new(predicate(&value["predicate"], block_exists)?)),
        "minecraft:true" => Predicate::True,
        other => return Err(format!("unsupported block predicate {other}")),
    })
}

fn provider<'providers>(
    value: &Value,
    states: States,
    named_providers: &dyn Fn(&str) -> Option<&'providers Value>,
    block_exists: &dyn Fn(&str) -> bool,
    depth: usize,
) -> std::result::Result<Provider, String> {
    if depth > 16 {
        return Err("block_state_provider reference nesting limit exceeded".into());
    }
    if let Some(id) = value.as_str() {
        let canon = Identifier::parse(id)
            .map_err(|e| format!("invalid provider id {id}: {e}"))?
            .to_string();
        let target = named_providers(&canon)
            .ok_or_else(|| format!("unknown block state provider {canon}"))?;
        return provider(target, states, named_providers, block_exists, depth + 1);
    }
    if !value.is_object() {
        return Err("a block state provider must be an object or registered provider id".into());
    }
    match value["type"].as_str() {
        Some("minecraft:rule_based") => {
            let mut rules = Vec::new();
            for rule in value["rules"]
                .as_array()
                .ok_or("rule_based: rules is required")?
            {
                rules.push((
                    predicate(&rule["if_true"], block_exists)?,
                    provider(
                        &rule["then"],
                        states,
                        named_providers,
                        block_exists,
                        depth + 1,
                    )?,
                ));
            }
            Ok(Provider::Rules(rules))
        }
        Some("minecraft:copy_properties") => Ok(Provider::Copy(Box::new(provider(
            &value["source"],
            states,
            named_providers,
            block_exists,
            depth + 1,
        )?))),
        Some("minecraft:simple_state_provider") => states(&value["state"]).map(Provider::State),
        Some(other) => Err(format!("unsupported block state provider {other}")),
        None => states(value).map(Provider::State),
    }
}

/// Decode one `BlockTransformer.BlockTransformData` JSON object against `registry`,
/// resolving named `minecraft:worldgen/block_state_provider` references and validating
/// predicate blocks and sound holders.
pub fn parse_transform<'providers>(
    value: &Value,
    registry: &BlockRegistry,
    named_providers: &dyn Fn(&str) -> Option<&'providers Value>,
    sound_exists: &dyn Fn(&str) -> bool,
) -> std::result::Result<Transform, String> {
    let block_exists = |name: &str| registry.default_state(name).is_some();
    transform(
        value,
        &resolved(registry),
        named_providers,
        &block_exists,
        sound_exists,
    )
}

/// `BlockTransformer.DIRECT_CODEC`: one to 200 `BlockTransformData`.
fn transforms<'providers>(
    value: &Value,
    states: States,
    named_providers: &dyn Fn(&str) -> Option<&'providers Value>,
    block_exists: &dyn Fn(&str) -> bool,
    sound_exists: &dyn Fn(&str) -> bool,
) -> std::result::Result<Vec<Transform>, String> {
    let list = value.as_array().ok_or("not a list")?;
    if !(1..=200).contains(&list.len()) {
        return Err(format!(
            "a list of 1 to 200 transforms is required, found {}",
            list.len()
        ));
    }
    list.iter()
        .enumerate()
        .map(|(index, t)| {
            transform(t, states, named_providers, block_exists, sound_exists)
                .map_err(|e| format!("[{index}]: {e}"))
        })
        .collect()
}

fn transform<'providers>(
    t: &Value,
    states: States,
    named_providers: &dyn Fn(&str) -> Option<&'providers Value>,
    block_exists: &dyn Fn(&str) -> bool,
    sound_exists: &dyn Fn(&str) -> bool,
) -> std::result::Result<Transform, String> {
    if !t.is_object() {
        return Err("not a map".into());
    }
    let choice =
        |key: &str, allowed: &[&str], default: &str| -> std::result::Result<String, String> {
            match t.get(key) {
                None => Ok(default.to_owned()),
                Some(v) => v
                    .as_str()
                    .filter(|s| allowed.contains(s))
                    .map(str::to_owned)
                    .ok_or(format!("{key}: expected one of {allowed:?}")),
            }
        };
    let flag = |key: &str| -> std::result::Result<bool, String> {
        t.get(key).map_or(Ok(true), |v| {
            v.as_bool().ok_or(format!("{key}: not a boolean"))
        })
    };
    let identifier = |key: &str, v: &Value| -> std::result::Result<String, String> {
        let s = v.as_str().ok_or(format!("{key}: not a string"))?;
        Identifier::parse(s).map_err(|e| format!("{key}: {e}"))?;
        Ok(s.to_owned())
    };
    // `SoundEvent.CODEC`: a registered name, or an inline `sound_id` event.
    let sound = match t.get("sound") {
        None => "minecraft:empty".to_owned(),
        Some(Value::String(name)) => {
            if !sound_exists(name) {
                return Err(format!("sound: unknown holder {name}"));
            }
            name.clone()
        }
        Some(Value::Object(inline)) => identifier(
            "sound.sound_id",
            inline.get("sound_id").unwrap_or(&Value::Null),
        )?,
        Some(_) => return Err("sound: not a sound event".into()),
    };
    let disallowed_faces = match t.get("disallowed_faces") {
        None => Vec::new(),
        Some(faces) => faces
            .as_array()
            .ok_or("disallowed_faces: not a list")?
            .iter()
            .map(|face| {
                face.as_str()
                    .filter(|f| ["down", "up", "north", "south", "west", "east"].contains(f))
                    .map(str::to_owned)
                    .ok_or(format!("disallowed_faces: unknown direction {face}"))
            })
            .collect::<std::result::Result<_, _>>()?,
    };
    let damage = match t.get("item_damage_per_use") {
        None => 0,
        Some(v) => v
            .as_i64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| i32::try_from(*v).is_ok())
            .ok_or("item_damage_per_use: a non-negative int is required")?,
    };
    Ok(Transform {
        provider: provider(
            &t["block_state_provider"],
            states,
            named_providers,
            block_exists,
            0,
        )
        .map_err(|e| format!("block_state_provider: {e}"))?,
        disallowed_faces,
        sound,
        particle: choice("particle", &["none", "scrape", "wax_on", "wax_off"], "none")?,
        loot: t.get("loot").map(|v| identifier("loot", v)).transpose()?,
        drop_strategy: choice(
            "drop_strategy",
            &["clicked_face", "from_middle"],
            "from_middle",
        )?,
        update_from_neighbors: flag("update_from_neighbors")?,
        transform_type: choice(
            "transform_type",
            &["single_block", "copper_chest"],
            "single_block",
        )?,
        consume_on_use: flag("consume_on_use")?,
        damage,
    })
}

/// `BlockState.withPropertiesOf`: the properties both blocks have.
fn with_properties_of(
    registry: &BlockRegistry,
    mut state: BlockState,
    old: &BlockState,
) -> Option<BlockState> {
    let defaults = registry
        .default_state(&state.name)
        .and_then(|id| registry.state(id))?;
    for (k, v) in &old.properties {
        if defaults.properties.contains_key(k) {
            let mut candidate = state.clone();
            candidate.properties.insert(k.clone(), v.clone());
            if registry.resolve(&candidate).is_ok() {
                state = candidate;
            }
        }
    }
    Some(state)
}

impl Predicate {
    fn test(&self, items: &Items, around: &dyn Around) -> bool {
        match self {
            Self::Blocks { names, offset } => {
                let state = around.state(*offset);
                names.iter().any(|name| match name.strip_prefix('#') {
                    Some(tag) => items
                        .block_tags
                        .get(tag)
                        .is_some_and(|members| members.contains(&state.name)),
                    None => *name == state.name,
                })
            }
            Self::Tag { tag, offset } => {
                let state = around.state(*offset);
                items
                    .block_tags
                    .get(tag)
                    .is_some_and(|members| members.contains(&state.name))
            }
            Self::AllOf(all) => all.iter().all(|p| p.test(items, around)),
            Self::AnyOf(any) => any.iter().any(|p| p.test(items, around)),
            Self::Not(inner) => !inner.test(items, around),
            Self::True => true,
        }
    }

    fn to_tag(&self) -> sunrise_core::nbt::Tag {
        use sunrise_core::nbt::Tag;
        let offset_tag = |o: [i32; 3]| Tag::List(o.into_iter().map(Tag::Int).collect());
        match self {
            Self::Blocks { names, offset } => {
                let mut fields = vec![
                    ("type", Tag::String("minecraft:matching_blocks".into())),
                    (
                        "blocks",
                        if names.len() == 1 {
                            Tag::String(names[0].as_str().into())
                        } else {
                            Tag::List(
                                names
                                    .iter()
                                    .map(|n| Tag::String(n.as_str().into()))
                                    .collect(),
                            )
                        },
                    ),
                ];
                if *offset != [0, 0, 0] {
                    fields.push(("offset", offset_tag(*offset)));
                }
                Tag::compound(fields)
            }
            Self::Tag { tag, offset } => {
                let mut fields = vec![
                    ("type", Tag::String("minecraft:matching_block_tag".into())),
                    ("tag", Tag::String(tag.as_str().into())),
                ];
                if *offset != [0, 0, 0] {
                    fields.push(("offset", offset_tag(*offset)));
                }
                Tag::compound(fields)
            }
            Self::AllOf(all) => Tag::compound([
                ("type", Tag::String("minecraft:all_of".into())),
                (
                    "predicates",
                    Tag::List(all.iter().map(Self::to_tag).collect()),
                ),
            ]),
            Self::AnyOf(any) => Tag::compound([
                ("type", Tag::String("minecraft:any_of".into())),
                (
                    "predicates",
                    Tag::List(any.iter().map(Self::to_tag).collect()),
                ),
            ]),
            Self::Not(inner) => Tag::compound([
                ("type", Tag::String("minecraft:not".into())),
                ("predicate", inner.to_tag()),
            ]),
            Self::True => Tag::compound([("type", Tag::String("minecraft:true".into()))]),
        }
    }
}

impl Provider {
    fn to_tag(&self) -> sunrise_core::nbt::Tag {
        use sunrise_core::nbt::Tag;
        match self {
            Self::Rules(rules) => Tag::compound([
                ("type", Tag::String("minecraft:rule_based".into())),
                (
                    "rules",
                    Tag::List(
                        rules
                            .iter()
                            .map(|(if_true, then)| {
                                Tag::compound([
                                    ("if_true", if_true.to_tag()),
                                    ("then", then.to_tag()),
                                ])
                            })
                            .collect(),
                    ),
                ),
            ]),
            Self::State(state) => {
                let mut fields = vec![("id", Tag::String(state.name.as_str().into()))];
                if !state.properties.is_empty() {
                    let props = Tag::compound(
                        state
                            .properties
                            .iter()
                            .map(|(k, v)| (k.as_str(), Tag::String(v.as_str().into()))),
                    );
                    fields.push(("properties", props));
                }
                Tag::compound(fields)
            }
            Self::Copy(source) => Tag::compound([
                ("type", Tag::String("minecraft:copy_properties".into())),
                ("source", source.to_tag()),
            ]),
        }
    }
}

impl Transform {
    /// Encode this validated `BlockTransformData` into canonical NeoForge NBT form so
    /// `DataMaps` publication and client sync never re-tag raw pack JSON.
    pub fn to_tag(&self) -> sunrise_core::nbt::Tag {
        use sunrise_core::nbt::Tag;
        let mut fields = vec![
            ("block_state_provider", self.provider.to_tag()),
            ("sound", Tag::String(self.sound.as_str().into())),
            ("particle", Tag::String(self.particle.as_str().into())),
            (
                "drop_strategy",
                Tag::String(self.drop_strategy.as_str().into()),
            ),
            (
                "update_from_neighbors",
                Tag::Byte(i8::from(self.update_from_neighbors)),
            ),
            (
                "transform_type",
                Tag::String(self.transform_type.as_str().into()),
            ),
            ("consume_on_use", Tag::Byte(i8::from(self.consume_on_use))),
            ("item_damage_per_use", Tag::Int(self.damage as i32)),
        ];
        if !self.disallowed_faces.is_empty() {
            fields.push((
                "disallowed_faces",
                Tag::List(
                    self.disallowed_faces
                        .iter()
                        .map(|f| Tag::String(f.as_str().into()))
                        .collect(),
                ),
            ));
        }
        if let Some(loot) = &self.loot {
            fields.push(("loot", Tag::String(loot.as_str().into())));
        }
        Tag::compound(fields)
    }
}

/// Build one NeoForge `DataMapHooks.onDataMapsUpdated` generated axe transform (`from` -> default
/// state of `to`, no property copy, `damage = 1`, `consume_on_use = true`, `update_from_neighbors = true`).
pub fn generated_axe_transform(
    from: &str,
    to: &str,
    sound: &str,
    particle: &str,
    registry: &BlockRegistry,
) -> Option<Transform> {
    let default_id = registry.default_state(to)?;
    let target = registry.state(default_id)?.clone();
    Some(Transform {
        provider: Provider::Rules(vec![(
            Predicate::Blocks {
                names: vec![from.to_owned()],
                offset: [0, 0, 0],
            },
            Provider::State(target),
        )]),
        disallowed_faces: Vec::new(),
        sound: sound.to_owned(),
        particle: particle.to_owned(),
        loot: None,
        drop_strategy: "from_middle".to_owned(),
        update_from_neighbors: true,
        transform_type: "single_block".to_owned(),
        consume_on_use: true,
        damage: 1,
    })
}

/// Append NeoForge's generated axe rules (`neoforge:oxidizables` before `neoforge:waxables`,
/// each in block-id order) to `extra["minecraft:axe"]`, placed between appenders and
/// transformables (`DataMapHooks.onDataMapsUpdated`).
pub fn append_generated_axe_transforms(
    extra: &mut HashMap<String, Vec<Transform>>,
    oxidizables: &[(String, String)],
    waxables: &[(String, String)],
    registry: &BlockRegistry,
) {
    if oxidizables.is_empty() && waxables.is_empty() {
        return;
    }
    let axe = extra.entry("minecraft:axe".to_owned()).or_default();
    for (from, to) in oxidizables {
        if let Some(t) =
            generated_axe_transform(from, to, "minecraft:item.axe.scrape", "scrape", registry)
        {
            axe.push(t);
        }
    }
    for (from, to) in waxables {
        if let Some(t) =
            generated_axe_transform(from, to, "minecraft:item.axe.wax_off", "wax_off", registry)
        {
            axe.push(t);
        }
    }
}

/// Decode one canonical synced `BlockTransformData` NBT compound through the same
/// [`parse_transform`] implementation used on the server.
pub fn parse_transform_tag(
    tag: &sunrise_core::nbt::Tag,
    registry: &BlockRegistry,
) -> std::result::Result<Transform, String> {
    let mut value = sunrise_core::json_nbt::JsonTag::for_projection(tag)
        .map_err(|error| error.to_string())?
        .to_json();
    if let Some(obj) = value.as_object_mut() {
        for key in ["update_from_neighbors", "consume_on_use"] {
            if let Some(n) = obj.get(key).and_then(Value::as_i64) {
                obj.insert(key.to_owned(), Value::Bool(n != 0));
            }
        }
    }
    parse_transform(&value, registry, &|_| None, &|_| true)
}

/// Build client-side effective extra transformers from synced built-in data-map rows in
/// NeoForge's `DataMapHooks` order: appenders -> generated oxidizables/waxables -> transformables.
pub fn build_extra_from_synced_maps(
    appenders: Option<&[(String, sunrise_core::nbt::Tag)]>,
    oxidizables: Option<&[(String, sunrise_core::nbt::Tag)]>,
    waxables: Option<&[(String, sunrise_core::nbt::Tag)]>,
    transformables: Option<&[(String, sunrise_core::nbt::Tag)]>,
    registry: &BlockRegistry,
    rank: impl Fn(&str) -> u32,
) -> std::result::Result<HashMap<String, Vec<Transform>>, String> {
    use sunrise_core::nbt::Tag;
    let mut extra: HashMap<String, Vec<Transform>> = HashMap::new();

    if let Some(rows) = appenders {
        for (transformer_id, tag) in rows {
            let Tag::List(items) = tag else {
                return Err(format!(
                    "neoforge:block_transform_appenders ({transformer_id}): expected list"
                ));
            };
            let entry = extra.entry(transformer_id.clone()).or_default();
            for item in items {
                entry.push(parse_transform_tag(item, registry)?);
            }
        }
    }

    let extract_generated = |rows: Option<&[(String, Tag)]>,
                             field: &str|
     -> std::result::Result<Vec<(String, String)>, String> {
        let mut out: Vec<(u32, String, String)> = Vec::new();
        for (block, tag) in rows.into_iter().flatten() {
            if !matches!(tag, Tag::Compound(_)) {
                continue;
            }
            let generate = !matches!(tag.get("generate_block_transform"), Some(Tag::Byte(0)));
            if !generate {
                continue;
            }
            let Some(Tag::String(target)) = tag.get(field) else {
                continue;
            };
            let target = target
                .to_string()
                .map_err(|_| format!("invalid UTF-16 block id in {field} for {block}"))?;
            out.push((rank(block), target, block.clone()));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
        Ok(out.into_iter().map(|(_, from, to)| (from, to)).collect())
    };
    let ox_pairs = extract_generated(oxidizables, "next_oxidation_stage")?;
    let wax_pairs = extract_generated(waxables, "waxed")?;
    append_generated_axe_transforms(&mut extra, &ox_pairs, &wax_pairs, registry);

    if let Some(rows) = transformables {
        for (block_id, tag) in rows {
            if !matches!(tag, Tag::Compound(_)) {
                return Err(format!(
                    "neoforge:transformables ({block_id}): expected compound"
                ));
            }
            if let (Some(Tag::String(transformer_id)), Some(data)) =
                (tag.get("transformer"), tag.get("transform_data"))
            {
                let transformer_id = transformer_id.to_string().map_err(|_| {
                    format!("neoforge:transformables ({block_id}): invalid UTF-16 transformer id")
                })?;
                let parsed = parse_transform_tag(data, registry)?;
                extra.entry(transformer_id).or_default().push(parsed);
            } else if let Some(Tag::Compound(transformers)) = tag.get("transformers") {
                for (transformer_id, data) in transformers {
                    let transformer_id = transformer_id.to_string().map_err(|_| {
                        format!(
                            "neoforge:transformables ({block_id}): invalid UTF-16 transformer id"
                        )
                    })?;
                    let parsed = parse_transform_tag(data, registry)?;
                    extra.entry(transformer_id).or_default().push(parsed);
                }
            } else {
                return Err(format!(
                    "neoforge:transformables ({block_id}): expected transformer/transform_data or transformers"
                ));
            }
        }
    }

    Ok(extra)
}

impl Provider {
    fn state(
        &self,
        items: &Items,
        registry: &BlockRegistry,
        around: &dyn Around,
    ) -> Option<BlockState> {
        match self {
            Self::Rules(rules) => rules
                .iter()
                .find(|(p, _)| p.test(items, around))
                .and_then(|(_, then)| then.state(items, registry, around)),
            Self::State(state) => Some(state.clone()),
            Self::Copy(source) => {
                let state = source.state(items, registry, around)?;
                with_properties_of(registry, state, &around.state([0, 0, 0]))
            }
        }
    }
}

impl Transformers {
    /// `BlockTransformer.DIRECT_CODEC` over one pack file's value, as the registry load decodes it:
    /// any error refuses the load. Blocks and their states are checked against the block
    /// registry by [`Self::build`].
    pub fn validate(
        value: &Value,
        sound_exists: &dyn Fn(&str) -> bool,
    ) -> std::result::Result<(), String> {
        transforms(value, &as_written, &|_| None, &|_| true, sound_exists).map(drop)
    }

    /// The world's `block_transformer` registry: its entries as the load admitted them
    /// (`id` -> file value), with their blocks and states bound to `registry`.
    pub fn build<'a>(
        entries: impl IntoIterator<Item = (&'a str, &'a Value)>,
        registry: &BlockRegistry,
    ) -> std::result::Result<Self, String> {
        let states = resolved(registry);
        let block_exists = |name: &str| registry.default_state(name).is_some();
        let mut transformers = HashMap::new();
        for (id, value) in entries {
            let list = transforms(value, &states, &|_| None, &block_exists, &|_| true)
                .map_err(|e| format!("{id}: {e}"))?;
            transformers.insert(id.to_owned(), list);
        }
        Ok(Self {
            transformers,
            extra: HashMap::new(),
        })
    }

    /// Attach data-map appended transforms (`neoforge:block_transform_appenders` followed by
    /// `neoforge:transformables`) evaluated after each transformer's base list.
    pub fn with_extra(mut self, extra: HashMap<String, Vec<Transform>>) -> Self {
        self.extra = extra;
        self
    }

    /// `BlockTransformer.transformBlock` without the world writes: the first
    /// transform that allows the clicked face and provides a state, with its
    /// index.
    pub fn apply<'a>(
        &'a self,
        items: &Items,
        registry: &BlockRegistry,
        id: &str,
        face: &str,
        around: &dyn Around,
    ) -> Option<(usize, &'a Transform, BlockState)> {
        self.apply_with_extra(
            self.extra.get(id).map(Vec::as_slice),
            items,
            registry,
            id,
            face,
            around,
        )
    }

    /// `DataMapHooks.appendDatamapTransformers`: evaluate `id`'s base transforms
    /// followed by any data-map appended transforms (`neoforge:block_transform_appenders`
    /// then `neoforge:transformables`).
    fn apply_with_extra<'a>(
        &'a self,
        extra: Option<&'a [Transform]>,
        items: &Items,
        registry: &BlockRegistry,
        id: &str,
        face: &str,
        around: &dyn Around,
    ) -> Option<(usize, &'a Transform, BlockState)> {
        let base = self.transformers.get(id).map(Vec::as_slice).unwrap_or(&[]);
        let extra = extra.unwrap_or(&[]);
        if base.is_empty() && extra.is_empty() {
            return None;
        }
        base.iter()
            .chain(extra.iter())
            .enumerate()
            .filter(|(_, t)| !t.disallowed_faces.iter().any(|f| f == face))
            .find_map(|(i, t)| Some((i, t, t.provider.state(items, registry, around)?)))
    }

    /// `HoneycombItem.getWaxed`: the waxed twin of a copper block, found from
    /// the axe's wax-off transforms (`WAX_OFF_BY_BLOCK` is the inverse of
    /// `WAXABLES`).
    pub fn waxed(&self, registry: &BlockRegistry, old: &BlockState) -> Option<BlockState> {
        let (names, _) = self
            .wax_pairs()
            .find(|(_, unwaxed)| unwaxed.name == old.name)?;
        let target = registry.state(registry.default_state(names.first()?)?)?;
        with_properties_of(registry, target.clone(), old)
    }

    /// `HoneycombItem.WAX_OFF_BY_BLOCK`: the unwaxed twin of `old`, read
    /// from the same axe rules as `waxed`, with shared properties copied.
    pub fn unwaxed(&self, registry: &BlockRegistry, old: &BlockState) -> Option<BlockState> {
        let (_, target) = self
            .wax_pairs()
            .find(|(names, _)| names.contains(&old.name))?;
        with_properties_of(registry, target.clone(), old)
    }

    fn wax_pairs(&self) -> impl Iterator<Item = (&[String], &BlockState)> {
        self.transformers
            .get("minecraft:axe")
            .into_iter()
            .flatten()
            .filter_map(|transform| match &transform.provider {
                Provider::Rules(rules) if transform.particle == "wax_off" => Some(rules),
                _ => None,
            })
            .flatten()
            .filter_map(|(predicate, then)| {
                let (Predicate::Blocks { names, .. }, Provider::Copy(source)) = (predicate, then)
                else {
                    return None;
                };
                let Provider::State(unwaxed) = &**source else {
                    return None;
                };
                (!names.is_empty()).then_some((names.as_slice(), unwaxed))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sunrise_core::nbt::Tag;

    /// air, stone and dirt.
    fn registry() -> BlockRegistry {
        let state = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(sunrise_world::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:air"),
                    state("minecraft:stone"),
                    state("minecraft:dirt"),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                    ("minecraft:dirt", Tag::Int(2)),
                ]),
            ),
        ]))
        .unwrap()
    }

    struct Stone;
    impl Around for Stone {
        fn state(&self, _: [i32; 3]) -> BlockState {
            BlockState {
                name: "minecraft:stone".into(),
                properties: Default::default(),
            }
        }
    }

    fn hammer(loot: &str) -> Value {
        json!([{
            "block_state_provider": {"type": "minecraft:rule_based", "rules": [{
                "if_true": {"type": "minecraft:matching_blocks", "blocks": "minecraft:stone"},
                "then": {"id": "minecraft:dirt"}
            }]},
            "sound": {"sound_id": "test:hammer"},
            "loot": loot,
            "drop_strategy": "clicked_face",
            "item_damage_per_use": 3
        }])
    }

    #[test]
    fn a_pack_entry_is_a_transformer_with_its_own_loot_table_and_drop_strategy() {
        let registry = registry();
        let entry = hammer("test:hammer_drops");
        let transformers = Transformers::build([("test:hammer", &entry)], &registry).unwrap();
        let (index, transform, state) = transformers
            .apply(&Items::default(), &registry, "test:hammer", "up", &Stone)
            .unwrap();
        assert_eq!((index, state.name.as_str()), (0, "minecraft:dirt"));
        assert_eq!(transform.loot.as_deref(), Some("test:hammer_drops"));
        assert_eq!(transform.drop_strategy, "clicked_face");
        assert_eq!(transform.damage, 3);
        assert!(
            transformers
                .apply(&Items::default(), &registry, "minecraft:axe", "up", &Stone)
                .is_none()
        );
    }

    #[test]
    fn an_entry_that_names_an_unknown_block_or_breaks_the_codec_is_refused() {
        let registry = registry();
        let mut unknown = hammer("test:hammer_drops");
        unknown[0]["block_state_provider"]["rules"] = json!([{
            "if_true": {"type": "minecraft:matching_blocks", "blocks": "minecraft:stone"},
            "then": {"id": "minecraft:nonexistent"}
        }]);
        unknown[0]["block_state_provider"]["type"] = json!("minecraft:rule_based");
        let error = Transformers::build([("test:unknown", &unknown)], &registry)
            .err()
            .unwrap();
        assert!(
            error.contains("test:unknown") && error.contains("minecraft:nonexistent"),
            "{error}"
        );
        let mut bad = hammer("test:hammer_drops");
        bad[0]["drop_strategy"] = json!("from_the_side");
        assert!(
            Transformers::validate(&bad, &|_| true)
                .unwrap_err()
                .contains("drop_strategy")
        );
        assert!(Transformers::validate(&json!([]), &|_| true).is_err());

        // Vec3i.offsetCodec(16): -16..=16 accepted; out-of-range offsets refused.
        let mut edge = hammer("test:hammer_drops");
        edge[0]["block_state_provider"]["rules"][0]["if_true"]["offset"] = json!([-16, 0, 16]);
        assert!(Transformers::validate(&edge, &|_| true).is_ok());

        for bad_offset in [
            json!([17, 0, 0]),
            json!([0, -17, 0]),
            json!([i32::MAX, 0, 0]),
        ] {
            let mut invalid = hammer("test:hammer_drops");
            invalid[0]["block_state_provider"]["rules"][0]["if_true"]["offset"] = bad_offset;
            assert!(
                Transformers::validate(&invalid, &|_| true)
                    .unwrap_err()
                    .contains("offset"),
                "expected offset range refusal"
            );
        }
    }

    #[test]
    fn synced_maps_refuse_unpaired_surrogates_and_non_finite_numbers() {
        use sunrise_core::nbt::JavaString;
        let registry = registry();
        let bad_utf16 = JavaString(vec![0xd800]);
        let valid_transform = parse_transform(
            &hammer("test:hammer_drops")[0],
            &registry,
            &|_| None,
            &|_| true,
        )
        .unwrap()
        .to_tag();

        // Unpaired surrogate inside transform payload is refused by JsonTag::for_projection.
        let surrogate_payload = Tag::compound([
            (
                "block_state_provider",
                Tag::compound([("id", Tag::String("minecraft:dirt".into()))]),
            ),
            ("sound", Tag::String(bad_utf16.clone())),
        ]);
        let err = parse_transform_tag(&surrogate_payload, &registry)
            .err()
            .unwrap();
        assert!(
            err.contains("UTF-16"),
            "expected UTF-16 refusal, got: {err}"
        );

        // Non-finite float/double inside transform payload is refused by JsonTag::for_projection.
        for non_finite in [
            Tag::Float(f32::NAN.to_bits()),
            Tag::Double(f64::INFINITY.to_bits()),
        ] {
            let nan_payload = Tag::compound([
                (
                    "block_state_provider",
                    Tag::compound([("id", Tag::String("minecraft:dirt".into()))]),
                ),
                ("item_damage_per_use", non_finite),
            ]);
            let err = parse_transform_tag(&nan_payload, &registry).err().unwrap();
            assert!(
                err.contains("non-finite"),
                "expected non-finite refusal, got: {err}"
            );
        }

        // Unpaired surrogate in oxidizables target and transformables transformer id is refused.
        let bad_ox = vec![(
            "minecraft:stone".to_owned(),
            Tag::compound([("next_oxidation_stage", Tag::String(bad_utf16.clone()))]),
        )];
        assert!(
            build_extra_from_synced_maps(None, Some(&bad_ox), None, None, &registry, |_| 0)
                .is_err()
        );

        let bad_single_transformable = vec![(
            "minecraft:stone".to_owned(),
            Tag::compound([
                ("transformer", Tag::String(bad_utf16.clone())),
                ("transform_data", valid_transform.clone()),
            ]),
        )];
        assert!(
            build_extra_from_synced_maps(
                None,
                None,
                None,
                Some(&bad_single_transformable),
                &registry,
                |_| 0
            )
            .is_err()
        );

        let bad_map_transformable = vec![(
            "minecraft:stone".to_owned(),
            Tag::compound([(
                "transformers",
                Tag::Compound([(bad_utf16, valid_transform)].into()),
            )]),
        )];
        assert!(
            build_extra_from_synced_maps(
                None,
                None,
                None,
                Some(&bad_map_transformable),
                &registry,
                |_| 0
            )
            .is_err()
        );
    }
}
