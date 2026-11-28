//! Bone snapshot evaluation matching GeckoLib 26.3's `AnimationProcessor`.

use super::easing::EasingType;
use super::state::{AnimationPoint, Axis, BoneSnapshot, BoneSnapshots, ControllerState, Transform};
use crate::math::MolangContext;
use crate::math::functions::wrap_degrees;
use std::collections::HashSet;

/// Evaluates [`ControllerState`]s into posed [`BoneSnapshots`].
pub struct AnimationProcessor;

impl AnimationProcessor {
    /// Apply `controller_state`'s keyframes (and transitions/resets) onto `snapshots`.
    pub fn apply_controller_state(
        controller_state: &ControllerState,
        snapshots: &mut BoneSnapshots,
    ) {
        let animation = &controller_state.animation_point;
        let prev_animation = controller_state.prev_animation_point.as_ref();
        let easing_override = controller_state.easing_override;
        let additive = controller_state.additive;
        let is_transitioning = controller_state.transition_time >= 0.0;
        let mut transitioned_bones: Option<HashSet<String>> = if is_transitioning {
            Some(HashSet::with_capacity(
                animation.animation.bone_animations.len(),
            ))
        } else {
            None
        };

        let mut ctx = MolangContext::with_queries(&controller_state.query_values);

        for (bone_idx, bone_anim) in animation.animation.bone_animations.iter().enumerate() {
            let Some(snapshot) = snapshots.get_mut(&bone_anim.bone_name) else {
                continue;
            };
            if let Some(set) = transitioned_bones.as_mut() {
                set.insert(bone_anim.bone_name.clone());
            }
            apply_bone_transforms(
                snapshot,
                bone_idx,
                controller_state,
                additive,
                animation,
                prev_animation,
                easing_override,
                &mut ctx,
            );
        }

        if let (Some(prev), Some(seen)) = (prev_animation, transitioned_bones.as_ref()) {
            let reset_state = ControllerState {
                animation_point: prev.clone(),
                prev_animation_point: None,
                transition_time: controller_state.transition_time,
                transition_ticks: controller_state.transition_ticks,
                additive,
                easing_override,
                query_values: controller_state.query_values.clone(),
            };
            for (bone_idx, bone_anim) in prev.animation.bone_animations.iter().enumerate() {
                if seen.contains(&bone_anim.bone_name) {
                    continue;
                }
                let Some(snapshot) = snapshots.get_mut(&bone_anim.bone_name) else {
                    continue;
                };
                apply_bone_transforms(
                    snapshot,
                    bone_idx,
                    &reset_state,
                    additive,
                    prev,
                    None,
                    easing_override,
                    &mut ctx,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_bone_transforms(
    snapshot: &mut BoneSnapshot,
    bone_idx: usize,
    state: &ControllerState,
    additive: bool,
    animation: &AnimationPoint,
    prev_animation: Option<&AnimationPoint>,
    easing_override: Option<EasingType>,
    ctx: &mut MolangContext<'_>,
) {
    let sx = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Scale,
        Axis::X,
        easing_override,
        ctx,
    );
    let sy = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Scale,
        Axis::Y,
        easing_override,
        ctx,
    );
    let sz = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Scale,
        Axis::Z,
        easing_override,
        ctx,
    );
    if additive {
        snapshot.scale.x *= sx;
        snapshot.scale.y *= sy;
        snapshot.scale.z *= sz;
    } else {
        snapshot.scale = glam::Vec3::new(sx, sy, sz);
    }

    let rx = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Rotation,
        Axis::X,
        easing_override,
        ctx,
    );
    let ry = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Rotation,
        Axis::Y,
        easing_override,
        ctx,
    );
    let rz = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Rotation,
        Axis::Z,
        easing_override,
        ctx,
    );
    if additive {
        snapshot.rotation.x += rx;
        snapshot.rotation.y += ry;
        snapshot.rotation.z += rz;
    } else {
        snapshot.rotation = glam::Vec3::new(rx, ry, rz);
    }

    let tx = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Translation,
        Axis::X,
        easing_override,
        ctx,
    );
    let ty = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Translation,
        Axis::Y,
        easing_override,
        ctx,
    );
    let tz = eval_axis(
        &snapshot.bone_name,
        state,
        animation,
        prev_animation,
        bone_idx,
        Transform::Translation,
        Axis::Z,
        easing_override,
        ctx,
    );
    if additive {
        snapshot.translation.x += tx;
        snapshot.translation.y += ty;
        snapshot.translation.z += tz;
    } else {
        snapshot.translation = glam::Vec3::new(tx, ty, tz);
    }
}

#[allow(clippy::too_many_arguments)]
fn eval_axis(
    bone_name: &str,
    state: &ControllerState,
    animation: &AnimationPoint,
    prev_animation: Option<&AnimationPoint>,
    bone_idx: usize,
    transform: Transform,
    axis: Axis,
    easing_override: Option<EasingType>,
    ctx: &mut MolangContext<'_>,
) -> f32 {
    if state.transition_time >= 0.0 {
        return match prev_animation {
            Some(prev) => eval_transition_value(
                bone_name,
                state,
                animation,
                prev,
                bone_idx,
                transform,
                axis,
                easing_override,
                ctx,
            ),
            None => eval_reset_value(
                bone_name,
                state,
                animation,
                bone_idx,
                transform,
                axis,
                easing_override,
                ctx,
            ),
        };
    }

    let Some((from_kf, to_kf)) = animation.current_and_next_keyframe(bone_idx, transform, axis)
    else {
        return transform.default_value();
    };

    let from = from_kf.end_value.eval(ctx);
    if std::ptr::eq(from_kf, to_kf) {
        return from as f32;
    }

    let to = to_kf.end_value.eval(ctx);
    let delta = if to_kf.length == 0.0 {
        0.0
    } else {
        (animation.anim_time - from_kf.start_time) / to_kf.length
    };
    let easing = easing_override.unwrap_or(to_kf.easing_type);
    easing.apply(delta, from, to, &to_kf.easing_args, ctx) as f32
}

#[allow(clippy::too_many_arguments)]
fn eval_transition_value(
    bone_name: &str,
    state: &ControllerState,
    animation: &AnimationPoint,
    prev_animation: &AnimationPoint,
    bone_idx: usize,
    transform: Transform,
    axis: Axis,
    easing_override: Option<EasingType>,
    ctx: &mut MolangContext<'_>,
) -> f32 {
    let Some(to_kf) = animation.current_keyframe(bone_idx, transform, axis) else {
        return transform.default_value();
    };

    let from = match prev_animation.find_bone_index(bone_name) {
        None => f64::from(transform.default_value()),
        Some(prev_idx) => {
            let prev_state = ControllerState {
                animation_point: prev_animation.clone(),
                prev_animation_point: None,
                transition_time: -1.0,
                transition_ticks: state.transition_ticks,
                additive: state.additive,
                easing_override: prev_animation.easing_override,
                query_values: state.query_values.clone(),
            };
            let raw = eval_axis(
                bone_name,
                &prev_state,
                prev_animation,
                None,
                prev_idx,
                transform,
                axis,
                prev_animation.easing_override,
                ctx,
            );
            wrap_if_rotation(f64::from(raw), transform)
        }
    };

    let to = to_kf.start_value.eval(ctx);
    let delta = if state.transition_ticks == 0 {
        1.0
    } else {
        (state.transition_time / (f64::from(state.transition_ticks) / 20.0)).min(1.0)
    };
    let easing = easing_override.unwrap_or(to_kf.easing_type);
    easing.apply(delta, from, to, &to_kf.easing_args, ctx) as f32
}

#[allow(clippy::too_many_arguments)]
fn eval_reset_value(
    bone_name: &str,
    state: &ControllerState,
    animation: &AnimationPoint,
    bone_idx: usize,
    transform: Transform,
    axis: Axis,
    easing_override: Option<EasingType>,
    ctx: &mut MolangContext<'_>,
) -> f32 {
    let prev_state = ControllerState {
        animation_point: animation.clone(),
        prev_animation_point: None,
        transition_time: -1.0,
        transition_ticks: 0,
        additive: state.additive,
        easing_override: state.easing_override,
        query_values: state.query_values.clone(),
    };
    let delta = if state.transition_ticks == 0 {
        1.0
    } else {
        (state.transition_time / (f64::from(state.transition_ticks) / 20.0)).min(1.0)
    };
    let raw = eval_axis(
        bone_name,
        &prev_state,
        animation,
        None,
        bone_idx,
        transform,
        axis,
        easing_override,
        ctx,
    );
    let from = wrap_if_rotation(f64::from(raw), transform);
    let to = f64::from(transform.default_value());
    let easing = easing_override.unwrap_or(EasingType::Linear);
    easing.apply(delta, from, to, &[], ctx) as f32
}

fn wrap_if_rotation(value: f64, transform: Transform) -> f64 {
    if transform != Transform::Rotation {
        return value;
    }
    wrap_degrees(value.to_degrees()).to_radians()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::controller::AnimationController;
    use crate::animation::raw_animation::RawAnimation;
    use crate::loading::{parse_animations_json, parse_geometry_json};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    #[test]
    fn controller_advances_poses_bones_and_fires_sound_keyframe() {
        let geo = parse_geometry_json(
            r#"{
                "format_version": "1.12.0",
                "minecraft:geometry": [{
                    "description": {"identifier": "geometry.box", "texture_width": 16, "texture_height": 16},
                    "bones": [{"name": "arm", "pivot": [0, 0, 0], "cubes": []}]
                }]
            }"#,
        )
        .unwrap();
        let anims = parse_animations_json(
            r#"{
                "format_version": "1.8.0",
                "animations": {
                    "swing": {
                        "loop": true,
                        "animation_length": 1.0,
                        "bones": {
                            "arm": {
                                "rotation": {
                                    "0.0": [0, 0, 0],
                                    "1.0": [0, 0, 90]
                                }
                            }
                        },
                        "sound_effects": {
                            "0.5": {"effect": "example:whoosh"}
                        }
                    }
                }
            }"#,
        )
        .unwrap();

        let heard = Arc::new(Mutex::new(Vec::new()));
        let heard_clone = Arc::clone(&heard);
        let mut controller = AnimationController::new("main", 0, |test| {
            test.set_and_continue(RawAnimation::begin().then_loop("swing"))
        })
        .with_sound_keyframe_handler(move |s| {
            heard_clone.lock().unwrap().push(s.sound.clone());
        });

        let state0 = controller
            .extract_state(0.0, 0.0, 0.0, false, HashMap::new(), |n| {
                anims.get(n).cloned()
            })
            .unwrap();
        let mut snaps = BoneSnapshots::from_model(&geo);
        AnimationProcessor::apply_controller_state(&state0, &mut snaps);
        assert!((snaps.get("arm").unwrap().rotation.z - 0.0).abs() < 1e-6);

        // Advance 10 ticks = 0.5 seconds (halfway to 90 deg, crossing 0.5s sound marker).
        let state10 = controller
            .extract_state(10.0, 0.0, 0.0, false, HashMap::new(), |n| {
                anims.get(n).cloned()
            })
            .unwrap();
        let mut snaps10 = BoneSnapshots::from_model(&geo);
        AnimationProcessor::apply_controller_state(&state10, &mut snaps10);
        assert!(
            (snaps10.get("arm").unwrap().rotation.z - 45.0_f32.to_radians()).abs() < 1e-5,
            "got {}",
            snaps10.get("arm").unwrap().rotation.z.to_degrees()
        );
        assert_eq!(heard.lock().unwrap().as_slice(), &["example:whoosh"]);
    }
}
