//! Set-1 bindings of a mod pipeline: the resources one draw binds beside vanilla's blocks,
//! the sampler layouts picked from the submitted texture formats, and the set-1
//! `BindGroupLayout` built from a translated program's declared entries.

use super::super::expression_blocks::{VANILLA_OFFSETS, VANILLA_SIZES};
use super::super::mod_render_targets::TargetMips;
use super::Built;
use mod_api::{BindingKind, Sampler, SamplerAddress, SamplerFilter};
use std::sync::Arc;
use sunrise_mod_pipeline::SPRITE_RECT_BINDING;

/// One resolved set-1 binding entry for a [`PipelineDraw`] (`#5428`).
#[derive(Clone, Debug)]
pub enum ResolvedSet1Entry {
    /// Retained GPU uniform buffer (`UniformBufferRef`).
    UniformBuffer {
        id: u64,
        buffer: wgpu::Buffer,
        byte_len: u64,
    },
    /// Inline std140 uniform byte range in `Batch::inline_uniforms` / `Batch::oit_inline_uniforms`.
    InlineUniform { byte_range: std::ops::Range<usize> },
    /// Resolved 2D texture view with a unique cache key id.
    Texture {
        view_id: u64,
        view: wgpu::TextureView,
        /// The render target mip range the view covers, when it is one.
        mips: Option<TargetMips>,
    },
    /// Expanded `i32`/`u32` texel buffer byte range in `Batch::texel_data` / `Batch::oit_texel_data`.
    TexelBuffer { byte_range: std::ops::Range<usize> },
    /// A range of a retained storage buffer (`StorageBufferRef`), already checked against the
    /// device's binding limits.
    StorageBuffer {
        id: u64,
        buffer: wgpu::Buffer,
        offset: u64,
        size: u64,
    },
    /// One mip level of a render target colour attachment bound as a storage image, already
    /// checked against the target's storage access, with the texel `format` of its texture.
    StorageImage {
        view_id: u64,
        view: wgpu::TextureView,
        format: wgpu::TextureFormat,
        mips: TargetMips,
    },
    /// Transient frame-graph target colour attachment, resolved to a pooled GPU texture view
    /// right before executing the pass in [`super::mod_frame_graph`].
    TransientColor {
        target: mod_api::TransientTargetId,
        attachment: u8,
    },
    /// Transient frame-graph target depth attachment, resolved to a pooled GPU texture view
    /// right before executing the pass in [`super::mod_frame_graph`].
    TransientDepth { target: mod_api::TransientTargetId },
}

/// The sampled-texture ordinals that need a different sampler layout from the base pipeline.
/// Empty and sparse layouts are inline regardless of the ordinals; clones share any spill.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SamplerLayout(NearestSamples);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum NearestSamples {
    Inline { ordinals: [u32; 4], len: u8 },
    Spilled(Arc<Vec<u32>>),
}

impl Default for SamplerLayout {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl SamplerLayout {
    pub(crate) const EMPTY: Self = Self(NearestSamples::Inline {
        ordinals: [0; 4],
        len: 0,
    });

    /// Record the format of the next sampled texture at submit, in ascending sampled-texture
    /// ordinal order (excluding uniform buffers, texel buffers and storage resources).
    pub fn record(
        &mut self,
        ordinal: u32,
        sampler: &Sampler,
        format: wgpu::TextureFormat,
        float32_filterable: bool,
    ) {
        if !sampler_filtering(sampler)
            || !(format.has_depth_aspect()
                || (format == wgpu::TextureFormat::R32Float && !float32_filterable))
        {
            return;
        }
        match &mut self.0 {
            NearestSamples::Inline { ordinals, len } => {
                if let Some(next) = ordinals.get_mut(usize::from(*len)) {
                    *next = ordinal;
                    *len += 1;
                } else {
                    let mut nearest = Vec::with_capacity(2 * ordinals.len());
                    nearest.extend_from_slice(ordinals);
                    nearest.push(ordinal);
                    self.0 = NearestSamples::Spilled(Arc::new(nearest));
                }
            }
            NearestSamples::Spilled(ordinals) => Arc::make_mut(ordinals).push(ordinal),
        }
    }

    /// Whether the base pipeline can serve this layout without a sampler variant.
    pub fn is_empty(&self) -> bool {
        self.ordinals().is_empty()
    }

    pub(crate) fn ordinals(&self) -> &[u32] {
        match &self.0 {
            NearestSamples::Inline { ordinals, len } => &ordinals[..usize::from(*len)],
            NearestSamples::Spilled(ordinals) => ordinals,
        }
    }

    pub(crate) fn needs_nearest(&self, ordinal: u32) -> bool {
        self.ordinals().binary_search(&ordinal).is_ok()
    }
}

/// Resolved set-1 resource bindings for one [`PipelineDraw`] in exact declaration order.
#[derive(Clone, Debug, Default)]
pub struct ResolvedDrawBindings {
    /// Sampler layout chosen from the submitted texture formats.
    pub sampler_layout: SamplerLayout,
    pub entries: Vec<ResolvedSet1Entry>,
    /// Optional push-constant byte range in `Batch::inline_uniforms` / `Batch::oit_inline_uniforms`.
    pub push_constants: Option<std::ops::Range<usize>>,
}

#[derive(Clone, Debug)]
pub(super) struct CompiledSet1Entry {
    pub(super) binding: u32,
    pub(super) kind: BindingKind,
    /// The device sampler of a [`BindingKind::CombinedImageSampler`] entry.
    pub(super) sampler: Option<wgpu::Sampler>,
    /// The texel format the shader declares for a [`BindingKind::StorageImage`] entry.
    pub(super) storage_format: Option<wgpu::TextureFormat>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Set1ResourceKey {
    /// Retained uniform buffer `(unique_id, byte_len)`.
    RetainedUniform(u64, u64),
    /// Inline uniform slice bound with dynamic offset (`bound_size`).
    InlineUniform(u64),
    /// Texture view `(unique_view_id)`.
    Texture(u64),
    /// Texel storage buffer range `(offset, size)`.
    TexelBuffer(u64, u64),
    /// Retained storage buffer range `(unique_id, offset, size)`.
    Storage(u64, u64, u64),
    /// Storage image view `(unique_view_id)`.
    StorageImage(u64),
}

/// Cache key for reusing a set-1 `wgpu::BindGroup` while the same resources are drawn.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Set1CacheKey {
    pub(super) slot: usize,
    pub(super) sampler_layout: SamplerLayout,
    pub(super) generation: u64,
    pub(super) resources: Vec<Set1ResourceKey>,
}

/// Whether `sampler` blends texels: a linear minification or magnification filter, or linear
/// blending between mip levels, which vanilla's backends do whenever `maxLod` allows more than
/// the base level (`GlSampler`'s `*_MIPMAP_LINEAR`; Vulkan's linear mipmap mode for
/// `maxLod > 0.25`). Wgpu lets such a sampler read a filterable texture only, so a binding of a
/// texture that is not filterable reads it through the nearest sampler instead.
pub(super) fn sampler_filtering(sampler: &Sampler) -> bool {
    sampler.min == SamplerFilter::Linear
        || sampler.mag == SamplerFilter::Linear
        || blends_mip_levels(sampler)
}

/// Vanilla's rule for linear blending between mip levels: `maxLod > 0.25`, where an absent
/// `maxLod` is its 1000.
pub(super) fn blends_mip_levels(sampler: &Sampler) -> bool {
    sampler.max_lod.is_none_or(|lod| lod > 0.25)
}

fn address_mode(address: SamplerAddress) -> wgpu::AddressMode {
    match address {
        SamplerAddress::Repeat => wgpu::AddressMode::Repeat,
        SamplerAddress::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
        _ => wgpu::AddressMode::ClampToEdge,
    }
}

fn filter_mode(filter: SamplerFilter) -> wgpu::FilterMode {
    match filter {
        SamplerFilter::Linear => wgpu::FilterMode::Linear,
        _ => wgpu::FilterMode::Nearest,
    }
}

/// A sampler and its texture must agree on filtering in both render and compute layouts.
pub(crate) fn sampled_layout_entries(
    binding: u32,
    visibility: wgpu::ShaderStages,
    sampler: &Sampler,
    nearest: bool,
) -> [wgpu::BindGroupLayoutEntry; 2] {
    let filterable = !nearest && sampler_filtering(sampler);
    super::super::oit::texture_sampler_layout(binding, visibility, filterable)
}

/// The device sampler for a mod set-1 [`Sampler`] entry, made once when its pipeline is
/// compiled. With `nearest` (the entry's texture is unfilterable) it keeps the sampler's
/// addressing and level range but takes the nearest filter for minification, magnification and
/// between mip levels, whatever `max_lod` says.
pub(crate) fn create_mod_sampler(
    device: &wgpu::Device,
    sampler: &Sampler,
    nearest: bool,
) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("Mod set-1 sampler"),
        address_mode_u: address_mode(sampler.address_u),
        address_mode_v: address_mode(sampler.address_v),
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: filter_mode(if nearest {
            SamplerFilter::Nearest
        } else {
            sampler.mag
        }),
        min_filter: filter_mode(if nearest {
            SamplerFilter::Nearest
        } else {
            sampler.min
        }),
        mipmap_filter: if !nearest && blends_mip_levels(sampler) {
            wgpu::MipmapFilterMode::Linear
        } else {
            wgpu::MipmapFilterMode::Nearest
        },
        lod_min_clamp: 0.0,
        lod_max_clamp: sampler.max_lod.unwrap_or(32.0),
        ..Default::default()
    })
}

/// The texel format `built`'s shader declares (`layout(rgba8) uniform image2D`) for the storage
/// image at set-1 `binding`, when it is one a render target can have.
pub(super) fn storage_image_format(built: &Built, binding: u32) -> Option<wgpu::TextureFormat> {
    [&built.program.vertex, &built.program.fragment]
        .into_iter()
        .find_map(|module| {
            module
                .global_variables
                .iter()
                .filter(|(_, var)| {
                    var.binding.as_ref().is_some_and(|at| {
                        at.group == sunrise_mod_pipeline::MOD_BIND_GROUP_SET
                            && at.binding == binding
                    })
                })
                .find_map(|(_, var)| match module.types[var.ty].inner {
                    naga::TypeInner::Image {
                        class: naga::ImageClass::Storage { format, .. },
                        ..
                    } => Some(format),
                    _ => None,
                })
        })
        .and_then(|format| match format {
            naga::StorageFormat::Rgba8Unorm => Some(wgpu::TextureFormat::Rgba8Unorm),
            naga::StorageFormat::Rgba16Float => Some(wgpu::TextureFormat::Rgba16Float),
            naga::StorageFormat::R32Float => Some(wgpu::TextureFormat::R32Float),
            _ => None,
        })
}

/// What a pipeline's set-0 group binds besides its uniform blocks: the same for the world's
/// group and a shader pack's.
pub(super) struct GlobalsBindings<'a> {
    layout: &'a wgpu::BindGroupLayout,
    program: &'a sunrise_glsl::Translated,
    sprite: Option<&'a wgpu::TextureView>,
    sprite_rect: Option<&'a wgpu::Buffer>,
    sampler: &'a wgpu::Sampler,
}

impl<'a> GlobalsBindings<'a> {
    pub(super) fn new(
        layout: &'a wgpu::BindGroupLayout,
        program: &'a sunrise_glsl::Translated,
        sprite: Option<&'a wgpu::TextureView>,
        sprite_rect: Option<&'a wgpu::Buffer>,
        sampler: &'a wgpu::Sampler,
    ) -> Self {
        Self {
            layout,
            program,
            sprite,
            sprite_rect,
            sampler,
        }
    }

    /// The set-0 group binding the 1024-byte vanilla blocks of `uniforms`.
    pub(super) fn group(
        &self,
        device: &wgpu::Device,
        label: &str,
        uniforms: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let program = self.program;
        let mut entries = Vec::new();
        for b in 0..4u32 {
            if !program.stages_reading(b).is_empty() {
                entries.push(wgpu::BindGroupEntry {
                    binding: b,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: uniforms,
                        offset: VANILLA_OFFSETS[b as usize],
                        size: wgpu::BufferSize::new(VANILLA_SIZES[b as usize]),
                    }),
                });
            }
        }
        let sampler0_stages = program.stages_reading(4) | program.stages_reading(5);
        if !sampler0_stages.is_empty()
            && let Some(view) = self.sprite
        {
            entries.push(wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(view),
            });
            entries.push(wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::Sampler(self.sampler),
            });
        }
        if !program.stages_reading(SPRITE_RECT_BINDING).is_empty()
            && let Some(buf) = self.sprite_rect
        {
            entries.push(wgpu::BindGroupEntry {
                binding: SPRITE_RECT_BINDING,
                resource: buf.as_entire_binding(),
            });
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: self.layout,
            entries: &entries,
        })
    }
}
