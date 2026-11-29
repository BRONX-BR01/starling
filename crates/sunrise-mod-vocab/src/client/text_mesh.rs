//! Retained text: a line laid out, shaped and meshed once by
//! [`ClientTextClientHost::prepare_text`](crate::prelude::ClientTextClientHost::prepare_text),
//! then drawn every frame from its mesh by [`GuiCanvas::draw_text_mesh`](crate::GuiCanvas::draw_text_mesh)
//! and [`WorldDrawContext::draw_text_mesh`](crate::WorldDrawContext::draw_text_mesh).
use crate::{InstanceGroupContext, TextFormError};

/// The most text meshes one mod holds at once ([`TextMeshError::ModMeshLimit`]).
pub const TEXT_MESHES_PER_MOD: u32 = 256;

/// A line of text laid out once by
/// [`ClientTextClientHost::prepare_text`](crate::prelude::ClientTextClientHost::prepare_text):
/// its styles resolved, put in visual order (bidi reordering, Arabic joining), its glyph quads
/// built with the shadow, the outline's eight ringing copies and the backdrop its options ask
/// for. Keep it between frames and draw it with [`GuiCanvas::draw_text_mesh`](crate::GuiCanvas::draw_text_mesh)
/// or [`WorldDrawContext::draw_text_mesh`](crate::WorldDrawContext::draw_text_mesh); prepare a
/// new one when the text changes and [`Self::destroy`] the old one.
///
/// It goes stale, and its draws answer [`TextMeshError::Stale`], after a resource reload, when
/// the font's glyphs move in the atlas (a font option such as "Force Unicode Font" changed, or
/// the glyph cache filled and started again), when its mod is disabled, and after
/// [`Self::destroy`]. A stale handle never becomes valid again, even when its slot is reused.
// no wire: local in-process client render-state handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
// exhaustive: private fields; only the engine creates text mesh handles
pub struct TextMeshRef(pub(crate) u64, pub(crate) u32);

impl TextMeshRef {
    pub(crate) fn from_parts(generation: u64, slot: u32) -> Result<Self, &'static str> {
        if generation == 0 {
            return Err("unpublished text mesh generation");
        }
        Ok(Self(generation, slot))
    }

    /// Retire this mesh and release its vertices now; it no longer counts towards
    /// [`TEXT_MESHES_PER_MOD`]. What was already drawn this frame stays. Later draws, and
    /// another destroy, answer [`TextMeshError::Stale`].
    pub fn destroy(self, host: &(impl InstanceGroupContext + ?Sized)) -> Result<(), TextMeshError> {
        host.instance_group_backend()
            .ok_or(TextMeshError::Stale)?
            .0
            .text_mesh_destroy(self)
    }
}

impl crate::__private::game::Fields for TextMeshRef {
    type Fields<'a> = crate::__private::game::ModelRefFields;
    fn fields(&self) -> Self::Fields<'_> {
        crate::__private::game::ModelRefFields {
            generation: self.0,
            slot: self.1,
        }
    }
}

/// Why a text mesh was not made or destroyed. A refused call keeps no mesh and changes none.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[derive(sunrise_mod_api_macros::Wire)]
pub enum TextMeshError {
    /// The mesh was destroyed, its mod was disabled, the resources reloaded or the font's glyphs
    /// moved: prepare it again.
    Stale,
    /// The calling mod already holds [`TEXT_MESHES_PER_MOD`] meshes: destroy one first.
    ModMeshLimit,
    /// [`WorldTextOptions::at`](crate::WorldTextOptions::at) is not finite.
    NonFinite,
    /// Called inside a GUI drawing group ([`DrawContext::draw_gui`](crate::DrawContext::draw_gui)):
    /// glyphs a refused group rasterized are forgotten with it, so prepare outside the group.
    InDrawGroup,
    /// The text's component metadata cannot be represented, as [`GuiCanvas::text`](crate::GuiCanvas::text)
    /// refuses it.
    Text(TextFormError),
}

impl std::fmt::Display for TextMeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stale => f.write_str("the text mesh is stale"),
            Self::ModMeshLimit => write!(
                f,
                "this mod already holds {TEXT_MESHES_PER_MOD} text meshes"
            ),
            Self::NonFinite => f.write_str("the text mesh's position is not finite"),
            Self::InDrawGroup => f.write_str("a text mesh cannot be prepared inside a GUI group"),
            Self::Text(error) => write!(f, "text mesh text: {error}"),
        }
    }
}

impl std::error::Error for TextMeshError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Text(error) => Some(error),
            _ => None,
        }
    }
}

impl crate::NoBackend for TextMeshError {
    fn no_backend() -> Self {
        Self::Stale
    }
}
