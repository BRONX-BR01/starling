//! The `register_render_controls` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// Declare at client registration that this enabled mod provides UI for saved extended
    /// renderer controls (`sunrise-graphics.txt` and extended render distance), so the engine
    /// activates those saved overrides at startup before worker pool and renderer creation.
    #[hook(
        target = "sunrise_gameplay_common::game::native_hooks::register_render_controls::native_register_render_controls",
        receiver = "associated",
        dispatch = "flat",
        side = "client",
        contract = "collect",
        out = "providers",
        context = "registration",
        answered_by = "mod"
    )]
    fn register_render_controls(providers: &mut Vec<Answered<RenderControlsProvider>>);
}
