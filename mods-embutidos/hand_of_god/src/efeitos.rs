//! Os efeitos de tela e de mundo do impacto e do corpo na mão, como o jar os faz:
//! a onda de choque (`OndaChoque` + `onda.glsl`), os quadros invertidos, o clarão e a vinheta
//! (`QuadrosTela`), o anel da lente em volta do sol (`LenteSol` + `lente.glsl`), as partículas
//! do impacto (`EfeitosImpacto`) e as fitas das rachaduras e do rastro (`Fitas`).
//!
//! O jar desenha a onda e a lente numa passada de tela cheia que lê a imagem e a profundidade.
//! O Sunrise não deixa um mod ler a imagem da tela, então a onda vira malha no mundo (o anel
//! colado no chão, a poeira atrás dele e a cortina de poeira e calor em pé na frente), com as
//! mesmas contas do shader; só a refração (a imagem empurrada) fica de fora.
use crate::comum::*;
use mod_api::{ClientHost, Identifier, PipelineQuad, RenderPipelineRef, WorldDepth, WorldQuad};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Instant;

pub const PIPE_BRILHO: &str = "hand_of_god:brilho";
pub const PIPE_FITA: &str = "hand_of_god:fita";
pub const PIPE_INVERTER: &str = "hand_of_god:inverter";
/// `lente.fsh` do jar: a passada que redesenha a tela entortada pela lente e pela onda.
pub const PIPE_TELA: &str = "hand_of_god:tela";

/// Se a passada de tela entrou no quadro: com ela, a onda e o anel não se desenham como malha.
static TELA_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Se a passada de tela do fork entrou neste quadro.
pub fn tela_ativa() -> bool {
    tela_ok()
}

fn tela_ok() -> bool {
    TELA_OK.load(std::sync::atomic::Ordering::Relaxed)
}

/// `OndaChoque.DURACAO`.
const DURACAO_ONDA: f32 = 1.2;
/// `Config.LARGURA_ONDA`.
const LARGURA_ONDA: f32 = 0.16;
/// `Config.INTENSIDADE_ONDA` (o sol) e `LUA_INTENSIDADE_ONDA`.
const INTENSIDADE_ONDA: f32 = 1.0;
/// `Config.QUADROS_INVERTIDOS`.
const QUADROS_INVERTIDOS: u32 = 3;
/// `EfeitosImpacto.DURACAO`, em ticks.
const DURACAO_IMPACTO: u32 = 120;

struct Onda {
    c: [f64; 3],
    rc: f32,
    y_chao: f64,
    inicio: Instant,
    lua: bool,
    roxa: bool,
}

struct Ativo {
    c: [f64; 3],
    r: f32,
    lua: bool,
    t: u32,
}

#[derive(Default, Clone, Copy)]
struct Pipes {
    brilho: Option<RenderPipelineRef>,
    fita: Option<RenderPipelineRef>,
    inverter: Option<RenderPipelineRef>,
    tela: Option<RenderPipelineRef>,
}

struct Efeitos {
    onda: Option<Onda>,
    ativos: Vec<Ativo>,
    invertidos: u32,
    tinta: Option<[f32; 3]>,
    flash_inicio: Option<Instant>,
    flash_forca: f32,
    flash_cor: [f32; 3],
    flash_duracao: f32,
    vinheta_suave: f32,
    vinheta_t: Option<Instant>,
    pipes: Pipes,
    rnd: u64,
}

static EFEITOS: LazyLock<Mutex<Efeitos>> = LazyLock::new(|| {
    Mutex::new(Efeitos {
        onda: None,
        ativos: Vec::new(),
        invertidos: 0,
        tinta: None,
        flash_inicio: None,
        flash_forca: 0.0,
        flash_cor: [1.0, 0.86, 0.62],
        flash_duracao: 0.6,
        vinheta_suave: 0.0,
        vinheta_t: None,
        pipes: Pipes::default(),
        rnd: 0x2545_F491_4F6C_DD1D,
    })
});

fn efeitos() -> std::sync::MutexGuard<'static, Efeitos> {
    EFEITOS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `LenteSol.tempo`: segundos, para as rugas e o calor.
pub fn tempo() -> f64 {
    static INICIO: OnceLock<Instant> = OnceLock::new();
    INICIO.get_or_init(Instant::now).elapsed().as_secs_f64() % 1000.0
}

fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn byte(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u32
}

/// A cor do quad (opaca: a força vai no `uv.x` de cada canto, que o shader `cor` multiplica).
pub fn rgb(c: [f32; 3]) -> u32 {
    0xFF00_0000 | byte(c[0]) << 16 | byte(c[1]) << 8 | byte(c[2])
}

/// Um quad com a força (alfa) de cada canto: o shader `cor` faz `alfa = cor.a * uv.x`.
pub fn quad(p: [[f64; 3]; 4], a: [f32; 4], cor: [f32; 3]) -> PipelineQuad {
    PipelineQuad::new(p, [[a[0], 0.0], [a[1], 0.0], [a[2], 0.0], [a[3], 0.0]], rgb(cor))
}

// ---- Os pipelines ---------------------------------------------------------------------------

pub fn registrar_pipelines(event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    use mod_api::{BlendFactor, BlendFunction, PipelineBlend, RenderPipeline};
    let id = |s: &str| Identifier::parse(s).expect("id");
    let base = |nome: &str, blend: PipelineBlend, depth: WorldDepth| {
        RenderPipeline::new(id(nome), id("hand_of_god:core/cor"), blend, depth)
            .vertex_shader(id("minecraft:core/position_tex_color"))
            .optional()
    };
    // `SolRenderTypes.BRILHO_QUADS`: aditivo, sem escrever profundidade.
    event.register(base(PIPE_BRILHO, PipelineBlend::Additive, WorldDepth::Tested));
    // `SolRenderTypes.FITA`: translúcido.
    event.register(base(PIPE_FITA, PipelineBlend::Translucent, WorldDepth::Tested));
    // `QuadrosTela.telaCheia(ONE_MINUS_DST_COLOR, ZERO)` e a tinta `(DST_COLOR, ZERO)` juntas:
    // `(1 - destino) * tinta`.
    event.register(base(
        PIPE_INVERTER,
        PipelineBlend::Custom(BlendFunction::separate(
            BlendFactor::OneMinusDstColor,
            BlendFactor::Zero,
            BlendFactor::Zero,
            BlendFactor::One,
        )),
        WorldDepth::ThroughWalls,
    ));
    // A passada de tela: lê a cópia da cor do mundo e a profundidade, escreve a cor por cima.
    let mut cena = mod_api::Sampler::new(mod_api::SamplerFilter::Linear, mod_api::SamplerAddress::ClampToEdge);
    cena.max_lod = Some(0.0);
    let mut prof = mod_api::Sampler::new(mod_api::SamplerFilter::Nearest, mod_api::SamplerAddress::ClampToEdge);
    prof.max_lod = Some(0.0);
    event.register(
        RenderPipeline::new(id(PIPE_TELA), id("hand_of_god:core/tela"), PipelineBlend::Opaque, WorldDepth::ThroughWalls)
            .vertex_shader(id("hand_of_god:core/tela"))
            .topology(mod_api::PrimitiveTopology::Triangles)
            .sampler("SceneSampler", cena)
            .sampler("DepthSampler", prof)
            .uniform_buffer("HogTela", TAMANHO_TELA as u32)
            .optional(),
    );
}

const TAMANHO_TELA: usize = 6 * 16 + 64 + 7 * 16 + 64;

pub fn definir_pipelines(pega: impl Fn(&Identifier) -> Option<RenderPipelineRef>) {
    let pega = |id: &str| Identifier::parse(id).ok().and_then(|i| pega(&i));
    efeitos().pipes = Pipes {
        brilho: pega(PIPE_BRILHO),
        fita: pega(PIPE_FITA),
        inverter: pega(PIPE_INVERTER),
        tela: pega(PIPE_TELA),
    };
}

/// Desenha quads aditivos (`BRILHO_QUADS`); sem o pipeline, translúcidos comuns.
pub fn desenhar_brilho(draw: &mut dyn mod_api::WorldDrawContext, quads: &[PipelineQuad]) {
    if quads.is_empty() {
        return;
    }
    let p = efeitos().pipes.brilho;
    match p {
        Some(p) => {
            let _ = draw.pipeline_quads(p, quads);
        }
        None => sem_pipeline(draw, quads, 0.6),
    }
}

/// Desenha quads translúcidos com alfa por canto (`FITA`).
pub fn desenhar_fita(draw: &mut dyn mod_api::WorldDrawContext, quads: &[PipelineQuad]) {
    if quads.is_empty() {
        return;
    }
    let p = efeitos().pipes.fita;
    match p {
        Some(p) => {
            let _ = draw.pipeline_quads(p, quads);
        }
        None => sem_pipeline(draw, quads, 1.0),
    }
}

/// Sem os shaders do mod: quads lisos com o alfa médio dos cantos.
fn sem_pipeline(draw: &mut dyn mod_api::WorldDrawContext, quads: &[PipelineQuad], ganho: f32) {
    let lisos: Vec<WorldQuad> = quads
        .iter()
        .filter_map(|q| {
            let a = (q.uv.iter().map(|u| u[0]).sum::<f32>() / 4.0 * ganho).clamp(0.0, 1.0);
            (a > 0.004).then(|| WorldQuad::new(q.corners, byte(a) << 24 | (q.color & 0x00FF_FFFF), WorldDepth::Tested))
        })
        .collect();
    let _ = draw.quads(&lisos);
}

// ---- Fitas -----------------------------------------------------------------------------------

/// Um ponto de uma fita (`Fitas.Tira`): posição no mundo, largura, cor e alfa.
#[derive(Clone, Copy)]
pub struct Ponto {
    pub p: [f64; 3],
    pub w: f32,
    pub cor: [f32; 3],
    pub a: f32,
}

/// `Tira.escalada`: a mesma fita mais larga, mais fraca e puxada para uma cor (o brilho dela).
pub fn escalada(t: &[Ponto], largura: f32, alfa: f32, cor: [f32; 3], mistura: f32) -> Vec<Ponto> {
    t.iter()
        .map(|p| Ponto {
            p: p.p,
            w: p.w * largura,
            cor: [
                p.cor[0] + (cor[0] - p.cor[0]) * mistura,
                p.cor[1] + (cor[1] - p.cor[1]) * mistura,
                p.cor[2] + (cor[2] - p.cor[2]) * mistura,
            ],
            a: p.a * alfa,
        })
        .collect()
}

/// `Fitas.desenhar`: a fita como quads, deitada no chão ou de frente para a câmera.
pub fn fita(t: &[Ponto], cam: [f64; 3], deitada: bool, out: &mut Vec<PipelineQuad>) {
    let n = t.len();
    if n < 2 {
        return;
    }
    let lados: Vec<[f64; 3]> = (0..n)
        .map(|i| {
            let i0 = i.saturating_sub(1);
            let i1 = (i + 1).min(n - 1);
            let tg = sub(t[i1].p, t[i0].p);
            let c = if deitada {
                [-tg[2], 0.0, tg[0]]
            } else {
                let v = sub(cam, t[i].p);
                [tg[1] * v[2] - tg[2] * v[1], tg[2] * v[0] - tg[0] * v[2], tg[0] * v[1] - tg[1] * v[0]]
            };
            let l = len(c);
            if l < 1e-9 { [0.0; 3] } else { mul(c, t[i].w as f64 * 0.5 / l) }
        })
        .collect();
    for i in 0..n - 1 {
        let j = i + 1;
        let (ai, aj) = (t[i].a.clamp(0.0, 1.0), t[j].a.clamp(0.0, 1.0));
        if ai <= 0.002 && aj <= 0.002 {
            continue;
        }
        let cor = [
            (t[i].cor[0] + t[j].cor[0]) * 0.5,
            (t[i].cor[1] + t[j].cor[1]) * 0.5,
            (t[i].cor[2] + t[j].cor[2]) * 0.5,
        ];
        out.push(quad(
            [sub(t[i].p, lados[i]), add(t[i].p, lados[i]), add(t[j].p, lados[j]), sub(t[j].p, lados[j])],
            [ai, ai, aj, aj],
            cor,
        ));
    }
}

/// `Fitas.brilho`: um disco de frente para a câmera, aceso no meio e sumindo na borda.
pub fn brilho(c: [f64; 3], raio: f64, cor: [f32; 3], a: f32, dir: [f64; 3], cima: [f64; 3], out: &mut Vec<PipelineQuad>) {
    if a <= 0.0 || raio <= 0.0 {
        return;
    }
    let seg = 24;
    for i in 0..seg {
        let a0 = std::f64::consts::TAU * i as f64 / seg as f64;
        let a1 = std::f64::consts::TAU * (i + 1) as f64 / seg as f64;
        let p0 = add(c, mul(add(mul(dir, a0.cos()), mul(cima, a0.sin())), raio));
        let p1 = add(c, mul(add(mul(dir, a1.cos()), mul(cima, a1.sin())), raio));
        out.push(quad([c, c, p1, p0], [a, a, 0.0, 0.0], cor));
    }
}

/// Um anel de frente para a câmera entre `r0` e `r1`, com a força `a0` dentro e `a1` fora.
pub fn anel(c: [f64; 3], r0: f64, r1: f64, a0: f32, a1: f32, cor: [f32; 3], dir: [f64; 3], cima: [f64; 3], out: &mut Vec<PipelineQuad>) {
    if a0 <= 0.002 && a1 <= 0.002 {
        return;
    }
    let seg = 64;
    for i in 0..seg {
        let t0 = std::f64::consts::TAU * i as f64 / seg as f64;
        let t1 = std::f64::consts::TAU * (i + 1) as f64 / seg as f64;
        let u0 = add(mul(dir, t0.cos()), mul(cima, t0.sin()));
        let u1 = add(mul(dir, t1.cos()), mul(cima, t1.sin()));
        out.push(quad(
            [add(c, mul(u0, r0)), add(c, mul(u1, r0)), add(c, mul(u1, r1)), add(c, mul(u0, r1))],
            [a0, a0, a1, a1],
            cor,
        ));
    }
}

// ---- O impacto ------------------------------------------------------------------------------

/// `EfeitosImpacto.iniciar` (o que não é som nem tremor): os quadros invertidos e o clarão
/// (`QuadrosTela.impacto`), a onda de choque (`OndaChoque.iniciar`) e a explosão.
pub fn impacto(host: &mut dyn ClientHost, c: [f64; 3], raio: f32, lua: bool, roxa: bool, d: f64) {
    {
        let mut e = efeitos();
        // `QuadrosTela.impacto`.
        let forca = clamp(1.25 - d / (raio.max(4.0) as f64 * 10.0), 0.25, 1.0) as f32;
        e.flash_cor = cor_flash(lua, roxa);
        e.tinta = cor_inversao(lua, roxa);
        e.invertidos = QUADROS_INVERTIDOS;
        e.flash_forca = if crate::config::FLASH_IMPACTO { forca } else { 0.0 };
        e.flash_duracao = 0.6;
        e.flash_inicio = Some(Instant::now());
        // `OndaChoque.iniciar`: o chão é a mediana de oito alturas em volta da cratera.
        let rc = raio.max(2.0);
        let mut chao = c[1];
        let mut alturas = Vec::new();
        let colunas: Vec<(i32, i32)> = (0..8)
            .map(|i| {
                let a = std::f64::consts::TAU * i as f64 / 8.0;
                ((c[0] + a.cos() * raio as f64 * 1.5).floor() as i32, (c[2] + a.sin() * raio as f64 * 1.5).floor() as i32)
            })
            .collect();
        alturas_em(host, &colunas, &mut |_, y| alturas.push(y.map_or(c[1], |y| y as f64)));
        if alturas.len() == 8 {
            alturas.sort_by(|a, b| a.total_cmp(b));
            chao = (alturas[3] + alturas[4]) * 0.5;
            if (chao - c[1]).abs() > raio as f64 {
                chao = c[1];
            }
        }
        e.onda = Some(Onda { c, rc, y_chao: chao, inicio: Instant::now(), lua, roxa });
        e.ativos.push(Ativo { c, r: raio.max(2.0), lua, t: 0 });
    }
    explosao(host, c, raio.max(2.0), lua, roxa);
}

fn cor_flash(lua: bool, roxa: bool) -> [f32; 3] {
    match (lua, roxa) {
        (false, _) => [1.0, 0.86, 0.62],
        (true, true) => [0.8, 0.55, 1.0],
        (true, false) => [0.78, 0.88, 1.0],
    }
}

/// `CorpoCliente.corInversao`: o sol inverte puro; a lua puxa para o azul ou o roxo.
fn cor_inversao(lua: bool, roxa: bool) -> Option<[f32; 3]> {
    match (lua, roxa) {
        (false, _) => None,
        (true, true) => Some([0.85, 0.5, 1.0]),
        (true, false) => Some([0.55, 0.75, 1.0]),
    }
}

/// `OndaChoque.raioEm`.
fn raio_em(t: f32, rc: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else if t <= DURACAO_ONDA {
        3.0 * rc * (t / DURACAO_ONDA).powf(0.6)
    } else {
        3.0 * rc + (t - DURACAO_ONDA) * velocidade_final(rc)
    }
}

fn velocidade_final(rc: f32) -> f32 {
    1.8000001 * rc / DURACAO_ONDA
}

/// `OndaChoque.chegada`: quando a onda passa por quem está a `d` blocos (na horizontal).
pub fn chegada(d: f64, rc: f32) -> f32 {
    let alcance = 3.0 * rc as f64;
    if d <= alcance {
        (DURACAO_ONDA as f64 * (d / alcance).powf(1.6666666004392863)) as f32
    } else {
        (DURACAO_ONDA as f64 + (d - alcance) / velocidade_final(rc) as f64) as f32
    }
}

fn alturas_em(host: &dyn ClientHost, colunas: &[(i32, i32)], visita: &mut dyn FnMut((i32, i32), Option<i32>)) {
    let nivel = host.camera().map(|cam| cam.dimension).and_then(|d| host.level(&d));
    let mut vistas = 0usize;
    if let Some(l) = nivel {
        let _ = l.visit_surface_heights(host, colunas, mod_api::Heightmap::MotionBlocking, &mut |col, y| {
            vistas += 1;
            visita(col, y);
            std::ops::ControlFlow::Continue(())
        });
    }
    for c in colunas.iter().skip(vistas) {
        visita(*c, None);
    }
}

// ---- As partículas (`EfeitosImpacto`) ---------------------------------------------------------

static PARTICULAS: OnceLock<HashMap<&'static str, mod_api::ParticleKey>> = OnceLock::new();

const NOMES: [&str; 12] = [
    "minecraft:explosion_emitter",
    "minecraft:explosion",
    "minecraft:flame",
    "minecraft:lava",
    "minecraft:cloud",
    "minecraft:poof",
    "minecraft:campfire_cosy_smoke",
    "minecraft:large_smoke",
    "minecraft:snowflake",
    "minecraft:end_rod",
    "minecraft:block",
    "minecraft:dust",
];

pub fn registrar_particulas(r: &mut dyn mod_api::Registrar) {
    let mapa = NOMES.iter().map(|n| (*n, r.particle_key(n))).collect();
    let _ = PARTICULAS.set(mapa);
}

fn tipo(nome: &str) -> Option<mod_api::ParticleOptions> {
    let k = *PARTICULAS.get()?.get(nome)?;
    Some(match nome {
        "minecraft:block" => mod_api::ParticleOptions::block(k, "block/stone".into(), 0xFF_FFFF),
        _ => mod_api::ParticleOptions::simple(k),
    })
}

fn bloco(sprite: &str) -> Option<mod_api::ParticleOptions> {
    let k = *PARTICULAS.get()?.get("minecraft:block")?;
    Some(mod_api::ParticleOptions::block(k, sprite.into(), 0xFF_FFFF))
}

/// A energia roxa da lua (`Particulas.ENERGIA`), feita com o pó colorido do jogo.
fn energia() -> Option<mod_api::ParticleOptions> {
    let k = *PARTICULAS.get()?.get("minecraft:dust")?;
    Some(mod_api::ParticleOptions::dust(k, [0.8, 0.45, 1.0], 1.2))
}

fn rnd(s: &mut u64) -> f64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 11) as f64 / (1u64 << 53) as f64
}

/// `EfeitosImpacto.esfera`: uma direção ao acaso.
fn esfera(s: &mut u64) -> [f64; 3] {
    loop {
        let d = [rnd(s) * 2.0 - 1.0, rnd(s) * 2.0 - 1.0, rnd(s) * 2.0 - 1.0];
        let q = dot(d, d);
        if q <= 1.0 && q >= 1e-4 {
            return norm(d);
        }
    }
}

fn semente() -> u64 {
    let mut e = efeitos();
    e.rnd = e.rnd.wrapping_mul(6364136223846793005).wrapping_add(
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64),
    ) | 1;
    e.rnd
}

fn p(host: &mut dyn ClientHost, t: &Option<mod_api::ParticleOptions>, x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64) {
    if let Some(t) = t {
        let _ = host.add_particle(t, [x, y, z], [vx, vy, vz]);
    }
}

/// `EfeitosImpacto.explosao`.
fn explosao(host: &mut dyn ClientHost, c: [f64; 3], r: f32, lua: bool, roxa: bool) {
    let mut s = semente();
    let r64 = r as f64;
    let emissor = tipo("minecraft:explosion_emitter");
    for _ in 0..5 {
        p(host, &emissor, c[0], c[1] + 0.5, c[2], 0.0, 0.0, 0.0);
    }
    let exp = tipo("minecraft:explosion");
    let n = 4 + (r / 2.0).round() as i32;
    for _ in 0..n {
        let (x, y, z) = (
            c[0] + (rnd(&mut s) - 0.5) * r64,
            c[1] + rnd(&mut s) * r64 * 0.4,
            c[2] + (rnd(&mut s) - 0.5) * r64,
        );
        p(host, &exp, x, y, z, 0.0, 0.0, 0.0);
    }
    if lua {
        let neve = tipo("minecraft:snowflake");
        let gelo = bloco("block/packed_ice");
        let pedra = bloco("block/stone");
        for i in 0..260 {
            let d = mul(esfera(&mut s), 0.25 + rnd(&mut s) * 0.9);
            let t = match i % 3 {
                0 => &neve,
                1 => &gelo,
                _ => &pedra,
            };
            p(host, t, c[0], c[1] + 0.5, c[2], d[0], d[1].abs() + 0.1, d[2]);
        }
        if roxa {
            let en = energia();
            for _ in 0..140 {
                let d = mul(esfera(&mut s), 0.3 + rnd(&mut s) * 1.1);
                p(host, &en, c[0], c[1] + 0.8, c[2], d[0], d[1].abs() * 0.8 + 0.1, d[2]);
            }
        }
        let vara = tipo("minecraft:end_rod");
        for _ in 0..60 {
            let (x, z) = (c[0] + (rnd(&mut s) - 0.5) * r64, c[2] + (rnd(&mut s) - 0.5) * r64);
            let vy = 0.05 + rnd(&mut s) * 0.1;
            p(host, &vara, x, c[1] + 0.5, z, 0.0, vy, 0.0);
        }
    } else {
        let chama = tipo("minecraft:flame");
        for _ in 0..220 {
            let d = mul(esfera(&mut s), 0.25 + rnd(&mut s) * 0.9);
            p(host, &chama, c[0], c[1] + 0.5, c[2], d[0], d[1].abs() + 0.1, d[2]);
        }
        let lava = tipo("minecraft:lava");
        for _ in 0..50 {
            let (x, z) = (c[0] + (rnd(&mut s) - 0.5) * r64, c[2] + (rnd(&mut s) - 0.5) * r64);
            p(host, &lava, x, c[1] + 0.5, z, 0.0, 0.0, 0.0);
        }
    }
    anel_particulas(host, &mut s, c, r, 1.25, &tipo("minecraft:cloud"), 180);
    anel_particulas(host, &mut s, c, r, 0.9, &tipo("minecraft:poof"), 120);
}

/// `EfeitosImpacto.anel`: um anel de partículas saindo do centro na horizontal.
fn anel_particulas(host: &mut dyn ClientHost, s: &mut u64, c: [f64; 3], r: f32, velocidade: f64, t: &Option<mod_api::ParticleOptions>, n: u32) {
    let v = velocidade * (r as f64 / 12.0).sqrt();
    for i in 0..n {
        let ang = std::f32::consts::TAU as f64 * i as f64 / n as f64 + rnd(s) * 0.05;
        let (cx, cz) = (ang.cos(), ang.sin());
        let sp = v * (0.9 + rnd(s) * 0.2);
        p(host, t, c[0] + cx * r as f64 * 0.4, c[1] + 0.3, c[2] + cz * r as f64 * 0.4, cx * sp, 0.01, cz * sp);
    }
}

/// `EfeitosImpacto.aoTick` e `depois`: a fumaça subindo, as chamas e os anéis atrasados.
pub fn tick(host: &mut dyn ClientHost) {
    let lista: Vec<(([f64; 3], f32, bool), u32)> = {
        let mut e = efeitos();
        for a in e.ativos.iter_mut() {
            a.t += 1;
        }
        let l = e.ativos.iter().map(|a| ((a.c, a.r, a.lua), a.t)).collect();
        e.ativos.retain(|a| a.t <= DURACAO_IMPACTO);
        l
    };
    if lista.is_empty() {
        return;
    }
    let mut s = semente();
    for ((c, r, lua), t) in lista {
        let r64 = r as f64;
        if t == 3 {
            anel_particulas(host, &mut s, c, r, 0.8, &tipo("minecraft:cloud"), 140);
        }
        if t == 4 {
            let ty = if lua { tipo("minecraft:snowflake") } else { tipo("minecraft:flame") };
            anel_particulas(host, &mut s, c, r, 0.7, &ty, 90);
        }
        let n = if t < 40 { 4 } else if t < 80 { 2 } else { 1 };
        let fumaca = if lua { tipo("minecraft:cloud") } else { tipo("minecraft:campfire_cosy_smoke") };
        for _ in 0..n {
            let ang = rnd(&mut s) * std::f64::consts::TAU;
            let rr = rnd(&mut s).sqrt() * r64 * 0.35;
            let y = c[1] + rnd(&mut s);
            let vy = 0.14 + rnd(&mut s) * 0.08;
            p(host, &fumaca, c[0] + ang.cos() * rr, y, c[2] + ang.sin() * rr, 0.0, vy, 0.0);
        }
        if t % 2 == 0 {
            let (x, z) = (c[0] + (rnd(&mut s) - 0.5) * r64, c[2] + (rnd(&mut s) - 0.5) * r64);
            p(host, &tipo("minecraft:large_smoke"), x, c[1], z, 0.0, 0.08, 0.0);
        }
        if t < 60 {
            let ty = if lua { tipo("minecraft:snowflake") } else { tipo("minecraft:flame") };
            for _ in 0..3 {
                let x = c[0] + (rnd(&mut s) - 0.5) * r64 * 1.4;
                let y = c[1] - r64 * 0.3 + rnd(&mut s) * r64 * 0.5;
                let z = c[2] + (rnd(&mut s) - 0.5) * r64 * 1.4;
                p(host, &ty, x, y, z, 0.0, 0.05, 0.0);
            }
        }
    }
}

pub fn limpar() {
    let mut e = efeitos();
    e.onda = None;
    e.ativos.clear();
    e.invertidos = 0;
    e.flash_inicio = None;
    e.flash_forca = 0.0;
    e.vinheta_suave = 0.0;
    e.vinheta_t = None;
}

// ---- A onda de choque (`OndaChoque.capturar` + `onda.glsl`) --------------------------------

/// O anel no chão, a poeira atrás dele e a cortina de poeira e calor, desenhados no mundo.
fn estado_onda() -> Option<([f64; 3], f32, f64, f32, bool, bool)> {
    let mut e = efeitos();
    let o = e.onda.as_ref()?;
    let t = o.inicio.elapsed().as_secs_f32();
    if t > DURACAO_ONDA + 0.1 {
        e.onda = None;
        return None;
    }
    Some((o.c, o.rc, o.y_chao, t, o.lua, o.roxa))
}

/// `OndaChoque.capturar`: os três vetores do shader, com o centro relativo à câmera.
fn uniformes_onda(cam: [f64; 3]) -> Option<[[f32; 4]; 3]> {
    let (c, rc, y_chao, t, lua, roxa) = estado_onda()?;
    let p = (t / DURACAO_ONDA).clamp(0.0, 1.0);
    let env = (t / 0.04).clamp(0.0, 1.0) * (1.0 - suave(0.7, 1.0, p));
    let forca = env * INTENSIDADE_ONDA;
    if forca <= 0.0 {
        return None;
    }
    let largura = (LARGURA_ONDA * rc).max(1.5);
    Some([
        [(c[0] - cam[0]) as f32, (c[1] - cam[1]) as f32, (c[2] - cam[2]) as f32, raio_em(t, rc)],
        [largura, forca, (y_chao - cam[1]) as f32, (0.14 * rc).max(2.5)],
        [rc, p, if lua { 1.0 } else { 0.0 }, if roxa { 1.0 } else { 0.0 }],
    ])
}

pub fn desenhar_onda(host: &dyn ClientHost, cam: [f64; 3], draw: &mut dyn mod_api::WorldDrawContext) {
    if tela_ok() {
        return;
    }
    let Some((c, rc, y_chao, t, lua, roxa)) = estado_onda() else { return };
    let ganho = INTENSIDADE_ONDA;
    let p = (t / DURACAO_ONDA).clamp(0.0, 1.0);
    let env = (t / 0.04).clamp(0.0, 1.0) * (1.0 - suave(0.7, 1.0, p));
    let forca = env * ganho;
    if forca <= 0.0 {
        return;
    }
    let r_onda = raio_em(t, rc) as f64;
    if r_onda <= 0.0 {
        return;
    }
    let w = (LARGURA_ONDA * rc).max(1.5).max(0.5) as f64;
    let h_po = (0.14 * rc).max(2.5).max(1.0) as f64;
    let rcf = rc.max(1.0) as f64;
    let (lu, rx) = (if lua { 1.0 } else { 0.0 }, if roxa { 1.0 } else { 0.0 });
    let mix3 = |a: [f32; 3], b: [f32; 3], k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
    let cor_borda = mix3(mix3([1.0, 0.82, 0.55], [0.72, 0.86, 1.0], lu), [0.80, 0.45, 1.0], rx);
    let cor_poeira = mix3([0.62, 0.45, 0.32], [0.62, 0.7, 0.8], lu);
    let tempo = tempo();

    // As colunas: ângulos em volta e distâncias da frente, em larguras da borda.
    const XS: [f64; 14] = [-8.0, -6.0, -4.5, -3.3, -2.4, -1.7, -1.1, -0.7, -0.35, 0.0, 0.35, 0.7, 1.1, 1.6];
    let seg = ((r_onda * std::f64::consts::TAU / 1.2).ceil() as usize).clamp(48, 220);
    let raios: Vec<f64> = XS.iter().map(|x| (r_onda + x * w).max(0.0)).collect();
    let mut colunas = Vec::with_capacity(seg * raios.len());
    for i in 0..seg {
        let a = std::f64::consts::TAU * i as f64 / seg as f64;
        for d in &raios {
            colunas.push(((c[0] + a.cos() * d).floor() as i32, (c[2] + a.sin() * d).floor() as i32));
        }
    }
    let mut ys: Vec<f64> = Vec::with_capacity(colunas.len());
    alturas_em(host, &colunas, &mut |_, y| ys.push(y.map_or(y_chao, |y| y as f64 + 0.05)));
    let pt = |i: usize, k: usize| -> [f64; 3] {
        let i = i % seg;
        let a = std::f64::consts::TAU * i as f64 / seg as f64;
        let d = raios[k];
        [c[0] + a.cos() * d, ys[i * raios.len() + k], c[2] + a.sin() * d]
    };
    let rugas = |i: usize| -> f32 {
        let ang = std::f64::consts::TAU * (i % seg) as f64 / seg as f64;
        // `atan` do shader vai de -pi a pi; o seno não liga para a volta.
        (0.75 + 0.25 * (ang * 23.0 + tempo * 3.0).sin() * (ang * 7.0 - tempo * 1.7).sin()) as f32
    };
    let janela = |y: f64| -> f32 {
        let h = (y - y_chao) as f32;
        let (rcf, hp) = (rcf as f32, h_po as f32);
        suave(-rcf * 2.0, -rcf * 1.6, h) * (1.0 - suave(hp * 2.5, hp * 5.0, h))
    };
    let frente = |k: usize| -> f32 {
        let x = XS[k] as f32;
        (-4.0 * x * x).exp()
    };
    let atras = |k: usize| -> f32 {
        let x = XS[k] as f32;
        if x < 0.0 { suave(0.0, -0.6, x) * (x / 3.5).exp() } else { 0.0 }
    };
    let mut brilhos = Vec::new();
    let mut poeiras = Vec::new();
    for i in 0..seg {
        let (ri, rj) = (rugas(i), rugas(i + 1));
        for k in 0..raios.len() - 1 {
            let q = [pt(i, k), pt(i + 1, k), pt(i + 1, k + 1), pt(i, k + 1)];
            let jn = [janela(q[0][1]), janela(q[1][1]), janela(q[2][1]), janela(q[3][1])];
            let rg = [ri, rj, rj, ri];
            let ks = [k, k, k + 1, k + 1];
            let b: [f32; 4] = std::array::from_fn(|n| forca * 2.2 * frente(ks[n]) * rg[n] * jn[n]);
            if b.iter().any(|v| *v > 0.004) {
                brilhos.push(quad(q, b.map(|v| v.min(1.0)), cor_borda));
                if b.iter().any(|v| *v > 1.0) {
                    brilhos.push(quad(q, b.map(|v| (v - 1.0).clamp(0.0, 1.0)), cor_borda));
                }
            }
            let po: [f32; 4] = std::array::from_fn(|n| (forca * 0.7 * atras(ks[n]) * jn[n] * rg[n]).clamp(0.0, 0.85));
            if po.iter().any(|v| *v > 0.004) {
                poeiras.push(quad(q, po, cor_poeira));
            }
        }
    }

    // A cortina: o cilindro de raio `R` em pé sobre o chão do impacto.
    const HS: [f64; 9] = [-0.6, -0.4, -0.2, 0.0, 0.4, 1.0, 1.8, 3.0, 4.6];
    let perfil = |h: f64| -> f32 {
        (suave(-0.6, 0.0, h as f32) * (-(h.max(0.0)) as f32).exp()) as f32
    };
    let seg_c = seg.min(160);
    let col = |i: usize| -> ([f64; 2], f32) {
        let a = std::f64::consts::TAU * (i % seg_c) as f64 / seg_c as f64;
        let n = [a.cos(), a.sin()];
        let px = [c[0] + n[0] * r_onda, c[2] + n[1] * r_onda];
        let v = [px[0] - cam[0], px[1] - cam[1]];
        let lv = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-6);
        let cos = ((n[0] * v[0] + n[1] * v[1]) / lv).abs();
        // `tang` do shader: com o raio quase tangente a cortina fica mais densa.
        let tang = (w * 2.0 / (2.0 * r_onda * cos).max(1e-3)).clamp(0.0, 1.5) as f32;
        (px, tang)
    };
    for i in 0..seg_c {
        let (p0, t0) = col(i);
        let (p1, t1) = col(i + 1);
        for k in 0..HS.len() - 1 {
            let (h0, h1) = (HS[k], HS[k + 1]);
            let (y0, y1) = (y_chao + h0 * h_po, y_chao + h1 * h_po);
            let q = [[p0[0], y0, p0[1]], [p1[0], y0, p1[1]], [p1[0], y1, p1[1]], [p0[0], y1, p0[1]]];
            let cort = [
                perfil(h0) * 0.5 * (1.0 + t0),
                perfil(h0) * 0.5 * (1.0 + t1),
                perfil(h1) * 0.5 * (1.0 + t1),
                perfil(h1) * 0.5 * (1.0 + t0),
            ];
            let b = cort.map(|v| (forca * 0.6 * v.min(1.5)).min(1.0));
            if b.iter().any(|v| *v > 0.004) {
                brilhos.push(quad(q, b, cor_borda));
            }
            let po = cort.map(|v| (forca * 0.35 * v.min(1.5)).clamp(0.0, 0.85));
            if po.iter().any(|v| *v > 0.004) {
                poeiras.push(quad(q, po, cor_poeira));
            }
        }
    }
    desenhar_fita(draw, &poeiras);
    desenhar_brilho(draw, &brilhos);
}

// ---- Os quadros invertidos e o clarão (`QuadrosTela.aoQuadro`) ------------------------------

/// No quadro do mundo: enquanto houver quadros invertidos, a tela inteira invertida.
pub fn desenhar_inversao(view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let (pipe, tinta) = {
        let mut e = efeitos();
        if e.invertidos == 0 {
            return;
        }
        e.invertidos -= 1;
        // O clarão só começa depois dos quadros invertidos.
        e.flash_inicio = Some(Instant::now());
        (e.pipes.inverter, e.tinta)
    };
    let Some(pipe) = pipe else { return };
    let cam = view.camera_position();
    let f = view.camera_forward();
    let l = view.camera_left();
    let u = view.camera_up();
    let f = [f[0] as f64, f[1] as f64, f[2] as f64];
    let l = [l[0] as f64, l[1] as f64, l[2] as f64];
    let u = [u[0] as f64, u[1] as f64, u[2] as f64];
    let c = add(cam, mul(f, 0.5));
    let (lx, uy) = (mul(l, 6.0), mul(u, 6.0));
    let q = quad(
        [sub(sub(c, lx), uy), add(sub(c, uy), lx), add(add(c, lx), uy), add(sub(c, lx), uy)],
        [1.0; 4],
        tinta.unwrap_or([1.0, 1.0, 1.0]),
    );
    let _ = draw.pipeline_quads(pipe, &[q]);
}

/// No HUD: o clarão e a vinheta da noite com o corpo na mão.
pub fn hud(draw: &mut dyn mod_api::DrawContext, na_mao: bool, nivel_noite: f32) {
    let [w, h] = draw.size();
    // `QuadrosTela.vinheta`.
    let v = {
        let mut e = efeitos();
        let agora = Instant::now();
        let dt = e.vinheta_t.map_or(0.0, |t| (agora - t).as_secs_f32().min(0.1));
        e.vinheta_t = Some(agora);
        let alvo = if na_mao { nivel_noite } else { 0.0 };
        e.vinheta_suave += (alvo - e.vinheta_suave) * (dt * 4.0).min(1.0);
        e.vinheta_suave * 0.75
    };
    if v >= 0.01 {
        vinheta(draw, w, h, v);
    }
    // O clarão: `a = 0,9 * força * p²`, com `p` indo de 1 a 0 em 0,6 s.
    let flash = {
        let mut e = efeitos();
        match e.flash_inicio {
            Some(i) if e.invertidos == 0 && e.flash_forca > 0.0 => {
                let idade = i.elapsed().as_secs_f32();
                if idade >= e.flash_duracao {
                    e.flash_inicio = None;
                    None
                } else {
                    let p = 1.0 - idade / e.flash_duracao;
                    Some((0.9 * e.flash_forca * p * p, e.flash_cor))
                }
            }
            _ => None,
        }
    };
    if let Some((a, cor)) = flash {
        draw.fill([0.0, 0.0, w, h], byte(a) << 24 | byte(cor[0]) << 16 | byte(cor[1]) << 8 | byte(cor[2]));
    }
}

/// A vinheta do jogo (`textures/misc/vignette.png` com `ZERO, ONE_MINUS_SRC_COLOR`): escurece as
/// bordas por `v`. Aqui é uma malha de triângulos com o preto mais forte longe do centro.
fn vinheta(draw: &mut dyn mod_api::DrawContext, w: f32, h: f32, v: f32) {
    const NX: usize = 16;
    const NY: usize = 10;
    let valor = |x: f32, y: f32| -> u32 {
        let (dx, dy) = ((x / w - 0.5) * 2.0, (y / h - 0.5) * 2.0);
        let r = (dx * dx + dy * dy).sqrt();
        let t = suave(0.25, 1.42, r);
        let a = v * t.powf(1.3);
        byte(a) << 24
    };
    let mut tris = Vec::with_capacity(NX * NY * 2);
    for i in 0..NX {
        for j in 0..NY {
            let (x0, x1) = (w * i as f32 / NX as f32, w * (i + 1) as f32 / NX as f32);
            let (y0, y1) = (h * j as f32 / NY as f32, h * (j + 1) as f32 / NY as f32);
            let vt = |x: f32, y: f32| mod_api::GuiVertex { pos: [x, y], argb: valor(x, y) };
            tris.push([vt(x0, y0), vt(x1, y0), vt(x1, y1)]);
            tris.push([vt(x0, y0), vt(x1, y1), vt(x0, y1)]);
        }
    }
    let _ = draw.draw_gui(&mut |g| g.triangles(&tris));
}

// ---- A lente (`LenteSol.capturar` + `lente.glsl`, só o anel) ------------------------------

fn mat_vec(m: &[f32; 16], v: [f32; 4]) -> [f32; 4] {
    std::array::from_fn(|r| m[r] * v[0] + m[4 + r] * v[1] + m[8 + r] * v[2] + m[12 + r] * v[3])
}

/// O anel de Einstein a 1,3 raio do corpo e o véu roxo da lua. `fase` é `LenteSol.fatorFase`
/// vezes o ganho do corpo; só o corpo de lente mais forte desenha, como no jar.
pub struct Lente {
    pub pos: [f64; 3],
    pub r: f32,
    pub fase: f32,
    pub cor: [f32; 4],
}

/// O corpo de lente mais forte: `(f, raio na tela, centro em NDC, corpo)`.
fn escolher_lente<'a>(cm: &mod_api::Camera, cam: [f64; 3], corpos: &'a [Lente]) -> Option<(f32, f32, [f32; 2], &'a Lente)> {
    let mut melhor: Option<(f32, f32, [f32; 2], &Lente)> = None;
    for l in corpos {
        if l.fase <= 0.0 {
            continue;
        }
        let rel = sub(l.pos, cam);
        let v = mat_vec(&cm.view, [rel[0] as f32, rel[1] as f32, rel[2] as f32, 1.0]);
        let c = mat_vec(&cm.projection, v);
        if c[3] <= 0.05 {
            continue;
        }
        let c2 = mat_vec(&cm.projection, [v[0], v[1] + l.r, v[2], 1.0]);
        let (nx, ny) = (c[0] / c[3], c[1] / c[3]);
        if nx.abs() > 3.0 || ny.abs() > 3.0 {
            continue;
        }
        let r_tela = (c2[1] / c2[3] - ny).abs() * 0.5;
        let tamanho = suave(0.01, 0.12, r_tela);
        let perto = clamp(1.0 - dist(l.pos, cam) / 96.0, 0.0, 1.0) as f32;
        let f = tamanho * (0.4 + 0.6 * perto) * l.fase;
        if f > melhor.map_or(0.0, |m| m.0) {
            melhor = Some((f, r_tela, [nx, ny], l));
        }
    }
    melhor
}

pub fn desenhar_lente(view: &mod_api::WorldRenderView<'_>, corpos: &[Lente], draw: &mut dyn mod_api::WorldDrawContext) {
    if tela_ok() {
        return;
    }
    let cam = view.camera_position();
    let Some((f, r_tela, _, l)) = escolher_lente(view.camera, cam, corpos) else { return };
    let le = view.camera_left();
    let up = view.camera_up();
    let dir = [-le[0] as f64, -le[1] as f64, -le[2] as f64];
    let cima = [up[0] as f64, up[1] as f64, up[2] as f64];
    // Larguras de tela viram blocos no plano do corpo: `r` blocos são `r_tela` alturas.
    let por_tela = l.r as f64 / r_tela.max(1e-5) as f64;
    let largura = ((r_tela * 0.035).max(0.0015) as f64) * por_tela;
    let centro = 1.3 * l.r as f64;
    let mistura = l.cor[3].clamp(0.0, 1.0);
    let cor_anel = [
        1.0 + (l.cor[0] - 1.0) * mistura,
        0.86 + (l.cor[1] - 0.86) * mistura,
        0.62 + (l.cor[2] - 0.62) * mistura,
    ];
    let forte = f.min(2.0) * 0.5;
    let mut quads = Vec::new();
    const XS: [f32; 11] = [-2.6, -2.0, -1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5, 2.0, 2.6];
    for k in 0..XS.len() - 1 {
        let (x0, x1) = (XS[k], XS[k + 1]);
        let r0 = centro + x0 as f64 * largura;
        let r1 = centro + x1 as f64 * largura;
        let a0 = forte * (-x0 * x0).exp();
        let a1 = forte * (-x1 * x1).exp();
        anel(l.pos, r0.max(0.0), r1.max(0.0), a0.min(1.0), a1.min(1.0), cor_anel, dir, cima, &mut quads);
    }
    // O véu: um brilho tênue na área puxada (só com a energia roxa da lua).
    if mistura > 0.0 {
        let r = l.r as f64;
        const ES: [f64; 7] = [1.0, 1.35, 1.8, 2.5, 3.5, 5.0, 7.0];
        let veu = |e: f64| -> f32 {
            let fora = suave(1.0, 1.35, e as f32);
            mistura * f.min(2.0) * 0.07 * fora * (-(e - 1.0) as f32 / 2.5).exp()
        };
        for k in 0..ES.len() - 1 {
            anel(l.pos, ES[k] * r, ES[k + 1] * r, veu(ES[k]).min(1.0), veu(ES[k + 1]).min(1.0), [l.cor[0], l.cor[1], l.cor[2]], dir, cima, &mut quads);
        }
    }
    desenhar_brilho(draw, &quads);
}

// ---- A passada de tela (`LenteSol.aposMundo` + `lente.fsh`) ---------------------------------

fn mat_mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    std::array::from_fn(|i| {
        let (col, row) = (i / 4, i % 4);
        (0..4).map(|k| a[k * 4 + row] * b[col * 4 + k]).sum()
    })
}

/// A inversa de uma matriz 4x4 (coluna por coluna), pelos cofatores.
fn mat_inv(m: &[f64; 16]) -> Option<[f64; 16]> {
    let mut inv = [0.0f64; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    if det.abs() < 1e-30 || !det.is_finite() {
        return None;
    }
    Some(inv.map(|v| v / det))
}

/// Põe no quadro a passada que redesenha a cor do mundo entortada (só com o motor que deixa um
/// mod desenhar por cima da cor do mundo lendo uma cópia dela). Sem ela, a onda e o anel saem
/// como malha no mundo.
pub fn passada_tela(event: &mut mod_api::FrameGraphSetupEvent<'_>, corpos: &[Lente], diretas: &[([f64; 3], f32, f32, [f32; 4])]) {
    use std::sync::atomic::Ordering;
    let cam = event.view.camera_position();
    let cm = event.view.camera;
    let onda = uniformes_onda(cam);
    let mut lente: Option<([f32; 4], [f32; 4])> =
        escolher_lente(cm, cam, corpos).map(|(f, r_tela, [nx, ny], l)| ([nx * 0.5 + 0.5, ny * 0.5 + 0.5, r_tela, f], l.cor));
    // `TelecineseCliente.aplicarLente`: o mob preso e os estouros, quando mais fortes.
    for (pos, raio, f, cor) in diretas {
        let rel = sub(*pos, cam);
        let v = mat_vec(&cm.view, [rel[0] as f32, rel[1] as f32, rel[2] as f32, 1.0]);
        let c = mat_vec(&cm.projection, v);
        if c[3] <= 0.05 {
            continue;
        }
        let c2 = mat_vec(&cm.projection, [v[0], v[1] + raio, v[2], 1.0]);
        let (nx, ny) = (c[0] / c[3], c[1] / c[3]);
        if nx.abs() > 2.0 || ny.abs() > 2.0 {
            continue;
        }
        let r_tela = (c2[1] / c2[3] - ny).abs() * 0.5;
        if !(0.004..=0.6).contains(&r_tela) {
            continue;
        }
        if *f > lente.map_or(0.0, |l| l.0[3]) {
            lente = Some(([nx * 0.5 + 0.5, ny * 0.5 + 0.5, r_tela, *f], *cor));
        }
    }
    let pipe = efeitos().pipes.tela;
    let lenta = crate::lenta::forca_tela();
    let clarao = crate::sombra_cli::clarao_tela(cam).max(crate::eletro_cli::clarao_tela(cam));
    let sepia = crate::volta::sepia();
    let real = crate::realidade::uniformes(cam);
    let tempo_u = crate::tempo::uniformes(cam, sepia, lenta);
    let tempo_ativo = tempo_u[0][3] > 0.0 || tempo_u[1][3].abs() > 1e-4 || tempo_u[2][0] > 0.0 || tempo_u[2][1] > 0.0 || tempo_u[3][3] > 0.0;
    let (Some(pipe), true) = (pipe, onda.is_some() || lente.is_some() || real.is_some() || tempo_ativo || clarao > 0.001) else {
        TELA_OK.store(false, Ordering::Relaxed);
        return;
    };
    let p64 = cm.projection.map(|v| v as f64);
    let v64 = cm.view.map(|v| v as f64);
    let Some(inv) = mat_inv(&mat_mul(&p64, &v64)) else {
        TELA_OK.store(false, Ordering::Relaxed);
        return;
    };
    let mut u: Vec<f32> = Vec::with_capacity(TAMANHO_TELA / 4);
    let [o1, o2, o3] = onda.unwrap_or([[0.0; 4]; 3]);
    u.extend_from_slice(&o1);
    u.extend_from_slice(&o2);
    u.extend_from_slice(&o3);
    match lente {
        Some((l, cor)) => {
            u.extend_from_slice(&l);
            u.extend_from_slice(&cor);
        }
        None => u.extend_from_slice(&[0.0; 8]),
    }
    u.extend_from_slice(&[tempo() as f32, lenta, clarao, sepia]);
    u.extend(inv.iter().map(|v| *v as f32));
    for v in real.unwrap_or([[0.0; 4]; 3]) {
        u.extend_from_slice(&v);
    }
    for v in tempo_u {
        u.extend_from_slice(&v);
    }
    u.extend(mat_mul(&p64, &v64).iter().map(|v| *v as f32));
    let bytes: Vec<u8> = u.iter().flat_map(|v| v.to_le_bytes()).collect();
    // O triângulo que cobre a tela (posição, uv, cor: o formato `position_tex_color`).
    let mut vtx = Vec::with_capacity(3 * 24);
    for (x, y) in [(-1.0f32, -1.0f32), (3.0, -1.0), (-1.0, 3.0)] {
        for v in [x, y, 0.0, 0.0, 0.0] {
            vtx.extend_from_slice(&v.to_le_bytes());
        }
        vtx.extend_from_slice(&[255, 255, 255, 255]);
    }
    let Ok(cena) = Identifier::parse("sunrise:scene_color") else { return };
    let desc = mod_api::FramePassDescriptor::new("hand_of_god:lente", mod_api::FrameTarget::MainColor)
        .after_stage(mod_api::RenderLevelStage::AfterLevel);
    let mut desenhou = false;
    let feita = event.graph.add_pass(desc, &mut |ctx| {
        let b = mod_api::DrawBindings::new()
            .inline_uniform("HogTela", &bytes)
            .texture("SceneSampler", mod_api::TextureSource::DynamicTexture(&cena))
            .texture("DepthSampler", mod_api::TextureSource::WorldDepth);
        desenhou = ctx.draw_vertices(pipe, &[&vtx], None, mod_api::MeshDraw::vertices(0..3), &b).is_ok();
    });
    TELA_OK.store(feita.is_ok() && desenhou, Ordering::Relaxed);
}
