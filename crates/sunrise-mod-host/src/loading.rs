//! Installed native code loading.
use crate::builtins::BuiltInMod;
use mod_api::__private::{game::Fields, native::BuiltMod};
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
};
use sunrise_mod_package::{
    Manifest,
    dependencies::{Overrides, Resolution, resolve_manifests},
    manifest::Side,
    mod_list,
};

fn resolve_startup(
    manifests: &[&Manifest],
    side: Side,
    game_dir: &Path,
) -> Result<Resolution, String> {
    // The native dynamic loader and compiled package inventory already enforce
    // native physical requirements. Only logical requirements reach this resolver.
    let overrides = Overrides::read(&game_dir.join(mod_list::DIR))?;
    resolve_manifests(manifests, side, &overrides).map_err(|error| error.to_string())
}

fn runs_on_side(declared: Side, installation: Side) -> bool {
    match declared {
        Side::Both => true,
        Side::Client => installation == Side::Client,
        Side::Server => installation == Side::Server,
        _ => false,
    }
}

/// Filter statically linked built-ins before `Runtime::load`: any built-in switched off in
/// `sunrise-mods.txt` (`mod.<id>:false`) and not required by any enabled mod, or targeting the
/// other side, is omitted without calling its hook factory, so it allocates nothing and never
/// enters `native.built()`, the join list, `code_ids`, or `level_mods`. Duplicate built-in ids are
/// refused unconditionally.
fn select_active_builtins(
    builtins: &[BuiltInMod],
    disabled: &BTreeSet<String>,
    required_enabled: &BTreeSet<String>,
    installation: Side,
) -> Result<(Vec<mod_api::ModEntry>, Vec<BuiltMod>), String> {
    let mut seen = HashSet::with_capacity(builtins.len());
    for builtin in builtins {
        if !seen.insert(builtin.id) {
            return Err(format!("duplicate built-in mod id {}", builtin.id));
        }
    }
    let mut entries = Vec::new();
    let mut metas = Vec::new();
    for builtin in builtins {
        if (disabled.contains(builtin.id) && !required_enabled.contains(builtin.id))
            || !runs_on_side(builtin.side, installation)
        {
            continue;
        }
        metas.push(builtin.built_mod());
        entries.push(mod_api::ModEntry::new(builtin.id, (builtin.hooks)()));
    }
    Ok((entries, metas))
}

/// Resolve which built-in mods are turned on by required dependencies of enabled mods using the
/// shared `sunrise_mod_package::dependencies::resolve_effective_mods` resolver.
fn resolve_required_builtins(
    exe: Option<&Path>,
    built: &[BuiltMod],
    builtins: &[BuiltInMod],
    game_dir: &Path,
    dev_mods: &[std::path::PathBuf],
    settings: &mod_list::ModList,
    installation: Side,
) -> Result<BTreeSet<String>, String> {
    let mut manifests = Vec::new();
    if let Some(dir) = exe.and_then(Path::parent) {
        let native_dir = dir.join(mod_list::NATIVE_DIR);
        for id in built
            .iter()
            .map(|b| b.id)
            .chain(builtins.iter().map(|b| b.id))
        {
            let path = native_dir.join(id).join("sunrise-mod.toml");
            if let Ok(text) = std::fs::read_to_string(&path)
                && let Ok(manifest) = Manifest::parse(&text)
            {
                manifests.push(manifest);
            }
        }
    }
    for content in
        sunrise_mod_package::selection::content_packages(game_dir, &settings.enabled, dev_mods)
    {
        manifests.push(content.package.manifest);
    }
    if manifests.is_empty() {
        return Ok(BTreeSet::new());
    }
    let refs: Vec<&Manifest> = manifests.iter().collect();
    let effective = sunrise_mod_package::dependencies::resolve_effective_mods(
        &refs,
        &settings.disabled,
        installation,
    )
    .map_err(|e| e.to_string())?;
    Ok(effective.enabled)
}

/// Whether `manifest` enters `level_mods::set_loaded` (`fml.LoadingModList`).
///
/// Built-in client-only mods (such as `sunrise_controllers`) are part of the shipped game build
/// and put nothing into a saved world; omitting them keeps vanilla saves free of an `fml` tag and
/// avoids false Missing Mods prompts when a built-in client mod is toggled off. Third-party mods
/// (including third-party client mods) retain the existing `mod_mismatch` saved-inventory contract.
fn record_in_level_mods(manifest: &Manifest) -> bool {
    !(manifest.builtin && manifest.side == Side::Client)
}

/// Load installed native code, register its dependency-ordered entries,
/// and start the engine. Keep the validated startup lease alive for the whole run.
pub fn main_with(
    mut mods: Vec<mod_api::ModEntry>,
    built: &'static [BuiltMod],
    builtins: &[BuiltInMod],
    startup: sunrise_client::entry::Startup,
) {
    // The title screen's Mods button: every game that loads mods has it, before the game seals
    // the title screen's buttons.
    if let Err(error) = sunrise_hooks::title::register(&crate::mods_button::MODS) {
        log::warn!("Sunrise: the title screen's Mods button did not register: {error}");
    }
    // Its label travels with it: the crate that supplies the row supplies its text.
    if let Err(error) = sunrise_hooks::lang::register(crate::mods_button::LANG) {
        log::warn!("Sunrise: the title screen's Mods label did not register: {error}");
    }
    // Platform instrumentation must precede registration and the first mod guard.
    if let Err(error) = mod_api::__private::initialize() {
        eprintln!("Sunrise: refusing startup because mod instrumentation is unavailable: {error}");
        std::process::exit(1);
    }
    if let Err(error) =
        mod_api::__private::platform::install_platform(mod_api::__private::platform::Platform {
            install_packages: mod_api::__private::install_packages,
            install_registration_data: mod_api::__private::install_registration_data,
            install_parts: mod_api::__private::install_parts,
            with_registration_open: mod_api::__private::with_registration_open,
            profiler_is_enabled: mod_api::__private::profiler::is_enabled,
            profiler_start: mod_api::__private::profiler::start,
            profiler_stop: mod_api::__private::profiler::stop,
            profiler_summary: mod_api::__private::profiler::summary,
            profiler_firefox_profile: mod_api::__private::profiler::firefox_profile,
        })
    {
        eprintln!("Sunrise: {error}");
        std::process::exit(1);
    }
    let exe = std::env::current_exe();
    let startup_settings = mod_list::ModList::load(&startup.launch().context.game_dir);
    let required_enabled = match resolve_required_builtins(
        exe.as_deref().ok(),
        built,
        builtins,
        &startup.launch().context.game_dir,
        &startup.launch().context.dev_mods,
        &startup_settings,
        startup.launch().installation_side(),
    ) {
        Ok(enabled) => enabled,
        Err(error) => {
            eprintln!("Sunrise: mod load refused: {error}");
            std::process::exit(1);
        }
    };
    let (builtin_entries, builtin_built) = match select_active_builtins(
        builtins,
        &startup_settings.disabled,
        &required_enabled,
        startup.launch().installation_side(),
    ) {
        Ok(selected) => selected,
        Err(error) => {
            eprintln!("Sunrise: {error}");
            std::process::exit(1);
        }
    };
    let mut all_built = Vec::with_capacity(built.len() + builtin_built.len());
    all_built.extend_from_slice(built);
    all_built.extend(builtin_built);
    mods.extend(builtin_entries);
    let native: Result<_, Box<dyn std::error::Error + Send + Sync>> = exe
        .as_ref()
        .map_err(|e| e.to_string().into())
        .and_then(|exe| {
            sunrise_mod_package::runtime::Runtime::load(exe, &all_built).map_err(Into::into)
        });
    let native = match native {
        Ok(native) => native,
        Err(error) => {
            eprintln!("Sunrise: {error}");
            std::process::exit(1);
        }
    };
    #[cfg(feature = "client")]
    mod_render::render::install();
    sunrise_client::entry::start(
        native,
        |native, launch| {
            // Installed code dispatch follows the resolved package order.
            let code_manifests: Vec<_> = native
                .packages()
                .iter()
                .map(|p| &p.manifest)
                .filter(|m| mods.iter().any(|entry| entry.fields().id == m.id))
                .collect();
            assert_eq!(
                code_manifests.len(),
                mods.len(),
                "loaded code has checked manifests"
            );
            let side = launch.installation_side();
            let code_ids: std::collections::HashSet<_> =
                mods.iter().map(|entry| entry.fields().id).collect();
            let settings = mod_list::ModList::load(&launch.context.game_dir);
            let content: Vec<_> = sunrise_mod_package::selection::content_packages(
                &launch.context.game_dir,
                &settings.enabled,
                &launch.context.dev_mods,
            )
            .collect();
            let manifests: Vec<_> = code_manifests
                .iter()
                .copied()
                .chain(content.iter().map(|source| &source.package.manifest))
                .collect();
            let order = resolve_startup(&manifests, side, &launch.context.game_dir).unwrap_or_else(
                |error| {
                    eprintln!("Sunrise: mod load refused: {error}");
                    sunrise_client::logging::flush();
                    std::process::exit(1);
                },
            );
            for warning in &order.warnings {
                log::warn!("Sunrise: {warning}");
            }
            // What every level.dat this game saves records (`fml.LoadingModList`).
            sunrise_client::save::level_mods::set_loaded(Some(
                order
                    .order
                    .iter()
                    .filter(|&&i| {
                        let manifest = manifests[i];
                        code_ids.contains(manifest.id.as_str()) && record_in_level_mods(manifest)
                    })
                    .map(|&i| sunrise_client::save::level_mods::ModRecord {
                        id: manifests[i].id.clone(),
                        version: manifests[i].version.to_string(),
                    })
                    .collect(),
            ));
            let mut entries: std::collections::BTreeMap<_, _> = mods
                .into_iter()
                .map(|entry| (entry.fields().id, entry))
                .collect();
            let mods: Vec<_> = order
                .order
                .into_iter()
                .filter(|&i| code_ids.contains(manifests[i].id.as_str()))
                .map(|i| {
                    let entry = entries.remove(manifests[i].id.as_str()).unwrap();
                    mod_api::__private::with_mod_side(entry, manifests[i].side)
                })
                .collect();
            mod_api::__private::install_dependencies(order.effective);
            mod_api::__private::install(mods.into());
        },
        startup,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::__private::native::BuiltMod;
    use std::{fs, path::PathBuf};
    use sunrise_mod_package::{dependencies::OVERRIDES, runtime::Runtime};

    #[test]
    fn native_startup_requires_manifest_only_data_unless_dropped() {
        const BUILT: &[BuiltMod] = &[
            BuiltMod {
                id: "addon",
                version: "1.0.0",
                side: Side::Both,
                builtin: false,
            },
            BuiltMod {
                id: "data",
                version: "1.0.0",
                side: Side::Both,
                builtin: false,
            },
        ];
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let root = Scratch(std::env::temp_dir().join(format!(
            "sunrise-native-startup-deps-{}",
            std::process::id()
        )));
        let package = root.0.join(mod_list::NATIVE_DIR).join("addon");
        fs::create_dir_all(package.join("src")).unwrap();
        fs::write(
            package.join("Cargo.toml"),
            "[package]\nname='addon'\nversion='1.0.0'\n",
        )
        .unwrap();
        fs::write(package.join("src/lib.rs"), "").unwrap();
        fs::write(package.join("sunrise-mod.toml"), format!(
            "id='addon'\nname='Addon'\nversion='1.0.0'\napi='0.2'\nside='both'\ncapabilities=['registries']\n[dependencies]\ndata='^1'\n[native]\ngame='26.3'\nsunrise='{}'\nmixins='{}'\n",
            "a".repeat(40), "b".repeat(40),
        )).unwrap();
        let executable = root.0.join("sunrise-client");
        let native = Runtime::load(&executable, &BUILT[..1]).unwrap();
        let manifests = [&native.packages()[0].manifest];
        assert_eq!(
            resolve_startup(&manifests, Side::Client, &root.0).unwrap_err(),
            "addon requires missing mod data"
        );

        let mods_dir = root.0.join(mod_list::DIR);
        fs::create_dir(&mods_dir).unwrap();
        fs::write(mods_dir.join(OVERRIDES), "[addon]\ndata='drop'\n").unwrap();
        let resolved = resolve_startup(&manifests, Side::Client, &root.0).unwrap();
        assert_eq!(resolved.order, [0]);
        assert!(!resolved.effective.permits("addon", "data"));

        // If the executable actually includes the dependency's code, its package
        // is required before logical policy can be applied, even with the drop.
        let error = Runtime::load(&executable, BUILT).unwrap_err();
        assert_eq!(error.refused.len(), 1);
        assert!(error.to_string().contains("data 1.0.0:"), "{error}");
    }

    #[test]
    fn select_active_builtins_omits_disabled_and_wrong_side_without_calling_factory() {
        struct Dummy;
        impl mod_api::Hooks for Dummy {
            fn subscribed(&self) -> &'static [Option<mod_api::HookId>] {
                &[]
            }
        }
        fn active_hooks() -> Box<dyn mod_api::Hooks> {
            Box::new(Dummy)
        }
        fn never_called() -> Box<dyn mod_api::Hooks> {
            panic!("disabled or wrong-side built-in factory must not run")
        }
        let builtins = [
            BuiltInMod {
                id: "sunrise_on",
                version: "0.1.0",
                side: Side::Client,
                hooks: active_hooks,
            },
            BuiltInMod {
                id: "sunrise_off",
                version: "0.1.0",
                side: Side::Client,
                hooks: never_called,
            },
            BuiltInMod {
                id: "sunrise_server_only",
                version: "0.1.0",
                side: Side::Server,
                hooks: never_called,
            },
        ];
        let disabled = BTreeSet::from(["sunrise_off".to_owned()]);
        let empty = BTreeSet::new();
        let (entries, metas) =
            select_active_builtins(&builtins, &disabled, &empty, Side::Client).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].fields().id, "sunrise_on");
        assert_eq!(metas.len(), 1);
        assert_eq!(metas[0].id, "sunrise_on");
        assert!(metas[0].builtin);

        // When a disabled built-in is required by an enabled dependent, it loads anyway.
        let required_builtin = [BuiltInMod {
            id: "sunrise_off",
            version: "0.1.0",
            side: Side::Client,
            hooks: active_hooks,
        }];
        let required = BTreeSet::from(["sunrise_off".to_owned()]);
        let (req_entries, req_metas) =
            select_active_builtins(&required_builtin, &disabled, &required, Side::Client).unwrap();
        assert_eq!(req_entries.len(), 1);
        assert_eq!(req_metas[0].id, "sunrise_off");

        // Duplicate built-in ids are refused even if one would be filtered out.
        let dup = [builtins[0], builtins[0]];
        assert!(
            select_active_builtins(&dup, &disabled, &empty, Side::Client)
                .is_err_and(|err| err.contains("duplicate built-in"))
        );
    }

    #[test]
    fn record_in_level_mods_omits_client_only_builtins() {
        let client_builtin = Manifest::parse(
            "id='sunrise_probe'\nname='Probe'\nversion='0.1.0'\nside='client'\nbuiltin=true\n",
        )
        .unwrap();
        let both_builtin = Manifest::parse(
            "id='sunrise_both'\nname='Both'\nversion='0.1.0'\nside='both'\nbuiltin=true\n",
        )
        .unwrap();
        let third_party_client = Manifest::parse(&format!(
            "id='third_client'\nname='Third Client'\nversion='0.1.0'\nside='client'\n[native]\ngame='26.3'\nsunrise='{}'\n",
            "a".repeat(40)
        ))
        .unwrap();
        let third_party_both = Manifest::parse(&format!(
            "id='third_both'\nname='Third Both'\nversion='0.1.0'\nside='both'\n[native]\ngame='26.3'\nsunrise='{}'\n",
            "a".repeat(40)
        ))
        .unwrap();
        let third_party_server = Manifest::parse(&format!(
            "id='third_server'\nname='Third Server'\nversion='0.1.0'\nside='server'\n[native]\ngame='26.3'\nsunrise='{}'\n",
            "a".repeat(40)
        ))
        .unwrap();
        assert!(!record_in_level_mods(&client_builtin));
        assert!(record_in_level_mods(&third_party_client));
        assert!(record_in_level_mods(&both_builtin));
        assert!(record_in_level_mods(&third_party_both));
        assert!(record_in_level_mods(&third_party_server));
    }
}
