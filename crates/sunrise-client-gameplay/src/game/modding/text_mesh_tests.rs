//! Retained text (#7264): `ClientTextClientHost::prepare_text` lays a line out once, and
//! `GuiCanvas::draw_text_mesh` and `WorldDrawContext::draw_text_mesh` draw exactly the vertices
//! `GuiCanvas::text` and `WorldDrawContext::text` draw for the same text and options.
use super::native_entity_refs::tests::with_client_game;
use super::world_name_tag_tests::{CAMERA, face_south};
use crate::game::ClientGame;
use crate::game::host::draw::GameWorldDrawContext;
use crate::game::host::draw::gui_canvas::multiply_abgr;
use glam::{Mat4, Vec3};
use mod_api::client::hud_layout::PoseOp;
use mod_api::prelude::ClientTextClientHost as _;
use mod_api::{
    ClientHost, DrawError, GuiCanvas, GuiDrawError, TEXT_MESHES_PER_MOD, Text, TextMeshError,
    TextMeshRef, WorldDrawContext, WorldTextOptions,
};
use sunrise_client::hud::{HudBatch, HudVertex};
use sunrise_client::hud_layout::abgr;
use sunrise_client::{mesher::Vertex, world_geometry::WorldGeometry};

/// Four blocks in front of the camera.
const ORIGIN: [f64; 3] = [0.5, 70.5, 0.5];
const ARABIC: &str = "مرحبا بالعالم، هذا سطر من كلمات الأغنية";
const THAI: &str = "สวัสดีชาวโลก นี่คือเนื้อเพลงหนึ่งบรรทัด";

/// Right-to-left joined Arabic, Thai with its combining marks, plain Latin, and Latin in bold,
/// italic and underlined spans (`§` codes).
fn lines() -> [Text; 4] {
    [
        Text::literal(ARABIC),
        Text::literal(THAI),
        Text::literal("Retained text, drawn every frame"),
        Text::literal("§lBold§r and §oitalic§r, §nunderlined§r"),
    ]
}

/// `m` as the row-major 3×4 a pose is given in.
fn rows(m: Mat4) -> [f32; 12] {
    m.transpose().to_cols_array()[..12].try_into().unwrap()
}

/// A name tag's text scale, rolled a little: a font pixel 0.025 blocks, y up in the world.
fn pose() -> [f32; 12] {
    rows(Mat4::from_rotation_z(0.3) * Mat4::from_scale(Vec3::new(0.025, -0.025, 0.025)))
}

fn bytes<T: bytemuck::Pod>(vertices: &[T]) -> &[u8] {
    bytemuck::cast_slice(vertices)
}

fn prepare(
    game: &ClientGame<'_>,
    text: &Text,
    options: WorldTextOptions,
) -> Result<TextMeshRef, TextMeshError> {
    let host: &dyn ClientHost = game;
    host.prepare_text(text, options)
}

/// Whether `mesh`'s GUI and world forms keep their quads.
fn kept(game: &ClientGame<'_>, mesh: TextMeshRef) -> Option<[bool; 2]> {
    game.client.text_meshes.borrow().kept(mesh)
}

/// One GUI group's result and what it painted.
fn gui(
    game: &ClientGame<'_>,
    draw: &mut dyn FnMut(&mut dyn GuiCanvas) -> Result<(), GuiDrawError>,
) -> (Result<(), GuiDrawError>, Vec<HudVertex>) {
    let mut batch = HudBatch::scratch([854, 480]);
    let result = game.draw_gui_canvas(&mut batch, None, draw);
    (result, batch.vertices)
}

/// One view's result and labels: what it draws with the name tags, then over everything.
fn world(
    game: &ClientGame<'_>,
    draw: impl FnOnce(&mut dyn WorldDrawContext) -> Result<f32, DrawError>,
) -> (Result<f32, DrawError>, [Vec<Vertex>; 2]) {
    let mut geometry = WorldGeometry::default();
    geometry.reset(CAMERA, Mat4::IDENTITY, [0.5, 0.5]);
    let result = draw(&mut GameWorldDrawContext::new(game, &mut geometry));
    (result, geometry.labels().map(<[Vertex]>::to_vec))
}

fn draw_world(
    game: &ClientGame<'_>,
    mesh: TextMeshRef,
) -> (Result<f32, DrawError>, [Vec<Vertex>; 2]) {
    world(game, |draw| {
        draw.draw_text_mesh(mesh, ORIGIN, pose(), u32::MAX)
    })
}

fn draw_gui(
    game: &ClientGame<'_>,
    mesh: TextMeshRef,
) -> (Result<(), GuiDrawError>, Vec<HudVertex>) {
    gui(game, &mut |canvas| canvas.draw_text_mesh(mesh, u32::MAX))
}

fn enter(owner: &'static str) -> impl Drop {
    mod_platform::content::crash::enter_native_mod(mod_api::content::crash::ModCall {
        id: owner,
        hook: "test",
        part: None,
    })
}

#[test]
#[ignore = "daily"]
fn a_prepared_mesh_draws_the_vertices_the_per_frame_text_draws() {
    with_client_game(|game| {
        face_south(game);
        let game = &*game;
        let outline = WorldTextOptions::default().with_outline(0xFF20_1000);
        let world_options = [
            WorldTextOptions::default(),
            WorldTextOptions::default()
                .with_shadow()
                .with_background(0x4000_0000)
                .with_light(0x50),
            outline,
            outline.with_glowing().with_color(0xFFE0_C040),
            outline.with_see_through().with_background(0x4000_0000),
        ];
        let squeeze = [
            PoseOp::Translate(3.0, 4.0),
            PoseOp::Scale(1.5, 0.75),
            PoseOp::Translate(-3.0, -4.0),
        ];
        for text in lines() {
            for options in world_options {
                // Centred as a mod centres a line: half its width to the left.
                let options = options.with_at([-37.5, 0.0]);
                let mesh = prepare(game, &text, options).unwrap();
                assert_eq!(kept(game, mesh), Some([true, true]));
                let (expected, expected_labels) =
                    world(game, |draw| draw.text(ORIGIN, pose(), &text, options));
                let (drawn, labels) = draw_world(game, mesh);
                assert!(expected.is_ok());
                assert_eq!(drawn, expected);
                assert!(expected_labels.iter().any(|label| !label.is_empty()));
                for (label, expected) in labels.iter().zip(&expected_labels) {
                    assert_eq!(bytes(label), bytes(expected));
                }
                mesh.destroy(game).unwrap();
            }
            for shadow in [false, true] {
                let base = WorldTextOptions::default()
                    .with_at([12.0, 30.5])
                    .with_color(0xFFE0_C040);
                let options = if shadow { base.with_shadow() } else { base };
                let mesh = prepare(game, &text, options).unwrap();
                let (expected_result, expected) = gui(game, &mut |canvas| {
                    canvas.scope(&squeeze, None, &mut |c: &mut dyn GuiCanvas| {
                        c.text(&text, options.at, options.color, shadow)
                    })
                });
                let (result, drawn) = gui(game, &mut |canvas| {
                    canvas.scope(&squeeze, None, &mut |c: &mut dyn GuiCanvas| {
                        c.draw_text_mesh(mesh, u32::MAX)
                    })
                });
                assert_eq!(expected_result, Ok(()));
                assert_eq!(result, Ok(()));
                assert!(!expected.is_empty());
                assert_eq!(bytes(&drawn), bytes(&expected));
                // A fade multiplies every vertex's colour and moves none.
                let (_, plain) = gui(game, &mut |c| {
                    c.text(&text, options.at, options.color, shadow)
                });
                let (_, faded) = gui(game, &mut |c| c.draw_text_mesh(mesh, 0x80FF_FFFF));
                assert_eq!(faded.len(), plain.len());
                for (faded, plain) in faded.iter().zip(&plain) {
                    assert_eq!(faded.pos, plain.pos);
                    assert_eq!(faded.color, multiply_abgr(plain.color, abgr(0x80FF_FFFF)));
                }
                // A transparent line or fade draws nothing, as GuiCanvas::text skips it.
                assert!(
                    gui(game, &mut |c| c.draw_text_mesh(mesh, 0x00FF_FFFF))
                        .1
                        .is_empty()
                );
                mesh.destroy(game).unwrap();
            }
        }
        // Obfuscated glyphs change on every draw: such a line is kept as text, laid out again.
        let secret = Text::literal("§kSecret§r line");
        let options = WorldTextOptions::default();
        let mesh = prepare(game, &secret, options).unwrap();
        assert_eq!(kept(game, mesh), Some([false, false]));
        let (expected, expected_labels) =
            world(game, |draw| draw.text(ORIGIN, pose(), &secret, options));
        let (drawn, labels) = draw_world(game, mesh);
        assert_eq!(drawn, expected);
        assert_eq!(labels[0].len(), expected_labels[0].len());
        let (expected_result, expected) = gui(game, &mut |c| {
            c.text(&secret, options.at, options.color, false)
        });
        let (result, drawn) = draw_gui(game, mesh);
        assert_eq!((result, drawn.len()), (expected_result, expected.len()));
    });
}

#[test]
#[ignore = "daily"]
fn a_mesh_is_stale_after_a_resource_reload_and_when_its_glyphs_move() {
    with_client_game(|game| {
        face_south(game);
        let game = &*game;
        let text = Text::literal(ARABIC);
        let options = WorldTextOptions::default().with_outline(0xFF00_0000);
        let mesh = prepare(game, &text, options).unwrap();
        assert!(draw_world(game, mesh).0.is_ok());
        assert_eq!(draw_gui(game, mesh).0, Ok(()));
        // A resource reload clears every mesh (world/packs' apply, as it clears prepared items).
        game.client.text_meshes.borrow_mut().clear();
        let (stale, drawn) = draw_world(game, mesh);
        assert_eq!(stale, Err(DrawError::StaleTextMesh));
        assert!(drawn.iter().all(Vec::is_empty));
        let (stale, drawn) = draw_gui(game, mesh);
        assert_eq!(stale, Err(GuiDrawError::StaleTextMesh));
        assert!(drawn.is_empty());
        assert_eq!(mesh.destroy(game), Err(TextMeshError::Stale));
        // The glyphs move in the atlas (a font option changed, or the glyph cache filled up):
        // the mesh names their old places, so it is stale too, and destroying it releases it.
        let moved = prepare(game, &text, options).unwrap();
        game.client.gui.atlas.font.reset_cache();
        assert_eq!(draw_world(game, moved).0, Err(DrawError::StaleTextMesh));
        assert_eq!(draw_gui(game, moved).0, Err(GuiDrawError::StaleTextMesh));
        assert_eq!(moved.destroy(game), Err(TextMeshError::Stale));
        assert_eq!(game.client.text_meshes.borrow().kept(moved), None);
        // Prepared again under the new glyphs, it draws.
        let fresh = prepare(game, &text, options).unwrap();
        assert!(draw_world(game, fresh).0.is_ok());
        assert_eq!(draw_gui(game, fresh).0, Ok(()));
    });
}

#[test]
#[ignore = "daily"]
fn destroy_the_per_mod_cap_and_disabling_the_mod_retire_meshes() {
    with_client_game(|game| {
        face_south(game);
        let game = &*game;
        let text = Text::literal("Line");
        let options = WorldTextOptions::default();
        let mesh = prepare(game, &text, options).unwrap();
        mesh.destroy(game).unwrap();
        assert_eq!(mesh.destroy(game), Err(TextMeshError::Stale));
        assert_eq!(draw_world(game, mesh).0, Err(DrawError::StaleTextMesh));
        assert_eq!(draw_gui(game, mesh).0, Err(GuiDrawError::StaleTextMesh));
        // The slot is reused, but the destroyed handle stays stale.
        let reused = prepare(game, &text, options).unwrap();
        assert_ne!(reused, mesh);
        assert_eq!(draw_gui(game, mesh).0, Err(GuiDrawError::StaleTextMesh));
        assert_eq!(draw_gui(game, reused).0, Ok(()));
        reused.destroy(game).unwrap();

        // A mod holds at most TEXT_MESHES_PER_MOD meshes; another mod's are not counted.
        const OWNER: &str = "capped_text_owner";
        let mut owned: Vec<TextMeshRef> = {
            let _entered = enter(OWNER);
            (0..TEXT_MESHES_PER_MOD)
                .map(|_| prepare(game, &text, options).unwrap())
                .collect()
        };
        {
            let _entered = enter(OWNER);
            assert_eq!(
                prepare(game, &text, options),
                Err(TextMeshError::ModMeshLimit)
            );
        }
        let other = prepare(game, &text, options).unwrap();
        owned.remove(0).destroy(game).unwrap();
        {
            let _entered = enter(OWNER);
            owned.push(prepare(game, &text, options).unwrap());
        }

        // Disabling the mod retires its meshes and no one else's.
        game.client
            .text_meshes
            .borrow_mut()
            .retire_disabled(&std::collections::BTreeSet::from([OWNER.into()]));
        for mesh in owned {
            assert_eq!(draw_gui(game, mesh).0, Err(GuiDrawError::StaleTextMesh));
        }
        assert_eq!(draw_gui(game, other).0, Ok(()));
        {
            let _entered = enter(OWNER);
            prepare(game, &text, options).unwrap();
        }

        // Refused: a start that is not finite, and a call inside a GUI group.
        assert_eq!(
            prepare(game, &text, options.with_at([f32::NAN, 0.0])),
            Err(TextMeshError::NonFinite)
        );
        let (inside, _) = gui(game, &mut |_| {
            assert_eq!(
                prepare(game, &text, options),
                Err(TextMeshError::InDrawGroup)
            );
            Ok(())
        });
        assert_eq!(inside, Ok(()));
    });
}
