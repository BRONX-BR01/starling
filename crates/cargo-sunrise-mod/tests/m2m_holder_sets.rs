//! Two separately built native mods prove mod-registered holder set kinds (`neoforge:holder_set_type`,
//! sunrise#5141):
//! - `hs_provider` registers `hs_provider:tag_without` (config decoded from `DatapackValue`,
//!   transported over `Wire`, resolving a bound tag minus a nested holder-set operand).
//! - `hs_consumer` depends on `hs_provider`, declares a datapack registry with a `minecraft:block`
//!   `HolderSet` field, and proves:
//!   1. `neoforge:holder_set_type` contains built-ins + `hs_provider:tag_without`,
//!   2. a custom set resolves `stone` and excludes `dirt`,
//!   3. a defined empty tag (`#hs_consumer:empty_blocks`) succeeds with an empty set,
//!   4. a real `/reload` updating `#hs_consumer:base_blocks` changes membership (`cobblestone`),
//!   5. a failed candidate reload referencing a missing tag (`#hs_consumer:nonexistent_tag`) is
//!      refused and leaves the previous generation usable.

use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const PROVIDER_SOURCE: &str = r#"
use std::collections::BTreeSet;

#[derive(Default)]
struct HsProvider;

#[derive(Clone, Debug, PartialEq, mod_api::Wire)]
struct TagWithoutConfig {
    tag: mod_api::Identifier,
    without: mod_api::DatapackValue,
}

struct TagWithoutKind;
impl mod_api::HolderSetKind for TagWithoutKind {
    type Config = TagWithoutConfig;

    fn decode(
        &self,
        data: &mod_api::DatapackValue,
    ) -> Result<Self::Config, mod_api::HolderSetError> {
        let tag_str = data
            .get("tag")
            .and_then(mod_api::DatapackValue::as_text)
            .ok_or_else(|| mod_api::HolderSetError::field("tag", "expected tag string"))?;
        let tag = mod_api::Identifier::parse_namespaced(tag_str.trim_start_matches('#'))
            .ok_or_else(|| {
                mod_api::HolderSetError::field("tag", format!("invalid tag {tag_str:?}"))
            })?;
        let without = data
            .get("without")
            .cloned()
            .ok_or_else(|| mod_api::HolderSetError::field("without", "missing nested operand"))?;
        Ok(TagWithoutConfig { tag, without })
    }

    fn resolve(
        &self,
        config: &Self::Config,
        lookup: &dyn mod_api::HolderSetLookup,
    ) -> Result<Vec<mod_api::Identifier>, mod_api::HolderSetError> {
        let members = lookup.tag(&config.tag)?;
        let excluded: BTreeSet<mod_api::Identifier> =
            lookup.resolve_nested(&config.without)?.into_iter().collect();
        Ok(members
            .into_iter()
            .filter(|id| !excluded.contains(id))
            .collect())
    }
}

#[mod_api::sunrise_mod]
impl mod_api::Hooks for HsProvider {
    fn register(&self, r: &mut dyn mod_api::Registrar, _: &mod_api::RegistrationContext) {
        r.register_holder_set_type(
            &mod_api::Identifier::parse_namespaced("hs_provider:tag_without").unwrap(),
            TagWithoutKind,
        );
    }
}
"#;

const CONSUMER_SOURCE: &str = r##"
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Default)]
struct HsConsumer {
    stage: AtomicU8,
}

#[mod_api::sunrise_mod]
impl mod_api::Hooks for HsConsumer {
    fn register(&self, r: &mut dyn mod_api::Registrar, _: &mod_api::RegistrationContext) {
        let schema = mod_api::DatapackSchema::record(vec![mod_api::DatapackField::required(
            "allowed",
            mod_api::DatapackFieldKind::HolderSet {
                registry: "minecraft:block".into(),
            },
        )]);
        r.register_datapack_registry("hs_consumer:block_rule", schema, true);
    }

    fn server_tick(
        &self,
        host: &mut dyn mod_api::ServerHost,
        _: &mut mod_api::ServerTickEvent,
    ) {
        let step = self.stage.fetch_add(1, Ordering::SeqCst);
        let level = host.levels().first().copied().expect("overworld level");
        let stone = host.block_key("minecraft:stone").expect("stone");
        let dirt = host.block_key("minecraft:dirt").expect("dirt");
        let cobble = host.block_key("minecraft:cobblestone").expect("cobblestone");

        let read_set = |host: &dyn mod_api::ServerHost, id: &str| -> Option<mod_api::HolderSetValue> {
            let entry = level.datapack_read(host, "hs_consumer:block_rule", id).ok()??;
            entry.get("allowed").and_then(mod_api::DatapackValue::as_holder_set)
        };

        if step == 0 {
            let has_kind = host
                .registry_entry(mod_api::HOLDER_SET_TYPES_REGISTRY, "hs_provider:tag_without")
                .is_some();
            let has_any = host
                .registry_entry(mod_api::HOLDER_SET_TYPES_REGISTRY, "neoforge:any")
                .is_some();
            assert!(has_kind && has_any, "neoforge:holder_set_type missing entries");

            let primary = read_set(host, "hs_consumer:primary").expect("primary rule");
            assert_eq!(primary.contains(host, stone), Ok(true));
            assert_eq!(primary.contains(host, dirt), Ok(false));
            assert_eq!(primary.contains(host, cobble), Ok(false));

            let empty_ok = read_set(host, "hs_consumer:empty_ok").expect("empty_ok rule");
            assert_eq!(empty_ok.contains(host, stone), Ok(false));
            assert_eq!(empty_ok.contains(host, dirt), Ok(false));

            // Stage a datapack tag update replacing #hs_consumer:base_blocks -> [cobblestone, dirt]
            let pack = std::path::Path::new("world/datapacks/reload_tag_update");
            std::fs::create_dir_all(pack.join("data/hs_consumer/tags/block")).unwrap();
            std::fs::write(
                pack.join("pack.mcmeta"),
                r#"{"pack":{"description":"tag update","min_format":61,"max_format":100}}"#,
            )
            .unwrap();
            std::fs::write(
                pack.join("data/hs_consumer/tags/block/base_blocks.json"),
                r#"{"replace":true,"values":["minecraft:cobblestone","minecraft:dirt"]}"#,
            )
            .unwrap();
            let _ = host.commands().run_command("reload");
        } else if step == 1 {
            // After tag reload: membership changed from stone -> cobblestone!
            let primary = read_set(host, "hs_consumer:primary").expect("reloaded primary");
            assert_eq!(primary.contains(host, cobble), Ok(true));
            assert_eq!(primary.contains(host, stone), Ok(false));
            assert_eq!(primary.contains(host, dirt), Ok(false));

            // Stage a broken candidate referencing a missing tag (#hs_consumer:nonexistent_tag).
            let pack = std::path::Path::new("world/datapacks/reload_missing_tag");
            std::fs::create_dir_all(pack.join("data/hs_consumer/hs_consumer/block_rule")).unwrap();
            std::fs::write(
                pack.join("pack.mcmeta"),
                r#"{"pack":{"description":"missing tag","min_format":61,"max_format":100}}"#,
            )
            .unwrap();
            std::fs::write(
                pack.join("data/hs_consumer/hs_consumer/block_rule/bad_missing.json"),
                r#"{"allowed":{"type":"hs_provider:tag_without","tag":"#hs_consumer:nonexistent_tag","without":[]}}"#,
            )
            .unwrap();
            let _ = host.commands().run_command("reload");
        } else if step == 2 {
            // Failed candidate left previous generation intact and usable!
            let primary = read_set(host, "hs_consumer:primary").expect("previous gen primary");
            assert_eq!(primary.contains(host, cobble), Ok(true));
            assert_eq!(primary.contains(host, stone), Ok(false));
            assert!(
                read_set(host, "hs_consumer:bad_missing").is_none(),
                "missing-tag candidate must not have published"
            );
            println!("m2m_holder_sets ok=true");
            std::process::exit(0);
        }
    }
}
"##;

fn passed(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), dest).unwrap();
        }
    }
}

fn write_file(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn prepared_resources() -> PathBuf {
    for var in ["SUNRISE_TEST_SERVER_PROFILE", "SUNRISE_TEST_RESOURCES"] {
        if let Some(path) = std::env::var_os(var) {
            let path = PathBuf::from(path);
            assert!(
                path.join("sunrise-resources.json").is_file(),
                "{var} ({}) is missing sunrise-resources.json",
                path.display()
            );
            return path;
        }
    }
    let fallback = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.local/sunrise-client/26.3");
    assert!(
        fallback.join("sunrise-resources.json").is_file(),
        "prepared resources not found at {}; set SUNRISE_TEST_RESOURCES",
        fallback.display()
    );
    fallback
}

fn stage_sdk(root: &Path) -> PathBuf {
    let sdk = root.join("sdk");
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let output = Command::new("cargo")
        .args([
            "run",
            "--manifest-path",
            manifest.to_str().unwrap(),
            "-p",
            "sunrise-stage",
            "--",
            "stage",
            "--out",
            sdk.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    passed(output);
    sdk
}

#[test]
#[ignore = "daily"]
fn two_separately_built_mods_share_holder_set_kinds_and_reload() {
    let root = std::env::temp_dir().join(format!(
        "sunrise-m2m-holder-sets-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let resources = prepared_resources();
    let sdk = stage_sdk(&root);
    let tool_bin = env!("CARGO_BIN_EXE_cargo-sunrise-mod");

    let tool = |dir: &Path, args: &[&str]| {
        let out = Command::new(tool_bin)
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        passed(out)
    };

    let stage = |name: &str, mod_dir: &Path| -> PathBuf {
        let app = root.join("staged").join(name);
        fs::create_dir_all(&app).unwrap();
        tool(
            mod_dir,
            &[
                "native-build",
                "--sdk",
                sdk.to_str().unwrap(),
                "--out",
                app.to_str().unwrap(),
            ],
        );
        app
    };

    // 1. hs_provider: built separately, registers hs_provider:tag_without.
    tool(&root, &["new", "hs_provider", "--template", "native"]);
    let provider = root.join("hs_provider");
    fs::write(provider.join("src/lib.rs"), PROVIDER_SOURCE).unwrap();
    let provider_app = stage("hs_provider", &provider);

    // 2. hs_consumer: built separately, depends on hs_provider, uses hs_provider:tag_without.
    tool(&root, &["new", "hs_consumer", "--template", "native"]);
    let consumer = root.join("hs_consumer");
    fs::write(consumer.join("src/lib.rs"), CONSUMER_SOURCE).unwrap();
    let manifest = fs::read_to_string(consumer.join("sunrise-mod.toml")).unwrap();
    fs::write(
        consumer.join("sunrise-mod.toml"),
        format!("{manifest}\n[dependencies]\nhs_provider = '^1'\n"),
    )
    .unwrap();
    write_file(
        &consumer.join("data/hs_consumer/tags/block/base_blocks.json"),
        r#"{"values":["minecraft:stone","minecraft:dirt"]}"#,
    );
    write_file(
        &consumer.join("data/hs_consumer/tags/block/empty_blocks.json"),
        r#"{"values":[]}"#,
    );
    write_file(
        &consumer.join("data/hs_consumer/hs_consumer/block_rule/primary.json"),
        r##"{"allowed":{"type":"hs_provider:tag_without","tag":"#hs_consumer:base_blocks","without":"minecraft:dirt"}}"##,
    );
    write_file(
        &consumer.join("data/hs_consumer/hs_consumer/block_rule/empty_ok.json"),
        r##"{"allowed":{"type":"hs_provider:tag_without","tag":"#hs_consumer:empty_blocks","without":[]}}"##,
    );
    let consumer_app = stage("hs_consumer", &consumer);

    let read_record = |app: &Path| -> Value {
        serde_json::from_str(&fs::read_to_string(app.join("native-mods.json")).unwrap()).unwrap()
    };
    let combined = root.join("combined");
    copy_dir(&consumer_app, &combined);
    let mut merged = read_record(&combined);
    let combined_rows = merged["libraries"].as_array_mut().unwrap();
    let provider_record = read_record(&provider_app);
    for row in provider_record["libraries"].as_array().unwrap() {
        let file = row["file"].as_str().unwrap();
        fs::copy(provider_app.join(file), combined.join(file)).unwrap();
        combined_rows.push(row.clone());
    }
    let extra_native = provider_app.join(sunrise_mod_package::mod_list::NATIVE_DIR);
    if extra_native.is_dir() {
        let target_native = combined.join(sunrise_mod_package::mod_list::NATIVE_DIR);
        fs::create_dir_all(&target_native).unwrap();
        for entry in fs::read_dir(&extra_native).unwrap() {
            let entry = entry.unwrap();
            let dest = target_native.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy_dir(&entry.path(), &dest);
            } else {
                fs::copy(entry.path(), dest).unwrap();
            }
        }
    }
    fs::write(combined.join("native-mods.json"), merged.to_string()).unwrap();

    let game_dir = root.join("run");
    let home = root.join("home");
    fs::create_dir_all(&game_dir).unwrap();
    fs::create_dir_all(&home).unwrap();
    let server_bin = combined.join("sunrise-client");
    let out = Command::new(&server_bin)
        .current_dir(&game_dir)
        .env("SUNRISE_HOME", &home)
        .env("SUNRISE_NO_AUDIO", "1")
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .args([
            "--dedicated",
            "--game-dir",
            game_dir.to_str().unwrap(),
            "--resources",
            resources.to_str().unwrap(),
            "--port",
            "0",
        ])
        .output()
        .unwrap();
    let stdout = passed(out);
    assert!(
        stdout.contains("m2m_holder_sets ok=true"),
        "expected m2m_holder_sets ok=true, got:\n{stdout}"
    );
    let _ = fs::remove_dir_all(&root);
}
