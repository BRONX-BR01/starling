//! Baked Bedrock geometry model types matching GeckoLib 26.3 (`BakedGeoModel`, `GeoBone`,
//! `GeoCube`, `GeoQuad`, `GeoVertex`, `GeoLocator`, `ModelProperties`).

use glam::Vec3;
use std::collections::HashMap;

/// Cube face direction matching Minecraft `Direction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaceDirection {
    Down,
    Up,
    North,
    South,
    West,
    East,
}

impl FaceDirection {
    /// Parse a lowercase Bedrock face name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "down" => Some(Self::Down),
            "up" => Some(Self::Up),
            "north" => Some(Self::North),
            "south" => Some(Self::South),
            "west" => Some(Self::West),
            "east" => Some(Self::East),
            _ => None,
        }
    }

    /// Unit face normal vector matching Minecraft `Direction.step()`.
    pub const fn normal(self) -> Vec3 {
        match self {
            Self::Down => Vec3::new(0.0, -1.0, 0.0),
            Self::Up => Vec3::new(0.0, 1.0, 0.0),
            Self::North => Vec3::new(0.0, 0.0, -1.0),
            Self::South => Vec3::new(0.0, 0.0, 1.0),
            Self::West => Vec3::new(-1.0, 0.0, 0.0),
            Self::East => Vec3::new(1.0, 0.0, 0.0),
        }
    }
}

/// A single vertex of a [`GeoQuad`] (position in block units, UV in normalized `[0, 1]` texture
/// space).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeoVertex {
    pub pos: Vec3,
    pub tex_u: f32,
    pub tex_v: f32,
}

impl GeoVertex {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self {
            pos: Vec3::new(x, y, z),
            tex_u: 0.0,
            tex_v: 0.0,
        }
    }

    pub const fn with_uv(self, u: f32, v: f32) -> Self {
        Self {
            pos: self.pos,
            tex_u: u,
            tex_v: v,
        }
    }
}

/// A single textured quad of a [`GeoCube`].
#[derive(Clone, Debug, PartialEq)]
pub struct GeoQuad {
    pub vertices: [GeoVertex; 4],
    pub normal: Vec3,
    pub direction: FaceDirection,
}

/// A baked cuboid attached to a [`GeoBone`].
#[derive(Clone, Debug, PartialEq)]
pub struct GeoCube {
    /// Up to 6 faces (`[West, East, North, South, Up, Down]`), `None` if zero-size or omitted.
    pub quads: [Option<GeoQuad>; 6],
    /// Pivot point in model units (texels, negated X per GeckoLib `GeometryCube.bake`).
    pub pivot: Vec3,
    /// Rotation in radians (`-x, -y, +z` per GeckoLib `GeometryCube.bake`).
    pub rotation: Vec3,
    /// Dimensions in model units (texels).
    pub size: Vec3,
    /// Whether this cube has a non-zero baked rotation.
    pub has_rotation: bool,
}

/// A named locator marker attached to a [`GeoBone`].
#[derive(Clone, Debug, PartialEq)]
pub struct GeoLocator {
    pub name: String,
    pub offset: Vec3,
    pub rotation: Vec3,
}

/// A baked bone in a [`BakedGeoModel`] hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct GeoBone {
    pub name: String,
    pub pivot: Vec3,
    /// Base rotation in radians (`-x, -y, +z` per GeckoLib `GeometryBone.bake`).
    pub base_rotation: Vec3,
    pub cubes: Vec<GeoCube>,
    pub locators: Vec<GeoLocator>,
    pub children: Vec<GeoBone>,
}

/// Metadata from the Bedrock geometry `description` block.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelProperties {
    pub identifier: String,
    pub texture_width: u32,
    pub texture_height: u32,
    pub visible_bounds_width: f32,
    pub visible_bounds_height: f32,
    pub visible_bounds_offset: Vec3,
}

impl Default for ModelProperties {
    fn default() -> Self {
        Self {
            identifier: "geometry.unknown".to_owned(),
            texture_width: 16,
            texture_height: 16,
            visible_bounds_width: 0.0,
            visible_bounds_height: 0.0,
            visible_bounds_offset: Vec3::ZERO,
        }
    }
}

/// A baked GeckoLib model ready for animation and rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedGeoModel {
    pub top_level_bones: Vec<GeoBone>,
    pub locators: HashMap<String, GeoLocator>,
    pub properties: ModelProperties,
}

impl BakedGeoModel {
    /// Look up a bone by name anywhere in the hierarchy (iterative, stack-safe on deep chains).
    pub fn get_bone(&self, name: &str) -> Option<&GeoBone> {
        let mut stack: Vec<&GeoBone> = self.top_level_bones.iter().rev().collect();
        while let Some(bone) = stack.pop() {
            if bone.name == name {
                return Some(bone);
            }
            for child in bone.children.iter().rev() {
                stack.push(child);
            }
        }
        None
    }

    /// Collect all bones in depth-first order (iterative, stack-safe on deep chains).
    pub fn all_bones(&self) -> Vec<&GeoBone> {
        let mut out = Vec::new();
        let mut stack: Vec<&GeoBone> = self.top_level_bones.iter().rev().collect();
        while let Some(bone) = stack.pop() {
            out.push(bone);
            for child in bone.children.iter().rev() {
                stack.push(child);
            }
        }
        out
    }

    /// Look up a locator by name.
    pub fn get_locator(&self, name: &str) -> Option<&GeoLocator> {
        self.locators.get(name)
    }
}
