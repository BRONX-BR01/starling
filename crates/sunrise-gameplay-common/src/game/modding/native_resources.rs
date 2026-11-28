//! Resource readers for native mods through the game's selected pack stacks.
use crate::game::side_ops::modapi_modding::SideOps as ModdingSideOps;
use mod_api::{Identifier, PackType, ResourceImage, ResourceImageError, ResourceOpenError};
use std::collections::BTreeSet;
use std::io::Read;
use sunrise_assets::resource_source::{ResourcePath, ResourceSource};

/// Decode PNG bytes into straight-alpha RGBA8 pixels matching vanilla `NativeImage.read`
/// (`NativeImage.Format.RGBA`).
pub(crate) fn decode_png_rgba8(bytes: &[u8]) -> Result<ResourceImage, ResourceImageError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.ignore_checksums(true);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| ResourceImageError::Decode(e.to_string()))?;
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| ResourceImageError::Decode("PNG image dimensions overflow".into()))?;
    let mut buf = vec![0u8; size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| ResourceImageError::Decode(e.to_string()))?;
    let channels = info.color_type.samples();
    let pixel_count = (info.width as usize)
        .checked_mul(info.height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| ResourceImageError::Decode("PNG RGBA buffer size overflow".into()))?;
    let mut rgba = Vec::with_capacity(pixel_count);
    for p in buf[..info.buffer_size()].chunks_exact(channels) {
        rgba.extend(match channels {
            4 => [p[0], p[1], p[2], p[3]],
            3 => [p[0], p[1], p[2], 255],
            2 => [p[0], p[0], p[0], p[1]],
            _ => [p[0], p[0], p[0], 255],
        });
    }
    Ok(ResourceImage::new(info.width, info.height, rgba))
}

pub trait NativeResourceReads<'g>: crate::game::SideGame<'g> {
    fn open_resource<'a>(
        &'a self,
        pack_type: PackType,
        identifier: &Identifier,
    ) -> Result<Option<Box<dyn Read + 'a>>, ResourceOpenError>
    where
        'g: 'a,
    {
        match pack_type {
            PackType::ClientResources if self.options.execution_role.is_client() => {
                let name = format!("assets/{}/{}", identifier.namespace(), identifier.path());
                let Some(path) = ResourcePath::new(&name) else {
                    return Ok(None);
                };
                self.pack.source.raw_pack_files().open_resource(path)
            }
            PackType::ServerData => ModdingSideOps::side_open_server_data_resource(
                self.side_state(),
                self.options.execution_role.is_logical_server(),
                &self.pack.data_changes,
                (!self.side_vanilla_data_disabled()).then_some(&self.pack.data_source),
                identifier,
            ),
            _ => return Ok(None),
        }
        .map_err(ResourceOpenError::Io)
    }

    /// `NativeImage.read(resource.open())`: open `identifier` through `open_resource` and decode
    /// the PNG bytes into straight-alpha RGBA8 pixels.
    fn read_resource_image(
        &self,
        pack_type: PackType,
        identifier: &Identifier,
    ) -> Result<Option<ResourceImage>, ResourceImageError> {
        let Some(mut reader) = self
            .open_resource(pack_type, identifier)
            .map_err(ResourceImageError::Open)?
        else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .map_err(|e| ResourceImageError::Open(ResourceOpenError::Io(e)))?;
        decode_png_rgba8(&bytes).map(Some)
    }

    /// `pack_type`'s top folder and its stack, lowest priority first. Client
    /// resources are already resolved into `PackResources::source` by
    /// `packs::resources` (filters and overrides included, each pack's copy kept
    /// as a layer); server data is stacked here in vanilla's priority order: the
    /// game's own data unless `minecraft:vanilla` is disabled, then the mods'
    /// content root, then the selected world packs (later overrides earlier).
    /// None on a server for client resources: only a client selects asset packs.
    fn resource_stack_sources<'__loan>(
        &'__loan self,
        pack_type: PackType,
    ) -> Option<(&'static str, Vec<&'__loan ResourceSource>)>
    where
        'g: '__loan,
    {
        Some(if pack_type == PackType::ClientResources {
            if !self.options.execution_role.is_client() {
                return None;
            }
            ("assets", vec![&self.pack.source])
        } else {
            let mut sources = Vec::new();
            if !self.side_vanilla_data_disabled() {
                sources.push(&self.pack.data_source);
            }
            sources.push(&self.pack.data_changes);
            if self.options.execution_role.is_logical_server() {
                ModdingSideOps::side_append_function_pack_sources(self.side_state(), &mut sources);
            }
            ("data", sources)
        })
    }

    /// `ResourceManager.getResourceStack`: every copy of `identifier`, lowest first.
    fn resource_stack(&self, pack_type: PackType, identifier: &Identifier) -> Vec<Vec<u8>> {
        let Some((top, sources)) = self.resource_stack_sources(pack_type) else {
            return Vec::new();
        };
        let name = format!("{top}/{}/{}", identifier.namespace(), identifier.path());
        sources
            .iter()
            .flat_map(|source| source.stack(&name))
            .filter_map(|copy| copy.read().ok())
            .collect()
    }

    /// `ResourceManager.listResources`: the names under `directory` in every namespace whose
    /// path ends in `suffix`, in `Identifier.compareTo` order (path, then namespace).
    fn list_resources(
        &self,
        pack_type: PackType,
        directory: &str,
        suffix: &str,
    ) -> Vec<Identifier> {
        let Some((top, sources)) = self.resource_stack_sources(pack_type) else {
            return Vec::new();
        };
        let mut found = BTreeSet::new();
        for source in sources {
            for namespace in source.namespaces(top) {
                let root = format!("{top}/{namespace}/");
                let under = match directory {
                    "" => root.clone(),
                    directory => format!("{root}{directory}/"),
                };
                found.extend(
                    source
                        .list(&under)
                        .iter()
                        .filter_map(|name| name.strip_prefix(&root))
                        .filter(|path| path.ends_with(suffix) && !path.ends_with(".mcmeta"))
                        .filter_map(|path| Identifier::from_parts(&namespace, path).ok()),
                );
            }
        }
        found.into_iter().collect()
    }
}

impl<'g, G: crate::game::SideGame<'g>> NativeResourceReads<'g> for G {}

use crate::game::side_ops::modapi_modding::ModapiModdingSideGameExt as _;

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_png(width: u32, height: u32, color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
        writer.finish().unwrap();
        out
    }

    /// #7160: `read_resource_image` decodes RGB, RGBA, Grayscale, and GrayscaleAlpha PNGs into
    /// straight-alpha RGBA8 (matching `NativeImage.read`) and rejects malformed PNGs without panicking.
    #[test]
    fn decode_resource_image_matches_native_image_rgba8_and_rejects_malformed_png() {
        let rgba_png = encode_png(
            2,
            1,
            png::ColorType::Rgba,
            &[10, 20, 30, 128, 40, 50, 60, 0],
        );
        let decoded = decode_png_rgba8(&rgba_png).unwrap();
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 1);
        assert_eq!(decoded.rgba, vec![10, 20, 30, 128, 40, 50, 60, 0]);

        let rgb_png = encode_png(1, 1, png::ColorType::Rgb, &[200, 100, 50]);
        let decoded_rgb = decode_png_rgba8(&rgb_png).unwrap();
        assert_eq!(decoded_rgb.rgba, vec![200, 100, 50, 255]);

        let ga_png = encode_png(1, 1, png::ColorType::GrayscaleAlpha, &[77, 99]);
        let decoded_ga = decode_png_rgba8(&ga_png).unwrap();
        assert_eq!(decoded_ga.rgba, vec![77, 77, 77, 99]);

        let bad = decode_png_rgba8(b"not a png").unwrap_err();
        assert!(matches!(bad, ResourceImageError::Decode(_)));
    }
}
