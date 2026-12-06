//! O Void no cliente (`SombraCliente`, `SombraProjecao` e `SombraDecal`): a tecla N, o clarão que
//! apaga o mob (silhueta preta virando fumaça, brilho, lente, golpe), a montagem da sombra
//! (`SombraProjecao.montar`, com os raios de `Raios`) e a sombra assada nas faces dos blocos.
use crate::comum::*;
use crate::rede::{self, SombraClarao, SombraDadosPk, SombraGesto, SombraRemover};
use crate::sombra_dados::{self as sd, Face, SombraDados};
use mod_api::{ClientHost, HostBlockStates, Identifier, LevelRef, RenderPipelineRef, SoundPlay, SoundSource};
use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

pub const PIPE_SOMBRA: &str = "hand_of_god:sombra";
const TEX_BRILHO: &str = "hand_of_god:textures/entity/sombra_brilho.png";
/// `Config.SB_*` do cliente (os valores padrão do jar).
const RESOLUCAO: usize = 128;
const INTENSIDADE: f32 = 0.82;
const HALO: f32 = 0.45;
const TEXELS: usize = 24;
const VOZES: usize = 4;
/// `SombraCliente.DURACAO_CLARAO` e `SombraProjecao.MARGEM_HALO`.
const DURACAO_CLARAO: f32 = 0.14;
const MARGEM_HALO: f32 = 0.7;

struct Gesto {
    inicio: Instant,
    alvos: Vec<i32>,
    passo: i32,
    atraso: i32,
    ultimas: Vec<Option<V3>>,
}

impl Gesto {
    fn duracao(&self) -> f32 {
        (self.atraso + (self.alvos.len() as i32 - 1).max(0) * self.passo) as f32 / 20.0 + 0.4
    }
}

struct Apagamento {
    centro: V3,
    dir: V3,
    tamanho: f32,
    inicio: Instant,
}

struct Impressa {
    s: SombraDados,
    sil: Vec<f32>,
    halo: Vec<f32>,
    tex: Option<Identifier>,
    tex_tam: [u32; 2],
    /// Por face desenhada: o índice da face, os cantos (mundo) e o retângulo na textura.
    face: Vec<usize>,
    cantos: Vec<[[f64; 3]; 4]>,
    uvs: Vec<[f32; 4]>,
    ok: Vec<bool>,
    caixa: [f64; 6],
    assada: bool,
}

#[derive(Default)]
struct Estado {
    gestos: HashMap<i32, Gesto>,
    apagando: Vec<Apagamento>,
    impressas: BTreeMap<i64, Impressa>,
    sons: Vec<(mod_api::SoundRef, Instant)>,
    tecla_antes: bool,
    pipe: Option<RenderPipelineRef>,
    proxima_textura: u32,
    ticks: u32,
    dimensao: String,
    /// As marcas de raio por montar (`ponto`, `id`, `semente`): uma por tick, para a rajada da
    /// Eletrocinese não travar o quadro montando todas de uma vez.
    marcas: std::collections::VecDeque<(V3, i64, u64)>,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| Mutex::new(Estado::default()));

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn id(s: &str) -> Identifier {
    Identifier::parse(s).expect("identificador do mod")
}

fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---- O pipeline -------------------------------------------------------------------------------

pub fn registrar_pipelines(event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    use mod_api::{BlendFactor, BlendFunction, PipelineBlend, RenderPipeline, Sampler, SamplerAddress, SamplerFilter, WorldDepth};
    // `SolRenderTypes.sombraMultiplicar`: a cor da superfície vezes 2 × a textura (128 neutro).
    let mult = BlendFunction::separate(BlendFactor::DstColor, BlendFactor::SrcColor, BlendFactor::Zero, BlendFactor::One);
    event.register(
        RenderPipeline::new(id(PIPE_SOMBRA), id("hand_of_god:core/sombra"), PipelineBlend::Custom(mult), WorldDepth::Tested)
            .vertex_shader(id("minecraft:core/position_tex_color"))
            .sampler("Sombra", Sampler::new(SamplerFilter::Linear, SamplerAddress::ClampToEdge))
            .cull(false)
            .depth_write(false)
            .depth_bias(-2, -2.0)
            .optional(),
    );
}

pub fn definir_pipelines(pega: impl Fn(&Identifier) -> Option<RenderPipelineRef>) {
    estado().pipe = pega(&id(PIPE_SOMBRA));
}

// ---- A tecla ----------------------------------------------------------------------------------

/// `SombraCliente.mira`: o mob vivo na mira, até o alcance, sem atravessar blocos.
fn mira(host: &dyn ClientHost) -> Option<mod_api::EntityRef> {
    let eu = host.camera_entity()?;
    let olho = eu.eye_position(host)?;
    let dir = eu.view_vector(host)?;
    let alcance = crate::sombra::ALCANCE;
    let fim_bloco = host.raycast(alcance as f32).map(|h| dist(olho, [h.x, h.y, h.z]));
    let alcance = fim_bloco.unwrap_or(alcance).min(alcance);
    let fim = add(olho, mul(dir, alcance));
    let mn = [olho[0].min(fim[0]) - 1.0, olho[1].min(fim[1]) - 1.0, olho[2].min(fim[2]) - 1.0];
    let mx = [olho[0].max(fim[0]) + 1.0, olho[1].max(fim[1]) + 1.0, olho[2].max(fim[2]) + 1.0];
    let level = host.camera().and_then(|c| host.level(&c.dimension))?;
    let mut melhor: Option<(f64, mod_api::EntityRef)> = None;
    let _ = level.visit_entities_in(host, mn, mx, &mut |e| {
        if e == eu || !parece_mob(host, e) || !e.is_alive(host).unwrap_or(true) || crate::po::escondida(e.id() as i32) {
            return std::ops::ControlFlow::Continue(());
        }
        if let Some(bb) = e.bounding_box(host) {
            let b = [bb[0][0] - 0.1, bb[0][1] - 0.1, bb[0][2] - 0.1, bb[1][0] + 0.1, bb[1][1] + 0.1, bb[1][2] + 0.1];
            if let Some((t, _)) = raio_caixa(olho, dir, b, 0.0, alcance)
                && melhor.is_none_or(|m| t < m.0)
            {
                melhor = Some((t, e));
            }
        }
        std::ops::ControlFlow::Continue(())
    });
    melhor.map(|m| m.1)
}

/// O sol que o céu desenhou (`SombraCliente.solDesenhado`).
fn sol_desenhado(host: &dyn ClientHost) -> V3 {
    if let Some(d) = crate::ceu::direcao(0) {
        return norm(d);
    }
    let dia = host.camera().and_then(|c| host.level(&c.dimension)).and_then(|l| l.day_time(host)).unwrap_or(6000);
    direcao_sol(dia as f64)
}

/// `SombraCliente.aoTick`: a tecla N (com Shift, o cone).
pub fn tick(host: &mut dyn ClientHost, tecla: bool, shift: bool, livre: bool) {
    montar_marca_pendente(host);
    let apertou = {
        let mut e = estado();
        let a = tecla && !e.tecla_antes;
        e.tecla_antes = tecla;
        a
    };
    if apertou && livre {
        let alvo = if shift { None } else { mira(host) };
        if shift || alvo.is_some() {
            let sol = sol_desenhado(host);
            if let Some(c) = rede::canais() {
                let m = rede::SombraPedido {
                    acao: if shift { 1 } else { 0 },
                    alvo: alvo.map_or(-1, |a| a.id() as i32),
                    sol: [sol[0] as f32, sol[1] as f32, sol[2] as f32],
                };
                let _ = c.sombra_pedido.send(host, &m);
            }
            let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
            let alvos = alvo.map(|a| vec![a.id() as i32]).unwrap_or_default();
            estado().gestos.insert(eu, Gesto { inicio: Instant::now(), alvos, passo: 2, atraso: 2, ultimas: Vec::new() });
        }
    }
    let dim = host.camera().map(|c| c.dimension.to_string()).unwrap_or_default();
    let conferir = {
        let mut e = estado();
        e.gestos.retain(|_, g| g.inicio.elapsed().as_secs_f32() <= g.duracao() + 0.4);
        e.apagando.retain(|a| a.inicio.elapsed().as_secs_f32() < 1.0);
        e.sons.retain(|(_, t)| t.elapsed().as_secs_f32() < 4.0);
        if e.dimensao != dim {
            e.dimensao = dim;
            let velhas: Vec<Identifier> = e.impressas.values_mut().filter_map(|i| i.tex.take()).collect();
            e.impressas.clear();
            drop(e);
            for t in velhas {
                let _ = host.release_dynamic_texture(&t);
            }
            false
        } else {
            e.ticks = e.ticks.wrapping_add(1);
            e.ticks % 10 == 0
        }
    };
    if conferir {
        conferir_blocos(host);
    }
    assar_pendentes(host);
}

/// `SombraCliente.extensao`: o quanto o braço está estendido para os alvos (0 a 1).
pub fn extensao(jogador: i32) -> f32 {
    let e = estado();
    let Some(g) = e.gestos.get(&jogador) else { return 0.0 };
    let t = g.inicio.elapsed().as_secs_f32();
    suave(0.0, 0.1, t).min(1.0 - suave(g.duracao(), g.duracao() + 0.25, t))
}

/// `SombraCliente.alvoBraco`: o mob da vez (o último lugar visto, se ele já sumiu).
pub fn alvo_braco(host: &dyn ClientHost, jogador: i32) -> Option<V3> {
    let mut e = estado();
    let g = e.gestos.get_mut(&jogador)?;
    if g.alvos.is_empty() {
        return None;
    }
    let tk = g.inicio.elapsed().as_secs_f32() * 20.0;
    let i = (((tk - g.atraso as f32) / g.passo as f32 - 0.25).ceil() as i32).clamp(0, g.alvos.len() as i32 - 1) as usize;
    if g.ultimas.len() != g.alvos.len() {
        g.ultimas = vec![None; g.alvos.len()];
    }
    for k in 0..g.alvos.len() {
        if let Some(x) = host.entity(g.alvos[k].max(0) as u32)
            && let (Some(p), Some(d)) = (x.position(host), x.dimensions(host))
        {
            g.ultimas[k] = Some([p[0], p[1] + d[1] * 0.55, p[2]]);
        }
    }
    g.ultimas[i]
}

/// `Rede.SombraGesto`.
pub fn gesto(m: SombraGesto) {
    estado().gestos.insert(m.jogador, Gesto { inicio: Instant::now(), alvos: m.alvos, passo: m.passo.max(1), atraso: m.atraso, ultimas: Vec::new() });
}

// ---- O clarão (`SombraCliente.clarao`) ---------------------------------------------------------

pub fn clarao(host: &mut dyn ClientHost, p: SombraClarao) {
    let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
    let id_mob = p.entidade.max(0) as u32;
    let ent = host.entity(id_mob);
    let tamanho = ent.and_then(|e| e.dimensions(host)).map_or(1.0, |d| d[0].max(d[1]) as f32);
    let caixa = ent.and_then(|e| e.bounding_box(host));
    let corpo = crate::po::corpo(host, id_mob);
    let d = norm(p.dir);
    if p.jogador == eu {
        match &corpo {
            None => registro!("[Hand of God] impressão de sombra {}: nada capturado do corpo (sem marca)", p.sombra),
            Some((origem, quads)) => {
                let cx = caixa.map_or([sub(p.centro, [0.5; 3]), add(p.centro, [0.5; 3])], |b| b);
                let comp = if p.modo == 0 { crate::sombra::DISTANCIA_PAREDE + 1.5 } else { crate::sombra::COMPRIMENTO_MAXIMO };
                let t0 = Instant::now();
                match montar(host, quads, *origem, p.centro, d, cx, p.sombra, p.modo, comp) {
                    None => registro!("[Hand of God] impressão de sombra {}: silhueta vazia (sem marca)", p.sombra),
                    Some((s, bytes)) => {
                        registro!(
                            "[Hand of God] impressão de sombra {} montada: {}x{}, {} faces, {} bytes, {:.2} ms",
                            p.sombra,
                            s.w,
                            s.h,
                            s.faces.len(),
                            bytes.len(),
                            t0.elapsed().as_secs_f64() * 1000.0
                        );
                        if let Some(c) = rede::canais() {
                            let _ = c.sombra_envio.send(host, &rede::SombraEnvio { dados: bytes });
                        }
                    }
                }
            }
        }
    }
    // A silhueta preta que vira fumaça.
    if corpo.is_some() {
        crate::po::fumaca(host, id_mob, d, (p.sombra as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    } else {
        crate::po::esconder(p.entidade);
    }
    estado().apagando.push(Apagamento { centro: p.centro, dir: d, tamanho, inicio: Instant::now() });
    golpe(host, p.centro, p.indice);
    // As partículas de fumaça indo com a sombra.
    let n = 6 + (tamanho * 4.0) as usize;
    let mut r = (p.sombra as u64) ^ 0xA076_1D64_78BD_642F;
    let mut rnd = || {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        (r >> 11) as f64 / (1u64 << 53) as f64
    };
    for i in 0..n {
        let t = tamanho as f64;
        let q = add(p.centro, [(rnd() - 0.5) * t * 0.8, (rnd() - 0.5) * t, (rnd() - 0.5) * t * 0.8]);
        let v = 0.06 + rnd() * 0.12;
        let nome = if i % 3 == 0 { "minecraft:large_smoke" } else { "minecraft:smoke" };
        crate::laser_cli::particula_vanilla(host, nome, q, [d[0] * v, d[1] * v + 0.01, d[2] * v]);
    }
}

/// `SombraCliente.somGolpe`: no máximo `VOZES` golpes ao mesmo tempo.
fn golpe(host: &mut dyn ClientHost, pos: V3, indice: i32) {
    let cam = host.camera().map_or(pos, |c| c.position);
    let velho = {
        let mut e = estado();
        if e.sons.len() >= VOZES { Some(e.sons.remove(0).0) } else { None }
    };
    if let Some(s) = velho {
        s.stop(host);
    }
    let nome = if indice % 2 == 0 { "hand_of_god:sombra_golpe" } else { "hand_of_god:sombra_golpe2" };
    let tom = if indice == 0 { 1.0 } else { 0.94 + 0.1 * ((indice * 7919 % 100) as f32 / 100.0) };
    let vol = if indice == 0 { 1.0 } else { 0.8 };
    let s = if dist(pos, cam) < 2.0 {
        let mut s = SoundPlay::ui(nome).with_pitch(tom).with_volume(vol);
        s.source = SoundSource::Players;
        s
    } else {
        SoundPlay::at(nome, SoundSource::Players, pos).with_pitch(tom).with_volume(vol)
    };
    if let Some(r) = host.play_local_sound(&s, 0) {
        estado().sons.push((r, Instant::now()));
    }
}

/// O clarão branco na tela agora (`QuadrosTela.claraoCurto`), de 0 a 1.
pub fn clarao_tela(cam: V3) -> f32 {
    let e = estado();
    let mut f = 0.0f32;
    for a in &e.apagando {
        let t = a.inicio.elapsed().as_secs_f32();
        if t >= DURACAO_CLARAO {
            continue;
        }
        let d = dist(cam, a.centro);
        let k = 1.0 - t / DURACAO_CLARAO;
        f = f.max(((0.62 - d / 90.0).clamp(0.12, 0.62) as f32) * k * k);
    }
    f
}

/// `SombraCliente.lente`: o pulso de lente no instante do apagamento.
pub fn lentes() -> Vec<(V3, f32, f32, [f32; 4])> {
    let e = estado();
    e.apagando
        .iter()
        .filter_map(|a| {
            let t = a.inicio.elapsed().as_secs_f32();
            if t >= 0.4 {
                return None;
            }
            let u = t / 0.4;
            let f = 0.28 * (1.0 - u) * (1.0 - u) * (t / 0.02 + 0.2).min(1.0);
            Some((a.centro, a.tamanho * (0.35 + 0.6 * u), f, [0.9, 0.9, 0.92, 0.0]))
        })
        .collect()
}

// ---- Os raios (`Raios.raio`) ------------------------------------------------------------------

/// A entrada de um raio numa caixa `[min x, y, z, max x, y, z]`: (t, lado de entrada).
fn raio_caixa(o: V3, d: V3, b: [f64; 6], t_min: f64, t_max: f64) -> Option<(f64, u8)> {
    let (mut t0, mut t1) = (t_min, t_max);
    let mut lado = 255u8;
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            if o[i] < b[i] || o[i] > b[i + 3] {
                return None;
            }
            continue;
        }
        let a = (b[i] - o[i]) / d[i];
        let c = (b[i + 3] - o[i]) / d[i];
        let (ta, tb) = if a < c { (a, c) } else { (c, a) };
        if ta > t0 {
            t0 = ta;
            // Entrou pela face de menor coordenada se anda no sentido positivo.
            lado = match (i, d[i] > 0.0) {
                (0, true) => 4,
                (0, false) => 5,
                (1, true) => 0,
                (1, false) => 1,
                (_, true) => 2,
                (_, false) => 3,
            };
        }
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }
    Some((t0, lado))
}

enum Batida {
    Dentro,
    Face(Face),
}

fn q16(v: f64) -> u8 {
    (v * 16.0).round().clamp(0.0, 16.0) as u8
}

fn nome_bloco(host: &dyn ClientHost, s: mod_api::BlockState) -> u32 {
    sd::id_bloco(s.block().id(host).unwrap_or(""))
}

/// `Raios.raio`: anda de bloco em bloco (DDA) até a primeira caixa de colisão.
fn raio(host: &dyn ClientHost, level: LevelRef, o: V3, d: V3, compr: f64, cache: &mut HashMap<[i32; 3], Vec<[f64; 6]>>) -> Option<Batida> {
    let mut b = [o[0].floor() as i32, o[1].floor() as i32, o[2].floor() as i32];
    let passo: [i32; 3] = std::array::from_fn(|k| if d[k] > 0.0 { 1 } else { -1 });
    let td: [f64; 3] = std::array::from_fn(|k| if d[k].abs() < 1e-9 { f64::MAX } else { (1.0 / d[k]).abs() });
    let mut tm: [f64; 3] = std::array::from_fn(|k| {
        if d[k].abs() < 1e-9 {
            f64::MAX
        } else if d[k] > 0.0 {
            (b[k] as f64 + 1.0 - o[k]) * td[k]
        } else {
            (o[k] - b[k] as f64) * td[k]
        }
    });
    let mut t = 0.0;
    let mut primeiro = true;
    while t <= compr {
        let caixas = cache.entry(b).or_insert_with(|| {
            let mut v = Vec::new();
            let _ = level.visit_block_collision(host, b, &mut |c| {
                v.push(c);
                std::ops::ControlFlow::Continue(())
            });
            v
        });
        if !caixas.is_empty() {
            let l = [o[0] - b[0] as f64, o[1] - b[1] as f64, o[2] - b[2] as f64];
            if primeiro && caixas.iter().any(|c| l[0] > c[0] && l[0] < c[3] && l[1] > c[1] && l[1] < c[4] && l[2] > c[2] && l[2] < c[5]) {
                return Some(Batida::Dentro);
            }
            let t_sai = tm[0].min(tm[1]).min(tm[2]);
            let mut melhor: Option<(f64, u8, [f64; 6])> = None;
            for c in caixas.iter() {
                if let Some((th, lado)) = raio_caixa(l, d, *c, t - 1e-4, t_sai + 1e-4)
                    && lado != 255
                    && melhor.is_none_or(|m| th < m.0)
                {
                    melhor = Some((th, lado, *c));
                }
            }
            if let Some((_, lado, c)) = melhor
                && let Some(st) = level.block_state(host, b)
            {
                return Some(Batida::Face(Face {
                    pos: b,
                    lado,
                    caixa: [q16(c[0]), q16(c[1]), q16(c[2]), q16(c[3]), q16(c[4]), q16(c[5])],
                    estado: nome_bloco(host, st),
                }));
            }
        }
        primeiro = false;
        let k = if tm[0] < tm[1] && tm[0] < tm[2] {
            0
        } else if tm[1] < tm[2] {
            1
        } else {
            2
        };
        t = tm[k];
        tm[k] += td[k];
        b[k] += passo[k];
    }
    None
}

// ---- A montagem (`SombraProjecao.montar`) -----------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn montar(
    host: &dyn ClientHost,
    quads: &[crate::po::QuadMundo],
    origem: V3,
    centro: V3,
    dir: V3,
    caixa: [[f64; 3]; 2],
    id: i64,
    modo: u8,
    comprimento: f64,
) -> Option<(SombraDados, Vec<u8>)> {
    let level = host.camera().and_then(|c| host.level(&c.dimension))?;
    let mut res = RESOLUCAO;
    let mut cache = HashMap::new();
    for _ in 0..4 {
        let s = montar_uma(host, level, quads, origem, centro, dir, caixa, id, modo, res, comprimento, &mut cache)?;
        let bytes = s.para_bytes();
        if bytes.len() <= 30000 || res <= 32 {
            return Some((s, bytes));
        }
        res = 32usize.max((res as f32 * 0.75) as usize);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn montar_uma(
    host: &dyn ClientHost,
    level: LevelRef,
    quads: &[crate::po::QuadMundo],
    oc: V3,
    centro: V3,
    dir: V3,
    caixa: [[f64; 3]; 2],
    id: i64,
    modo: u8,
    res: usize,
    comprimento: f64,
    cache: &mut HashMap<[i32; 3], Vec<[f64; 6]>>,
) -> Option<SombraDados> {
    let d = norm(dir);
    let mut v = sub([0.0, 1.0, 0.0], mul(d, d[1]));
    if dot(v, v) < 0.04 {
        v = sub([0.0, 0.0, 1.0], mul(d, d[2]));
    }
    v = norm(v);
    let u = norm(cross(v, d));
    let v = norm(cross(d, u));
    // A silhueta no plano (u, v).
    let mut pa = Vec::with_capacity(quads.len() * 4);
    let mut pb = Vec::with_capacity(quads.len() * 4);
    let (mut a_min, mut a_max, mut b_min, mut b_max) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for q in quads {
        for p in q.p {
            let w = [oc[0] + p[0] as f64 - centro[0], oc[1] + p[1] as f64 - centro[1], oc[2] + p[2] as f64 - centro[2]];
            let a = dot(w, u) as f32;
            let b = dot(w, v) as f32;
            pa.push(a);
            pb.push(b);
            a_min = a_min.min(a);
            a_max = a_max.max(a);
            b_min = b_min.min(b);
            b_max = b_max.max(b);
        }
    }
    if a_min > a_max {
        return None;
    }
    a_min -= MARGEM_HALO;
    a_max += MARGEM_HALO;
    b_min -= MARGEM_HALO;
    b_max += MARGEM_HALO;
    let cel = (a_max - a_min).max(b_max - b_min) / res as f32;
    let w = (((a_max - a_min) / cel).ceil() as usize).clamp(1, sd::MAX_LADO);
    let h = (((b_max - b_min) / cel).ceil() as usize).clamp(1, sd::MAX_LADO);
    let (sw, sh) = (w * 2, h * 2);
    let sub_c = cel * 0.5;
    let mut am = vec![false; sw * sh];
    for qi in 0..quads.len() {
        let b0 = qi * 4;
        for t in [[0usize, 1, 2], [0, 2, 3]] {
            let (i0, i1, i2) = (b0 + t[0], b0 + t[1], b0 + t[2]);
            let (x0, y0) = ((pa[i0] - a_min) / sub_c, (pb[i0] - b_min) / sub_c);
            let (x1, y1) = ((pa[i1] - a_min) / sub_c, (pb[i1] - b_min) / sub_c);
            let (x2, y2) = ((pa[i2] - a_min) / sub_c, (pb[i2] - b_min) / sub_c);
            let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
            if area.abs() < 1e-6 {
                continue;
            }
            let xa = (x0.min(x1).min(x2).floor().max(0.0)) as usize;
            let xb = (x0.max(x1).max(x2).ceil() as i64).min(sw as i64 - 1);
            let ya = (y0.min(y1).min(y2).floor().max(0.0)) as usize;
            let yb = (y0.max(y1).max(y2).ceil() as i64).min(sh as i64 - 1);
            if xb < 0 || yb < 0 {
                continue;
            }
            let inv = 1.0 / area;
            for y in ya..=yb as usize {
                let py = y as f32 + 0.5;
                for x in xa..=xb as usize {
                    let k = y * sw + x;
                    if am[k] {
                        continue;
                    }
                    let px = x as f32 + 0.5;
                    let w0 = ((x1 - px) * (y2 - py) - (x2 - px) * (y1 - py)) * inv;
                    let w1 = ((x2 - px) * (y0 - py) - (x0 - px) * (y2 - py)) * inv;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    am[k] = true;
                }
            }
        }
    }
    let mut mascara = vec![0u8; w * h];
    let mut algo = false;
    for y in 0..h {
        for x in 0..w {
            let n = am[2 * y * sw + 2 * x] as u32
                + am[2 * y * sw + 2 * x + 1] as u32
                + am[(2 * y + 1) * sw + 2 * x] as u32
                + am[(2 * y + 1) * sw + 2 * x + 1] as u32;
            mascara[y * w + x] = (n * 64).min(255) as u8;
            algo |= n > 0;
        }
    }
    if !algo {
        return None;
    }
    let perto = dilatar(&mascara, w, h, (MARGEM_HALO / cel).ceil() as i32);
    // Até onde os raios andam: da frente da caixa do mob até `comprimento` depois dela.
    let (mut t_min, mut t_max) = (f64::MAX, f64::MIN);
    for k in 0..8 {
        let x = if k & 1 == 0 { caixa[0][0] } else { caixa[1][0] };
        let y = if k & 2 == 0 { caixa[0][1] } else { caixa[1][1] };
        let z = if k & 4 == 0 { caixa[0][2] } else { caixa[1][2] };
        let t = dot(sub([x, y, z], centro), d);
        t_min = t_min.min(t);
        t_max = t_max.max(t);
    }
    let t_ini = t_min - 0.05;
    let t_fim = t_max + comprimento;
    let mut grade = vec![-1i16; w * h];
    let mut faces: Vec<Face> = Vec::new();
    let mut indice: HashMap<([i32; 3], u8, [u8; 6]), usize> = HashMap::new();
    for y in 0..h {
        for x in 0..w {
            if !perto[y * w + x] {
                continue;
            }
            let a = a_min as f64 + (x as f64 + 0.5) * cel as f64;
            let b = b_min as f64 + (y as f64 + 0.5) * cel as f64;
            let s = add(centro, add(mul(u, a), mul(v, b)));
            let Some(Batida::Face(f)) = raio(host, level, add(s, mul(d, t_ini)), d, t_fim - t_ini, cache) else { continue };
            let chave = (f.pos, f.lado, f.caixa);
            let fi = match indice.get(&chave) {
                Some(i) => *i,
                None => {
                    if faces.len() >= sd::MAX_FACES {
                        continue;
                    }
                    indice.insert(chave, faces.len());
                    faces.push(f);
                    faces.len() - 1
                }
            };
            grade[y * w + x] = fi as i16;
        }
    }
    let f3 = |x: V3| [x[0] as f32, x[1] as f32, x[2] as f32];
    Some(SombraDados {
        id,
        tick: 0,
        modo,
        o: centro,
        d: f3(d),
        u: f3(u),
        v: f3(v),
        a0: a_min,
        b0: b_min,
        celula: cel,
        w,
        h,
        mascara,
        grade,
        faces,
    })
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `SombraProjecao.dilatar`: as células a até `r` de alguma célula da silhueta (quadrado).
fn dilatar(m: &[u8], w: usize, h: usize, r: i32) -> Vec<bool> {
    let mut lin = vec![false; w * h];
    for y in 0..h {
        let mut ultimo = -1_000_000i32;
        for x in 0..w {
            if m[y * w + x] != 0 {
                ultimo = x as i32;
            }
            lin[y * w + x] = x as i32 - ultimo <= r;
        }
        let mut ultimo = 1_000_000i32;
        for x in (0..w).rev() {
            if m[y * w + x] != 0 {
                ultimo = x as i32;
            }
            if ultimo - x as i32 <= r {
                lin[y * w + x] = true;
            }
        }
    }
    let mut out = vec![false; w * h];
    for x in 0..w {
        let mut ultimo = -1_000_000i32;
        for y in 0..h {
            if lin[y * w + x] {
                ultimo = y as i32;
            }
            out[y * w + x] = y as i32 - ultimo <= r;
        }
        let mut ultimo = 1_000_000i32;
        for y in (0..h).rev() {
            if lin[y * w + x] {
                ultimo = y as i32;
            }
            if ultimo - y as i32 <= r {
                out[y * w + x] = true;
            }
        }
    }
    out
}

// ---- A sombra assada (`SombraDecal`) ----------------------------------------------------------

/// `Rede.SombraDadosPk`.
pub fn dados(host: &mut dyn ClientHost, pk: SombraDadosPk) {
    let Some(s) = SombraDados::de_bytes(&pk.dados) else {
        registro!("[Hand of God] impressão de sombra: dados inválidos do servidor");
        return;
    };
    let (sil, halo) = processar_mascara(&s);
    let velha = estado().impressas.remove(&s.id).and_then(|i| i.tex);
    if let Some(t) = velha {
        let _ = host.release_dynamic_texture(&t);
    }
    let n = s.faces.len();
    estado().impressas.insert(
        s.id,
        Impressa {
            s,
            sil,
            halo,
            tex: None,
            tex_tam: [0, 0],
            face: Vec::new(),
            cantos: Vec::new(),
            uvs: Vec::new(),
            ok: Vec::new(),
            caixa: [0.0; 6],
            assada: false,
        },
    );
    let _ = n;
    assar_pendentes(host);
}

/// `Rede.SombraRemover`.
pub fn remover(host: &mut dyn ClientHost, pk: SombraRemover) {
    let velhas: Vec<Identifier> = {
        let mut e = estado();
        pk.ids.iter().filter_map(|i| e.impressas.remove(i)).filter_map(|i| i.tex).collect()
    };
    for t in velhas {
        let _ = host.release_dynamic_texture(&t);
    }
}

fn processar_mascara(s: &SombraDados) -> (Vec<f32>, Vec<f32>) {
    let (w, h) = (s.w, s.h);
    let cob: Vec<f32> = s.mascara.iter().map(|m| *m as f32 / 255.0).collect();
    if s.modo == sd_modo_lichtenberg() {
        let sil = borrar(&cob, w, h, 1, 1);
        let mut ch = borrar(&cob, w, h, ((0.05 / s.celula).round() as usize).max(1), 2);
        for c in ch.iter_mut() {
            *c = (*c * 1.4).clamp(0.0, 1.0) * 0.4;
        }
        return (sil, ch);
    }
    let rs = ((0.03 / s.celula).round() as usize).max(1);
    let rh = ((0.2 / s.celula).round() as usize).max(2);
    let sil = borrar(&cob, w, h, rs, 2);
    let mut hl = borrar(&cob, w, h, rh, 3);
    for (i, x) in hl.iter_mut().enumerate() {
        let v = (*x * 3.0).clamp(0.0, 1.0);
        let v = v * v * (3.0 - 2.0 * v);
        *x = (v - sil[i]).max(0.0);
    }
    (sil, hl)
}

/// `SombraDados.MODO_LICHTENBERG`: as marcas queimadas dos raios da Eletrocinese.
const fn sd_modo_lichtenberg() -> u8 {
    3
}

/// `SombraDecal.borrar`: caixa separável, `passadas` vezes, com a borda repetida.
fn borrar(src: &[f32], w: usize, h: usize, r: usize, passadas: usize) -> Vec<f32> {
    let mut a = src.to_vec();
    let mut b = vec![0.0f32; w * h];
    let r = r as i64;
    let div = (2 * r + 1) as f32;
    for _ in 0..passadas {
        for y in 0..h {
            let mut soma = 0.0;
            for x in -r..=r {
                soma += a[y * w + x.clamp(0, w as i64 - 1) as usize];
            }
            for x in 0..w as i64 {
                b[y * w + x as usize] = soma / div;
                soma += a[y * w + (x + r + 1).min(w as i64 - 1) as usize] - a[y * w + (x - r).max(0) as usize];
            }
        }
        for x in 0..w {
            let mut soma = 0.0;
            for y in -r..=r {
                soma += b[y.clamp(0, h as i64 - 1) as usize * w + x];
            }
            for y in 0..h as i64 {
                a[y as usize * w + x] = soma / div;
                soma += b[(y + r + 1).min(h as i64 - 1) as usize * w + x] - b[(y - r).max(0) as usize * w + x];
            }
        }
    }
    a
}

fn at(m: &[f32], w: usize, h: usize, x: i32, y: i32) -> f32 {
    if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 { 0.0 } else { m[y as usize * w + x as usize] }
}

/// `SombraDecal.amostrar`: bilinear, zero fora.
fn amostrar(m: &[f32], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let (x, y) = (x - 0.5, y - 0.5);
    let (x0, y0) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let a = at(m, w, h, x0, y0);
    let b = at(m, w, h, x0 + 1, y0);
    let c = at(m, w, h, x0, y0 + 1);
    let d = at(m, w, h, x0 + 1, y0 + 1);
    let l = |t: f32, p: f32, q: f32| p + (q - p) * t;
    l(fy, l(fx, a, b), l(fx, c, d))
}

/// `SombraDecal.plano`: (s0, s1, t0, t1, p) da face no bloco.
fn plano(f: &Face) -> (f32, f32, f32, f32, f32) {
    let c: [f32; 6] = std::array::from_fn(|k| f.caixa[k] as f32 / 16.0);
    let (x0, y0, z0, x1, y1, z1) = (c[0], c[1], c[2], c[3], c[4], c[5]);
    match f.lado {
        0 => (x0, x1, z0, z1, y0),
        1 => (x0, x1, z0, z1, y1),
        2 => (x0, x1, y0, y1, z0),
        3 => (x0, x1, y0, y1, z1),
        4 => (z0, z1, y0, y1, x0),
        _ => (z0, z1, y0, y1, x1),
    }
}

/// `SombraDecal.ponto`.
fn ponto(lado: u8, s: f32, t: f32, p: f32) -> [f32; 3] {
    match sd::eixo_lado(lado) {
        1 => [s, p, t],
        2 => [s, t, p],
        _ => [p, t, s],
    }
}

/// `SombraDecal.visivel`: a célula da grade (ou uma vizinha) acertou o mesmo plano.
fn visivel(s: &SombraDados, id_plano: &[usize], face: usize, gx: f32, gy: f32) -> bool {
    let (cx, cy) = (gx.floor() as i32, gy.floor() as i32);
    let alvo = id_plano[face];
    for dy in -1..=1 {
        let y = cy + dy;
        if y < 0 || y >= s.h as i32 {
            continue;
        }
        for dx in -1..=1 {
            let x = cx + dx;
            if x < 0 || x >= s.w as i32 {
                continue;
            }
            let g = s.grade[y as usize * s.w + x as usize];
            if g >= 0 && id_plano[g as usize] == alvo {
                return true;
            }
        }
    }
    false
}

/// `SombraDecal.cor` (multiplicar).
fn cor(sv: f32, hv: f32, inten: f32, halo: f32) -> [u8; 4] {
    let f = (1.0 - inten * sv) * (1.0 + 0.9 * halo * hv);
    let g = (f * 0.5 * 255.0).round().clamp(0.0, 255.0) as u8;
    [g, g, g, 255]
}

/// `SombraDecal.corQueimado` (multiplicar).
fn cor_queimado(sv: f32, hv: f32, inten: f32) -> [u8; 4] {
    let esc = (inten * (sv + hv * (1.0 - sv))).clamp(0.0, 1.0).powf(0.6);
    let f = 1.0 - 0.96 * esc;
    let g = (f * 0.5 * 255.0).round().clamp(0.0, 255.0);
    [g as u8, (g * (1.0 - 0.07 * esc)).round() as u8, (g * (1.0 - 0.16 * esc)).round() as u8, 255]
}

fn assar_pendentes(host: &mut dyn ClientHost) {
    let ids: Vec<i64> = estado().impressas.iter().filter(|(_, i)| !i.assada).map(|(k, _)| *k).take(2).collect();
    for k in ids {
        let Some(mut im) = estado().impressas.remove(&k) else { continue };
        assar(host, &mut im);
        estado().impressas.insert(k, im);
    }
}

/// `SombraDecal.assar`: cada face ativa ganha um retângulo de texels numa textura só.
fn assar(host: &mut dyn ClientHost, im: &mut Impressa) {
    im.assada = true;
    let s = &im.s;
    let lich = s.modo == sd_modo_lichtenberg();
    let t_bloco = if lich { TEXELS.max(40) } else { TEXELS } as f32;
    let inten = if lich { 0.95 } else { INTENSIDADE };
    let halo = if lich { 1.0 } else { HALO };
    let h_l = if lich { (s.d[0] * s.d[0] + s.d[1] * s.d[1] + s.d[2] * s.d[2]).sqrt() } else { 1.0 };
    let dn = [s.d[0] / h_l, s.d[1] / h_l, s.d[2] / h_l];
    // Os planos (faces no mesmo plano contam juntas para a visibilidade).
    let mut planos: HashMap<(u8, i32), usize> = HashMap::new();
    let id_plano: Vec<usize> = s
        .faces
        .iter()
        .map(|f| {
            let base = f.pos[sd::eixo_lado(f.lado)];
            let chave = (f.lado, ((base as f32 + plano(f).4) * 16.0).round() as i32);
            let n = planos.len();
            *planos.entry(chave).or_insert(n)
        })
        .collect();
    let gcel = s.celula;
    let mut blocos: Vec<Vec<[f32; 2]>> = Vec::new();
    // (face, x0, y0, w, h, atlas x, atlas y, halo da face)
    let mut rects: Vec<(usize, usize, usize, usize, usize, usize, usize, f32)> = Vec::new();
    let mut area = 0usize;
    for (i, f) in s.faces.iter().enumerate() {
        let (s0, s1, t0, t1, pp) = plano(f);
        let n = sd::vetor_lado(f.lado);
        let incid = (n[0] as f32 * s.d[0] + n[1] as f32 * s.d[1] + n[2] as f32 * s.d[2]).abs();
        let halo_face = if lich { halo } else { halo * (incid * 1.6).clamp(0.15, 1.0) };
        let bp = f.pos;
        let mut rasante = 1.0f32;
        if lich {
            let fx = bp[0] as f64 + (s0 + s1) as f64 * 0.5 - s.o[0];
            let mut fy = bp[1] as f64 + 0.5 - s.o[1];
            let fz = bp[2] as f64 + (t0 + t1) as f64 * 0.5 - s.o[2];
            if sd::eixo_lado(f.lado) == 1 {
                fy = bp[1] as f64 + pp as f64 - s.o[1];
            }
            let fl = (fx * fx + fy * fy + fz * fz).sqrt().max(1e-4);
            let inc = ((n[0] as f64 * fx + n[1] as f64 * fy + n[2] as f64 * fz) / fl).abs() as f32;
            rasante = ((inc - 0.12) / 0.45).clamp(0.0, 1.0);
            if rasante <= 0.01 {
                continue;
            }
        }
        let tw = (((s1 - s0) * t_bloco - 0.001).ceil() as usize).max(1);
        let th = (((t1 - t0) * t_bloco - 0.001).ceil() as usize).max(1);
        let mut px = vec![[0.0f32; 2]; tw * th];
        let (mut cx0, mut cy0, mut cx1, mut cy1) = (tw as i64, th as i64, -1i64, -1i64);
        for ty in 0..th {
            for tx in 0..tw {
                let ss = s1.min(s0 + (tx as f32 + 0.5) / t_bloco);
                let tt = t1.min(t0 + (ty as f32 + 0.5) / t_bloco);
                let p = ponto(f.lado, ss, tt, pp);
                let q = [bp[0] as f64 + p[0] as f64 - s.o[0], bp[1] as f64 + p[1] as f64 - s.o[1], bp[2] as f64 + p[2] as f64 - s.o[2]];
                let mut a = (q[0] * s.u[0] as f64 + q[1] * s.u[1] as f64 + q[2] * s.u[2] as f64) as f32;
                let mut b = (q[0] * s.v[0] as f64 + q[1] * s.v[1] as f64 + q[2] * s.v[2] as f64) as f32;
                if lich {
                    let prof = q[0] * dn[0] as f64 + q[1] * dn[1] as f64 + q[2] * dn[2] as f64;
                    if prof < 0.05 {
                        continue;
                    }
                    let kk = (h_l as f64 / prof) as f32;
                    a *= kk;
                    b *= kk;
                }
                let mx = (a - s.a0) / s.celula;
                let my = (b - s.b0) / s.celula;
                if mx < -1.0 || my < -1.0 || mx > (s.w + 1) as f32 || my > (s.h + 1) as f32 {
                    continue;
                }
                if !visivel(s, &id_plano, i, (a - s.a0) / gcel, (b - s.b0) / gcel) {
                    continue;
                }
                let sv = amostrar(&im.sil, s.w, s.h, mx, my);
                let hv = amostrar(&im.halo, s.w, s.h, mx, my);
                if sv < 0.004 && hv < 0.004 {
                    continue;
                }
                px[ty * tw + tx] = [sv * rasante, hv * rasante];
                cx0 = cx0.min(tx as i64);
                cy0 = cy0.min(ty as i64);
                cx1 = cx1.max(tx as i64);
                cy1 = cy1.max(ty as i64);
            }
        }
        if cx1 < 0 {
            continue;
        }
        let cx0 = (cx0 - 1).max(0) as usize;
        let cy0 = (cy0 - 1).max(0) as usize;
        let cx1 = (cx1 + 1).min(tw as i64 - 1) as usize;
        let cy1 = (cy1 + 1).min(th as i64 - 1) as usize;
        let (cw, ch) = (cx1 - cx0 + 1, cy1 - cy0 + 1);
        let mut rec = Vec::with_capacity(cw * ch);
        for y in 0..ch {
            rec.extend_from_slice(&px[(cy0 + y) * tw + cx0..(cy0 + y) * tw + cx0 + cw]);
        }
        blocos.push(rec);
        rects.push((i, cx0, cy0, cw, ch, 0, 0, halo_face));
        area += (cw + 2) * (ch + 2);
    }
    im.face.clear();
    im.cantos.clear();
    im.uvs.clear();
    if rects.is_empty() {
        return;
    }
    // O empacotamento em prateleiras, os mais altos primeiro.
    let mut ordem: Vec<usize> = (0..rects.len()).collect();
    ordem.sort_by(|a, b| rects[*b].4.cmp(&rects[*a].4));
    let mut largura = (((area as f64).sqrt() * 1.15).ceil() as usize).clamp(16, 4096);
    for r in &rects {
        largura = largura.max(r.3 + 2);
    }
    largura = (largura + 3) & !3;
    let (mut x, mut y, mut linha) = (0usize, 0usize, 0usize);
    for &k in &ordem {
        let r = &mut rects[k];
        if x + r.3 + 2 > largura {
            x = 0;
            y += linha;
            linha = 0;
        }
        r.5 = x + 1;
        r.6 = y + 1;
        x += r.3 + 2;
        linha = linha.max(r.4 + 2);
    }
    let altura = (y + linha + 3) & !3;
    let mut img = vec![128u8; largura * altura * 4];
    for p in img.chunks_exact_mut(4) {
        p[3] = 255;
    }
    for (k, r) in rects.iter().enumerate() {
        let rec = &blocos[k];
        let (cw, ch) = (r.3 as i64, r.4 as i64);
        for yy in -1..=ch {
            for xx in -1..=cw {
                let sx = xx.clamp(0, cw - 1) as usize;
                let sy = yy.clamp(0, ch - 1) as usize;
                let [sv, hv] = rec[sy * cw as usize + sx];
                let c = if lich { cor_queimado(sv, hv, inten) } else { cor(sv, hv, inten, r.7) };
                let ix = (r.5 as i64 + xx) as usize;
                let iy = (r.6 as i64 + yy) as usize;
                let o = (iy * largura + ix) * 4;
                img[o..o + 4].copy_from_slice(&c);
            }
        }
    }
    let tex = {
        let mut e = estado();
        e.proxima_textura += 1;
        id(&format!("hand_of_god:sombra/{}", e.proxima_textura))
    };
    if let Some(velha) = im.tex.take() {
        let _ = host.release_dynamic_texture(&velha);
    }
    if host.create_dynamic_texture(&tex, largura as u32, altura as u32, 1, &img).is_err() {
        registro!("[Hand of God] impressão de sombra {}: textura recusada ({largura}x{altura})", s.id);
        return;
    }
    im.tex = Some(tex);
    im.tex_tam = [largura as u32, altura as u32];
    let (mut mn, mut mx) = ([f64::MAX; 3], [f64::MIN; 3]);
    for r in &rects {
        let f = &s.faces[r.0];
        let (s0, s1, t0, t1, pp) = plano(f);
        let sa = s0 + r.1 as f32 / t_bloco;
        let sb = s1.min(s0 + (r.1 + r.3) as f32 / t_bloco);
        let ta = t0 + r.2 as f32 / t_bloco;
        let tb = t1.min(t0 + (r.2 + r.4) as f32 / t_bloco);
        let off = if matches!(f.lado, 1 | 3 | 5) { 0.002 } else { -0.002 };
        let mut c4 = [[0.0f64; 3]; 4];
        for (v, (ss, tt)) in [(sa, ta), (sb, ta), (sb, tb), (sa, tb)].into_iter().enumerate() {
            let p = ponto(f.lado, ss, tt, pp + off);
            c4[v] = [f.pos[0] as f64 + p[0] as f64, f.pos[1] as f64 + p[1] as f64, f.pos[2] as f64 + p[2] as f64];
            for k in 0..3 {
                mn[k] = mn[k].min(c4[v][k]);
                mx[k] = mx[k].max(c4[v][k]);
            }
        }
        let ws = (sb - sa) * t_bloco;
        let wt = (tb - ta) * t_bloco;
        im.uvs.push([
            r.5 as f32 / largura as f32,
            r.6 as f32 / altura as f32,
            (r.5 as f32 + ws) / largura as f32,
            (r.6 as f32 + wt) / altura as f32,
        ]);
        im.cantos.push(c4);
        im.face.push(r.0);
    }
    im.ok = vec![true; im.face.len()];
    im.caixa = [mn[0], mn[1], mn[2], mx[0], mx[1], mx[2]];
    let sid = im.s.id;
    conferir_uma(host, im);
    registro!(
        "[Hand of God] impressão de sombra {} assada: {}x{}, {} de {} faces à mostra, caixa {:?}",
        sid,
        largura,
        altura,
        im.ok.iter().filter(|o| **o).count(),
        im.ok.len(),
        im.caixa.map(|v| v.round())
    );
}

fn conferir_uma(host: &dyn ClientHost, im: &mut Impressa) {
    let Some(level) = host.camera().and_then(|c| host.level(&c.dimension)) else { return };
    for (k, fi) in im.face.iter().enumerate() {
        let f = &im.s.faces[*fi];
        im.ok[k] = level
            .block_state(host, f.pos)
            .is_some_and(|st| !host.block_states().is_air(st).unwrap_or(false) && nome_bloco(host, st) == f.estado);
    }
}

/// `SombraDecal.conferirBlocos`: a face some quando o bloco dela muda.
fn conferir_blocos(host: &dyn ClientHost) {
    let mut e = estado();
    for im in e.impressas.values_mut() {
        if im.assada && !im.face.is_empty() {
            conferir_uma(host, im);
        }
    }
}

/// `SombraCliente.desenhar` e `SombraDecal.desenhar`.
pub fn desenhar(view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let cam = view.camera_position();
    let e = estado();
    if e.pipe.is_none() && !e.impressas.is_empty() {
        static AVISOU: std::sync::Once = std::sync::Once::new();
        AVISOU.call_once(|| registro!("[Hand of God] impressão de sombra: sem pipeline para desenhar"));
    }
    if let Some(pipe) = e.pipe {
        for im in e.impressas.values() {
            let Some(tex) = &im.tex else { continue };
            let c = [(im.caixa[0] + im.caixa[3]) * 0.5, (im.caixa[1] + im.caixa[4]) * 0.5, (im.caixa[2] + im.caixa[5]) * 0.5];
            if dist(c, cam) > 400.0 {
                continue;
            }
            let mut out = Vec::with_capacity(im.face.len() * 96);
            for (k, c4) in im.cantos.iter().enumerate() {
                if !im.ok[k] {
                    continue;
                }
                let [u0, v0, u1, v1] = im.uvs[k];
                for (v, uv) in [[u0, v0], [u1, v0], [u1, v1], [u0, v1]].into_iter().enumerate() {
                    let p = [(c4[v][0] - cam[0]) as f32, (c4[v][1] - cam[1]) as f32, (c4[v][2] - cam[2]) as f32];
                    crate::tkv::vertice(&mut out, p, uv, [255, 255, 255, 255]);
                }
            }
            if out.is_empty() {
                continue;
            }
            let b = mod_api::DrawBindings::new().texture("Sombra", mod_api::TextureSource::DynamicTexture(tex));
            let _ = draw.draw_vertices(pipe, &[&out], None, mod_api::MeshDraw::vertices(0..(out.len() / 24) as u32), &b);
        }
    }
    // O brilho e o feixe do clarão.
    if e.apagando.is_empty() {
        return;
    }
    let le = view.camera_left();
    let dir_t = [-le[0], -le[1], -le[2]];
    let cima = view.camera_up();
    let mut out = Vec::new();
    for a in &e.apagando {
        let t = a.inicio.elapsed().as_secs_f32();
        if t >= 0.224 {
            continue;
        }
        let k = (1.0 - t / 0.224).max(0.0);
        let c = add(a.centro, mul(a.dir, a.tamanho as f64 * 0.6));
        let p = [(c[0] - cam[0]) as f32, (c[1] - cam[1]) as f32, (c[2] - cam[2]) as f32];
        crate::tkv::brilho_tela(&mut out, p, a.tamanho * (1.6 + 1.4 * (1.0 - k)), [0.95 * k; 3], dir_t, cima);
        // `feixe`: uma fita do jogador para trás do mob, que some para o lado do jogador.
        let de = sub(a.centro, mul(a.dir, 7.0));
        let ate = add(a.centro, mul(a.dir, 0.6));
        let eixo = sub(ate, de);
        let meio = add(de, mul(eixo, 0.5));
        let lado = cross(eixo, sub(meio, cam));
        if dot(lado, lado) < 1e-8 {
            continue;
        }
        let lado = mul(norm(lado), a.tamanho as f64 * 0.9);
        let al = 0.35 * k;
        let g = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        for (q, u, vv, cc) in [
            (sub(de, lado), 0.0, 0.5, 0.0),
            (add(de, lado), 1.0, 0.5, 0.0),
            (add(ate, lado), 1.0, 0.5, al),
            (sub(ate, lado), 0.0, 0.5, al),
        ] {
            let p = [(q[0] - cam[0]) as f32, (q[1] - cam[1]) as f32, (q[2] - cam[2]) as f32];
            crate::tkv::vertice(&mut out, p, [u, vv], [g(cc), g(cc), g(cc), 255]);
        }
    }
    drop(e);
    crate::tkv::aditivo(draw, &id(TEX_BRILHO), &out);
}

pub fn limpar(host: &mut dyn ClientHost) {
    let velhas: Vec<Identifier> = {
        let mut e = estado();
        e.gestos.clear();
        e.apagando.clear();
        e.dimensao.clear();
        e.marcas.clear();
        let v = e.impressas.values_mut().filter_map(|i| i.tex.take()).collect();
        e.impressas.clear();
        v
    };
    for t in velhas {
        let _ = host.release_dynamic_texture(&t);
    }
}

/// Quantas sombras o cliente tem (para o painel e os testes).
#[allow(dead_code)]
pub fn quantas() -> usize {
    estado().impressas.len()
}

// ---- As marcas da Eletrocinese (`Lichtenberg`) ------------------------------------------------

const RAIO_MARCA: f32 = 3.5;
const MAX_MARCAS: usize = 40;

/// `Lichtenberg.galho`: um caminho que se abre em galhos cada vez mais finos.
#[allow(clippy::too_many_arguments)]
fn galho(m: &mut [u8], n: usize, mut x: f32, mut y: f32, mut ang: f32, comp: f32, esp: f32, r: &mut u64, prof: u32) {
    let rnd = |r: &mut u64| {
        *r ^= *r << 13;
        *r ^= *r >> 7;
        *r ^= *r << 17;
        (*r >> 40) as f32 / (1u64 << 24) as f32
    };
    let passo = 1.2f32;
    let mut s = 0.0;
    while s < comp {
        let k = 1.0 - s / comp;
        let raio = (esp * (0.35 + 0.65 * k)).max(0.6);
        let val = (150.0 + 105.0 * k) as u8;
        let ri = raio.ceil() as i32;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                if (dx * dx + dy * dy) as f32 > raio * raio {
                    continue;
                }
                let (px, py) = (x as i32 + dx, y as i32 + dy);
                if px >= 0 && py >= 0 && (px as usize) < n && (py as usize) < n {
                    let c = &mut m[py as usize * n + px as usize];
                    *c = (*c).max(val);
                }
            }
        }
        ang += (rnd(r) - 0.5) * 0.7;
        x += ang.cos() * passo;
        y += ang.sin() * passo;
        s += passo;
        if prof < 4 && rnd(r) < 0.09 {
            let lado = if rnd(r) < 0.5 { -1.0 } else { 1.0 };
            galho(m, n, x, y, ang + lado * (0.4 + 0.5 * rnd(r)), (comp - s) * (0.45 + 0.3 * rnd(r)), esp * 0.6, r, prof + 1);
        }
    }
}

/// `Lichtenberg.marcar`: guarda a marca para montar num tick seguinte (uma por tick).
pub fn marca_lichtenberg(_host: &mut dyn ClientHost, ponto: V3, id: i64, semente: u64) {
    estado().marcas.push_back((ponto, id, semente));
}

fn montar_marca_pendente(host: &mut dyn ClientHost) {
    let Some((ponto, id, semente)) = estado().marcas.pop_front() else { return };
    let t0 = Instant::now();
    montar_lichtenberg(host, ponto, id, semente);
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    if ms > 8.0 {
        registro!("[Hand of God] marca de raio {id} montada em {ms:.1} ms");
    }
}

/// `Lichtenberg.marcar`: a figura de Lichtenberg queimada em volta de onde o raio caiu.
fn montar_lichtenberg(host: &mut dyn ClientHost, ponto: V3, id: i64, semente: u64) {
    let Some(level) = host.camera().and_then(|c| host.level(&c.dimension)) else { return };
    let n = 96usize;
    let cel = 2.0 * RAIO_MARCA / n as f32;
    let mut mascara = vec![0u8; n * n];
    let mut r = semente | 1;
    let meio = n as f32 * 0.5;
    let galhos = 5 + (semente % 3) as usize;
    for i in 0..galhos {
        let ang = i as f32 / galhos as f32 * std::f32::consts::TAU + ((semente >> (i * 5)) % 100) as f32 / 100.0 * 0.8;
        let comp = meio * (0.6 + 0.35 * ((semente >> (i * 3 + 1)) % 100) as f32 / 100.0);
        galho(&mut mascara, n, meio, meio, ang, comp, 2.6, &mut r, 0);
    }
    let perto = dilatar(&mascara, n, n, 2);
    let o = [ponto[0], ponto[1] + 1.0, ponto[2]];
    let d = [0.0, -1.0, 0.0];
    let (u, v) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    let a0 = -RAIO_MARCA;
    let b0 = -RAIO_MARCA;
    let mut cache = HashMap::new();
    let mut grade = vec![-1i16; n * n];
    let mut faces: Vec<Face> = Vec::new();
    let mut indice: HashMap<([i32; 3], u8, [u8; 6]), usize> = HashMap::new();
    for y in 0..n {
        for x in 0..n {
            if !perto[y * n + x] {
                continue;
            }
            let a = a0 as f64 + (x as f64 + 0.5) * cel as f64;
            let b = b0 as f64 + (y as f64 + 0.5) * cel as f64;
            let alvo = add(add(o, d), add(mul(u, a), mul(v, b)));
            let dir = norm(sub(alvo, o));
            let Some(Batida::Face(f)) = raio(host, level, o, dir, 4.5, &mut cache) else { continue };
            let chave = (f.pos, f.lado, f.caixa);
            let fi = match indice.get(&chave) {
                Some(i) => *i,
                None => {
                    if faces.len() >= sd::MAX_FACES {
                        continue;
                    }
                    indice.insert(chave, faces.len());
                    faces.push(f);
                    faces.len() - 1
                }
            };
            grade[y * n + x] = fi as i16;
        }
    }
    if faces.is_empty() {
        return;
    }
    let s = SombraDados {
        id,
        tick: 0,
        modo: sd_modo_lichtenberg(),
        o,
        d: [0.0, -1.0, 0.0],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
        a0,
        b0,
        celula: cel,
        w: n,
        h: n,
        mascara,
        grade,
        faces,
    };
    let velhas: Vec<Identifier> = {
        let mut e = estado();
        let mut locais: Vec<i64> = e.impressas.keys().copied().filter(|k| *k < 0).collect();
        let mut v = Vec::new();
        // As mais antigas (ids mais perto de zero, pois descem) saem primeiro.
        locais.sort_by(|a, b| b.cmp(a));
        while locais.len() >= MAX_MARCAS {
            let k = locais.remove(0);
            if let Some(t) = e.impressas.remove(&k).and_then(|i| i.tex) {
                v.push(t);
            }
        }
        v
    };
    for t in velhas {
        let _ = host.release_dynamic_texture(&t);
    }
    let (sil, halo) = processar_mascara(&s);
    estado().impressas.insert(
        s.id,
        Impressa { s, sil, halo, tex: None, tex_tam: [0, 0], face: Vec::new(), cantos: Vec::new(), uvs: Vec::new(), ok: Vec::new(), caixa: [0.0; 6], assada: false },
    );
    assar_pendentes(host);
}
