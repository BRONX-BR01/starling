//! Manipulação da Matéria no cliente (`DesintegracaoCliente` + `Poeira` + `CapturaCorpo`): o estalo
//! de dedos, o corpo do mob capturado em pedaços com a textura dele, a frente de dissolução que
//! atravessa o corpo com o vento e o pó que espirala, fica cinza e some.
//!
//! O jar captura o que o renderizador do mob desenhou. Aqui o corpo vem do modelo do mob
//! (`bake_layer`) na pose do último quadro (`living_model_posed`), com a textura do mob.
use crate::comum::*;
use crate::rede::{self, Desintegrar, Estalo};
use mod_api::{ClientHost, Identifier, RenderPipelineRef, SoundPlay, SoundSource, WorldDepth};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

pub const PIPE_PELE: &str = "hand_of_god:pele";
pub const PIPE_PO: &str = "hand_of_god:po";

/// `DesintegracaoCliente.DURACAO_ESTALO`.
const DURACAO_ESTALO: f32 = 0.85;
/// `Config.DESINT_*` do cliente.
const TAMANHO_FRAGMENTO: f32 = 0.09;
const FRAGMENTOS_MOB: usize = 1600;
const FRAGMENTOS_TOTAL: usize = 14000;
const TURBULENCIA: f32 = 1.0;
const VIDA_MIN: f32 = 3.0;
const VIDA_MAX: f32 = 5.0;
const COLISAO_CHAO: bool = true;
const VOZES: usize = 8;
const ALCANCE: f64 = 64.0;
/// `Poeira.DESINTEGRACAO`.
const COR_PO: [f32; 3] = [0.6, 0.57, 0.52];

/// `Poeira.Estilo`: o jeito do pó (a Matéria, ou a fumaça da silhueta do Void).
#[derive(Clone, Copy)]
pub struct Estilo {
    pub cor_po: [f32; 3],
    pub brilho: f32,
    pub crescer: f32,
    pub vento_y: f32,
    pub vida_min: f32,
    pub vida_max: f32,
    pub subida: f32,
    pub gravidade: f32,
    pub empurrao: f32,
    /// O corpo vira uma silhueta preta antes de se soltar.
    pub preto: bool,
    /// Segundos parado (a estátua carbonizada da Eletrocinese) antes de a frente começar.
    pub atraso: f32,
}

/// `Poeira.DESINTEGRACAO`.
const DESINTEGRACAO: Estilo = Estilo {
    cor_po: COR_PO,
    brilho: 0.6,
    crescer: 0.0,
    vento_y: 0.0,
    vida_min: -1.0,
    vida_max: -1.0,
    subida: 0.5,
    gravidade: 0.32,
    empurrao: 0.35,
    preto: false,
    atraso: 0.0,
};
const DT: f32 = 0.05;
const ARRASTO: f32 = 1.4;

/// A pose de um mob no último quadro: cada parte pelo caminho de nomes, com a pose local
/// (posição em texels, rotação em radianos, escala) e se está visível.
struct Pose {
    camada: String,
    partes: HashMap<String, ([f32; 9], bool)>,
    corpo: f32,
    pos: [f64; 3],
    escala: f32,
    quando: Instant,
}

struct Poeira {
    estilo: Estilo,
    origem: [f64; 3],
    textura: Option<Identifier>,
    n: usize,
    cx: Vec<f32>,
    cy: Vec<f32>,
    cz: Vec<f32>,
    off: Vec<f32>,
    uv: Vec<f32>,
    uvc: Vec<[f32; 2]>,
    nrm: Vec<f32>,
    t_solta: Vec<f32>,
    vida: Vec<f32>,
    eixo: Vec<f32>,
    giro: Vec<f32>,
    p: Vec<[f32; 3]>,
    antes: Vec<[f32; 3]>,
    v: Vec<[f32; 3]>,
    solto: Vec<bool>,
    passos: usize,
    max_passos: usize,
    chao: f32,
    vento: [f32; 3],
    fim: f32,
    rnd: u64,
    meia_altura: f32,
}

#[derive(Default)]
struct Estado {
    estalos: HashMap<i32, Instant>,
    som_estalo: HashMap<i32, bool>,
    escondidas: HashMap<i32, Instant>,
    poses: HashMap<u32, Pose>,
    ativas: Vec<Poeira>,
    sons: Vec<(mod_api::SoundRef, [f64; 3], Instant)>,
    tecla_antes: bool,
    pele: Option<RenderPipelineRef>,
    po: Option<RenderPipelineRef>,
    /// As camadas já assadas (`bake_layer`), para capturar um corpo a cada quadro.
    camadas: HashMap<String, Option<mod_api::ModelPart>>,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| Mutex::new(Estado::default()));
/// Se as poses dos mobs são guardadas a cada quadro (a Matéria escolhida, ou um estalo no ar).
static GRAVANDO: AtomicBool = AtomicBool::new(false);

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn suave(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + (b - a) * t
}

fn rnd(s: &mut u64) -> f32 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 40) as f32 / (1u64 << 24) as f32
}

// ---- Os pipelines -------------------------------------------------------------------------

/// Posição, uv, cor (a cor do pó e o alfa) e a mistura (cinza, brilho, luz).
fn formato() -> Option<mod_api::VertexFormat> {
    use mod_api::{VertexAttributeFormat as F, VertexFormat, VertexStepMode};
    VertexFormat::builder(VertexStepMode::Vertex)
        .attribute("Position", F::Float32x3)
        .attribute("UV0", F::Float32x2)
        .attribute("Color", F::Unorm8x4)
        .attribute("Mistura", F::Unorm8x4)
        .build()
        .ok()
}

pub fn registrar_pipelines(event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    use mod_api::{PipelineBlend, RenderPipeline};
    let Some(fmt) = formato() else { return };
    let id = |s: &str| Identifier::parse(s).expect("id");
    let mut amostra = mod_api::Sampler::new(mod_api::SamplerFilter::Nearest, mod_api::SamplerAddress::ClampToEdge);
    amostra.max_lod = Some(0.0);
    let base = |nome: &str, blend: PipelineBlend| {
        RenderPipeline::new(id(nome), id("hand_of_god:core/po"), blend, WorldDepth::Tested)
            .vertex_shader(id("hand_of_god:core/po"))
            .vertex_binding(0, fmt.clone())
            .sampler("Pele", amostra)
            .cull(false)
            .optional()
    };
    // O corpo ainda inteiro (`RenderType.entityCutoutNoCull`) e o pó solto, que esmaece.
    event.register(base(PIPE_PELE, PipelineBlend::Opaque));
    event.register(base(PIPE_PO, PipelineBlend::Translucent).depth_write(false));
}

pub fn definir_pipelines(pega: impl Fn(&Identifier) -> Option<RenderPipelineRef>) {
    let pega = |id: &str| Identifier::parse(id).ok().and_then(|i| pega(&i));
    let mut e = estado();
    e.pele = pega(PIPE_PELE);
    e.po = pega(PIPE_PO);
}

// ---- A pose do mob ------------------------------------------------------------------------

/// `living_model_posed`: guarda a pose do mob neste quadro, para capturar o corpo no estalo.
pub fn gravar(event: &mut mod_api::LivingModelPosedEvent<'_>) {
    if !GRAVANDO.load(Ordering::Relaxed) || event.entity.distance_to_camera_sq > 128.0 * 128.0 {
        return;
    }
    let Some(viva) = &event.entity.living else { return };
    // Só o corpo (`<mob>#main`): a armadura e as camadas de cima também posam e tomariam o lugar dele.
    if !event.layer.ends_with("#main") {
        return;
    }
    let modelo = &*event.model;
    let mut partes = HashMap::new();
    fn andar(modelo: &dyn mod_api::FrameModel, i: usize, caminho: String, partes: &mut HashMap<String, ([f32; 9], bool)>) {
        let Some(p) = modelo.part_at(i) else { return };
        partes.insert(caminho.clone(), (*p.local_pose, p.visible));
        let mut filho = p.first_child;
        while let Some(f) = filho {
            let Some(fp) = modelo.part_at(f) else { break };
            let c = if caminho.is_empty() { fp.name.to_string() } else { format!("{caminho}/{}", fp.name) };
            andar(modelo, f, c, partes);
            filho = fp.next_sibling;
        }
    }
    let raiz = modelo.root().index;
    andar(modelo, raiz, String::new(), &mut partes);
    let pose = Pose {
        camada: event.layer.to_string(),
        partes,
        corpo: viva.body_rot,
        pos: event.entity.position,
        escala: viva.scale,
        quando: Instant::now(),
    };
    estado().poses.insert(event.entity.id, pose);
}

// ---- Matrizes -----------------------------------------------------------------------------

type M4 = [f32; 16];

fn m_ident() -> M4 {
    let mut m = [0.0; 16];
    m[0] = 1.0;
    m[5] = 1.0;
    m[10] = 1.0;
    m[15] = 1.0;
    m
}

fn m_mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| {
        let (c, r) = (i / 4, i % 4);
        (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum()
    })
}

fn m_trans(x: f32, y: f32, z: f32) -> M4 {
    let mut m = m_ident();
    m[12] = x;
    m[13] = y;
    m[14] = z;
    m
}

fn m_escala(x: f32, y: f32, z: f32) -> M4 {
    let mut m = m_ident();
    m[0] = x;
    m[5] = y;
    m[10] = z;
    m
}

fn m_rx(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    let mut m = m_ident();
    m[5] = c;
    m[6] = s;
    m[9] = -s;
    m[10] = c;
    m
}

fn m_ry(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    let mut m = m_ident();
    m[0] = c;
    m[2] = -s;
    m[8] = s;
    m[10] = c;
    m
}

fn m_rz(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    let mut m = m_ident();
    m[0] = c;
    m[1] = s;
    m[4] = -s;
    m[5] = c;
    m
}

fn m_ponto(m: &M4, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r])
}

fn m_dir(m: &M4, p: [f32; 3]) -> [f32; 3] {
    let v: [f32; 3] = std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2]);
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
    [v[0] / l, v[1] / l, v[2] / l]
}

// ---- A captura do corpo (`CapturaCorpo`) ----------------------------------------------------

struct Quad {
    p: [[f32; 3]; 4],
    u: [[f32; 2]; 4],
    n: [f32; 3],
    /// A parte do primeiro e do segundo nível do modelo (`CapturaCorpo.parte0/parte1`), -1 sem.
    parte: [i32; 2],
}

fn textura_de(camada: &str) -> Option<Identifier> {
    let nome = camada.strip_prefix("minecraft:").unwrap_or(camada);
    let tex = crate::texturas::TEXTURAS.iter().find(|(c, _)| *c == nome).map(|(_, t)| *t)?;
    Identifier::parse(&format!("minecraft:textures/{tex}.png")).ok()
}

/// O corpo do mob como quads no espaço do mundo, relativos à posição dele
/// (`LivingEntityRenderer.render` + `ModelPart.render`).
fn capturar(host: &dyn ClientHost, pose: &Pose) -> Vec<Quad> {
    let Some(raiz) = host.bake_layer(&pose.camada) else { return Vec::new() };
    capturar_de(&raiz, pose)
}

/// Um quad do corpo, no mundo, relativo à posição do mob.
pub struct QuadMundo {
    pub p: [[f32; 3]; 4],
    pub u: [[f32; 2]; 4],
    pub n: [f32; 3],
    pub parte: [i32; 2],
}

/// A textura da camada do mob `id` (para os pedaços da Telecinese).
pub fn textura(id: u32) -> Option<Identifier> {
    let e = estado();
    textura_de(&e.poses.get(&id)?.camada)
}

/// Os pipelines do corpo inteiro e do pó (formato de 28 bytes: posição, uv, cor, mistura).
pub fn pipes() -> (Option<RenderPipelineRef>, Option<RenderPipelineRef>) {
    let e = estado();
    (e.pele, e.po)
}

/// O corpo do mob `id` como ele se desenhou no último quadro (para a pele de energia da
/// Telecinese): a posição dele e os quads relativos a ela.
pub fn corpo(host: &dyn ClientHost, id: u32) -> Option<([f64; 3], Vec<QuadMundo>)> {
    let mut e = estado();
    let e = &mut *e;
    let pose = e.poses.get(&id)?;
    if pose.quando.elapsed().as_secs_f32() > 0.5 {
        return None;
    }
    let raiz = e.camadas.entry(pose.camada.clone()).or_insert_with(|| host.bake_layer(&pose.camada)).as_ref()?;
    let quads = capturar_de(raiz, pose).into_iter().map(|q| QuadMundo { p: q.p, u: q.u, n: q.n, parte: q.parte }).collect();
    Some((pose.pos, quads))
}

fn capturar_de(raiz: &mod_api::ModelPart, pose: &Pose) -> Vec<Quad> {
    let s = pose.escala.max(0.01);
    let corpo = m_mul(
        &m_mul(&m_escala(s, s, s), &m_ry((180.0 - pose.corpo).to_radians())),
        &m_mul(&m_escala(-1.0, -1.0, 1.0), &m_trans(0.0, -1.501, 0.0)),
    );
    let mut quads = Vec::new();
    #[allow(clippy::too_many_arguments)]
    fn andar(parte: &mod_api::ModelPart, caminho: &str, pai: &M4, pose: &Pose, quads: &mut Vec<Quad>, nivel: usize, ids: [i32; 2], contador: &mut i32) {
        let (l, vis) = pose.partes.get(caminho).copied().unwrap_or((
            [parte.x, parte.y, parte.z, parte.x_rot, parte.y_rot, parte.z_rot, parte.x_scale, parte.y_scale, parte.z_scale],
            parte.visible,
        ));
        if !vis || !parte.visible {
            return;
        }
        let mut m = m_mul(pai, &m_trans(l[0] / 16.0, l[1] / 16.0, l[2] / 16.0));
        m = m_mul(&m, &m_mul(&m_rz(l[5]), &m_mul(&m_ry(l[4]), &m_rx(l[3]))));
        if l[6] != 1.0 || l[7] != 1.0 || l[8] != 1.0 {
            m = m_mul(&m, &m_escala(l[6], l[7], l[8]));
        }
        if !parte.skip_draw {
            for poli in &parte.polygons {
                let v = poli.vertices;
                quads.push(Quad {
                    p: std::array::from_fn(|k| m_ponto(&m, [v[k].pos[0] / 16.0, v[k].pos[1] / 16.0, v[k].pos[2] / 16.0])),
                    u: std::array::from_fn(|k| [v[k].u, v[k].v]),
                    n: m_dir(&m, poli.normal),
                    parte: ids,
                });
            }
        }
        for (nome, filho) in parte.children() {
            let c = if caminho.is_empty() { nome.to_string() } else { format!("{caminho}/{nome}") };
            let mut f_ids = ids;
            if nivel < 2 {
                *contador += 1;
                f_ids[nivel] = *contador;
            }
            andar(filho, &c, &m, pose, quads, nivel + 1, f_ids, contador);
        }
    }
    let mut contador = 0;
    andar(raiz, "", &corpo, pose, &mut quads, 0, [-1, -1], &mut contador);
    quads
}

// ---- Os fragmentos (`Poeira.criar` e `subdividir`) ----------------------------------------

struct Frags {
    pos: Vec<f32>,
    uv: Vec<f32>,
    nrm: Vec<f32>,
    n: usize,
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()
}

fn subdividir(quads: &[Quad], tam: f32) -> Frags {
    let mut f = Frags { pos: Vec::new(), uv: Vec::new(), nrm: Vec::new(), n: 0 };
    for q in quads {
        let ls = dist3(q.p[0], q.p[1]).max(dist3(q.p[3], q.p[2]));
        let lt = dist3(q.p[0], q.p[3]).max(dist3(q.p[1], q.p[2]));
        if ls < 1e-5 && lt < 1e-5 {
            continue;
        }
        let ns = ((ls / tam).round() as i32).clamp(1, 96);
        let nt = ((lt / tam).round() as i32).clamp(1, 96);
        let canto = |f: &mut Frags, s: f32, t: f32| {
            for k in 0..3 {
                let a = lerp(s, q.p[0][k], q.p[1][k]);
                let b = lerp(s, q.p[3][k], q.p[2][k]);
                f.pos.push(lerp(t, a, b));
            }
            for k in 0..2 {
                let a = lerp(s, q.u[0][k], q.u[1][k]);
                let b = lerp(s, q.u[3][k], q.u[2][k]);
                f.uv.push(lerp(t, a, b));
            }
        };
        for ia in 0..ns {
            let (s0, s1) = (ia as f32 / ns as f32, (ia + 1) as f32 / ns as f32);
            for ib in 0..nt {
                let (t0, t1) = (ib as f32 / nt as f32, (ib + 1) as f32 / nt as f32);
                canto(&mut f, s0, t0);
                canto(&mut f, s1, t0);
                canto(&mut f, s1, t1);
                canto(&mut f, s0, t1);
                f.nrm.extend_from_slice(&q.n);
                f.n += 1;
            }
        }
    }
    f
}

/// `Poeira.hash`.
fn hash(x: i32, y: i32, z: i32, sal: i32) -> f32 {
    let mut h = x
        .wrapping_mul(374761393)
        .wrapping_add(y.wrapping_mul(668265263))
        .wrapping_add(z.wrapping_mul(1274126177))
        .wrapping_add(sal.wrapping_mul(1442695041));
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1274126177);
    h ^= ((h as u32) >> 16) as i32;
    (h & 0xFFFF) as f32 / 32767.5 - 1.0
}

/// `Poeira.ruidoValor`.
fn ruido(x: f32, y: f32, z: f32, sal: i32) -> f32 {
    let (x0, y0, z0) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);
    let s = |f: f32| f * f * (3.0 - 2.0 * f);
    let (fx, fy, fz) = (s(x - x0 as f32), s(y - y0 as f32), s(z - z0 as f32));
    let mut r = 0.0;
    for c in 0..8 {
        let (dx, dy, dz) = (c & 1, (c >> 1) & 1, (c >> 2) & 1);
        let w = (if dx == 1 { fx } else { 1.0 - fx }) * (if dy == 1 { fy } else { 1.0 - fy }) * (if dz == 1 { fz } else { 1.0 - fz });
        r += w * hash(x0 + dx, y0 + dy, z0 + dz, sal);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn criar(quads: &[Quad], origem: [f64; 3], textura: Option<Identifier>, orcamento: usize, m: &Desintegrar, estilo: Estilo) -> Option<Poeira> {
    let mut tam = TAMANHO_FRAGMENTO;
    let mut fr = None;
    for _ in 0..8 {
        let f = subdividir(quads, tam);
        let n = f.n;
        fr = Some(f);
        if n <= orcamento {
            break;
        }
        tam *= ((n as f64 / orcamento as f64).sqrt() * 1.04) as f32;
    }
    let fr = fr?;
    let n = fr.n;
    if n == 0 {
        return None;
    }
    let mut cx = vec![0.0; n];
    let mut cy = vec![0.0; n];
    let mut cz = vec![0.0; n];
    let mut off = vec![0.0; n * 12];
    let mut uvc = vec![[0.0; 2]; n];
    let (mut min_y, mut max_y) = (f32::MAX, f32::MIN);
    for i in 0..n {
        let (mut x0, mut y0, mut z0) = (0.0, 0.0, 0.0);
        for k in 0..4 {
            x0 += fr.pos[i * 12 + k * 3];
            y0 += fr.pos[i * 12 + k * 3 + 1];
            z0 += fr.pos[i * 12 + k * 3 + 2];
        }
        x0 *= 0.25;
        y0 *= 0.25;
        z0 *= 0.25;
        cx[i] = x0;
        cy[i] = y0;
        cz[i] = z0;
        min_y = min_y.min(y0);
        max_y = max_y.max(y0);
        for k in 0..4 {
            off[i * 12 + k * 3] = fr.pos[i * 12 + k * 3] - x0;
            off[i * 12 + k * 3 + 1] = fr.pos[i * 12 + k * 3 + 1] - y0;
            off[i * 12 + k * 3 + 2] = fr.pos[i * 12 + k * 3 + 2] - z0;
        }
        let u = &fr.uv[i * 8..i * 8 + 8];
        uvc[i] = [(u[0] + u[2] + u[4] + u[6]) * 0.25, (u[1] + u[3] + u[5] + u[7]) * 0.25];
    }
    let chao = 0.02f32.min(min_y);
    let vento = [m.vento_x, estilo.vento_y, m.vento_z];
    let mut r = m.semente | 1;
    let (mut mn, mut mx) = (f32::MAX, f32::MIN);
    for i in 0..n {
        let p = cx[i] * vento[0] + cy[i] * vento[1] + cz[i] * vento[2];
        mn = mn.min(p);
        mx = mx.max(p);
    }
    let faixa = (mx - mn).max(0.05);
    let (v_min, v_max) = (
        if estilo.vida_min > 0.0 { estilo.vida_min } else { VIDA_MIN.min(VIDA_MAX) },
        if estilo.vida_max > 0.0 { estilo.vida_max } else { VIDA_MIN.max(VIDA_MAX) },
    );
    let sal = (r >> 32) as i32;
    let mut t_solta = vec![0.0; n];
    let mut vida = vec![0.0; n];
    let mut eixo = vec![0.0; n * 3];
    let mut giro = vec![0.0; n];
    let mut ultimo: f32 = 0.0;
    for i in 0..n {
        let f = (mx - (cx[i] * vento[0] + cy[i] * vento[1] + cz[i] * vento[2])) / faixa;
        let ru = ruido(cx[i] * 2.6, cy[i] * 2.6, cz[i] * 2.6, sal) * 0.7 + ruido(cx[i] * 7.0, cy[i] * 7.0, cz[i] * 7.0, sal.wrapping_add(17)) * 0.3;
        t_solta[i] = estilo.atraso + m.duracao_frente * (f * 0.8 + 0.1 + 0.17 * ru).clamp(0.0, 1.0);
        vida[i] = v_min + rnd(&mut r) * (v_max - v_min);
        ultimo = ultimo.max(t_solta[i] + vida[i]);
        let e = [rnd(&mut r) * 2.0 - 1.0, rnd(&mut r) * 2.0 - 1.0, rnd(&mut r) * 2.0 - 1.0];
        let l = (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt().max(0.001);
        eixo[i * 3] = e[0] / l;
        eixo[i * 3 + 1] = e[1] / l;
        eixo[i * 3 + 2] = e[2] / l;
        giro[i] = (1.2 + 3.5 * rnd(&mut r)) * if rnd(&mut r) < 0.5 { 1.0 } else { -1.0 };
    }
    let fim = ultimo + 0.05;
    let p: Vec<[f32; 3]> = (0..n).map(|i| [cx[i], cy[i], cz[i]]).collect();
    Some(Poeira {
        estilo,
        origem,
        textura,
        n,
        cx,
        cy,
        cz,
        off,
        uv: fr.uv,
        uvc,
        nrm: fr.nrm,
        t_solta,
        vida,
        eixo,
        giro,
        antes: p.clone(),
        p,
        v: vec![[0.0; 3]; n],
        solto: vec![false; n],
        passos: 0,
        max_passos: (fim / DT).ceil() as usize + 2,
        chao,
        vento: [m.vento_x * m.vento_forca, estilo.vento_y * m.vento_forca, m.vento_z * m.vento_forca],
        fim,
        rnd: r,
        meia_altura: 0.3f32.max((max_y - 0.0f32.min(min_y)) * 0.5),
    })
}

fn curl_x(_x: f32, y: f32, z: f32, t: f32) -> f32 {
    2.3 * (2.3 * y + 0.9 * t + 1.3).cos() - 1.05 * (1.05 * z + 0.6 * t + 2.1).cos()
        + 0.45 * (4.6 * (4.6 * z + 1.1 * t).cos() - 2.1 * (2.1 * y + 0.4).cos())
}

fn curl_y(x: f32, _y: f32, z: f32, t: f32) -> f32 {
    2.3 * (2.3 * z + 0.7 * t + 0.2).cos() - 1.05 * (1.05 * x + 0.5 * t + 4.0).cos()
        + 0.45 * (4.6 * (4.6 * x + 1.3 * t + 0.7).cos() - 2.1 * (2.1 * z + 2.2).cos())
}

fn curl_z(x: f32, y: f32, _z: f32, t: f32) -> f32 {
    2.3 * (2.3 * x + 0.8 * t + 3.3).cos() - 1.05 * (1.05 * y + 0.4 * t + 0.9).cos()
        + 0.45 * (4.6 * (4.6 * y + 0.9 * t + 1.9).cos() - 2.1 * (2.1 * x + 1.4).cos())
}

impl Poeira {
    /// `Poeira.passo`: um tick do vento, da turbulência e do chão.
    fn passo(&mut self) {
        if self.passos >= self.max_passos {
            return;
        }
        self.antes.clone_from(&self.p);
        let t1 = (self.passos + 1) as f32 * DT;
        let w = self.vento;
        let tb = 0.85 * TURBULENCIA;
        for i in 0..self.n {
            if !self.solto[i] {
                if t1 < self.t_solta[i] {
                    continue;
                }
                self.solto[i] = true;
                let em = self.estilo.empurrao;
                let ev = if self.estilo.preto { 1.0 - em } else { 0.0 };
                self.v[i] = [
                    self.nrm[i * 3] * em + (rnd(&mut self.rnd) - 0.5) * 0.3 + w[0] * ev,
                    self.nrm[i * 3 + 1] * em + 0.15 + (rnd(&mut self.rnd) - 0.5) * 0.3 + w[1] * ev,
                    self.nrm[i * 3 + 2] * em + (rnd(&mut self.rnd) - 0.5) * 0.3 + w[2] * ev,
                ];
            }
            if t1 - self.t_solta[i] > self.vida[i] {
                continue;
            }
            let [x, y, z] = self.p[i];
            let mut a = [
                ARRASTO * (w[0] - self.v[i][0]),
                ARRASTO * (w[1] - self.v[i][1]) + self.estilo.subida - self.estilo.gravidade,
                ARRASTO * (w[2] - self.v[i][2]),
            ];
            if tb > 0.0 {
                a[0] += tb * curl_x(x, y, z, t1);
                a[1] += tb * curl_y(x, y, z, t1) * 0.7;
                a[2] += tb * curl_z(x, y, z, t1);
            }
            for k in 0..3 {
                self.v[i][k] += a[k] * DT;
            }
            let mut q = [x + self.v[i][0] * DT, y + self.v[i][1] * DT, z + self.v[i][2] * DT];
            if COLISAO_CHAO && q[1] < self.chao {
                q[1] = self.chao;
                if self.v[i][1] < 0.0 {
                    self.v[i][1] = -self.v[i][1] * 0.15;
                }
                self.v[i][0] *= 0.85;
                self.v[i][2] *= 0.85;
            }
            self.p[i] = q;
        }
        self.passos += 1;
    }

    fn terminou(&self) -> bool {
        self.passos as f32 * DT >= self.fim
    }
}

// ---- O estalo e a tecla ---------------------------------------------------------------------

/// Liga a gravação das poses (a Matéria está escolhida).
pub fn definir_gravando(ligado: bool) {
    let algum = !estado().estalos.is_empty();
    GRAVANDO.store(ligado || algum, Ordering::Relaxed);
}

/// `DesintegracaoCliente.mira`: o mob vivo na mira, até 64 blocos, sem atravessar blocos.
fn mira(host: &dyn ClientHost) -> Option<mod_api::EntityRef> {
    let eu = host.camera_entity()?;
    let olho = eu.eye_position(host)?;
    let dir = eu.view_vector(host)?;
    let fim_bloco = host.raycast(ALCANCE as f32).map(|h| dist(olho, [h.x, h.y, h.z]));
    let alcance = fim_bloco.unwrap_or(ALCANCE).min(ALCANCE);
    let fim = add(olho, mul(dir, alcance));
    let mn = [olho[0].min(fim[0]) - 1.0, olho[1].min(fim[1]) - 1.0, olho[2].min(fim[2]) - 1.0];
    let mx = [olho[0].max(fim[0]) + 1.0, olho[1].max(fim[1]) + 1.0, olho[2].max(fim[2]) + 1.0];
    let level = host.camera().and_then(|c| host.level(&c.dimension))?;
    let escondidas: Vec<i32> = estado().escondidas.keys().copied().collect();
    let mut melhor: Option<(f64, mod_api::EntityRef)> = None;
    let _ = level.visit_entities_in(host, mn, mx, &mut |e| {
        if e == eu || !crate::comum::parece_mob(host, e) || !e.is_alive(host).unwrap_or(true) || escondidas.contains(&(e.id() as i32)) {
            return std::ops::ControlFlow::Continue(());
        }
        if let Some(bb) = e.bounding_box(host)
            && let Some(t) = raio_caixa(olho, dir, bb)
            && t <= alcance
            && melhor.is_none_or(|m| t < m.0)
        {
            melhor = Some((t, e));
        }
        std::ops::ControlFlow::Continue(())
    });
    melhor.map(|m| m.1)
}

fn raio_caixa(o: V3, d: V3, b: [[f64; 3]; 2]) -> Option<f64> {
    let (mut t0, mut t1) = (0.0f64, f64::MAX);
    for i in 0..3 {
        if d[i].abs() < 1e-9 {
            if o[i] < b[0][i] || o[i] > b[1][i] {
                return None;
            }
            continue;
        }
        let a = (b[0][i] - o[i]) / d[i];
        let c = (b[1][i] - o[i]) / d[i];
        t0 = t0.max(a.min(c));
        t1 = t1.min(a.max(c));
    }
    (t0 <= t1).then_some(t0)
}

/// `DesintegracaoCliente.aoTick`: a tecla V (com Shift, em área), o pó andando, os sons.
pub fn tick(host: &mut dyn ClientHost, tecla: bool, shift: bool, livre: bool) {
    let apertou = {
        let mut e = estado();
        let a = tecla && !e.tecla_antes;
        e.tecla_antes = tecla;
        a
    };
    if apertou && livre {
        let alvo = if shift { None } else { mira(host) };
        if shift || alvo.is_some() {
            let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
            {
                let mut e = estado();
                e.estalos.insert(eu, Instant::now());
                e.som_estalo.insert(eu, false);
            }
            GRAVANDO.store(true, Ordering::Relaxed);
            if let Some(c) = rede::canais() {
                let m = rede::MateriaPedido { acao: if shift { 1 } else { 0 }, alvo: alvo.map_or(-1, |a| a.id() as i32) };
                let _ = c.materia_pedido.send(host, &m);
            }
        }
    }
    let mut e = estado();
    e.estalos.retain(|_, t| t.elapsed().as_secs_f32() <= DURACAO_ESTALO + 0.2);
    e.escondidas.retain(|_, t| t.elapsed().as_secs_f32() <= 3.0);
    e.poses.retain(|_, p| p.quando.elapsed().as_secs_f32() < 1.0);
    for p in e.ativas.iter_mut() {
        p.passo();
    }
    e.ativas.retain(|p| !p.terminou());
    e.sons.retain(|(_, _, t)| t.elapsed().as_secs_f32() < 8.0);
}

/// `DesintegracaoCliente.aoQuadro`: o som do estalo, 0,2 s depois do gesto.
pub fn quadro(host: &dyn ClientHost) {
    let tocar: Vec<i32> = {
        let mut e = estado();
        let Estado { som_estalo, estalos, .. } = &mut *e;
        let prontos: Vec<i32> = som_estalo
            .keys()
            .copied()
            .filter(|id| estalos.get(id).is_some_and(|t| t.elapsed().as_secs_f32() >= 0.2))
            .collect();
        som_estalo.retain(|id, _| !prontos.contains(id) && estalos.contains_key(id));
        prontos
    };
    let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
    for id in tocar {
        if id == eu {
            let mut s = SoundPlay::ui("hand_of_god:estalo");
            s.source = SoundSource::Players;
            let _ = host.play_local_sound(&s, 0);
        } else if let Some(ent) = host.entity(id.max(0) as u32)
            && let (Some(olho), Some(dir)) = (ent.eye_position(host), ent.view_vector(host))
        {
            let s = SoundPlay::at("hand_of_god:estalo", SoundSource::Players, add(olho, mul(dir, 0.4)));
            let _ = host.play_local_sound(&s, 0);
        }
    }
}

/// `Rede.Estalo`.
pub fn estalo(host: &mut dyn ClientHost, m: Estalo) {
    let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
    if m.jogador != eu {
        let mut e = estado();
        e.estalos.insert(m.jogador, Instant::now());
        e.som_estalo.insert(m.jogador, false);
    }
    GRAVANDO.store(true, Ordering::Relaxed);
}

/// `Rede.Desintegrar`: captura o corpo e solta o pó.
pub fn desintegrar(host: &mut dyn ClientHost, m: Desintegrar) {
    let id = m.entidade.max(0) as u32;
    let pose = estado().poses.remove(&id);
    estado().escondidas.insert(m.entidade, Instant::now());
    let Some(pose) = pose else { return };
    let quads = capturar(host, &pose);
    if quads.is_empty() {
        return;
    }
    let orcamento = FRAGMENTOS_MOB.min(60usize.max(FRAGMENTOS_TOTAL / m.grupo.max(1) as usize));
    let Some(po) = criar(&quads, pose.pos, textura_de(&pose.camada), orcamento, &m, DESINTEGRACAO) else { return };
    let centro = add(po.origem, [0.0, po.meia_altura as f64, 0.0]);
    estado().ativas.push(po);
    // `somPoeira`: até `VOZES` ao mesmo tempo; o mais longe cede o lugar.
    let cam = host.camera().map_or(centro, |c| c.position);
    let longe = {
        let e = estado();
        if e.sons.len() >= VOZES {
            e.sons
                .iter()
                .enumerate()
                .max_by(|a, b| dist(a.1.1, cam).total_cmp(&dist(b.1.1, cam)))
                .filter(|(_, s)| dist(s.1, cam) > dist(centro, cam))
                .map(|(i, s)| (i, s.0))
        } else {
            None
        }
    };
    let cheio = estado().sons.len() >= VOZES;
    if let Some((i, s)) = longe {
        s.stop(host);
        estado().sons.remove(i);
    } else if cheio {
        return;
    }
    let s = SoundPlay::at("hand_of_god:poeira", SoundSource::Neutral, centro);
    if let Some(r) = host.play_local_sound(&s, 0) {
        estado().sons.push((r, centro, Instant::now()));
    }
}

/// `SombraCliente.criarFumaca`: a silhueta preta do mob apagado pelo Void, que vira fumaça
/// cinza indo para `dir` (e um pouco para cima).
pub fn fumaca(host: &dyn ClientHost, id: u32, dir: [f64; 3], semente: u64) -> bool {
    estado().escondidas.insert(id as i32, Instant::now());
    let Some(pose) = estado().poses.remove(&id) else { return false };
    let quads = capturar(host, &pose);
    if quads.is_empty() {
        return false;
    }
    let d = norm([dir[0], dir[1] + 1.1, dir[2]]);
    let estilo = Estilo {
        cor_po: [0.36, 0.35, 0.34],
        brilho: 0.0,
        crescer: 1.8,
        vento_y: d[1] as f32,
        vida_min: 1.3,
        vida_max: 2.6,
        subida: 0.1,
        gravidade: 0.04,
        empurrao: 0.12,
        preto: true,
        atraso: 0.0,
    };
    let m = Desintegrar {
        entidade: id as i32,
        semente,
        vento_x: d[0] as f32,
        vento_z: d[2] as f32,
        vento_forca: 1.8,
        duracao_frente: 0.28,
        grupo: 1,
    };
    let Some(po) = criar(&quads, pose.pos, textura_de(&pose.camada), 900, &m, estilo) else { return false };
    estado().ativas.push(po);
    true
}

/// `EstatuaCliente`, simplificada: o mob atingido pelo raio vira carvão parado por `segundos` e
/// depois desmorona em cinza, de cima para baixo.
pub fn estatua(host: &dyn ClientHost, id: u32, segundos: f32, semente: u64) -> bool {
    estado().escondidas.insert(id as i32, Instant::now());
    let Some(pose) = estado().poses.remove(&id) else { return false };
    let quads = capturar(host, &pose);
    if quads.is_empty() {
        return false;
    }
    let estilo = Estilo {
        cor_po: [0.24, 0.23, 0.22],
        brilho: 0.0,
        crescer: 0.6,
        vento_y: -1.0,
        vida_min: 0.9,
        vida_max: 1.8,
        subida: 0.0,
        gravidade: 0.45,
        empurrao: 0.25,
        preto: true,
        atraso: segundos,
    };
    let m = Desintegrar {
        entidade: id as i32,
        semente,
        vento_x: 0.0,
        vento_z: 0.0,
        vento_forca: 0.6,
        duracao_frente: 1.2,
        grupo: 1,
    };
    let Some(po) = criar(&quads, pose.pos, textura_de(&pose.camada), 900, &m, estilo) else { return false };
    estado().ativas.push(po);
    true
}

/// Esconde o mob `id` por uns segundos (ele sumiu num efeito).
pub fn esconder(id: i32) {
    estado().escondidas.insert(id, Instant::now());
}

/// `DesintegracaoCliente.escondida`: o mob capturado não se desenha mais.
pub fn escondida(id: i32) -> bool {
    estado().escondidas.contains_key(&id)
}

/// `DesintegracaoCliente.pose`: (o quanto o braço levantou, o tranco do estalo).
pub fn pose(id: i32) -> Option<(f32, f32)> {
    let t = estado().estalos.get(&id)?.elapsed().as_secs_f32();
    if t > DURACAO_ESTALO {
        return None;
    }
    let sobe = suave(0.0, 0.16, t);
    let desce = 1.0 - suave(0.55, 0.85, t);
    let levanta = sobe.min(desce);
    let tr = if t >= 0.17 {
        let u = t - 0.17;
        ((-u as f64 * 13.0).exp() * (u as f64 * 34.0).sin()) as f32
    } else {
        0.0
    };
    Some((levanta, tr))
}

pub fn limpar() {
    let mut e = estado();
    e.estalos.clear();
    e.som_estalo.clear();
    e.escondidas.clear();
    e.ativas.clear();
    e.poses.clear();
}

// ---- O desenho (`Poeira.desenhar` e `fragmento`) -------------------------------------------

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn desenhar(view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let e = estado();
    if e.ativas.is_empty() {
        return;
    }
    let cam = view.camera_position();
    let parcial = view.camera.partial_tick;
    let (pele, po) = (e.pele, e.po);
    for p in &e.ativas {
        let tau = (((p.passos as f32) - 1.0 + parcial) * DT).max(0.0);
        let f = parcial.clamp(0.0, 1.0);
        let mut presos: Vec<u8> = Vec::new();
        let mut soltos: Vec<u8> = Vec::new();
        let rel = [(p.origem[0] - cam[0]) as f32, (p.origem[1] - cam[1]) as f32, (p.origem[2] - cam[2]) as f32];
        for i in 0..p.n {
            let age = tau - p.t_solta[i];
            if age > p.vida[i] {
                continue;
            }
            let est = &p.estilo;
            let (x, y, z, escala, cinza, alfa, mut brilho, ang) = if age <= 0.0 {
                let b = if est.brilho > 0.0 && -age < 0.3 { 1.0 - (-age) / 0.3 } else { 0.0 };
                (p.cx[i], p.cy[i], p.cz[i], 1.0, 0.0, 1.0, b, 0.0)
            } else {
                let a = p.antes[i];
                let b = p.p[i];
                let s = age / p.vida[i];
                let (escala, cinza, alfa) = if est.crescer > 0.0 {
                    (1.0 + est.crescer * (1.0 - (1.0 - s) * (1.0 - s)), suave(0.0, 0.75, s), (1.0 - suave(0.35, 1.0, s)) * 0.9)
                } else {
                    (1.0 - suave(0.25, 1.0, s), suave(0.05, 0.6, s), 1.0 - suave(0.72, 1.0, s))
                };
                (
                    lerp(f, a[0], b[0]),
                    lerp(f, a[1], b[1]),
                    lerp(f, a[2], b[2]),
                    escala,
                    cinza,
                    alfa,
                    if est.brilho > 0.0 && age < 0.35 { 1.0 - age / 0.35 } else { 0.0 },
                    p.giro[i] * age,
                )
            };
            brilho *= brilho;
            let gb = est.brilho * brilho;
            let (ex, ey, ez) = (p.eixo[i * 3], p.eixo[i * 3 + 1], p.eixo[i * 3 + 2]);
            let r: [f32; 9] = if ang != 0.0 {
                let (si, co) = ang.sin_cos();
                let t = 1.0 - co;
                [
                    t * ex * ex + co, t * ex * ey - si * ez, t * ex * ez + si * ey,
                    t * ex * ey + si * ez, t * ey * ey + co, t * ey * ez - si * ex,
                    t * ex * ez - si * ey, t * ey * ez + si * ex, t * ez * ez + co,
                ]
            } else {
                [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
            };
            let n0 = [p.nrm[i * 3], p.nrm[i * 3 + 1], p.nrm[i * 3 + 2]];
            let ny = r[3] * n0[0] + r[4] * n0[1] + r[5] * n0[2];
            // A luz do jar vem do mapa de luz no lugar do pedaço; aqui, o sombreamento das
            // faces de entidade (de cima claro, de baixo escuro), aceso pelo brilho da frente.
            let luz = (0.62 + 0.38 * (0.5 + 0.5 * ny)).max(gb * 1.6).min(1.0);
            let solto = age > 0.0;
            let out = if solto { &mut soltos } else { &mut presos };
            for v in 0..4 {
                let o = [p.off[i * 12 + v * 3] * escala, p.off[i * 12 + v * 3 + 1] * escala, p.off[i * 12 + v * 3 + 2] * escala];
                let w = [
                    rel[0] + x + r[0] * o[0] + r[1] * o[1] + r[2] * o[2],
                    rel[1] + y + r[3] * o[0] + r[4] * o[1] + r[5] * o[2],
                    rel[2] + z + r[6] * o[0] + r[7] * o[1] + r[8] * o[2],
                ];
                let uv = if solto { p.uvc[i] } else { [p.uv[i * 8 + v * 2], p.uv[i * 8 + v * 2 + 1]] };
                for c in w {
                    out.extend_from_slice(&c.to_le_bytes());
                }
                out.extend_from_slice(&uv[0].to_le_bytes());
                out.extend_from_slice(&uv[1].to_le_bytes());
                out.extend_from_slice(&[byte(est.cor_po[0]), byte(est.cor_po[1]), byte(est.cor_po[2]), byte(alfa)]);
                out.extend_from_slice(&[byte(cinza), byte(gb), byte(luz), if est.preto { 0 } else { 255 }]);
            }
        }
        let tex = p.textura.clone();
        let mut ok = false;
        if let Some(tex) = &tex {
            let b = mod_api::DrawBindings::new().texture("Pele", mod_api::TextureSource::StandaloneTexture(tex));
            let mut ok_p = true;
            if let Some(pipe) = pele
                && !presos.is_empty()
            {
                ok_p = draw.draw_vertices(pipe, &[&presos], None, mod_api::MeshDraw::vertices(0..(presos.len() / 28) as u32), &b).is_ok();
            }
            let mut ok_s = true;
            if let Some(pipe) = po
                && !soltos.is_empty()
            {
                ok_s = draw.draw_vertices(pipe, &[&soltos], None, mod_api::MeshDraw::vertices(0..(soltos.len() / 28) as u32), &b).is_ok();
            }
            ok = pele.is_some() && po.is_some() && ok_p && ok_s;
        }
        if !ok {
            sem_textura(draw, cam, &presos, &soltos);
        }
    }
}

/// Sem a textura do mob ou os shaders: os pedaços na cor do pó.
fn sem_textura(draw: &mut dyn mod_api::WorldDrawContext, cam: [f64; 3], presos: &[u8], soltos: &[u8]) {
    let mut quads = Vec::new();
    for (bytes, solto) in [(presos, false), (soltos, true)] {
        for q in bytes.chunks_exact(28 * 4) {
            let canto = |k: usize| -> [f64; 3] {
                let b = &q[k * 28..k * 28 + 12];
                let f = |o: usize| f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as f64;
                [f(0) + cam[0], f(4) + cam[1], f(8) + cam[2]]
            };
            let a = q[23] as f32 / 255.0;
            let cinza = if solto { 0.8 } else { 0.55 };
            let cor = [COR_PO[0] * cinza / 0.6, COR_PO[1] * cinza / 0.6, COR_PO[2] * cinza / 0.6];
            quads.push(crate::efeitos::quad([canto(0), canto(1), canto(2), canto(3)], [a; 4], cor));
        }
    }
    crate::efeitos::desenhar_fita(draw, &quads);
}
