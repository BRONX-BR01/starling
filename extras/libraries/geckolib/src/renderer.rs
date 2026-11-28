//! GeckoLib renderers built on Sunrise's typed mod-API draw surfaces (`BlockEntityDrawContext`,
//! `SpecialModelCollector`, `EntityRenderLayer`, `FrameModel`) without duplicating Sunrise's
//! rendering pipeline.

use crate::animation::{AnimationProcessor, BoneSnapshots, ControllerState};
use crate::cache::model::{BakedGeoModel, GeoBone, GeoCube, GeoQuad};
use glam::{EulerRot, Mat4, Quat, Vec3};
use mod_api::{
    ArmorLayerSlot, BlockEntityDrawContext, FrameModel, SpecialModelBakeContext,
    SpecialModelCollector, SpecialModelGeometry, SpecialModelQuad, SpecialModelSubmitOptions,
    SpecialModelTints,
};
use std::collections::HashMap;

/// Submit a posed [`BakedGeoModel`] to Sunrise's [`BlockEntityDrawContext`] (used by
/// `GeoEntityRenderer`, `GeoBlockRenderer`, and `GeoArmorRenderer`).
pub fn submit_geo_model(
    model: &BakedGeoModel,
    snapshots: &BoneSnapshots,
    texture_sprite: &str,
    tint_rgb: u32,
    draw: &mut dyn BlockEntityDrawContext,
) {
    for bone in &model.top_level_bones {
        submit_bone(bone, snapshots, texture_sprite, tint_rgb, draw);
    }
}

/// Submit a single [`GeoBone`] and its children (used by `GeoArmorRenderer` for per-slot bone
/// roots).
pub fn submit_bone(
    bone: &GeoBone,
    snapshots: &BoneSnapshots,
    texture_sprite: &str,
    tint_rgb: u32,
    draw: &mut dyn BlockEntityDrawContext,
) {
    let snap = snapshots.get(&bone.name);
    let hidden = snap.is_some_and(|s| s.hidden);
    let children_hidden = snap.is_some_and(|s| s.children_hidden);

    draw.push();
    apply_bone_pose(bone, snap, draw);

    if !hidden {
        for cube in &bone.cubes {
            submit_cube(cube, texture_sprite, tint_rgb, draw);
        }
    }

    if !children_hidden {
        for child in &bone.children {
            submit_bone(child, snapshots, texture_sprite, tint_rgb, draw);
        }
    }

    draw.pop();
}

/// Apply GeckoLib's exact bone transform sequence (`RenderUtil.prepMatrixForBone`) to `draw`.
fn apply_bone_pose(
    bone: &GeoBone,
    snap: Option<&crate::animation::BoneSnapshot>,
    draw: &mut dyn BlockEntityDrawContext,
) {
    let (trans, rot, scale) = match snap {
        Some(s) => (s.translation, bone.base_rotation + s.rotation, s.scale),
        None => (Vec3::ZERO, bone.base_rotation, Vec3::ONE),
    };

    if trans != Vec3::ZERO {
        draw.translate([trans.x / 16.0, trans.y / 16.0, trans.z / 16.0]);
    }

    let pivot = [
        bone.pivot.x / 16.0,
        bone.pivot.y / 16.0,
        bone.pivot.z / 16.0,
    ];
    let has_pivot = bone.pivot != Vec3::ZERO;
    if has_pivot {
        draw.translate(pivot);
    }

    if rot.z != 0.0 {
        draw.rotate_about([0.0, 0.0, 1.0], rot.z.to_degrees(), [0.0; 3]);
    }
    if rot.y != 0.0 {
        draw.rotate_about([0.0, 1.0, 0.0], rot.y.to_degrees(), [0.0; 3]);
    }
    if rot.x != 0.0 {
        draw.rotate_about([1.0, 0.0, 0.0], rot.x.to_degrees(), [0.0; 3]);
    }

    if scale != Vec3::ONE {
        draw.scale([scale.x, scale.y, scale.z]);
    }

    if has_pivot {
        draw.translate([-pivot[0], -pivot[1], -pivot[2]]);
    }
}

fn submit_cube(
    cube: &GeoCube,
    texture_sprite: &str,
    tint_rgb: u32,
    draw: &mut dyn BlockEntityDrawContext,
) {
    if cube.has_rotation {
        draw.push();
        let pivot = [
            cube.pivot.x / 16.0,
            cube.pivot.y / 16.0,
            cube.pivot.z / 16.0,
        ];
        draw.translate(pivot);
        if cube.rotation.z != 0.0 {
            draw.rotate_about([0.0, 0.0, 1.0], cube.rotation.z.to_degrees(), [0.0; 3]);
        }
        if cube.rotation.y != 0.0 {
            draw.rotate_about([0.0, 1.0, 0.0], cube.rotation.y.to_degrees(), [0.0; 3]);
        }
        if cube.rotation.x != 0.0 {
            draw.rotate_about([1.0, 0.0, 0.0], cube.rotation.x.to_degrees(), [0.0; 3]);
        }
        draw.translate([-pivot[0], -pivot[1], -pivot[2]]);
    }

    for quad in cube.quads.iter().flatten() {
        submit_quad(quad, texture_sprite, tint_rgb, draw);
    }

    if cube.has_rotation {
        draw.pop();
    }
}

fn submit_quad(
    quad: &GeoQuad,
    texture_sprite: &str,
    tint_rgb: u32,
    draw: &mut dyn BlockEntityDrawContext,
) {
    let corners = [
        quad.vertices[0].pos.to_array(),
        quad.vertices[1].pos.to_array(),
        quad.vertices[2].pos.to_array(),
        quad.vertices[3].pos.to_array(),
    ];
    let u0 = quad.vertices[0].tex_u * 16.0;
    let v0 = quad.vertices[0].tex_v * 16.0;
    let u1 = quad.vertices[2].tex_u * 16.0;
    let v1 = quad.vertices[2].tex_v * 16.0;
    draw.quad(texture_sprite, corners, [u0, v0, u1, v1], tint_rgb);
}

/// Evaluate all `controller_states` onto fresh [`BoneSnapshots`] for `model`.
pub fn pose_model(model: &BakedGeoModel, controller_states: &[ControllerState]) -> BoneSnapshots {
    let mut snapshots = BoneSnapshots::from_model(model);
    for state in controller_states {
        AnimationProcessor::apply_controller_state(state, &mut snapshots);
    }
    snapshots
}

/// Per-bone baked [`SpecialModelGeometry`] leases for drawing a GeckoLib model inside a
/// [`mod_api::SpecialModelRenderer`].
pub struct BakedSpecialGeoModel {
    bone_geometries: HashMap<String, SpecialModelGeometry>,
}

impl BakedSpecialGeoModel {
    /// Bake each bone's cubes into a [`SpecialModelGeometry`] against `bake_ctx`.
    pub fn bake(
        model: &BakedGeoModel,
        texture_sprite: &str,
        bake_ctx: &dyn SpecialModelBakeContext,
    ) -> Result<Self, String> {
        let mut bone_geometries = HashMap::new();
        for bone in model.all_bones() {
            if bone.cubes.is_empty() {
                continue;
            }
            let mut quads = Vec::new();
            for cube in &bone.cubes {
                let cube_mat = cube_local_matrix(cube);
                for quad in cube.quads.iter().flatten() {
                    let positions = quad.vertices.map(|v| {
                        if cube.has_rotation {
                            cube_mat.transform_point3(v.pos).to_array()
                        } else {
                            v.pos.to_array()
                        }
                    });
                    let uv = quad.vertices.map(|v| [v.tex_u, v.tex_v]);
                    quads.push(SpecialModelQuad::new(positions, uv, texture_sprite));
                }
            }
            if !quads.is_empty() {
                let geom = bake_ctx.bake_geometry(&quads)?;
                bone_geometries.insert(bone.name.clone(), geom);
            }
        }
        Ok(Self { bone_geometries })
    }

    /// Submit `model` posed with `snapshots` into `collector`.
    pub fn submit(
        &self,
        model: &BakedGeoModel,
        snapshots: &BoneSnapshots,
        tints: SpecialModelTints,
        options: SpecialModelSubmitOptions,
        collector: &mut SpecialModelCollector<'_>,
    ) -> Result<(), String> {
        for bone in &model.top_level_bones {
            self.submit_bone(bone, snapshots, &tints, options, collector)?;
        }
        Ok(())
    }

    fn submit_bone(
        &self,
        bone: &GeoBone,
        snapshots: &BoneSnapshots,
        tints: &SpecialModelTints,
        options: SpecialModelSubmitOptions,
        collector: &mut SpecialModelCollector<'_>,
    ) -> Result<(), String> {
        let snap = snapshots.get(&bone.name);
        let hidden = snap.is_some_and(|s| s.hidden);
        let children_hidden = snap.is_some_and(|s| s.children_hidden);
        let mat = bone_local_matrix(bone, snap);

        collector.with_pose(mat4_to_row_major_3x4(mat), |c| {
            if !hidden && let Some(geom) = self.bone_geometries.get(&bone.name) {
                c.submit_model(geom, tints.clone(), options)?;
            }
            if !children_hidden {
                for child in &bone.children {
                    self.submit_bone(child, snapshots, tints, options, c)?;
                }
            }
            Ok(())
        })
    }
}

fn bone_local_matrix(bone: &GeoBone, snap: Option<&crate::animation::BoneSnapshot>) -> Mat4 {
    let (trans, rot, scale) = match snap {
        Some(s) => (s.translation, bone.base_rotation + s.rotation, s.scale),
        None => (Vec3::ZERO, bone.base_rotation, Vec3::ONE),
    };
    let pivot = bone.pivot / 16.0;
    Mat4::from_translation(trans / 16.0)
        * Mat4::from_translation(pivot)
        * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, rot.z, rot.y, rot.x))
        * Mat4::from_scale(scale)
        * Mat4::from_translation(-pivot)
}

fn cube_local_matrix(cube: &GeoCube) -> Mat4 {
    if !cube.has_rotation {
        return Mat4::IDENTITY;
    }
    let pivot = cube.pivot / 16.0;
    Mat4::from_translation(pivot)
        * Mat4::from_quat(Quat::from_euler(
            EulerRot::ZYX,
            cube.rotation.z,
            cube.rotation.y,
            cube.rotation.x,
        ))
        * Mat4::from_translation(-pivot)
}

fn mat4_to_row_major_3x4(m: Mat4) -> [f32; 12] {
    let cols = m.to_cols_array_2d();
    [
        cols[0][0], cols[1][0], cols[2][0], cols[3][0], cols[0][1], cols[1][1], cols[2][1],
        cols[3][1], cols[0][2], cols[1][2], cols[2][2], cols[3][2],
    ]
}

/// Humanoid armor segment mapping matching GeckoLib's `GeoArmorRenderer.ArmorSegment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArmorSegment {
    Head,
    Chest,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
    LeftFoot,
    RightFoot,
}

impl ArmorSegment {
    /// Default segments rendered for each [`ArmorLayerSlot`].
    pub const fn for_slot(slot: ArmorLayerSlot) -> &'static [Self] {
        match slot {
            ArmorLayerSlot::Head => &[Self::Head],
            ArmorLayerSlot::Chest => &[Self::Chest, Self::LeftArm, Self::RightArm],
            ArmorLayerSlot::Legs => &[Self::LeftLeg, Self::RightLeg],
            ArmorLayerSlot::Feet => &[Self::LeftFoot, Self::RightFoot],
        }
    }

    /// Default GeckoLib bone name for this armor segment.
    pub const fn default_bone_name(self) -> &'static str {
        match self {
            Self::Head => "armorHead",
            Self::Chest => "armorBody",
            Self::LeftArm => "armorLeftArm",
            Self::RightArm => "armorRightArm",
            Self::LeftLeg => "armorLeftLeg",
            Self::RightLeg => "armorRightLeg",
            Self::LeftFoot => "armorLeftBoot",
            Self::RightFoot => "armorRightBoot",
        }
    }

    /// Corresponding vanilla `FrameModel` part name on a humanoid body.
    pub const fn vanilla_part_name(self) -> &'static str {
        match self {
            Self::Head => "head",
            Self::Chest => "body",
            Self::LeftArm => "left_arm",
            Self::RightArm => "right_arm",
            Self::LeftLeg | Self::LeftFoot => "left_leg",
            Self::RightLeg | Self::RightFoot => "right_leg",
        }
    }

    /// Match a vanilla humanoid `ModelPart` position to GeckoLib armor bone translation
    /// (`GeoArmorRenderer.ArmorSegment.modelPartMatcher`).
    pub fn match_translation(self, x: f32, y: f32, z: f32) -> Vec3 {
        match self {
            Self::Head | Self::Chest => Vec3::new(x, -y, z),
            Self::LeftArm => Vec3::new(x - 5.0, 2.0 - y, z),
            Self::RightArm => Vec3::new(x + 5.0, 2.0 - y, z),
            Self::LeftLeg | Self::LeftFoot => Vec3::new(x - 2.0, 12.0 - y, z),
            Self::RightLeg | Self::RightFoot => Vec3::new(x + 2.0, 12.0 - y, z),
        }
    }
}

/// Copy humanoid limb poses from Sunrise's posed [`FrameModel`] onto GeckoLib's armor
/// [`BoneSnapshots`] (matching `GeoArmorRenderer.adjustModelBonesForRender`).
pub fn sync_armor_bones_to_humanoid(
    slot: ArmorLayerSlot,
    body: &dyn FrameModel,
    snapshots: &mut BoneSnapshots,
) {
    for &segment in ArmorSegment::for_slot(slot) {
        let Some(part) = body.part(segment.vanilla_part_name()) else {
            continue;
        };
        let Some(snap) = snapshots.get_mut(segment.default_bone_name()) else {
            continue;
        };
        let pose = part.pose();
        snap.rotation += Vec3::new(-pose.x_rot, -pose.y_rot, pose.z_rot);
        snap.translation += segment.match_translation(pose.x, pose.y, pose.z);
    }
}

/// Submit the armor segments for `slot` using GeckoLib's `GeoArmorRenderer` pose adjustment.
///
/// Sunrise's entity-layer draw surface is already Y-up at the entity's feet (`y = 0` feet,
/// `y = 1.5` neck), matching Bedrock geometry coordinates directly.
pub fn submit_armor_slot(
    model: &BakedGeoModel,
    slot: ArmorLayerSlot,
    snapshots: &BoneSnapshots,
    texture_sprite: &str,
    tint_rgb: u32,
    draw: &mut dyn BlockEntityDrawContext,
) {
    for &segment in ArmorSegment::for_slot(slot) {
        if let Some(bone) = model.get_bone(segment.default_bone_name()) {
            submit_bone(bone, snapshots, texture_sprite, tint_rgb, draw);
        }
    }
}

/// Shared [`mod_api::RenderDataKey`] used by [`GeoEntityRenderer`] and
/// [`mod_api::EntityRenderStateModifier`]s to carry a frame's [`GeoRenderState`]
/// across the P1 extraction boundary into host-less `submit`.
pub fn geo_render_state_key() -> mod_api::RenderDataKey<crate::GeoRenderState> {
    mod_api::RenderDataKey::new(
        mod_api::Identifier::parse("geckolib:render_state").expect("valid identifier"),
    )
}

/// Ready-to-register [`mod_api::EntityRenderer`] for a GeckoLib animated entity (wired to P1
/// render-state data).
pub struct GeoEntityRenderer {
    model_id: String,
    texture_sprite: String,
    animation_set_id: Option<String>,
    default_animation: Option<String>,
    tint_rgb: u32,
}

impl GeoEntityRenderer {
    /// Create a GeckoLib entity renderer referencing a model in [`crate::GeckoLibCache`].
    pub fn new(model_id: impl Into<String>, texture_sprite: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            texture_sprite: texture_sprite.into(),
            animation_set_id: None,
            default_animation: None,
            tint_rgb: 0x00FF_FFFF,
        }
    }

    /// Attach an animation set and default looping animation name from [`crate::GeckoLibCache`].
    pub fn with_animation(
        mut self,
        animation_set_id: impl Into<String>,
        animation_name: impl Into<String>,
    ) -> Self {
        self.animation_set_id = Some(animation_set_id.into());
        self.default_animation = Some(animation_name.into());
        self
    }

    /// Set the RGB tint multiplier (default white `0xFFFFFF`).
    pub fn with_tint(mut self, tint_rgb: u32) -> Self {
        self.tint_rgb = tint_rgb;
        self
    }
}

fn pose_looping_animation(
    model: &BakedGeoModel,
    animation_set_id: Option<&str>,
    animation_name: Option<&str>,
    age_ticks: f64,
) -> BoneSnapshots {
    if let (Some(set_id), Some(anim_name)) = (animation_set_id, animation_name)
        && let Some(anims) = crate::runtime().cache().get_animations(set_id)
        && let Some(anim) = anims.get(anim_name)
    {
        let age_seconds = age_ticks / 20.0;
        let anim_time = if anim.length.is_finite() && anim.length > 0.0 {
            age_seconds.rem_euclid(anim.length)
        } else {
            age_seconds
        };
        let state = ControllerState {
            animation_point: crate::AnimationPoint::create(
                anim.clone(),
                None,
                crate::LoopType::Loop,
                anim_time,
            ),
            prev_animation_point: None,
            transition_time: -1.0,
            transition_ticks: 0,
            additive: false,
            easing_override: None,
            query_values: HashMap::from([
                ("query.anim_time".into(), anim_time),
                ("query.life_time".into(), age_seconds),
            ]),
        };
        return pose_model(model, &[state]);
    }
    BoneSnapshots::from_model(model)
}

impl mod_api::EntityRenderer for GeoEntityRenderer {
    fn submit(
        &self,
        entity: &mod_api::EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let Some(model) = crate::runtime().cache().get_model(&self.model_id) else {
            return Ok(());
        };
        let _ = entity.render_data(&geo_render_state_key());
        let snapshots = pose_looping_animation(
            &model,
            self.animation_set_id.as_deref(),
            self.default_animation.as_deref(),
            f64::from(entity.age),
        );
        draw.push();
        draw.rotate_about([0.0, 1.0, 0.0], -entity.yaw, [0.0, 0.0, 0.0]);
        submit_geo_model(
            &model,
            &snapshots,
            &self.texture_sprite,
            self.tint_rgb,
            draw,
        );
        draw.pop();
        Ok(())
    }
}

/// Ready-to-use GeckoLib block-entity renderer helper for `Hooks::block_entity_submit`.
pub struct GeoBlockRenderer {
    model_id: String,
    texture_sprite: String,
    animation_set_id: Option<String>,
    default_animation: Option<String>,
    tint_rgb: u32,
}

impl GeoBlockRenderer {
    pub fn new(model_id: impl Into<String>, texture_sprite: impl Into<String>) -> Self {
        Self {
            model_id: model_id.into(),
            texture_sprite: texture_sprite.into(),
            animation_set_id: None,
            default_animation: None,
            tint_rgb: 0x00FF_FFFF,
        }
    }

    pub fn with_animation(
        mut self,
        animation_set_id: impl Into<String>,
        animation_name: impl Into<String>,
    ) -> Self {
        self.animation_set_id = Some(animation_set_id.into());
        self.default_animation = Some(animation_name.into());
        self
    }

    /// Pose and submit the animated block entity model into `draw`.
    pub fn submit(
        &self,
        age_ticks: f64,
        _partial_tick: f32,
        draw: &mut dyn BlockEntityDrawContext,
    ) {
        let Some(model) = crate::runtime().cache().get_model(&self.model_id) else {
            return;
        };
        let snapshots = pose_looping_animation(
            &model,
            self.animation_set_id.as_deref(),
            self.default_animation.as_deref(),
            age_ticks,
        );
        draw.push();
        draw.translate([0.5, 0.0, 0.5]);
        submit_geo_model(
            &model,
            &snapshots,
            &self.texture_sprite,
            self.tint_rgb,
            draw,
        );
        draw.pop();
    }
}

/// Ready-to-register [`mod_api::SpecialModelRenderer`] for a GeckoLib animated item (wired to P3
/// `SpecialModelContext` & optional `EntityRef` holder, and P4 `StackAnimatableIdComponent`).
pub struct GeoItemRenderer {
    model: std::sync::Arc<BakedGeoModel>,
    baked: BakedSpecialGeoModel,
    animation_set_id: Option<String>,
    default_animation: Option<String>,
}

impl GeoItemRenderer {
    /// Bake a GeckoLib model against `bake_ctx` for use as a `minecraft:special` item model.
    pub fn bake(
        model: std::sync::Arc<BakedGeoModel>,
        texture_sprite: &str,
        animation_set_id: Option<String>,
        default_animation: Option<String>,
        bake_ctx: &dyn SpecialModelBakeContext,
    ) -> Result<Self, String> {
        let baked = BakedSpecialGeoModel::bake(&model, texture_sprite, bake_ctx)?;
        Ok(Self {
            model,
            baked,
            animation_set_id,
            default_animation,
        })
    }
}

impl mod_api::SpecialModelRenderer for GeoItemRenderer {
    type Argument = (Option<i64>, Option<mod_api::EntityRef>);

    fn extract_argument(
        &self,
        _host: &dyn mod_api::ClientHost,
        stack: &mod_api::SpecialModelStack<'_>,
        context: &mod_api::SpecialModelContext,
    ) -> Self::Argument {
        let anim_id = stack.get(&crate::StackAnimatableIdComponent);
        (anim_id, context.holder)
    }

    fn submit(
        &self,
        _argument: &Self::Argument,
        context: &mod_api::SpecialModelContext,
        collector: &mut SpecialModelCollector<'_>,
    ) -> Result<(), String> {
        let age = context.game_time.unwrap_or(0) as f64 + f64::from(context.partial_tick);
        let snapshots = pose_looping_animation(
            &self.model,
            self.animation_set_id.as_deref(),
            self.default_animation.as_deref(),
            age,
        );
        self.baked.submit(
            &self.model,
            &snapshots,
            SpecialModelTints::Untinted,
            SpecialModelSubmitOptions::default(),
            collector,
        )
    }
}

/// Ready-to-register [`mod_api::EntityRenderLayer`] for GeckoLib animated armour on players,
/// humanoid mobs, and armour stands (wired to P2 `register_entity_layers` + `StockLayerDraw`).
pub struct GeoArmorLayer {
    slot: ArmorLayerSlot,
    model_id: String,
    texture_sprite: String,
    animation_set_id: Option<String>,
    default_animation: Option<String>,
    tint_rgb: u32,
}

impl GeoArmorLayer {
    pub fn new(
        slot: ArmorLayerSlot,
        model_id: impl Into<String>,
        texture_sprite: impl Into<String>,
    ) -> Self {
        Self {
            slot,
            model_id: model_id.into(),
            texture_sprite: texture_sprite.into(),
            animation_set_id: None,
            default_animation: None,
            tint_rgb: 0x00FF_FFFF,
        }
    }

    pub fn with_animation(
        mut self,
        animation_set_id: impl Into<String>,
        animation_name: impl Into<String>,
    ) -> Self {
        self.animation_set_id = Some(animation_set_id.into());
        self.default_animation = Some(animation_name.into());
        self
    }
}

impl mod_api::EntityRenderLayer for GeoArmorLayer {
    fn submit(
        &self,
        entity: &mod_api::EntityRenderState,
        model: Option<&dyn FrameModel>,
        draw: &mut dyn BlockEntityDrawContext,
        stock: &mut dyn mod_api::StockLayerDraw,
    ) -> Result<(), String> {
        let Some(geo_model) = crate::runtime().cache().get_model(&self.model_id) else {
            return stock.draw_stock_layer(mod_api::StockLayer::Armor(
                self.slot,
                mod_api::ArmorLayerPass::Base,
            ));
        };
        let mut snapshots = pose_looping_animation(
            &geo_model,
            self.animation_set_id.as_deref(),
            self.default_animation.as_deref(),
            f64::from(entity.age),
        );
        if let Some(body) = model {
            sync_armor_bones_to_humanoid(self.slot, body, &mut snapshots);
        }
        submit_armor_slot(
            &geo_model,
            self.slot,
            &snapshots,
            &self.texture_sprite,
            self.tint_rgb,
            draw,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loading::{parse_animations_json, parse_geometry_json};
    use std::sync::Arc;

    #[test]
    fn pose_looping_animation_converts_ticks_to_seconds_and_handles_molang_infinite_length() {
        let model = parse_geometry_json(
            r#"{
              "format_version": "1.12.0",
              "minecraft:geometry": [{
                "description": { "identifier": "geometry.t", "texture_width": 16, "texture_height": 16 },
                "bones": [{ "name": "wing", "pivot": [0, 0, 0], "cubes": [] }]
              }]
            }"#,
        )
        .unwrap();
        let anims = parse_animations_json(
            r#"{
              "format_version": "1.8.0",
              "animations": {
                "flap": {
                  "loop": true,
                  "bones": {
                    "wing": { "rotation": [0, 0, "math.sin(query.anim_time * 360) * 90"] }
                  }
                }
              }
            }"#,
        )
        .unwrap();
        assert_eq!(anims.get("flap").unwrap().length, f64::MAX);
        crate::runtime()
            .cache()
            .insert_animations("test:molang_flap", Arc::new(anims));

        // 5 ticks = 0.25s -> sin(90 deg) * 90 deg = +90 deg (+PI/2 rad).
        let at_quarter =
            pose_looping_animation(&model, Some("test:molang_flap"), Some("flap"), 5.0);
        let z_quarter = at_quarter.get("wing").unwrap().rotation.z;
        assert!(
            (z_quarter - std::f32::consts::FRAC_PI_2).abs() < 1e-4,
            "expected +PI/2 rad at 5 ticks (0.25s), got {z_quarter}"
        );

        // 15 ticks = 0.75s -> sin(270 deg) * 90 deg = -90 deg (-PI/2 rad).
        let at_three_quarters =
            pose_looping_animation(&model, Some("test:molang_flap"), Some("flap"), 15.0);
        let z_three_quarters = at_three_quarters.get("wing").unwrap().rotation.z;
        assert!(
            (z_three_quarters + std::f32::consts::FRAC_PI_2).abs() < 1e-4,
            "expected -PI/2 rad at 15 ticks (0.75s), got {z_three_quarters}"
        );
    }
}
