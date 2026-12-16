// Starling Dragons: the game side. Compiled into Starling's `game` module (`crate::game::starling_dragons`),
// so it reaches the game's own state the way the game's files do. The decisions that don't need the game
// (the egg's countdown, flight math, the model) live in the mod's crate, `starling_dragons_engine`.
//
// Two halves, as every native mod that changes the world:
// - the server half (the single player server thread, a LAN host, a dedicated server): the egg block, the
//   countdown, hatching, growing up, the harness, and the fireballs;
// - the client half (the window): the dragon's model, the fire key, sinking with Sneak and the speed boost
//   while riding.
// They talk over one mod message channel (`starling_dragons:fire`).
use super::Game;
use super::native_block_entity_draw::{BlockEntityDraw, CubeFace};
use super::native_hooks::NativeMod;
use super::native_mob_draw::NativeMobRender;
use super::native_mobs::NativeSpawn;
use horizon_client::items::ItemStack;
use horizon_client::mobs::{Mob, Species};
use starling_dragons_engine::{self as engine, egg, flight, model, net};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub(super) const VERSION: &str = "0.1.0";

// ---- shared ------------------------------------------------------------------------------------------------

/// Whether `m` is one of our dragons: a happy ghast with the dragons' name. The name is saved with the mob
/// and sent to every client, so both halves tell dragons apart without a list of their own.
fn is_dragon(m: &Mob) -> bool {
    m.species() == Species::HappyGhast && m.custom_name.as_deref() == Some(engine::DRAGON_NAME)
}

// ---- the server half ---------------------------------------------------------------------------------------

/// The server half's state. A `Mutex`, not a thread local: player hooks and level ticks run on the server's
/// thread, but a dedicated server and the single player server thread are different threads of one process.
struct Server {
    /// Eggs counting down, in every dimension.
    eggs: Vec<egg::Egg>,
    /// Fire requests heard from clients, for the next tick of their dimension: (player, dragon).
    fire: Vec<(u128, u32)>,
    /// Hearts to show where a young dragon was fed: (dimension, position).
    fed: Vec<(String, [f64; 3])>,
    /// The tick each player last breathed fire, by the level tick counter below.
    last_fire: BTreeMap<u128, u64>,
    ticks: u64,
}

static SERVER: Mutex<Server> = Mutex::new(Server {
    eggs: Vec::new(),
    fire: Vec::new(),
    fed: Vec::new(),
    last_fire: BTreeMap::new(),
    ticks: 0,
});

fn server() -> std::sync::MutexGuard<'static, Server> {
    SERVER.lock().unwrap_or_else(|e| e.into_inner())
}

/// `native_blocks`: the egg, declared in code (no content file needed). It copies the vanilla dragon egg's
/// look, shape and sounds; `item: true` gives it a block item, listed in the creative inventory's search tab
/// (and in the mod's own tab when its content pack is on).
pub(super) fn blocks(blocks: &mut Vec<horizon_mods::content::Block>) {
    blocks.push(horizon_mods::content::Block {
        id: engine::EGG_ID.to_owned(),
        template: "minecraft:dragon_egg".to_owned(),
        properties: horizon_mods::content::BlockProperties {
            hardness: Some(0.5),
            light: Some(3),
            ..Default::default()
        },
        item: true,
        ..Default::default()
    });
}

fn track_egg(server: &mut Server, dimension: &str, pos: [i32; 3]) {
    if !server.eggs.iter().any(|e| e.pos == pos && e.dimension == dimension) {
        server.eggs.push(egg::Egg::new(dimension, pos));
    }
}

/// `native_place_block`: a player placed the egg, so its countdown starts.
pub(super) fn placed(game: &mut Game<'_>, stack: &ItemStack, pos: [i32; 3]) {
    if &*stack.item == engine::EGG_ID {
        track_egg(&mut server(), game.dim.id(), pos);
    }
}

/// `native_right_click_block`: tapping the egg doesn't teleport it away (the vanilla dragon egg's
/// behaviour), and starts an egg that isn't counting down yet (one placed before the world was last closed).
pub(super) fn right_click(game: &mut Game<'_>, pos: [i32; 3], canceled: &mut bool) {
    if game.native_block(pos) == engine::EGG_ID {
        *canceled = true;
        track_egg(&mut server(), game.dim.id(), pos);
    }
}

/// `native_left_click_block`: in survival the egg can't be hit away either (it hatches by itself). Creative
/// players still break it at once.
pub(super) fn left_click(game: &mut Game<'_>, pos: [i32; 3], canceled: &mut bool) {
    let creative = game.native_acting_player().is_some_and(|p| p.game_mode == 1);
    if !creative && game.native_block(pos) == engine::EGG_ID {
        *canceled = true;
        track_egg(&mut server(), game.dim.id(), pos);
    }
}

/// `native_interact_entity`: meat or fish grows a young dragon up at once.
pub(super) fn interact(game: &mut Game<'_>, entity: i32, stack: Option<&ItemStack>, claimed: &mut bool) {
    let Some(stack) = stack.filter(|s| engine::is_dragon_food(&s.item)) else {
        return;
    };
    let Ok(id) = u32::try_from(entity) else { return };
    let Some(m) = game.mobs.iter_mut().find(|m| m.id == id && !m.removed) else {
        return;
    };
    if !is_dragon(m) || !m.is_baby() {
        return;
    }
    horizon_client::mobs::finalize::set_age(m, 0);
    let at = [m.position.x, m.position.y + 1.0, m.position.z];
    let item = stack.item.to_string();
    game.native_take_items(&item, 1);
    server().fed.push((game.dim.id().to_owned(), at));
    *claimed = true;
}

/// `native_net_from_client`: a rider asked for fire. What a client sends is a player's input: the request
/// is checked in the level's tick (a grown dragon, near the player, not too often).
pub(super) fn from_client(player: u128, channel: &str, data: &[u8]) {
    if channel != engine::FIRE_CHANNEL {
        return;
    }
    if let Some(fire) = net::Fire::decode(data) {
        let mut s = server();
        if s.fire.len() < 64 {
            s.fire.push((player, fire.dragon));
        }
    }
}

/// Runs a command as the server's console in `dimension`, quietly.
fn command(game: &mut Game<'_>, dimension: &str, line: &str) {
    game.native_run_command(&format!("execute in {dimension} run {line}"));
}

fn particles(game: &mut Game<'_>, dimension: &str, particle: &str, at: [f64; 3], spread: f32, count: u32) {
    let [x, y, z] = at;
    command(
        game,
        dimension,
        &format!("particle {particle} {x:.2} {y:.2} {z:.2} {spread} {spread} {spread} 0.02 {count}"),
    );
}

fn sound(game: &mut Game<'_>, dimension: &str, sound: &str, at: [f64; 3], pitch: f32) {
    let [x, y, z] = at;
    command(
        game,
        dimension,
        &format!("playsound {sound} block @a {x:.2} {y:.2} {z:.2} 1 {pitch}"),
    );
}

/// `native_level_tick_post`: the server half's work in the level just ticked (its mobs are in place).
pub(super) fn level_tick(game: &mut Game<'_>, dimension: &str) {
    if game.native_window() {
        return;
    }
    // The eggs of this dimension, a tick older.
    let (mut effects, fed, fire, now) = {
        let mut s = server();
        s.ticks += 1;
        let mut effects = Vec::new();
        for e in s.eggs.iter_mut().filter(|e| e.dimension == dimension) {
            effects.push((e.pos, e.step()));
        }
        s.eggs.retain(|e| e.dimension != dimension || e.age < egg::HATCH_TICKS);
        let fed = take_where(&mut s.fed, |f| f.0 == dimension);
        let fire = std::mem::take(&mut s.fire);
        (effects, fed, fire, s.ticks)
    };
    for (pos, list) in effects.drain(..) {
        let center = [
            f64::from(pos[0]) + 0.5,
            f64::from(pos[1]) + 0.5,
            f64::from(pos[2]) + 0.5,
        ];
        for effect in list {
            match effect {
                egg::Effect::Particles {
                    particle,
                    count,
                    spread,
                } => {
                    particles(game, dimension, particle, center, spread, count);
                }
                egg::Effect::Crack(n) => {
                    sound(
                        game,
                        dimension,
                        "minecraft:block.sniffer_egg.crack",
                        center,
                        0.8 + 0.1 * f32::from(n),
                    );
                    particles(game, dimension, "minecraft:poof", center, 0.25, 3 + u32::from(n) * 2);
                }
                egg::Effect::Hatch => hatch(game, dimension, pos, center),
            }
        }
    }
    for (_, at) in fed {
        particles(game, dimension, "minecraft:heart", at, 0.5, 5);
        sound(game, dimension, "minecraft:entity.generic.eat", at, 1.0);
    }
    // Requests for another dimension wait for its tick.
    let mut later = Vec::new();
    for (player, dragon) in fire {
        if !breathe_fire(game, dimension, player, dragon, now) {
            later.push((player, dragon));
        }
    }
    if !later.is_empty() {
        let mut s = server();
        // Dropped once stale: a request whose dimension never ticks (the player left) would wait forever.
        later.truncate(16);
        s.fire.extend(later);
    }
    // Once a second: grown dragons wear a harness, so they can be ridden, and show their name only when
    // looked at.
    if now.is_multiple_of(20) {
        for m in game.mobs.iter_mut().filter(|m| is_dragon(m) && !m.removed) {
            m.name_visible = false;
            if !m.is_baby() && m.extra.head.is_none() {
                m.extra.head = Some(engine::HARNESS.into());
            }
        }
    }
}

fn take_where<T>(list: &mut Vec<T>, keep_out: impl Fn(&T) -> bool) -> Vec<T> {
    let (out, rest): (Vec<T>, Vec<T>) = std::mem::take(list).into_iter().partition(|t| keep_out(t));
    *list = rest;
    out
}

/// The egg breaks and a young dragon comes out, born tame (nobody needs to tame it). An egg that is gone
/// (broken, pushed by a piston, its chunk unloaded) hatches nothing.
fn hatch(game: &mut Game<'_>, dimension: &str, pos: [i32; 3], center: [f64; 3]) {
    if game.native_block(pos) != engine::EGG_ID {
        return;
    }
    let [x, y, z] = pos;
    command(game, dimension, &format!("setblock {x} {y} {z} minecraft:air"));
    sound(game, dimension, "minecraft:block.sniffer_egg.hatch", center, 1.0);
    particles(game, dimension, "minecraft:explosion", center, 0.1, 1);
    particles(game, dimension, "minecraft:flame", center, 0.4, 12);
    let options = NativeSpawn {
        name: Some(engine::DRAGON_NAME.to_owned()),
        ..Default::default()
    };
    let feet = [center[0], f64::from(y), center[2]];
    let Some(id) = game.native_spawn_mob(dimension, engine::BASE_MOB, feet, &options) else {
        return;
    };
    if let Some(m) = game.mobs.iter_mut().find(|m| m.id == id) {
        // Young for two minutes (vanilla's `Age` counts up to 0), as `DriedGhastBlock` sets a ghastling's.
        horizon_client::mobs::finalize::set_age(m, -egg::YOUNG_TICKS);
        m.name_visible = false;
        m.persistent = true;
    }
}

/// A fireball from the dragon `dragon`, which `player` rides, along the player's look. False when the request
/// is for another dimension's tick.
fn breathe_fire(game: &mut Game<'_>, dimension: &str, player: u128, dragon: u32, now: u64) -> bool {
    let Some(p) = game.native_server_players().into_iter().find(|p| p.uuid == player) else {
        return true;
    };
    if p.dimension != dimension {
        return false;
    }
    let Some(m) = game.mobs.iter().find(|m| m.id == dragon && !m.removed) else {
        return true;
    };
    if !is_dragon(m) || m.is_baby() {
        return true;
    }
    let feet = [m.position.x, m.position.y, m.position.z];
    let d = [
        p.position[0] - feet[0],
        p.position[1] - feet[1],
        p.position[2] - feet[2],
    ];
    if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > flight::FIRE_REACH {
        return true;
    }
    {
        let mut s = server();
        let last = s.last_fire.get(&player).copied();
        if last.is_some_and(|t| now < t + u64::from(flight::FIRE_COOLDOWN)) {
            return true;
        }
        s.last_fire.insert(player, now);
    }
    let height = f64::from(m.height());
    let (start, motion) = flight::fireball(feet, height, p.yaw, p.pitch);
    let [x, y, z] = start;
    let [mx, my, mz] = motion;
    command(
        game,
        dimension,
        &format!(
            "summon minecraft:small_fireball {x:.3} {y:.3} {z:.3} {{Motion:[{mx:.4}d,{my:.4}d,{mz:.4}d],acceleration_power:0.1d}}"
        ),
    );
    particles(game, dimension, "minecraft:flame", start, 0.3, 10);
    sound(game, dimension, "minecraft:entity.blaze.shoot", start, 0.7);
    true
}

// ---- the client half ---------------------------------------------------------------------------------------

/// The fire key went down since the last tick.
static FIRE_PRESSED: AtomicBool = AtomicBool::new(false);
/// The rider holds Sneak in the air this tick: the dragon sinks instead of letting them off.
static SINKING: AtomicBool = AtomicBool::new(false);
/// The rider's joystick this tick (forward, strafe), for the boost.
static STICK: Mutex<(f32, f32)> = Mutex::new((0.0, 0.0));
/// Which of the model's two sprite names the atlas knows: 0 not tried yet, 1 the first, 2 the fallback.
static SPRITE: AtomicU8 = AtomicU8::new(0);

thread_local! {
    /// Ticks until the client may ask for fire again.
    static COOLDOWN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The dragon this window's player rides, if any.
fn ridden_dragon<'a>(game: &'a Game<'_>) -> Option<&'a Mob> {
    let id = game.riding?;
    game.mobs.iter().find(|m| m.id == id && is_dragon(m))
}

/// `native_mods`: the mod's row in Options > Mods, with its key (rebind it there; on a touch screen, give
/// a custom button of the control editor the same key).
pub(super) fn mods(mods: &mut Vec<NativeMod>) {
    mods.push(NativeMod {
        id: engine::MOD_ID.to_owned(),
        title: format!("Starling Dragons {VERSION}"),
        description: "Ovo de dragão, dragão montável que voa e solta bolas de fogo.".to_owned(),
        keys: vec![[
            engine::FIRE_KEY.to_owned(),
            "Soprar fogo (dragão)".to_owned(),
            engine::FIRE_KEY_DEFAULT.to_owned(),
        ]],
    });
}

/// `native_key`: the fire key, while playing.
pub(super) fn key(game: &mut Game<'_>, key: &str, pressed: bool) {
    if !pressed || game.screen != super::Screen::Playing || !game.native_on(engine::MOD_ID) {
        return;
    }
    if game.native_mod_key(engine::MOD_ID, engine::FIRE_KEY, engine::FIRE_KEY_DEFAULT) == key {
        FIRE_PRESSED.store(true, Ordering::Relaxed);
    }
}

/// `native_movement_input`: Sneak on a dragon in the air sinks it instead of getting off (it lets the
/// rider off once the dragon stands on the ground, as vanilla's Sneak does). Jump already makes it climb.
pub(super) fn movement(game: &Game<'_>, forward: f32, strafe: f32, sneak: &mut bool) {
    let Some(dragon) = ridden_dragon(game) else {
        SINKING.store(false, Ordering::Relaxed);
        return;
    };
    *STICK.lock().unwrap_or_else(|e| e.into_inner()) = (forward, strafe);
    let sinking = *sneak && !dragon.on_ground;
    if sinking {
        *sneak = false;
    }
    SINKING.store(sinking, Ordering::Relaxed);
}

/// `native_tick`: the client half's tick: fire, sinking and the boost while riding.
pub(super) fn tick(game: &mut Game<'_>) {
    if !game.native_window() || !game.native_on(engine::MOD_ID) {
        return;
    }
    COOLDOWN.with(|c| c.set(c.get().saturating_sub(1)));
    let pressed = FIRE_PRESSED.swap(false, Ordering::Relaxed);
    let Some(id) = ridden_dragon(game).map(|m| m.id) else {
        return;
    };
    if pressed && COOLDOWN.with(|c| c.get()) == 0 {
        let fire = net::Fire {
            dragon: id,
            yaw: game.yaw,
            pitch: game.pitch,
        };
        if game
            .native_net_send_to_server(engine::FIRE_CHANNEL, &fire.encode())
            .is_ok()
        {
            COOLDOWN.with(|c| c.set(flight::FIRE_COOLDOWN));
        }
    }
    let (forward, strafe) = *STICK.lock().unwrap_or_else(|e| e.into_inner());
    let sinking = SINKING.load(Ordering::Relaxed);
    let yaw = game.yaw;
    // The rider's own client moves a ridden happy ghast (as vanilla's `isClientAuthoritative`), so the push
    // goes to this window's copy of it.
    if let Some(m) = game.mobs.iter_mut().find(|m| m.id == id) {
        if sinking {
            m.velocity.y = flight::sink(m.velocity.y);
        }
        let push = flight::boost(yaw, forward, strafe, [m.velocity.x, m.velocity.y, m.velocity.z]);
        m.velocity.x += push[0];
        m.velocity.z += push[2];
    }
}

/// `native_mob_submit`: our dragons are drawn with the mod's own boxes instead of the happy ghast's model.
pub(super) fn draw(game: &Game<'_>, mob: &NativeMobRender<'_>, draw: &mut BlockEntityDraw, drawn: &mut bool) {
    if mob.kind != engine::BASE_MOB || mob.custom_name != Some(engine::DRAGON_NAME) {
        return;
    }
    let frame = model::Frame {
        age: mob.age,
        walk_position: mob.walk_position,
        walk_speed: mob.walk_speed,
        head_yaw: mob.head_yaw,
        pitch: mob.pitch,
        on_ground: mob.on_ground,
        hurt: mob.hurt_time > 0,
    };
    let sprite = match SPRITE.load(Ordering::Relaxed) {
        2 => model::TEXTURE_FALLBACK,
        _ => model::TEXTURE,
    };
    draw.push();
    if mob.baby {
        draw.scale([model::YOUNG_SCALE; 3]);
    }
    let mut known = true;
    for part in model::pose(&frame) {
        draw.push();
        for t in &part.turns {
            draw.rotate_about(t.axis, t.degrees, t.pivot.map(|v| v / 16.0));
        }
        let face = || Some(CubeFace { sprite, uv: None });
        known &= game.native_draw_cube(
            draw,
            part.from,
            part.to,
            [face(), face(), face(), face(), face(), face()],
            part.tint,
        );
        draw.pop();
    }
    draw.pop();
    // The first frame finds which name the atlas uses for the sprite; a frame drawn with an unknown one
    // left its faces out, so the vanilla model draws instead until the next frame.
    match (SPRITE.load(Ordering::Relaxed), known) {
        (0 | 1, true) => SPRITE.store(1, Ordering::Relaxed),
        (0 | 1, false) => {
            SPRITE.store(2, Ordering::Relaxed);
            return;
        }
        _ => {}
    }
    *drawn = true;
}
