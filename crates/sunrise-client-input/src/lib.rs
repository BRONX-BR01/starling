//! The client's input layer, below gameplay and screens: key bindings and their
//! names, toggle keys, mouse settings, the clipboard and window options.
//! sunrise-client re-exports each module under its old path (`sunrise_client::keybinds`, ...).
#![forbid(unsafe_code)]
pub mod actions;
pub mod clipboard;
pub mod focus_nav;
pub mod held;
pub mod input;
<<<<<<< 48ae2be03d6
pub mod input_mode;
pub mod input_source;
=======
>>>>>>> 40574922ba3
pub mod interaction_input;
pub use sunrise_game_data::key_names;
pub mod keybinds;
pub mod keymapping;
pub mod modifiers;
pub mod mouse;
pub mod window;
