//! A Visão Térmica no cliente (`LaserCliente`, `FaiscaParticula`): segurar a tecla B carrega os
//! olhos (brilho e som de carga) e liga dois feixes de calor que saem dos olhos, tremendo, com o
//! núcleo branco, o meio vermelho e a névoa larga. No ponto tocado: o brilho do impacto, faíscas
//! que quicam, fumaça, o bloco em brasa, as marcas de queimado nas faces e o som de fritura.
use crate::comum::*;
use crate::rede::{LaserCorte, LaserEstado, LaserPedido};
use mod_api::{BlockFace, BlockState, ClientHost, ClipBlock, HostBlockStates, ClipFluid, ClipOutcome, CollisionContext, Identifier, SoundPlay, SoundRef, SoundSource};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

const ALCANCE: f64 = 64.0;
const TEX_FEIXE: &str = "hand_of_god:textures/entity/laser_feixe.png";
const TEX_BRILHO: &str = "hand_of_god:textures/entity/laser_brilho.png";
const TEX_BRASA: &str = "hand_of_god:textures/entity/laser_brasa.png";
const TEX_QUEIMADO: &str = "hand_of_god:textures/entity/laser_queimado.png";
/// `LaserCliente.VIDA_MARCA_NS`.
const VIDA_MARCA: f32 = 20.0;

struct Olhos {
    inicio: Instant,
    ligado_em: Option<Instant>,
    fim: Option<Instant>,
    carga: f32,
    ligado: bool,
    som: Option<SoundRef>,
    fritura: Option<SoundRef>,
    fritura_vol: f32,
    impacto: Option<V3>,
    bloco: Option<[i32; 3]>,
    estado_bloco: Option<BlockState>,
    ticks_no_bloco: i32,
    dureza: f32,
}

struct Quente {
    estado: BlockState,
    calor: f32,
    calor_ant: f32,
    tocado: u64,
}

struct Marca {
    pos: [i32; 3],
    face: BlockFace,
    u: f32,
    v: f32,
    tam: f32,
    giro: f32,
    quando: Instant,
}

/// `FaiscaParticula`: cai, quica no chão e esfria do amarelo ao laranja.
struct Faisca {
    pos: V3,
    ant: V3,
    vel: V3,
    idade: i32,
    vida: i32,
    tam: f32,
    tam0: f32,
    quente: f32,
}

#[derive(Default)]
struct Estado {
    olhos: HashMap<i32, Olhos>,
    quentes: HashMap<[i32; 3], Quente>,
    marcas: Vec<Marca>,
    faiscas: Vec<Faisca>,
    escondidas: HashMap<i32, Instant>,
    pedindo: bool,
    esperar_soltar: bool,
    ticks: u64,
    rnd: u64,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| Mutex::new(Estado { rnd: 0x9E37_79B9_7F4A_7C15, ..Default::default() }));

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

impl Estado {
    fn f(&mut self) -> f64 {
        self.rnd ^= self.rnd << 13;
        self.rnd ^= self.rnd >> 7;
        self.rnd ^= self.rnd << 17;
        (self.rnd >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uma normal aproximada (soma de uniformes) para os desvios das faíscas.
    fn g(&mut self) -> f64 {
        (self.f() + self.f() + self.f() + self.f() - 2.0) * 1.2
    }

    /// `LaserCliente.faisca`.
    fn faisca(&mut self, c: V3, v: V3) {
        if self.faiscas.len() >= 1500 {
            return;
        }
        let vida = 6 + (self.f() * 12.0) as i32;
        let tam = 0.025 + self.f() as f32 * 0.035;
        let quente = 0.6 + self.f() as f32 * 0.4;
        self.faiscas.push(Faisca { pos: c, ant: c, vel: v, idade: 0, vida, tam, tam0: tam, quente });
    }
}

fn id(s: &str) -> Identifier {
    Identifier::parse(s).expect("id")
}

/// Algum feixe por perto (para gravar a pose dos mobs, que o corte captura).
pub fn ativo() -> bool {
    !estado().olhos.is_empty()
}

pub fn escondida(entidade: i32) -> bool {
    estado().escondidas.contains_key(&entidade)
}

fn tocar(host: &dyn ClientHost, nome: &str, pos: V3, vol: f32, tom: f32) -> Option<SoundRef> {
    let mut s = SoundPlay::at(&format!("hand_of_god:{nome}"), SoundSource::Players, pos).with_volume(vol).with_pitch(tom.clamp(0.5, 2.0));
    s.source = SoundSource::Players;
    host.play_local_sound(&s, 0)
}

static CHAVES: LazyLock<Mutex<HashMap<String, mod_api::ParticleKey>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// As partículas do Minecraft que o laser usa (fumaça e cinza).
pub fn registrar_particulas(r: &mut dyn mod_api::Registrar) {
    let mut c = CHAVES.lock().unwrap_or_else(|e| e.into_inner());
    for nome in ["minecraft:smoke", "minecraft:large_smoke", "minecraft:white_ash", "minecraft:end_rod", "minecraft:reverse_portal", "minecraft:electric_spark"] {
        c.insert(nome.to_string(), r.particle_key(nome));
    }
}

/// Uma partícula do Minecraft (fumaça, cinza) pelo nome.
pub fn particula_vanilla(host: &mut dyn ClientHost, nome: &str, p: V3, v: V3) {
    let k = CHAVES.lock().unwrap_or_else(|e| e.into_inner()).get(nome).copied();
    if let Some(k) = k {
        let _ = host.add_particle(&mod_api::ParticleOptions::simple(k), p, v);
    }
}

fn pode_usar(host: &dyn ClientHost) -> bool {
    host.camera_entity().is_some()
        && !crate::visual::ceu_ocupado()
        && !crate::tk::ocupado()
        && !crate::cliente::gesto_ativo()
}

fn pedir(host: &mut dyn ClientHost, acao: u8) {
    if let Some(c) = crate::rede::canais() {
        let _ = c.laser_pedido.send(host, &LaserPedido { acao });
    }
}

fn face_normal(f: BlockFace) -> [f64; 3] {
    match f {
        BlockFace::Down => [0.0, -1.0, 0.0],
        BlockFace::Up => [0.0, 1.0, 0.0],
        BlockFace::North => [0.0, 0.0, -1.0],
        BlockFace::South => [0.0, 0.0, 1.0],
        BlockFace::West => [-1.0, 0.0, 0.0],
        _ => [1.0, 0.0, 0.0],
    }
}

fn eixo(f: BlockFace) -> usize {
    match f {
        BlockFace::West | BlockFace::East => 0,
        BlockFace::Down | BlockFace::Up => 1,
        _ => 2,
    }
}

fn positiva(f: BlockFace) -> bool {
    matches!(f, BlockFace::Up | BlockFace::South | BlockFace::East)
}

/// `LaserCliente.uvNaFace`.
fn uv_na_face(b: [i32; 3], f: BlockFace, p: V3) -> [f32; 2] {
    let l = [(p[0] - b[0] as f64) as f32, (p[1] - b[1] as f64) as f32, (p[2] - b[2] as f64) as f32];
    match eixo(f) {
        0 => [l[2], l[1]],
        1 => [l[0], l[2]],
        _ => [l[0], l[1]],
    }
}

/// O fim do feixe: o bloco na frente (o ponto e a normal da face) ou o fim do alcance.
fn alvo_do(host: &dyn ClientHost, e: mod_api::EntityRef, de: V3, dir: V3) -> (V3, Option<([i32; 3], BlockFace)>) {
    let fim = add(de, mul(dir, ALCANCE));
    let Some(level) = e.level(host) else { return (fim, None) };
    match level.clip(host, de, fim, ClipBlock::Outline, ClipFluid::None, CollisionContext::Entity(e)) {
        Ok(ClipOutcome::Hit(h)) if !h.miss => (h.location, Some((h.block, h.face))),
        _ => (fim, None),
    }
}

/// O tick: a tecla, os impactos, os blocos em brasa, as marcas, as faíscas e as metades.
pub fn tick(host: &mut dyn ClientHost, tecla: bool) {
    let (pedindo, esperar) = {
        let mut e = estado();
        e.ticks += 1;
        if !tecla {
            e.esperar_soltar = false;
        }
        (e.pedindo, e.esperar_soltar)
    };
    if tecla && !pedindo && !esperar && pode_usar(host) {
        pedir(host, 0);
        estado().pedindo = true;
    } else if !tecla && pedindo {
        pedir(host, 1);
        estado().pedindo = false;
    }
    let ids: Vec<i32> = estado().olhos.keys().copied().collect();
    for j in ids {
        let (fim, inicio, ligado) = {
            let e = estado();
            let Some(o) = e.olhos.get(&j) else { continue };
            (o.fim, o.inicio, o.ligado)
        };
        let ent = host.entity(j.max(0) as u32);
        if fim.is_some_and(|f| f.elapsed().as_secs_f32() > 0.4) || (ent.is_none() && inicio.elapsed().as_secs_f32() > 2.0) {
            let o = estado().olhos.remove(&j);
            if let Some(o) = o {
                parar_sons(host, &o);
            }
            continue;
        }
        match ent {
            Some(ent) if ligado && fim.is_none() => tick_impacto(host, j, ent),
            _ => {
                let fr = estado().olhos.get_mut(&j).and_then(|o| o.fritura.take());
                if let Some(s) = fr {
                    s.fade(host, 0.0, 4);
                }
            }
        }
    }
    // Os blocos em brasa esfriam; as marcas e as faíscas envelhecem.
    let level = host.camera().and_then(|c| host.level(&c.dimension));
    {
        let mut e = estado();
        let agora_t = e.ticks;
        let posicoes: Vec<[i32; 3]> = e.quentes.keys().copied().collect();
        for pos in posicoes {
            let q = e.quentes.get_mut(&pos).expect("quente");
            q.calor_ant = q.calor;
            if q.tocado != agora_t {
                let t = crate::laser::tempo_quebra(host, q.estado, false);
                q.calor -= 0.03 / t.max(0.05);
            }
            let mesmo = level.and_then(|l| l.block_state(host, pos)) == Some(q.estado);
            if q.calor <= 0.0 || !mesmo {
                e.quentes.remove(&pos);
            }
        }
        if agora_t % 5 == 0 {
            e.marcas.retain(|m| {
                m.quando.elapsed().as_secs_f32() <= VIDA_MARCA
                    && level.and_then(|l| l.block_state(host, m.pos)).is_some_and(|s| !host.block_states().is_air(s).unwrap_or(true))
            });
        }
        let mut faiscas = std::mem::take(&mut e.faiscas);
        faiscas.retain_mut(|f| {
            f.ant = f.pos;
            f.idade += 1;
            if f.idade >= f.vida {
                return false;
            }
            f.vel[1] -= 0.04 * 0.9;
            let caixa = [f.pos[0] - 0.05, f.pos[1] - 0.05, f.pos[2] - 0.05, f.pos[0] + 0.05, f.pos[1] + 0.05, f.pos[2] + 0.05];
            let anda = crate::pedacos::mover(host, level, caixa, f.vel);
            let no_chao = (anda[1] - f.vel[1]).abs() > 1e-5 && f.vel[1] < 0.0;
            f.pos = add(f.pos, anda);
            f.vel = mul(f.vel, 0.94);
            if no_chao {
                f.vel[1] = -f.vel[1] * 0.35;
                f.vel[0] *= 0.6;
                f.vel[2] *= 0.6;
            }
            let p = f.idade as f32 / f.vida as f32;
            f.tam = f.tam0 * (1.0 - 0.6 * p);
            true
        });
        e.faiscas = faiscas;
        e.escondidas.retain(|_, t| t.elapsed().as_secs_f32() < 3.0);
    }
    crate::metades::tick(host);
}

/// `LaserCliente.tickImpacto`: onde o feixe deste jogador bate neste tick.
fn tick_impacto(host: &mut dyn ClientHost, j: i32, ent: mod_api::EntityRef) {
    let (Some(olho), Some(dir)) = (ent.eye_position(host), ent.view_vector(host)) else { return };
    let (ponto, bateu) = alvo_do(host, ent, olho, dir);
    let level = ent.level(host);
    // O bloco que o feixe vinha esquentando sumiu: o estalo, faíscas e fumaça.
    let quebrou = {
        let e = estado();
        e.olhos.get(&j).and_then(|o| {
            let b = o.bloco?;
            o.estado_bloco?;
            let ar = level.and_then(|l| l.block_state(host, b)).is_none_or(|s| host.block_states().is_air(s).unwrap_or(true));
            (ar && o.ticks_no_bloco >= 1).then_some((b, o.dureza))
        })
    };
    if let Some((b, dureza)) = quebrou {
        let c = [b[0] as f64 + 0.5, b[1] as f64 + 0.5, b[2] as f64 + 0.5];
        let vol = 0.6 + 0.5 * (dureza / 1.5).clamp(0.0, 1.0);
        let tom = 0.9 + estado().f() as f32 * 0.2;
        tocar(host, "laser_estalo", c, vol, tom);
        let mut fumos = Vec::new();
        {
            let mut e = estado();
            for _ in 0..10 {
                let v = [e.g() * 0.12, (e.g() + 0.5) * 0.12, e.g() * 0.12];
                e.faisca(c, v);
            }
            for _ in 0..4 {
                fumos.push([c[0] + e.g() * 0.2, c[1], c[2] + e.g() * 0.2]);
            }
            if let Some(o) = e.olhos.get_mut(&j) {
                o.bloco = None;
                o.estado_bloco = None;
                o.ticks_no_bloco = 0;
            }
        }
        for p in fumos {
            particula_vanilla(host, "minecraft:large_smoke", p, [0.0, 0.03, 0.0]);
        }
    }
    let Some((bp, face)) = bateu else {
        let fr = {
            let mut e = estado();
            e.olhos.get_mut(&j).and_then(|o| {
                o.impacto = Some(ponto);
                o.bloco = None;
                o.estado_bloco = None;
                o.ticks_no_bloco = 0;
                o.fritura_vol = 0.0;
                o.fritura
            })
        };
        if let Some(s) = fr {
            s.fade(host, 0.01, 3);
        }
        return;
    };
    let Some(s) = level.and_then(|l| l.block_state(host, bp)) else { return };
    let inflamavel = level.is_some_and(|l| l.fire_odds(host, bp, s, mod_api::Direction::Up).is_ok_and(|(a, b)| a > 0 || b > 0));
    let t = crate::laser::tempo_quebra(host, s, inflamavel);
    let n = face_normal(face);
    let c = add(ponto, mul(n, 0.04));
    let mut fumos = Vec::new();
    let fritura = {
        let mut e = estado();
        let ticks = e.ticks;
        if t > 0.0 {
            let q = e.quentes.entry(bp).or_insert(Quente { estado: s, calor: 0.0, calor_ant: 0.0, tocado: ticks });
            if q.estado != s {
                q.estado = s;
                q.calor = 0.0;
            }
            q.calor = (q.calor + 0.05 / t).min(1.0);
            q.tocado = ticks;
        }
        let duro = if t < 0.0 { 1.2 } else { (t / 1.2).clamp(0.15, 1.2) };
        let nf = 1 + (duro * 3.0 + e.f() as f32) as i32;
        for _ in 0..nf {
            let k = 0.06 + e.f() * 0.12;
            let v = [n[0] * k + e.g() * 0.07, n[1] * k + e.f() * 0.08, n[2] * k + e.g() * 0.07];
            e.faisca(c, v);
        }
        if ticks % 2 == 0 {
            fumos.push(("minecraft:smoke", c, [n[0] * 0.02, 0.03, n[2] * 0.02]));
        }
        if inflamavel && e.f() < 0.3 {
            fumos.push(("minecraft:large_smoke", c, [0.0, 0.02, 0.0]));
        }
        if t > 0.0 {
            // `LaserCliente.marcar`: uma marca nova, ou a mesma renovada.
            let uv = uv_na_face(bp, face, ponto);
            let agora = Instant::now();
            let mut achou = false;
            for m in e.marcas.iter_mut().rev().take(40) {
                if m.face == face && m.pos == bp && (m.u - uv[0]).abs() < 0.12 && (m.v - uv[1]).abs() < 0.12 {
                    m.quando = agora;
                    achou = true;
                    break;
                }
            }
            if !achou {
                if e.marcas.len() > 600 {
                    e.marcas.remove(0);
                }
                let (tam, giro) = (0.26 + e.f() as f32 * 0.1, e.f() as f32 * std::f32::consts::TAU);
                e.marcas.push(Marca { pos: bp, face, u: uv[0], v: uv[1], tam, giro, quando: agora });
            }
        }
        let Some(o) = e.olhos.get_mut(&j) else { return };
        o.impacto = Some(ponto);
        if o.bloco == Some(bp) && o.estado_bloco == Some(s) {
            o.ticks_no_bloco += 1;
        } else {
            o.bloco = Some(bp);
            o.estado_bloco = Some(s);
            o.ticks_no_bloco = 1;
        }
        o.dureza = t;
        o.fritura_vol = 0.35 + 0.65 * ((if t < 0.0 { 4.0 } else { t }) / 1.5).clamp(0.0, 1.0);
        (o.fritura, o.fritura_vol)
    };
    for (tipo, p, v) in fumos {
        particula_vanilla(host, tipo, p, v);
    }
    // `SomFritura`: o chiado no ponto do impacto, mais alto nos blocos duros.
    match fritura.0 {
        Some(s) if s.state(host).is_some_and(|st| st != mod_api::SoundState::Stopped) => {
            s.move_to(host, c);
            s.fade(host, fritura.1, 2);
        }
        _ => {
            let mut sp = SoundPlay::at("hand_of_god:laser_fritura", SoundSource::Players, c).with_volume(fritura.1);
            sp.looping = true;
            let novo = host.play_local_sound(&sp, 0);
            if let Some(o) = estado().olhos.get_mut(&j) {
                o.fritura = novo;
            }
        }
    }
}

fn parar_sons(host: &dyn ClientHost, o: &Olhos) {
    if let Some(s) = o.som {
        s.fade(host, 0.0, 4);
    }
    if let Some(s) = o.fritura {
        s.fade(host, 0.0, 3);
    }
}

/// `LaserCliente.estado`.
pub fn estado_pacote(host: &mut dyn ClientHost, m: LaserEstado) {
    let eu = host.camera_entity().is_some_and(|e| e.id() as i32 == m.jogador);
    let ent = host.entity(m.jogador.max(0) as u32);
    match m.estado {
        0 => {
            let velho = estado().olhos.remove(&m.jogador);
            if let Some(o) = velho {
                parar_sons(host, &o);
            }
            estado().olhos.insert(
                m.jogador,
                Olhos {
                    inicio: Instant::now(),
                    ligado_em: None,
                    fim: None,
                    carga: m.valor.max(0.05),
                    ligado: false,
                    som: None,
                    fritura: None,
                    fritura_vol: 0.0,
                    impacto: None,
                    bloco: None,
                    estado_bloco: None,
                    ticks_no_bloco: 0,
                    dureza: 0.0,
                },
            );
            if let Some(e) = ent {
                if eu {
                    let s = SoundPlay::ui("hand_of_god:laser_carga").with_volume(0.9);
                    let _ = host.play_local_sound(&s, 0);
                } else if let Some(p) = e.eye_position(host) {
                    tocar(host, "laser_carga", p, 0.9, 1.0);
                }
            }
        }
        1 => {
            let mut som = None;
            if let Some(e) = ent {
                let mut s = if eu {
                    SoundPlay::ui("hand_of_god:laser_feixe")
                } else {
                    SoundPlay::at("hand_of_god:laser_feixe", SoundSource::Players, e.eye_position(host).unwrap_or([0.0; 3]))
                }
                .with_volume(0.9);
                s.looping = true;
                som = host.play_local_sound(&s, 0);
            }
            let mut e = estado();
            let o = e.olhos.entry(m.jogador).or_insert(Olhos {
                inicio: Instant::now(),
                ligado_em: None,
                fim: None,
                carga: 0.3,
                ligado: false,
                som: None,
                fritura: None,
                fritura_vol: 0.0,
                impacto: None,
                bloco: None,
                estado_bloco: None,
                ticks_no_bloco: 0,
                dureza: 0.0,
            });
            o.ligado = true;
            o.ligado_em = Some(Instant::now());
            o.som = som;
        }
        2 => {
            let parar = {
                let mut e = estado();
                let mut p = None;
                if let Some(o) = e.olhos.get_mut(&m.jogador)
                    && o.fim.is_none()
                {
                    o.fim = Some(Instant::now());
                    p = Some((o.som.take(), o.fritura.take()));
                }
                if eu {
                    e.pedindo = false;
                    e.esperar_soltar = crate::cliente::tecla_laser(host);
                }
                p
            };
            if let Some((a, b)) = parar {
                if let Some(s) = a {
                    s.fade(host, 0.0, 4);
                }
                if let Some(s) = b {
                    s.fade(host, 0.0, 3);
                }
            }
        }
        3 => {
            let o = {
                let mut e = estado();
                if eu {
                    e.pedindo = false;
                    e.esperar_soltar = true;
                }
                e.olhos.remove(&m.jogador)
            };
            if let Some(o) = o {
                parar_sons(host, &o);
            }
        }
        _ => {}
    }
}

/// `LaserCliente.corte`: o som, as metades e as faíscas no plano do corte.
pub fn corte(host: &mut dyn ClientHost, m: LaserCorte) {
    let tom = 0.92 + estado().f() as f32 * 0.16;
    tocar(host, "laser_corte", m.ponto, 1.0, tom);
    let Some(ent) = host.entity(m.entidade.max(0) as u32) else { return };
    let bb = ent.bounding_box(host);
    if crate::metades::criar(host, m.entidade, m.ponto, m.normal, m.varredura)
        && let Some(b) = bb
    {
        let mut fumos = Vec::new();
        {
            let mut e = estado();
            for k in 0..14 {
                let mut p = [
                    b[0][0] + (b[1][0] - b[0][0]) * e.f(),
                    b[0][1] + (b[1][1] - b[0][1]) * e.f(),
                    b[0][2] + (b[1][2] - b[0][2]) * e.f(),
                ];
                let d = (p[0] - m.ponto[0]) * m.normal[0] + (p[1] - m.ponto[1]) * m.normal[1] + (p[2] - m.ponto[2]) * m.normal[2];
                p = sub(p, mul(m.normal, d));
                let v = [e.g() * 0.06, 0.04 + e.f() * 0.08, e.g() * 0.06];
                e.faisca(p, v);
                if k % 3 == 0 {
                    fumos.push(p);
                }
            }
        }
        for p in fumos {
            particula_vanilla(host, "minecraft:smoke", p, [0.0, 0.03, 0.0]);
        }
    }
    estado().escondidas.insert(m.entidade, Instant::now());
}

pub fn limpar(host: &dyn ClientHost) {
    let olhos: Vec<Olhos> = estado().olhos.drain().map(|(_, o)| o).collect();
    for o in &olhos {
        parar_sons(host, o);
    }
    let mut e = estado();
    e.quentes.clear();
    e.marcas.clear();
    e.faiscas.clear();
    e.escondidas.clear();
    e.pedindo = false;
    e.esperar_soltar = false;
    drop(e);
    crate::metades::limpar();
}

// ---- O desenho (`LaserCliente.desenhar`) ---------------------------------------------------

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn rel(p: V3, cam: V3) -> [f32; 3] {
    [(p[0] - cam[0]) as f32, (p[1] - cam[1]) as f32, (p[2] - cam[2]) as f32]
}

fn cruz(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norma(v: V3) -> V3 {
    let l = len(v);
    if l < 1e-12 { v } else { mul(v, 1.0 / l) }
}

/// `LaserCliente.fita`: o feixe como uma tira virada para a câmera, que nasce fina no olho,
/// treme e corre (a textura desliza).
#[allow(clippy::too_many_arguments)]
fn fita(out: &mut Vec<u8>, cam: V3, a: V3, b: V3, largura: f32, ini: f32, cor: [f32; 3], esc_v: f32, des_v: f32, tempo: f32, semente: i32, tremor: f32) {
    let d = sub(b, a);
    let comp = len(d);
    if comp < 0.001 || largura <= 0.0 {
        return;
    }
    let segs = ((comp * 1.5) as i32 + 8).clamp(10, 64) as usize;
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let t = (i as f64 / segs as f64).powf(1.7);
        let dist = t * comp;
        let p = add(a, mul(d, t));
        let mut lado = cruz(d, sub(p, cam));
        if ponto3(lado, lado) < 1e-10 {
            lado = cruz(d, [0.0, 1.0, 0.0]);
        }
        let lado = norma(lado);
        let ond = ((dist * 2.3 + (tempo * 29.0) as f64 + semente as f64) as f32).sin() as f64 * 0.6
            + ((dist * 5.1 - (tempo * 41.0) as f64 + (semente * 3) as f64) as f32).sin() as f64 * 0.4;
        let amp = tremor as f64 * (1.0 + dist * 0.04) * (dist / 1.5).min(1.0) * (1.0 - t * t);
        let cresce = (dist / ini as f64).clamp(0.0, 1.0) as f32;
        let w = largura * (0.12 + 0.88 * cresce * cresce * (3.0 - 2.0 * cresce));
        let v = (dist * esc_v as f64 + des_v as f64) as f32;
        pts.push((add(p, mul(lado, ond * amp)), lado, w, v));
    }
    let c = [byte(cor[0]), byte(cor[1]), byte(cor[2]), 255];
    for i in 0..segs {
        let (p0, l0, w0, v0) = pts[i];
        let (p1, l1, w1, v1) = pts[i + 1];
        crate::tkv::vertice(out, rel(add(p0, mul(l0, -w0 as f64 * 0.5)), cam), [0.0, v0], c);
        crate::tkv::vertice(out, rel(add(p0, mul(l0, w0 as f64 * 0.5)), cam), [1.0, v0], c);
        crate::tkv::vertice(out, rel(add(p1, mul(l1, w1 as f64 * 0.5)), cam), [1.0, v1], c);
        crate::tkv::vertice(out, rel(add(p1, mul(l1, -w1 as f64 * 0.5)), cam), [0.0, v1], c);
    }
}

fn ponto3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `LaserCliente.olhosModelo`: os olhos na cabeça do modelo (terceira pessoa).
fn olhos_modelo(host: &dyn ClientHost, e: mod_api::EntityRef) -> Option<[V3; 2]> {
    let base = e.position(host)?;
    let olho = e.eye_position(host)?;
    let r = e.rotation(host)?;
    let (yaw, pitch) = (r[0].to_radians() as f64, r[1].to_radians() as f64);
    let pescoco = olho[1] - base[1] - 0.205;
    let frente = [-yaw.sin(), 0.0, yaw.cos()];
    let direita = [-yaw.cos(), 0.0, -yaw.sin()];
    Some(std::array::from_fn(|k| {
        let lx = if k == 0 { 0.088 } else { -0.088 };
        let (ly, lz) = (0.205, 0.255);
        let y2 = ly * pitch.cos() - lz * pitch.sin();
        let z2 = ly * pitch.sin() + lz * pitch.cos();
        add(add(add(base, [0.0, pescoco + y2, 0.0]), mul(direita, lx)), mul(frente, z2))
    }))
}

/// `LaserCliente.caixaBrilho`: o bloco em brasa.
fn caixa_brilho(out: &mut Vec<u8>, cam: V3, p: [i32; 3], cor: [f32; 3], tempo: f32) {
    let e = 0.004;
    let x0 = (p[0] as f64 - cam[0]) as f32 - e;
    let y0 = (p[1] as f64 - cam[1]) as f32 - e;
    let z0 = (p[2] as f64 - cam[2]) as f32 - e;
    let (x1, y1, z1) = (x0 + 1.0 + 2.0 * e, y0 + 1.0 + 2.0 * e, z0 + 1.0 + 2.0 * e);
    let o = tempo * 0.05;
    let faces = [
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
        [[x0, y0, z0], [x0, y1, z0], [x1, y1, z0], [x1, y0, z0]],
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
    ];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let c = [byte(cor[0]), byte(cor[1]), byte(cor[2]), 255];
    for f in faces {
        for i in 0..4 {
            crate::tkv::vertice(out, f[i], [uvs[i][0] + o, uvs[i][1] - o], c);
        }
    }
}

/// `LaserCliente.marcaQuad`: a marca de queimado colada na face (girada, recortada na face).
fn marca_quad(out: &mut Vec<u8>, cam: V3, m: &Marca, afasta: f32, cor: [f32; 4], esc: f32) {
    let t = m.tam * esc;
    let (u0, u1) = ((m.u - t).max(0.0), (m.u + t).min(1.0));
    let (v0, v1) = ((m.v - t).max(0.0), (m.v + t).min(1.0));
    if u1 - u0 < 0.01 || v1 - v0 < 0.01 {
        return;
    }
    let cs = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    let pos = positiva(m.face);
    let (cg, sg) = (m.giro.cos(), m.giro.sin());
    let c = [byte(cor[0]), byte(cor[1]), byte(cor[2]), byte(cor[3])];
    for i in 0..4 {
        let k = cs[if pos { i } else { 3 - i }];
        let off = if pos { 1.0 + afasta } else { -afasta };
        let l = match eixo(m.face) {
            0 => [off, k[1], k[0]],
            1 => [k[0], off, k[1]],
            _ => [k[0], k[1], off],
        };
        let du = (k[0] - m.u) / (2.0 * t);
        let dv = (k[1] - m.v) / (2.0 * t);
        let tu = 0.5 + du * cg - dv * sg;
        let tv = 0.5 + du * sg + dv * cg;
        let w = [m.pos[0] as f64 + l[0] as f64, m.pos[1] as f64 + l[1] as f64, m.pos[2] as f64 + l[2] as f64];
        crate::tkv::vertice(out, rel(w, cam), [tu, tv], c);
    }
}

pub fn desenhar(host: &dyn ClientHost, view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let cam = view.camera_position();
    let parcial = view.partial_tick;
    let tempo = crate::efeitos::tempo() as f32;
    let le = view.camera_left();
    let up = view.camera_up();
    let esquerda = [le[0] as f64, le[1] as f64, le[2] as f64];
    let cima = [up[0] as f64, up[1] as f64, up[2] as f64];
    let frente = cruz(esquerda, cima);
    let eu = host.camera_entity();
    let primeira_pessoa = eu.and_then(|e| e.eye_position(host)).is_some_and(|o| dist(o, cam) < 0.35);
    let mut queimado = Vec::new();
    let mut brilho = Vec::new();
    let mut brasa = Vec::new();
    let mut feixe = Vec::new();
    let mut pontos: Vec<([f64; 3], f32, [f32; 4])> = Vec::new();
    {
        let e = estado();
        // As marcas de queimado e o brilho delas logo depois.
        for m in &e.marcas {
            let idade = m.quando.elapsed().as_secs_f32();
            let a = if idade < 6.0 { 0.92 } else { 0.92 * (1.0 - (idade - 6.0) / 14.0).max(0.0) };
            if a > 0.01 {
                marca_quad(&mut queimado, cam, m, 0.004, [1.0, 1.0, 1.0, a], 1.0);
            }
            if idade <= 2.5 {
                let c = crate::metades::incandescente(0.75 * (-idade / 0.7).exp());
                marca_quad(&mut brilho, cam, m, 0.006, [c[0], c[1], c[2], 1.0], 0.7);
            }
        }
        // Os blocos em brasa.
        for (pos, q) in &e.quentes {
            let k = q.calor_ant + (q.calor - q.calor_ant) * parcial;
            if k <= 0.02 {
                continue;
            }
            let c = crate::metades::incandescente(0.2 + 0.45 * k);
            let i = 0.8 * k.powf(1.3) * (0.85 + 0.15 * (tempo * 23.0 + pos[0] as f32).sin());
            caixa_brilho(&mut brasa, cam, *pos, [c[0] * i, c[1] * i, c[2] * i], tempo);
        }
        // As faíscas.
        for f in &e.faiscas {
            let p = f.idade as f32 / f.vida as f32;
            let w = [
                f.ant[0] + (f.pos[0] - f.ant[0]) * parcial as f64,
                f.ant[1] + (f.pos[1] - f.ant[1]) * parcial as f64,
                f.ant[2] + (f.pos[2] - f.ant[2]) * parcial as f64,
            ];
            let t = (f.quente * (1.0 - p)).clamp(0.0, 1.0);
            let tam = f.tam * (dist(w, cam) / 4.0).clamp(0.1, 1.0) as f32;
            pontos.push((w, tam, [1.0, 0.42 + 0.5 * t, 0.08 + 0.62 * t * t, 1.0 - p * p]));
        }
        // Os feixes, os olhos e o impacto.
        for (j, o) in &e.olhos {
            let Some(ent) = host.entity((*j).max(0) as u32) else { continue };
            let primeira = primeira_pessoa && eu == Some(ent);
            let tc = o.inicio.elapsed().as_secs_f32();
            let mut olhos = (tc / o.carga.max(0.05)).min(1.0);
            let mut forca = o.ligado_em.map_or(0.0, |l| (l.elapsed().as_secs_f32() / 0.06).min(1.0));
            if let Some(f) = o.fim {
                let tf = f.elapsed().as_secs_f32();
                forca *= (1.0 - tf / 0.12).max(0.0);
                olhos *= (1.0 - tf / 0.35).max(0.0);
            }
            if olhos <= 0.005 && forca <= 0.005 {
                continue;
            }
            let de: [V3; 2] = if primeira {
                std::array::from_fn(|k| {
                    let s = if k == 0 { 1.0 } else { -1.0 };
                    add(add(add(cam, mul(frente, 0.22)), mul(cima, -0.115)), mul(esquerda, 0.085 * s))
                })
            } else {
                let Some(m) = olhos_modelo(host, ent) else { continue };
                m
            };
            let mut ate = None;
            if forca > 0.0
                && let Some(dir) = ent.view_vector(host)
            {
                let origem = if primeira { cam } else { ent.eye_position(host).unwrap_or(cam) };
                ate = Some(alvo_do(host, ent, origem, dir));
            }
            if let Some((b, _)) = ate {
                for k in 0..2 {
                    let a = de[k];
                    let fl = 0.9 + 0.1 * (tempo * 47.0 + k as f32 * 2.0).sin() + 0.06 * (tempo * 113.0 + k as f32).sin();
                    let s = forca;
                    let ini = if primeira { 0.12 } else { 0.35 };
                    let sd = (k * 7) as i32;
                    fita(&mut feixe, cam, a, b, 0.36 * s, ini, [0.12 * fl, 0.014, 0.004], 0.6, -tempo * 3.1, tempo, sd + 1, 0.02);
                    fita(&mut feixe, cam, a, b, 0.11 * s * fl, ini, [1.0, 0.07, 0.02], 0.9, -tempo * 9.0, tempo, sd + 2, 0.007);
                    let w = 0.032 * s * (0.85 + 0.3 * (tempo * 71.0 + k as f32 * 3.0).sin());
                    fita(&mut feixe, cam, a, b, w, ini, [1.0, 0.93, 0.82], 1.6, -tempo * 14.0, tempo, sd + 3, 0.002);
                }
            }
            let ol = olhos * (0.85 + 0.15 * (tempo * 31.0).sin());
            let dirf = [-le[0], -le[1], -le[2]];
            for a in de {
                let tam = if primeira { 0.018 } else { 0.07 };
                let p = rel(a, cam);
                crate::tkv::brilho_tela(&mut brilho, p, tam * (1.0 + 0.5 * forca), [ol, 0.38 * ol, 0.1 * ol], dirf, up);
                crate::tkv::brilho_tela(&mut brilho, p, tam * 0.4, [ol, 0.9 * ol, 0.7 * ol], dirf, up);
            }
            if let Some((b, Some((_, face)))) = ate
                && forca > 0.0
            {
                let c = rel(add(b, mul(face_normal(face), 0.03)), cam);
                let pul = 0.85 + 0.15 * (tempo * 37.0).sin() + 0.08 * (tempo * 91.0).sin();
                let s = forca;
                crate::tkv::brilho_tela(&mut brilho, c, 0.9 * pul, [0.5 * s, 0.1 * s, 0.02 * s], dirf, up);
                crate::tkv::brilho_tela(&mut brilho, c, 0.38 * pul, [s, 0.5 * s, 0.12 * s], dirf, up);
                crate::tkv::brilho_tela(&mut brilho, c, 0.13 * pul, [s, 0.95 * s, 0.85 * s], dirf, up);
            }
        }
    }
    crate::tkv::translucido(draw, &id(TEX_QUEIMADO), &queimado);
    crate::tkv::aditivo(draw, &id(TEX_BRASA), &brasa);
    crate::metades::desenhar(view, draw);
    crate::tkv::aditivo(draw, &id(TEX_FEIXE), &feixe);
    crate::tkv::aditivo(draw, &id(TEX_BRILHO), &brilho);
    crate::tkv::billboards(view, draw, &pontos);
}
