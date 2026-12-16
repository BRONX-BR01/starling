//! Starling Dragons: the parts of the mod that don't touch the game.
//!
//! The game-side glue (`glue.rs`, compiled into Starling's `game` module) asks this crate:
//! - [`egg`]: how a placed egg counts down, and which particles and sounds it makes on the way;
//! - [`flight`]: where the rider looks, how fast a sneaking rider sinks, where a fireball starts;
//! - [`model`]: the dragon's procedural model (boxes in texels) posed for one frame;
//! - [`net`]: the bytes the client half sends the server half when the player breathes fire.
//!
//! Keeping this apart lets `cargo test` check it in seconds, without building the whole game.

/// The mod's id: its namespace, its keys' lines and its settings folder.
pub const MOD_ID: &str = "starling_dragons";
/// The egg block (and its item), declared in code by the glue (`native_blocks`).
pub const EGG_ID: &str = "starling_dragons:dragon_egg";
/// The vanilla mob the dragon is made from: it flies, a harness makes it rideable with the
/// joystick and Jump, and its box (4 x 4 x 4 blocks adult, about 1 block young) is the hitbox the
/// model below is built to fill.
pub const BASE_MOB: &str = "minecraft:happy_ghast";
/// The custom name that marks a happy ghast as one of our dragons, on the server and on every
/// client (it is saved with the mob, so dragons stay dragons after a restart).
pub const DRAGON_NAME: &str = "Dragão";
/// The harness put on a dragon once it is grown, so it can be ridden.
pub const HARNESS: &str = "minecraft:red_harness";
/// Mod messages: the client asks its server to breathe fire.
pub const FIRE_CHANNEL: &str = "starling_dragons:fire";
/// The mod key for fire (Options > Mods > Starling Dragons) and its default.
pub const FIRE_KEY: &str = "fire";
pub const FIRE_KEY_DEFAULT: &str = "key.keyboard.r";

/// Food a young dragon grows up on at once (it is born tame: feeding is only a shortcut).
pub fn is_dragon_food(item: &str) -> bool {
    matches!(
        item,
        "minecraft:beef"
            | "minecraft:cooked_beef"
            | "minecraft:porkchop"
            | "minecraft:cooked_porkchop"
            | "minecraft:chicken"
            | "minecraft:cooked_chicken"
            | "minecraft:mutton"
            | "minecraft:cooked_mutton"
            | "minecraft:rabbit"
            | "minecraft:cooked_rabbit"
            | "minecraft:cod"
            | "minecraft:cooked_cod"
            | "minecraft:salmon"
            | "minecraft:cooked_salmon"
            | "minecraft:tropical_fish"
    )
}

pub mod egg {
    //! A placed egg: 20 seconds of particles and three cracks, then a young dragon.

    /// Ticks from placing to hatching (20 per second): 20 seconds.
    pub const HATCH_TICKS: u32 = 400;
    /// How long a hatched dragon stays young, in ticks (vanilla's `Age`, counted up to 0):
    /// two minutes, unless it is fed meat or fish.
    pub const YOUNG_TICKS: i32 = 2400;

    /// What an egg does on one tick.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Effect {
        /// Particles around the egg: the vanilla particle, how many, how far they spread.
        Particles {
            particle: &'static str,
            count: u32,
            spread: f32,
        },
        /// The shell cracks a little (1, 2, 3): a sound and a puff.
        Crack(u8),
        /// The egg breaks and the dragon comes out.
        Hatch,
    }

    /// One egg counting down where it was placed.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Egg {
        pub dimension: String,
        pub pos: [i32; 3],
        pub age: u32,
    }

    impl Egg {
        pub fn new(dimension: &str, pos: [i32; 3]) -> Self {
            Self {
                dimension: dimension.to_owned(),
                pos,
                age: 0,
            }
        }

        /// One tick older: what the egg does now. `Hatch` comes once, on the last tick.
        pub fn step(&mut self) -> Vec<Effect> {
            self.age += 1;
            let mut out = Vec::new();
            if self.age >= HATCH_TICKS {
                out.push(Effect::Hatch);
                return out;
            }
            // A crack at a quarter, a half and three quarters of the wait.
            for n in 1..=3u32 {
                if self.age == HATCH_TICKS * n / 4 {
                    out.push(Effect::Crack(n as u8));
                }
            }
            // Simple, cheap particles: a few every half second, more in the last 3 seconds.
            let last = self.age + 60 >= HATCH_TICKS;
            let every = if last { 5 } else { 10 };
            if self.age.is_multiple_of(every) {
                out.push(Effect::Particles {
                    particle: if last { "minecraft:flame" } else { "minecraft:portal" },
                    count: if last { 6 } else { 4 },
                    spread: 0.3,
                });
            }
            out
        }
    }
}

pub mod flight {
    //! Riding: where the rider looks, sinking, and the fireball.

    /// The unit vector a yaw and pitch (degrees, Minecraft's: yaw 0 looks south, +z; pitch
    /// positive looks down) point along.
    pub fn look(yaw: f32, pitch: f32) -> [f64; 3] {
        let (y, p) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
        [-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos()]
    }

    /// Blocks per tick a sneaking rider's dragon gains downwards, and the fastest it sinks.
    pub const SINK: f64 = 0.06;
    pub const SINK_MAX: f64 = 0.6;

    /// The dragon's vertical speed after a tick of the rider holding Sneak in the air.
    pub fn sink(vy: f64) -> f64 {
        (vy - SINK).max(-SINK_MAX)
    }

    /// A push forward each tick while the rider holds the joystick forward: the happy ghast the
    /// dragon is made from is slow, a dragon is not. Blocks per tick.
    pub const BOOST: f64 = 0.035;
    /// No boost past this horizontal speed (blocks per tick: about 16 blocks a second).
    pub const BOOST_MAX: f64 = 0.8;

    /// The horizontal push for a rider pushing `forward` (-1 to 1) and `strafe` while facing
    /// `yaw`, given the dragon's horizontal speed now.
    pub fn boost(yaw: f32, forward: f32, strafe: f32, velocity: [f64; 3]) -> [f64; 3] {
        let speed = velocity[0].hypot(velocity[2]);
        if speed >= BOOST_MAX || (forward <= 0.0 && strafe == 0.0) {
            return [0.0; 3];
        }
        let f = look(yaw, 0.0);
        // Left of the look (strafe is positive to the left, as vanilla's xxa).
        let l = [f[2], 0.0, -f[0]];
        let (fw, st) = (f64::from(forward.max(0.0)), f64::from(strafe) * 0.5);
        [(f[0] * fw + l[0] * st) * BOOST, 0.0, (f[2] * fw + l[2] * st) * BOOST]
    }

    /// Ticks between two fireballs.
    pub const FIRE_COOLDOWN: u32 = 10;
    /// Blocks a tick a fireball starts with.
    pub const FIRE_SPEED: f64 = 1.4;
    /// The farthest a player may be from the dragon they fire from (they ride on its back, 4
    /// blocks up).
    pub const FIRE_REACH: f64 = 8.0;

    /// Where the fireball starts and how it moves, for a dragon standing at `feet` (its
    /// position) and a rider looking along `yaw` and `pitch`. `adult_height` is its box's height:
    /// the ball starts ahead of the head, out of the dragon's box, so it doesn't hit its own.
    pub fn fireball(feet: [f64; 3], adult_height: f64, yaw: f32, pitch: f32) -> ([f64; 3], [f64; 3]) {
        let d = look(yaw, pitch);
        let head = [feet[0], feet[1] + adult_height * 0.85, feet[2]];
        let start = [head[0] + d[0] * 3.5, head[1] + d[1] * 3.5, head[2] + d[2] * 3.5];
        let motion = [d[0] * FIRE_SPEED, d[1] * FIRE_SPEED, d[2] * FIRE_SPEED];
        (start, motion)
    }
}

pub mod net {
    //! The fire request: the dragon's id and where the rider looks, 12 bytes.

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Fire {
        pub dragon: u32,
        pub yaw: f32,
        pub pitch: f32,
    }

    impl Fire {
        pub fn encode(&self) -> Vec<u8> {
            let mut out = Vec::with_capacity(12);
            out.extend_from_slice(&self.dragon.to_le_bytes());
            out.extend_from_slice(&self.yaw.to_le_bytes());
            out.extend_from_slice(&self.pitch.to_le_bytes());
            out
        }

        /// A client's bytes are a player's input: anything but 12 bytes of finite angles is
        /// refused.
        pub fn decode(data: &[u8]) -> Option<Self> {
            let data: &[u8; 12] = data.try_into().ok()?;
            let word = |i: usize| [data[i], data[i + 1], data[i + 2], data[i + 3]];
            let fire = Self {
                dragon: u32::from_le_bytes(word(0)),
                yaw: f32::from_le_bytes(word(4)),
                pitch: f32::from_le_bytes(word(8)),
            };
            (fire.yaw.is_finite() && fire.pitch.is_finite() && fire.pitch.abs() <= 90.0).then_some(fire)
        }
    }
}

pub mod model {
    //! The dragon's model, made of boxes, as a mob model's cubes are: no texture of its own (it
    //! tints one plain vanilla sprite), so it costs no GPU memory and suits light phones. The
    //! boxes are in texels (16 a block) from the mob's feet, +z the way it faces, +x its left,
    //! +y up. The grown dragon fills the happy ghast's 4 x 4 x 4 box (x and z -32..32, y 0..64),
    //! its hitbox; the wings and tail tip reach past it, as a Java mod's wings do past theirs.

    /// The sprite every box is drawn with, tinted: a plain white texture from the game's own
    /// atlas. A resource pack may replace `TEXTURE` with a scale texture of its own (16x16
    /// keeps within any phone's limits).
    pub const TEXTURE: &str = "minecraft:block/white_concrete";
    /// The same sprite's other name in the atlas, tried when the first is unknown.
    pub const TEXTURE_FALLBACK: &str = "block/white_concrete";

    /// How much smaller the young dragon is than the grown one (the ghastling's box is about
    /// 1 block against 4).
    pub const YOUNG_SCALE: f32 = 0.24;

    pub const SCALES: u32 = 0x9A2A1F;
    pub const BELLY: u32 = 0xE0B070;
    pub const WING: u32 = 0x6E1A14;
    pub const HORN: u32 = 0xEDE3C8;
    pub const EYE: u32 = 0xFFD23F;
    pub const SPIKE: u32 = 0x3B0E0A;

    /// One turn applied to a box: about `axis`, `degrees`, through `pivot` (texels).
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Turn {
        pub axis: [f32; 3],
        pub degrees: f32,
        pub pivot: [f32; 3],
    }

    /// One box of the posed model: its corners (texels), its colour, and the turns that pose
    /// it, outermost first.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Part {
        pub from: [f32; 3],
        pub to: [f32; 3],
        pub tint: u32,
        pub turns: Vec<Turn>,
    }

    /// What the frame says of the mob (the glue copies it from `NativeMobRender`).
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Frame {
        /// Ticks lived plus the partial tick.
        pub age: f32,
        pub walk_position: f32,
        pub walk_speed: f32,
        /// The head's turn from the body and its pitch, degrees.
        pub head_yaw: f32,
        pub pitch: f32,
        pub on_ground: bool,
        pub hurt: bool,
    }

    const X: [f32; 3] = [1.0, 0.0, 0.0];
    const Y: [f32; 3] = [0.0, 1.0, 0.0];
    const Z: [f32; 3] = [0.0, 0.0, 1.0];

    fn turn(axis: [f32; 3], degrees: f32, pivot: [f32; 3]) -> Turn {
        Turn { axis, degrees, pivot }
    }

    fn part(from: [f32; 3], to: [f32; 3], tint: u32, turns: Vec<Turn>) -> Part {
        Part { from, to, tint, turns }
    }

    /// The wings' angle up from flat, degrees: beating while it flies, folded up on the ground,
    /// with a slow breath either way.
    pub fn wing_angle(f: &Frame) -> f32 {
        if f.on_ground {
            62.0 + (f.age * 0.08).sin() * 3.0
        } else {
            (f.age * 0.45).sin() * 38.0 + 8.0
        }
    }

    /// A vanilla quadruped's leg swing, degrees.
    pub fn leg_swing(f: &Frame) -> f32 {
        ((f.walk_position * 0.6662).cos() * 1.4 * f.walk_speed).to_degrees()
    }

    /// The posed model for one frame, every box with its turns.
    pub fn pose(f: &Frame) -> Vec<Part> {
        let mut parts = Vec::with_capacity(32);

        // Legs: diagonal pairs swing together while walking; tucked back while flying.
        let swing = if f.on_ground { leg_swing(f) } else { 0.0 };
        let tuck = if f.on_ground { 0.0 } else { 35.0 };
        for (x0, z0, sign) in [
            (8.0, 10.0, 1.0),
            (-16.0, 10.0, -1.0),
            (8.0, -18.0, -1.0),
            (-16.0, -18.0, 1.0),
        ] {
            let hip = [x0 + 4.0, 32.0, z0 + 4.0];
            let turns = vec![turn(X, swing * sign + tuck, hip)];
            parts.push(part([x0, 0.0, z0], [x0 + 8.0, 32.0, z0 + 8.0], SCALES, turns.clone()));
            // A pale claw at the foot's front.
            parts.push(part([x0 + 1.0, 0.0, z0 + 8.0], [x0 + 7.0, 2.0, z0 + 10.0], HORN, turns));
        }

        // Body, belly and the spikes along the back.
        parts.push(part([-16.0, 28.0, -24.0], [16.0, 56.0, 22.0], SCALES, Vec::new()));
        parts.push(part([-12.0, 27.0, -20.0], [12.0, 28.0, 18.0], BELLY, Vec::new()));
        for z in [-18.0, -8.0, 2.0, 12.0] {
            parts.push(part([-1.5, 56.0, z], [1.5, 60.0, z + 4.0], SPIKE, Vec::new()));
        }

        // Neck and head: the head follows the rider's look (head_yaw, pitch), gently.
        let neck = vec![turn(X, -20.0, [0.0, 48.0, 20.0])];
        parts.push(part([-6.0, 44.0, 18.0], [6.0, 58.0, 32.0], SCALES, neck.clone()));
        let mut head = neck;
        head.push(turn(Y, f.head_yaw.clamp(-45.0, 45.0), [0.0, 58.0, 30.0]));
        head.push(turn(X, f.pitch.clamp(-30.0, 30.0) * 0.5, [0.0, 58.0, 30.0]));
        parts.push(part([-8.0, 52.0, 28.0], [8.0, 66.0, 44.0], SCALES, head.clone()));
        parts.push(part([-5.0, 52.0, 44.0], [5.0, 60.0, 54.0], SCALES, head.clone()));
        parts.push(part([-4.0, 50.0, 44.0], [4.0, 52.0, 53.0], BELLY, head.clone()));
        parts.push(part([7.5, 60.0, 38.0], [8.5, 62.0, 41.0], EYE, head.clone()));
        parts.push(part([-8.5, 60.0, 38.0], [-7.5, 62.0, 41.0], EYE, head.clone()));
        for x in [3.0, -5.0] {
            let mut horn = head.clone();
            horn.push(turn(X, -35.0, [x + 1.0, 66.0, 31.0]));
            parts.push(part([x, 66.0, 30.0], [x + 2.0, 75.0, 32.0], HORN, horn));
        }

        // Tail: three pieces, swaying more towards the tip.
        let sway = (f.age * 0.1).sin() * 10.0;
        let mut tail = vec![turn(Y, sway, [0.0, 44.0, -24.0])];
        parts.push(part([-6.0, 38.0, -40.0], [6.0, 50.0, -24.0], SCALES, tail.clone()));
        tail.push(turn(Y, sway * 0.8, [0.0, 44.0, -40.0]));
        parts.push(part([-4.0, 40.0, -54.0], [4.0, 48.0, -40.0], SCALES, tail.clone()));
        tail.push(turn(Y, sway * 0.6, [0.0, 44.0, -54.0]));
        parts.push(part([-2.0, 42.0, -64.0], [2.0, 46.0, -54.0], SCALES, tail.clone()));
        parts.push(part([-0.5, 46.0, -62.0], [0.5, 50.0, -56.0], SPIKE, tail));

        // Wings: a bone along the front and a thin membrane, hinged at the shoulders.
        let wing = wing_angle(f);
        let left = vec![turn(Z, -wing, [16.0, 54.0, 0.0])];
        parts.push(part([16.0, 54.0, 12.0], [58.0, 57.0, 15.0], SCALES, left.clone()));
        parts.push(part([16.0, 54.5, -18.0], [56.0, 55.5, 12.0], WING, left));
        let right = vec![turn(Z, wing, [-16.0, 54.0, 0.0])];
        parts.push(part([-58.0, 54.0, 12.0], [-16.0, 57.0, 15.0], SCALES, right.clone()));
        parts.push(part([-56.0, 54.5, -18.0], [-16.0, 55.5, 12.0], WING, right));

        if f.hurt {
            for p in &mut parts {
                p.tint = hurt_tint(p.tint);
            }
        }
        parts
    }

    /// The red flash of a hit, as vanilla's overlay: halfway to pure red.
    pub fn hurt_tint(tint: u32) -> u32 {
        let r = (((tint >> 16) & 255) + 255) / 2;
        let g = ((tint >> 8) & 255) / 2;
        let b = (tint & 255) / 2;
        (r.min(255) << 16) | (g << 8) | b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_egg_cracks_three_times_then_hatches_after_twenty_seconds() {
        let mut egg = egg::Egg::new("minecraft:overworld", [0, 64, 0]);
        let mut cracks = Vec::new();
        let mut hatched_at = None;
        for tick in 1..=egg::HATCH_TICKS {
            for e in egg.step() {
                match e {
                    egg::Effect::Crack(n) => cracks.push((n, tick)),
                    egg::Effect::Hatch => hatched_at = Some(tick),
                    egg::Effect::Particles { .. } => {}
                }
            }
        }
        assert_eq!(cracks, vec![(1, 100), (2, 200), (3, 300)]);
        assert_eq!(hatched_at, Some(20 * 20));
    }

    #[test]
    fn looking_south_and_down_points_along_plus_z_and_minus_y() {
        let south = flight::look(0.0, 0.0);
        assert!((south[2] - 1.0).abs() < 1e-9 && south[0].abs() < 1e-9);
        let east = flight::look(-90.0, 0.0);
        assert!((east[0] - 1.0).abs() < 1e-9);
        let down = flight::look(0.0, 90.0);
        assert!((down[1] + 1.0).abs() < 1e-9);
    }

    #[test]
    fn sinking_speeds_up_to_a_limit() {
        let mut vy = 0.0;
        for _ in 0..100 {
            vy = flight::sink(vy);
        }
        assert_eq!(vy, -flight::SINK_MAX);
    }

    #[test]
    fn no_boost_backwards_or_past_the_top_speed() {
        assert_eq!(flight::boost(0.0, -1.0, 0.0, [0.0; 3]), [0.0; 3]);
        assert_eq!(flight::boost(0.0, 1.0, 0.0, [0.0, 0.0, 0.9]), [0.0; 3]);
        let push = flight::boost(0.0, 1.0, 0.0, [0.0; 3]);
        assert!(push[2] > 0.0 && push[0].abs() < 1e-9);
    }

    #[test]
    fn the_fireball_starts_out_of_the_dragons_box() {
        let feet = [10.0, 70.0, 10.0];
        let (start, motion) = flight::fireball(feet, 4.0, 0.0, 0.0);
        // The box reaches 2 blocks from the centre; the ball starts 3.5 ahead.
        assert!(start[2] - feet[2] > 2.0);
        assert!(motion[2] > 1.0);
    }

    #[test]
    fn fire_requests_round_trip_and_refuse_junk() {
        let fire = net::Fire {
            dragon: 42,
            yaw: 12.5,
            pitch: -30.0,
        };
        assert_eq!(net::Fire::decode(&fire.encode()), Some(fire));
        assert_eq!(net::Fire::decode(&[1, 2, 3]), None);
        let bad = net::Fire {
            dragon: 1,
            yaw: f32::NAN,
            pitch: 0.0,
        };
        assert_eq!(net::Fire::decode(&bad.encode()), None);
    }

    #[test]
    fn the_body_and_legs_stay_inside_the_hitbox() {
        // Everything but the wings, horns and tail tip, unposed, keeps to the 4-block box
        // (64 texels: x and z -32..32, y 0..64) the game collides with.
        let frame = model::Frame {
            on_ground: true,
            ..Default::default()
        };
        let parts = model::pose(&frame);
        let body: Vec<_> = parts
            .iter()
            .filter(|p| p.tint != model::WING && p.tint != model::HORN && p.turns.is_empty())
            .collect();
        assert!(!body.is_empty());
        for p in body {
            for i in [0, 2] {
                assert!(p.from[i] >= -32.0 && p.to[i] <= 32.0, "{p:?}");
            }
            assert!(p.from[1] >= 0.0 && p.to[1] <= 64.0, "{p:?}");
        }
    }

    #[test]
    fn wings_beat_in_the_air_and_fold_on_the_ground() {
        let ground = model::Frame {
            on_ground: true,
            ..Default::default()
        };
        assert!(model::wing_angle(&ground) > 55.0);
        let angles: Vec<f32> = (0..20)
            .map(|t| {
                model::wing_angle(&model::Frame {
                    age: t as f32,
                    ..Default::default()
                })
            })
            .collect();
        let (lo, hi) = angles
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(hi - lo > 50.0, "the wings beat: {lo}..{hi}");
    }

    #[test]
    fn a_hit_turns_the_dragon_red() {
        let t = model::hurt_tint(0x000000);
        assert!(t >> 16 > 100 && (t & 0xFFFF) == 0);
    }

    #[test]
    fn meat_and_fish_feed_it_and_other_things_do_not() {
        assert!(is_dragon_food("minecraft:cooked_beef"));
        assert!(is_dragon_food("minecraft:salmon"));
        assert!(!is_dragon_food("minecraft:snowball"));
    }
}
