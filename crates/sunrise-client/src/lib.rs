//! Gameplay and startup, above the reusable client library.
// The Android hooks (android.rs) call into the activity through JNI and the C library.
// No `#![recursion_limit]` or other inner attribute horizon-mixins doesn't know here: the
// launcher's horizon-mixins then rejects every native mod targeting this crate (#8169).
<<<<<<< 48ae2be03d6
#![cfg_attr(not(target_os = "android"), forbid(unsafe_code))]
=======
#![forbid(unsafe_code)]

#[cfg(test)]
mod_platform::__install_engine_test_platform!();

>>>>>>> 40574922ba3
extern crate self as sunrise_client;
#[cfg(feature = "client")]
pub use sunrise_client_lib::carrier_store;
#[cfg(feature = "client")]
pub use sunrise_client_lib::*;
<<<<<<< 48ae2be03d6
#[cfg(target_os = "android")]
pub mod android;
// Horizon Android 0.7.8's launcher, before the game (ha_launcher/mod.rs).
// The parity fixtures' build compiles the lib test's helpers without the tests that use most of them.
#[cfg_attr(
    sunrise_parity_fixtures,
    allow(dead_code, unused_imports, unused_macros)
)]
=======
>>>>>>> 40574922ba3
#[doc(hidden)]
pub mod entry;
#[cfg(target_os = "android")]
pub mod ha_launcher;

// The game's allocator lives in the library, not the executable: the prebuilt game (#589) is this crate as a
// dylib, and the allocator must be the one its code and the mods' executable share. The Windows and macOS archives
// build with `system-allocator`: their loaders bind each library to std's own allocator, which everything then
// shares (#2394, #3877).

// The unit-test crate uses the allocator from its self dev-dependency.
#[cfg(all(not(test), not(feature = "system-allocator")))]
#[global_allocator]
static ALLOCATOR: sunrise_threads::GameAllocator = sunrise_threads::GAME_ALLOCATOR;
<<<<<<< 48ae2be03d6
#[cfg_attr(
    sunrise_parity_fixtures,
    allow(dead_code, unused_imports, unused_macros)
)]
pub mod game;

pub mod diagnostics;
pub mod orb_limits;
pub mod performance;
#[cfg(test)]
=======
mod cut_layout;
pub mod game_facade;
pub use cut_layout::game;
#[cfg(all(feature = "test-support", feature = "client"))]
#[doc(hidden)]
pub use cut_layout::game::native_item_places_test_support;
#[cfg(all(any(test, feature = "parity-fixtures"), not(feature = "client")))]
pub(crate) use sunrise_client_lib::settings;
#[cfg(all(test, not(feature = "client")))]
pub(crate) use sunrise_game_data::scoreboard;
#[cfg(all(test, not(feature = "client")))]
pub(crate) use sunrise_items::items;
#[cfg(all(test, not(feature = "client")))]
pub(crate) use sunrise_level::chunk;
#[cfg(all(test, not(feature = "client")))]
pub(crate) use sunrise_sim::{datapack_net, entities, motion, raw_payloads};
pub use sunrise_sim::{lan, orb_limits, save};
#[cfg(all(test, feature = "client"))]
mod fresh_process;
#[cfg(any(test, feature = "parity-fixtures"))]
>>>>>>> 40574922ba3
mod test_game_dir;

// The one way a unit test gets prepared data: `SUNRISE_TEST_RESOURCES`, else the checkout's
// `.local/sunrise-client/<version>`, with every input it names required.
#[cfg(test)]
#[path = "../../sunrise-core/src/prepared_test_root.rs"]
pub(crate) mod prepared_test_root;

pub use sunrise_level::{crash, logging, spans};

/// Fixtures available to the parity dispatcher in this build.
#[cfg(feature = "parity-fixtures")]
pub fn parity_fixtures() -> &'static [(&'static str, fn())] {
    game::PARITY_FIXTURES
}
