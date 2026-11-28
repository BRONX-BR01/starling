//! Statically linked built-in mods passed into startup by the official layer.
//!
//! Built-ins are ordinary typed-API mods (`mod_api::Hooks`) whose package folders live beside
//! the game executable under `sunrise-native-mods/<id>/` with `builtin = true` in
//! `sunrise-mod.toml`. A built-in that is disabled in `sunrise-mods.txt` (`mod.<id>:false`) or
//! does not run on the current installation side is dropped before `Runtime::load` without ever
//! calling its [`BuiltInMod::hooks`] factory.
use mod_api::{__private::native::BuiltMod, Hooks, Side};

/// One statically linked built-in mod supplied to `sunrise_mod_host::main_with`.
#[derive(Clone, Copy)]
pub struct BuiltInMod {
    pub id: &'static str,
    pub version: &'static str,
    pub side: Side,
    /// Deferred factory: never called when the built-in is switched off or on the other side.
    pub hooks: fn() -> Box<dyn Hooks>,
}

impl BuiltInMod {
    /// The manifest identity checked against `sunrise-native-mods/<id>/sunrise-mod.toml`.
    pub const fn built_mod(&self) -> BuiltMod {
        BuiltMod {
            id: self.id,
            version: self.version,
            side: self.side,
            builtin: true,
        }
    }
}
