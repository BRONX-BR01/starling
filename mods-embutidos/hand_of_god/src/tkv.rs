//! A Telecinese desenhada, como o jar a desenha: a mão de dedos com a pele do jogador e o brilho
//! vermelho (`MaoTelecinese`), a pele de energia em volta do mob preso e o tremor dele
//! (`PeleEnergia`), as partículas (`TelecineseParticula`), os clarões dos estouros e a lente.
//!
//! O brilho da mão é aditivo no jar (`RenderType.energySwirl`). A mão do Starling só aceita
//! texturas translúcidas, então a energia vira texturas dinâmicas com o alfa já calculado
//! (cor = energia * vermelho * brilho; alfa = o canal mais forte): o mesmo vermelho por cima da pele.
use crate::comum::*;
use mod_api::{
    BlockEntityDrawContext, ClientHost, CubeListBuilder, Identifier, LayerDefinition, MeshDefinition, ModelPart,
    PartPose, RenderPipelineRef, WorldDepth,
};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

pub const PIPE_ENERGIA: &str = "hand_of_god:energia";
pub const PIPE_PARTICULA: &str = "hand_of_god:particula";
const TEX_ENERGIA: &str = "hand_of_god:textures/entity/telecinese_energia.png";
const TEX_BRILHO: &str = "hand_of_god:textures/entity/telecinese_brilho.png";
const TEX_GLOW: &str = "minecraft:textures/particle/glow.png";

/// `PeleEnergia.COR_VANILLA`.
const COR_PELE: [f32; 3] = [1.0, 0.36, 0.56];
/// `TelecineseParticula.VERMELHO`.
const VERMELHO: [f32; 3] = [1.0, 0.13, 0.42];
/// `MaoTelecinese.POSE_1P`.
const POSE_1P: [f32; 4] = [-0.06, 0.16, 9.0, 0.0];
/// `MaoTelecinese.LADO_PALMA`.
const LADO_PALMA: f32 = -1.0;
/// Os brilhos da mão que viram texturas (o mais perto é usado).
const NIVEIS: [f32; 8] = [0.1, 0.2, 0.35, 0.5, 0.7, 0.9, 1.15, 1.4];
const PELE_PADRAO: &str = "entity/player/wide/steve";
const PELE_PADRAO_FINA: &str = "entity/player/slim/alex";

#[derive(Default)]
struct Estado {
    energia: Option<RenderPipelineRef>,
    particula: Option<RenderPipelineRef>,
    dedos: HashMap<(bool, bool), ModelPart>,
    bracos: HashMap<(bool, bool), ModelPart>,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| Mutex::new(Estado::default()));

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn id(s: &str) -> Identifier {
    Identifier::parse(s).expect("id")
}

// ---- Os pipelines e as texturas ------------------------------------------------------------

pub fn registrar_pipelines(event: &mut mod_api::RegisterRenderPipelinesEvent<'_>) {
    use mod_api::{PipelineBlend, RenderPipeline, Sampler, SamplerAddress, SamplerFilter};
    let repete = Sampler::new(SamplerFilter::Linear, SamplerAddress::Repeat);
    let borda = Sampler::new(SamplerFilter::Linear, SamplerAddress::ClampToEdge);
    // `SolRenderTypes.energiaTelecinese`: aditivo, sem escrever profundidade, sem descartar faces.
    event.register(
        RenderPipeline::new(id(PIPE_ENERGIA), id("hand_of_god:core/energia"), PipelineBlend::Additive, WorldDepth::Tested)
            .vertex_shader(id("minecraft:core/position_tex_color"))
            .sampler("Energia", repete)
            .cull(false)
            .depth_write(false)
            .optional(),
    );
    // `ParticleRenderType.PARTICLE_SHEET_TRANSLUCENT`.
    event.register(
        RenderPipeline::new(id(PIPE_PARTICULA), id("hand_of_god:core/particula"), PipelineBlend::Translucent, WorldDepth::Tested)
            .vertex_shader(id("minecraft:core/position_tex_color"))
            .sampler("Brilho", borda)
            .cull(false)
            .depth_write(false)
            .optional(),
    );
}

pub fn definir_pipelines(pega: impl Fn(&Identifier) -> Option<RenderPipelineRef>) {
    let mut e = estado();
    e.energia = pega(&id(PIPE_ENERGIA));
    e.particula = pega(&id(PIPE_PARTICULA));
}

pub fn pipe_energia() -> Option<RenderPipelineRef> {
    estado().energia
}

/// Quads de 24 bytes (posição relativa à câmera, uv, cor) somados à cena com a textura `tex`
/// (`RenderType.energySwirl` do jar).
pub fn aditivo(draw: &mut dyn mod_api::WorldDrawContext, tex: &Identifier, verts: &[u8]) {
    let Some(pipe) = estado().energia else { return };
    if verts.is_empty() {
        return;
    }
    let b = mod_api::DrawBindings::new().texture("Energia", mod_api::TextureSource::StandaloneTexture(tex));
    let _ = draw.draw_vertices(pipe, &[verts], None, mod_api::MeshDraw::vertices(0..(verts.len() / 24) as u32), &b);
}

/// Os mesmos quads, translúcidos (o alfa da textura vezes o da cor, abaixo de 0,1 descartado).
pub fn translucido(draw: &mut dyn mod_api::WorldDrawContext, tex: &Identifier, verts: &[u8]) {
    let Some(pipe) = estado().particula else { return };
    if verts.is_empty() {
        return;
    }
    let b = mod_api::DrawBindings::new().texture("Brilho", mod_api::TextureSource::StandaloneTexture(tex));
    let _ = draw.draw_vertices(pipe, &[verts], None, mod_api::MeshDraw::vertices(0..(verts.len() / 24) as u32), &b);
}

pub fn tex_energia() -> Identifier {
    id(TEX_ENERGIA)
}

pub fn tex_brilho() -> Identifier {
    id(TEX_BRILHO)
}

/// O sprite do brilho da mão para o brilho `b` (as texturas `tk_mao_N`: a energia vezes o
/// vermelho da mão, em 8 níveis).
fn sprite_nivel(b: f32) -> String {
    let i = NIVEIS
        .iter()
        .enumerate()
        .min_by(|a, c| (a.1 - b).abs().total_cmp(&(c.1 - b).abs()))
        .map_or(0, |(i, _)| i);
    format!("hand_of_god:entity/tk_mao_{i}")
}

/// `RenderType.energySwirl` sobre a parte (somado): o motor do fork (`energy_model_part`) desenha
/// a meia força, como o vanilla; duas vezes dão a força do jar.
fn energia(d: &mut dyn BlockEntityDrawContext, m: &ModelPart, b: f32, seg: f32) {
    let s = sprite_nivel(b);
    let off = [(seg * 0.35) % 1.0, (seg * 0.22) % 1.0];
    for _ in 0..2 {
        d.energy_model_part(m, &s, off, 1.0, None);
    }
}

// ---- Os modelos (`MaoTelecinese.criar` e o braço) ------------------------------------------

fn criar_dedos(direito: bool, fino: bool) -> ModelPart {
    let mut md = MeshDefinition::new();
    let raiz = md.root();
    let (u, v) = if direito { (44, 28) } else { (36, 60) };
    let centro = (if fino { 0.5 } else { 1.0 }) * if direito { -1.0 } else { 1.0 };
    let palma = LADO_PALMA * if direito { 1.0 } else { -1.0 };
    for k in 0..4 {
        let z = -1.5 + k as f32;
        let comp = if k == 0 || k == 3 { 1.9 } else { 2.3 };
        let d = md.add_or_replace_child(
            raiz,
            &format!("d{k}"),
            CubeListBuilder::create().tex_offs(u, v).add_box([-0.5, 0.0, -0.45], [1.0, comp, 0.9]),
            PartPose::offset(centro - palma * 0.4, 9.7, z),
        );
        md.add_or_replace_child(
            d,
            "p",
            CubeListBuilder::create().tex_offs(u, v).add_box([-0.5, 0.0, -0.42], [1.0, comp * 0.8, 0.84]),
            PartPose::offset(0.0, comp - 0.1, 0.0),
        );
    }
    let pol = md.add_or_replace_child(
        raiz,
        "pol",
        CubeListBuilder::create().tex_offs(u, v).add_box([-0.5, 0.0, -0.5], [1.0, 1.8, 1.0]),
        PartPose::offset(centro + palma * 1.3, 8.4, -1.3),
    );
    md.add_or_replace_child(
        pol,
        "p",
        CubeListBuilder::create().tex_offs(u, v).add_box([-0.5, 0.0, -0.45], [1.0, 1.5, 0.9]),
        PartPose::offset(0.0, 1.7, 0.0),
    );
    LayerDefinition::create(md, 64, 64).bake_root()
}

/// O cubo do braço do `PlayerModel` (sem a manga), na pose zero.
fn criar_braco(direito: bool, fino: bool) -> ModelPart {
    let mut md = MeshDefinition::new();
    let raiz = md.root();
    let largura = if fino { 3.0 } else { 4.0 };
    let (u, v, x) = if direito { (40, 16, if fino { -2.0 } else { -3.0 }) } else { (32, 48, -1.0) };
    md.add_or_replace_child(
        raiz,
        "braco",
        CubeListBuilder::create().tex_offs(u, v).add_box([x, -2.0, -2.0], [largura, 12.0, 4.0]),
        PartPose::ZERO,
    );
    LayerDefinition::create(md, 64, 64).bake_root()
}

fn dedos(direito: bool, fino: bool) -> ModelPart {
    estado().dedos.entry((direito, fino)).or_insert_with(|| criar_dedos(direito, fino)).clone()
}

fn braco(direito: bool, fino: bool) -> ModelPart {
    estado().bracos.entry((direito, fino)).or_insert_with(|| criar_braco(direito, fino)).clone()
}

/// `MaoTelecinese.posar`.
fn posar(m: &mut ModelPart, direito: bool, dobra: f32, abre: f32) {
    let s = LADO_PALMA * if direito { 1.0 } else { -1.0 };
    for k in 0..4 {
        if let Some(d) = m.get_child_mut(&format!("d{k}")) {
            d.z_rot = -s * dobra * 0.95;
            d.x_rot = (k as f32 - 1.5) * 0.24 * abre;
            if let Some(p) = d.get_child_mut("p") {
                p.z_rot = -s * dobra * 1.15;
            }
        }
    }
    if let Some(pol) = m.get_child_mut("pol") {
        pol.z_rot = -s * (0.35 + 0.45 * dobra);
        pol.x_rot = 0.55 * dobra.max(0.0) - 0.35 * abre;
        if let Some(p) = pol.get_child_mut("p") {
            p.z_rot = -s * 0.55 * dobra.max(0.0);
        }
    }
}

/// `MaoTelecinese.escalar`.
fn escalar(m: &mut ModelPart, s: f32) {
    for nome in ["d0", "d1", "d2", "d3", "pol"] {
        if let Some(d) = m.get_child_mut(nome) {
            d.x_scale = s;
            d.y_scale = s;
            d.z_scale = s;
        }
    }
}

/// `MaoTelecinese.brilho`.
fn brilho(k: f32, dobra: f32, segundos: f32) -> f32 {
    k * (0.75 + 0.25 * (segundos * 6.3).sin()) * if dobra > 0.9 { 1.35 } else { 1.0 }
}

/// A pele do jogador (o caminho no atlas, e se é o modelo fino): pela lista do Tab.
fn pele(host: &dyn ClientHost, uuid: Option<u128>, nome: Option<&str>) -> (String, bool) {
    let sessao = host.client_session();
    let mut u = uuid;
    if u.is_none()
        && let Some(n) = nome
        && let Ok(Some(tab)) = sessao.client_tab_list()
    {
        let _ = tab.visit_entries(&mut |e| {
            if e.name() == n {
                u = Some(e.uuid());
                std::ops::ControlFlow::Break(())
            } else {
                std::ops::ControlFlow::Continue(())
            }
        });
    }
    if let Some(u) = u
        && let Some(peles) = sessao.client_player_skins()
        && let Some(p) = peles.entries.iter().find(|p| p.uuid == u)
    {
        return (p.skin.clone(), p.slim);
    }
    (PELE_PADRAO.to_string(), false)
}

/// `MaoTelecinese.desenharDedos` (o desenho já está no lugar do braço).
#[allow(clippy::too_many_arguments)]
fn desenhar_dedos(
    _host: &dyn ClientHost,
    d: &mut dyn BlockEntityDrawContext,
    pele: &str,
    fino: bool,
    direito: bool,
    dobra: f32,
    abre: f32,
    b: f32,
    seg: f32,
) {
    let mut m = dedos(direito, fino);
    posar(&mut m, direito, dobra, abre);
    if !d.model_part(&m, pele, 0xFF_FFFF) {
        let _ = d.model_part(&m, if fino { PELE_PADRAO_FINA } else { PELE_PADRAO }, 0xFF_FFFF);
    }
    if b <= 0.0 {
        return;
    }
    escalar(&mut m, 1.35);
    energia(d, &m, b, seg);
}

/// `MaoTelecinese.brilhoBraco` (o desenho já está no lugar do braço, sem a escala dele).
fn brilho_braco(_host: &dyn ClientHost, d: &mut dyn BlockEntityDrawContext, direito: bool, fino: bool, b: f32, seg: f32) {
    if b <= 0.0 {
        return;
    }
    let m = braco(direito, fino);
    d.push();
    d.scale([1.09, 1.04, 1.09]);
    energia(d, &m, b, seg);
    d.pop();
}

/// O braço do `PlayerModel` no lugar dele, como `renderHand` o deixa (sem girar em x, a ponta
/// um pouco para fora).
fn no_braco(d: &mut dyn BlockEntityDrawContext, direito: bool, fino: bool) {
    let y = if fino { 2.5 } else { 2.0 };
    if direito {
        d.translate([-5.0 / 16.0, y / 16.0, 0.0]);
        d.rotate_about([0.0, 0.0, 1.0], 0.1f32.to_degrees(), [0.0; 3]);
    } else {
        d.translate([5.0 / 16.0, y / 16.0, 0.0]);
        d.rotate_about([0.0, 0.0, 1.0], (-0.1f32).to_degrees(), [0.0; 3]);
    }
}

/// `MaoTelecinese.primeiraPessoa`: a mão aberta para o mob, os dedos e o brilho. `None` sem a
/// Telecinese.
pub fn mao_1p(host: &dyn ClientHost, event: &mut mod_api::RenderHandEvent<'_, '_>) -> Option<mod_api::Flow> {
    if event.render.hand != mod_api::Hand::Main || event.render.stack.is_some() {
        return None;
    }
    let eu = event.render.player_entity_id;
    let [k, dobra, abre, tranco] = crate::tk::mao_pose(eu)?;
    let direito = host
        .entity(eu.max(0) as u32)
        .and_then(|e| e.main_arm(host))
        .is_none_or(|m| m == mod_api::MainHand::Right);
    let f = if direito { 1.0 } else { -1.0 };
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let (skin, fino) = pele(host, Some(event.render.player), None);
    let seg = crate::efeitos::tempo() as f32;
    let b = brilho(k, dobra, seg);
    let d = &mut *event.draw;
    d.push();
    let pb = POSE_1P;
    d.translate([f * pb[0] * k, pb[1] * k, -0.08 * tranco * k]);
    d.rotate_about(x, pb[2] * k + 6.0 * tranco * k, [0.0; 3]);
    d.rotate_about(y, f * pb[3] * k, [0.0; 3]);
    d.translate([f * 0.64000005, -0.6, -0.71999997]);
    d.rotate_about(y, f * 45.0, [0.0; 3]);
    d.translate([f * -1.0, 3.6, 3.5]);
    d.rotate_about(z, f * 120.0, [0.0; 3]);
    d.rotate_about(x, 200.0, [0.0; 3]);
    d.rotate_about(y, f * -135.0, [0.0; 3]);
    d.translate([f * 5.6, 0.0, 0.0]);
    d.render_arm(if direito { mod_api::MainHand::Right } else { mod_api::MainHand::Left });
    d.push();
    no_braco(d, direito, fino);
    desenhar_dedos(host, d, &skin, fino, direito, dobra, abre, b, seg);
    brilho_braco(host, d, direito, fino, b * 0.6, seg);
    d.pop();
    d.pop();
    Some(mod_api::Flow::Cancel)
}

/// `MaoTelecinese.Camada`: em terceira pessoa, os dedos na ponta do braço direito e o brilho.
pub fn mao_3p(host: &dyn ClientHost, event: &mut mod_api::RenderPlayerPostEvent<'_>) {
    let id = event.player.id as i32;
    let Some([k, dobra, abre, _]) = crate::tk::mao_pose(id) else { return };
    let Some(modelo) = event.model else { return };
    let Some(braco) = modelo.part("right_arm") else { return };
    // O caminho da raiz até o braço.
    let mut cadeia = vec![*braco.local_pose];
    let mut pai = braco.parent;
    while let Some(i) = pai {
        let Some(p) = modelo.part_at(i) else { break };
        cadeia.push(*p.local_pose);
        pai = p.parent;
    }
    let (skin, fino) = pele(host, None, Some(event.who.name));
    let seg = crate::efeitos::tempo() as f32;
    let br = brilho(k, dobra, seg);
    let d = &mut *event.draw;
    d.push();
    d.scale([1.0, -1.0, -1.0]);
    d.translate([0.0, -1.501, 0.0]);
    for l in cadeia.iter().rev() {
        d.translate([l[0] / 16.0, l[1] / 16.0, l[2] / 16.0]);
        if l[5] != 0.0 {
            d.rotate_about([0.0, 0.0, 1.0], l[5].to_degrees(), [0.0; 3]);
        }
        if l[4] != 0.0 {
            d.rotate_about([0.0, 1.0, 0.0], l[4].to_degrees(), [0.0; 3]);
        }
        if l[3] != 0.0 {
            d.rotate_about([1.0, 0.0, 0.0], l[3].to_degrees(), [0.0; 3]);
        }
        if l[6] != 1.0 || l[7] != 1.0 || l[8] != 1.0 {
            d.scale([l[6], l[7], l[8]]);
        }
    }
    // `Mth.lerp(k, 0.2, dobra)`.
    let dobra3 = 0.2 + k * (dobra - 0.2);
    desenhar_dedos(host, d, &skin, fino, true, dobra3, abre * k, br, seg);
    brilho_braco(host, d, true, fino, br * 0.6, seg);
    d.pop();
}

// ---- A mão elétrica (`MaoEletrica`) ---------------------------------------------------------

const POSE_ELETRO_1P: [f32; 4] = [-0.12, 0.22, 12.0, 0.0];
const SPRITE_RAIO: &str = "hand_of_god:entity/eletro_raio";
const SPRITE_BRILHO_EL: &str = "hand_of_god:entity/eletro_brilho";
const SPRITE_BRANCO: &str = "hand_of_god:entity/branco";

struct Rnd(u64);

impl Rnd {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn i(&mut self, n: u32) -> u32 {
        ((self.f() * n as f32) as u32).min(n - 1)
    }
}

/// `MaoEletrica.segmento`: duas fitas cruzadas de `a` a `b`.
fn segmento(d: &mut dyn BlockEntityDrawContext, sprite: &str, a: [f32; 3], b: [f32; 3], w: f32, cor: [f32; 3]) {
    let tinta = rgb(cor);
    let (dx, dy, dz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
    let l = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-5);
    let (mut ux, mut uy, mut uz) = if (dy / l).abs() < 0.9 { (dz, 0.0, -dx) } else { (0.0, -dz, dy) };
    let ul = (ux * ux + uy * uy + uz * uz).sqrt().max(1e-5);
    ux /= ul;
    uy /= ul;
    uz /= ul;
    let v = [(dy * uz - dz * uy) / l, (dz * ux - dx * uz) / l, (dx * uy - dy * ux) / l];
    for s in [[ux, uy, uz], v] {
        let o = [s[0] * w * 0.5, s[1] * w * 0.5, s[2] * w * 0.5];
        let c = [
            [a[0] - o[0], a[1] - o[1], a[2] - o[2]],
            [a[0] + o[0], a[1] + o[1], a[2] + o[2]],
            [b[0] + o[0], b[1] + o[1], b[2] + o[2]],
            [b[0] - o[0], b[1] - o[1], b[2] - o[2]],
        ];
        quad_aceso(d, c, tinta);
    }
    let _ = sprite;
}

/// Um quad aceso (sem luz nem sombra de face) do branco vezes `tinta`, dos dois lados. O
/// `energySwirl` do jar (somado) não aparece na mão nem no corpo neste motor; o quad comum aceso
/// dá a linha branca e o contorno azul dos arcos.
fn quad_aceso(d: &mut dyn BlockEntityDrawContext, c: [[f32; 3]; 4], tinta: u32) {
    d.unlit(true);
    let ok = d.quad(SPRITE_BRANCO, c, [0.0, 0.0, 16.0, 16.0], tinta) && d.quad(SPRITE_BRANCO, [c[3], c[2], c[1], c[0]], [0.0, 0.0, 16.0, 16.0], tinta);
    d.unlit(false);
    if !ok {
        static AVISOU: std::sync::Once = std::sync::Once::new();
        AVISOU.call_once(|| registro!("[Hand of God] arco: o motor recusou o quad de {SPRITE_BRANCO}"));
    }
}

/// `0xRRGGBB` de uma cor 0..1 (cada canal limitado a 1, como `Math.min(1, r)` do jar).
fn rgb(c: [f32; 3]) -> u32 {
    let g = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (g(c[0]) << 16) | (g(c[1]) << 8) | g(c[2])
}

/// `MaoEletrica.arco`: um arco quebrado (halo azul e núcleo branco).
fn arco(d: &mut dyn BlockEntityDrawContext, r: &mut Rnd, p0: [f32; 3], p1: [f32; 3], b: f32, primeira: bool) {
    let n = 5 + r.i(3) as usize;
    let len = ((p1[0] - p0[0]).powi(2) + (p1[1] - p0[1]).powi(2) + (p1[2] - p0[2]).powi(2)).sqrt();
    let pts: Vec<[f32; 3]> = (0..n)
        .map(|i| {
            let t = i as f32 / (n - 1) as f32;
            let j = if i == 0 || i == n - 1 { 0.0 } else { len * 0.22 };
            [
                p0[0] + (p1[0] - p0[0]) * t + (r.f() - 0.5) * j,
                p0[1] + (p1[1] - p0[1]) * t + (r.f() - 0.5) * j,
                p0[2] + (p1[2] - p0[2]) * t + (r.f() - 0.5) * j,
            ]
        })
        .collect();
    // O halo somado do jar (0,03 / 0,05) vira um contorno azul sólido: mais estreito.
    let wc = if primeira { 0.008 } else { 0.014 };
    let wg = wc * 2.4;
    for w in pts.windows(2) {
        segmento(d, SPRITE_BRILHO_EL, w[0], w[1], wg, [0.35 * b, 0.45 * b, b]);
        segmento(d, SPRITE_RAIO, w[0], w[1], wc, [b, b, b]);
    }
}

fn superficie(r: &mut Rnd, x0: f32, x1: f32, y: f32) -> [f32; 3] {
    let e = 0.012;
    match r.i(4) {
        0 => [x0 - e, y, (r.f() - 0.5) * 0.25],
        1 => [x1 + e, y, (r.f() - 0.5) * 0.25],
        2 => [x0 + (x1 - x0) * r.f(), y, -0.125 - e],
        _ => [x0 + (x1 - x0) * r.f(), y, 0.125 + e],
    }
}

/// `MaoEletrica.desenharArcos`: os arcos correndo pelo braço (no espaço do braço).
fn arcos_braco(d: &mut dyn BlockEntityDrawContext, k: f32, seg: f32, sal: i32, direito: bool, primeira: bool) {
    let quadro = (seg * 22.0).floor() as i64;
    let mut r = Rnd((quadro as u64).wrapping_mul(7919) ^ (sal as u64).wrapping_mul(104_729) | 1);
    let (x0, x1) = if direito { (-0.1875, 0.0625) } else { (-0.0625, 0.1875) };
    let n = ((3 + r.i(4)) as f32 * k.clamp(0.5, 1.6)).round() as usize;
    for _ in 0..n {
        let y0 = 0.05 + r.f() * 0.6;
        let p0 = superficie(&mut r, x0, x1, y0);
        let p1 = if r.f() < 0.45 {
            [(x0 + x1) * 0.5 + (r.f() - 0.5) * 0.5, 0.62 + r.f() * 0.3, (r.f() - 0.5) * 0.5]
        } else {
            let y = (p0[1] + (r.f() - 0.5) * 0.5).clamp(0.0, 0.68);
            superficie(&mut r, x0, x1, y)
        };
        let b = k * (0.6 + 0.4 * r.f());
        arco(d, &mut r, p0, p1, b, primeira);
    }
    let (cx, cy) = ((x0 + x1) * 0.5, 0.64);
    for _ in 0..4 {
        let ang = r.f() * std::f32::consts::TAU;
        let el = (r.f() - 0.3) * 1.2;
        let comp = 0.06 + r.f() * 0.1;
        let p1 = [cx + ang.cos() * comp, cy + el.sin() * comp + comp * 0.5, ang.sin() * comp];
        let b = k * (0.5 + 0.5 * r.f());
        arco(d, &mut r, [cx, cy, 0.0], p1, b, primeira);
    }
}

/// `MaoEletrica.primeiraPessoa`: o braço à vista com os arcos.
pub fn mao_eletrica_1p(host: &dyn ClientHost, event: &mut mod_api::RenderHandEvent<'_, '_>, k: f32, arcos: f32) -> mod_api::Flow {
    let eu = event.render.player_entity_id;
    let direito = host
        .entity(eu.max(0) as u32)
        .and_then(|e| e.main_arm(host))
        .is_none_or(|m| m == mod_api::MainHand::Right);
    let f = if direito { 1.0 } else { -1.0 };
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let (_, fino) = pele(host, Some(event.render.player), None);
    let seg = crate::efeitos::tempo() as f32;
    let d = &mut *event.draw;
    d.push();
    let pb = POSE_ELETRO_1P;
    d.translate([f * pb[0] * k, pb[1] * k, 0.0]);
    d.rotate_about(x, pb[2] * k, [0.0; 3]);
    d.rotate_about(y, f * pb[3] * k, [0.0; 3]);
    d.translate([f * 0.64000005, -0.6, -0.71999997]);
    d.rotate_about(y, f * 45.0, [0.0; 3]);
    d.translate([f * -1.0, 3.6, 3.5]);
    d.rotate_about(z, f * 120.0, [0.0; 3]);
    d.rotate_about(x, 200.0, [0.0; 3]);
    d.rotate_about(y, f * -135.0, [0.0; 3]);
    d.translate([f * 5.6, 0.0, 0.0]);
    d.render_arm(if direito { mod_api::MainHand::Right } else { mod_api::MainHand::Left });
    if arcos > 0.0 {
        d.push();
        no_braco(d, direito, fino);
        arcos_braco(d, arcos, seg, eu, direito, true);
        d.pop();
    }
    d.pop();
    mod_api::Flow::Cancel
}

/// O caminho da raiz do modelo até `parte`, aplicado (para desenhar no espaço dela em 3ª pessoa).
fn ate_parte(d: &mut dyn BlockEntityDrawContext, modelo: &dyn mod_api::FrameModel, parte: &str) -> bool {
    let Some(p) = modelo.part(parte) else { return false };
    let mut cadeia = vec![*p.local_pose];
    let mut pai = p.parent;
    while let Some(i) = pai {
        let Some(q) = modelo.part_at(i) else { break };
        cadeia.push(*q.local_pose);
        pai = q.parent;
    }
    d.scale([1.0, -1.0, -1.0]);
    d.translate([0.0, -1.501, 0.0]);
    for l in cadeia.iter().rev() {
        d.translate([l[0] / 16.0, l[1] / 16.0, l[2] / 16.0]);
        if l[5] != 0.0 {
            d.rotate_about([0.0, 0.0, 1.0], l[5].to_degrees(), [0.0; 3]);
        }
        if l[4] != 0.0 {
            d.rotate_about([0.0, 1.0, 0.0], l[4].to_degrees(), [0.0; 3]);
        }
        if l[3] != 0.0 {
            d.rotate_about([1.0, 0.0, 0.0], l[3].to_degrees(), [0.0; 3]);
        }
        if l[6] != 1.0 || l[7] != 1.0 || l[8] != 1.0 {
            d.scale([l[6], l[7], l[8]]);
        }
    }
    true
}

/// `MaoEletrica.desenharOlhos`: os olhos acesos (na cabeça).
fn olhos(d: &mut dyn BlockEntityDrawContext, k: f32, seg: f32) {
    let pulso = 0.85 + 0.15 * (seg * 9.0).sin() + 0.1 * (seg * 31.0).sin();
    let b = k.min(1.0) * pulso;
    let z = -0.255;
    for lado in [-1.0f32, 1.0] {
        let cx = lado * 2.0 / 16.0;
        let cy = -0.21875;
        for (zz, w, h, sprite, cor) in [
            (z - 0.004, 0.16, 0.09, SPRITE_BRILHO_EL, [0.25 * b, 0.35 * b, 0.85 * b]),
            (z - 0.008, 0.075, 0.04, SPRITE_RAIO, [0.85 * b, 0.92 * b, b]),
        ] {
            let c = [
                [cx - w * 0.5, cy - h * 0.5, zz],
                [cx + w * 0.5, cy - h * 0.5, zz],
                [cx + w * 0.5, cy + h * 0.5, zz],
                [cx - w * 0.5, cy + h * 0.5, zz],
            ];
            let _ = sprite;
            quad_aceso(d, c, rgb(cor));
        }
    }
}

/// `MaoEletrica.Camada`: em terceira pessoa, os arcos no braço e os olhos acesos.
pub fn eletro_3p(_host: &dyn ClientHost, event: &mut mod_api::RenderPlayerPostEvent<'_>) {
    let id = event.player.id as i32;
    let k = crate::eletro_cli::arcos(id);
    if k <= 0.0 {
        return;
    }
    let Some(modelo) = event.model else { return };
    let seg = crate::efeitos::tempo() as f32;
    let d = &mut *event.draw;
    d.push();
    if ate_parte(d, modelo, "right_arm") {
        arcos_braco(d, k, seg, id, true, false);
    }
    d.pop();
    d.push();
    if ate_parte(d, modelo, "head") {
        olhos(d, k, seg);
    }
    d.pop();
}

// ---- O mob preso (`PeleEnergia`) -----------------------------------------------------------

type M4 = [f32; 16];

fn m4_ident() -> M4 {
    let mut m = [0.0; 16];
    m[0] = 1.0;
    m[5] = 1.0;
    m[10] = 1.0;
    m[15] = 1.0;
    m
}

fn m4_mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| {
        let (c, r) = (i / 4, i % 4);
        (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum()
    })
}

fn m4_trans(v: [f32; 3]) -> M4 {
    let mut m = m4_ident();
    m[12] = v[0];
    m[13] = v[1];
    m[14] = v[2];
    m
}

fn m4_escala(v: [f32; 3]) -> M4 {
    let mut m = m4_ident();
    m[0] = v[0];
    m[5] = v[1];
    m[10] = v[2];
    m
}

fn m4_lin(r: &[f32; 9]) -> M4 {
    let mut m = m4_ident();
    for c in 0..3 {
        for l in 0..3 {
            m[c * 4 + l] = r[c * 3 + l];
        }
    }
    m
}

fn m4_ry(a: f32) -> M4 {
    let (s, c) = a.sin_cos();
    m4_lin(&[c, 0.0, -s, 0.0, 1.0, 0.0, s, 0.0, c])
}

/// `PeleEnergia.desenhar`: o mob preso balança em volta do centro e, na implosão, encolhe tremendo.
/// O jar mexe na pilha de poses em volta da entidade; aqui, a mesma conta vai na pose da raiz do
/// modelo (no espaço dele, de cabeça para baixo e virado pelo corpo).
pub fn posar_presa(event: &mut mod_api::LivingModelPosedEvent<'_>) {
    let id = event.entity.id as i32;
    let Some(v) = crate::tk::visual(id) else { return };
    let Some(viva) = &event.entity.living else { return };
    let s = viva.scale.max(0.01);
    let raiz = event.model.root();
    let (i, l) = (raiz.index, *raiz.local_pose);
    // O xz da escala é um só, para a conta caber numa pose (a rotação do corpo gira em y).
    let sxz = (v.escala[0] + v.escala[2]) * 0.5;
    let esc = [sxz, v.escala[1], sxz];
    let c = [0.0, v.meia_altura, 0.0];
    let a = m4_mul(
        &m4_mul(&m4_trans([c[0] + v.desvio[0], c[1] + v.desvio[1], c[2] + v.desvio[2]]), &m4_lin(&v.rot)),
        &m4_mul(&m4_escala(esc), &m4_trans([-c[0], -c[1], -c[2]])),
    );
    let giro = (180.0 - viva.body_rot).to_radians();
    let e = m4_mul(
        &m4_mul(&m4_ry(giro), &m4_escala([s, s, s])),
        &m4_mul(&m4_escala([-1.0, -1.0, 1.0]), &m4_trans([0.0, -1.501, 0.0])),
    );
    let e_inv = m4_mul(
        &m4_mul(&m4_trans([0.0, 1.501, 0.0]), &m4_escala([-1.0, -1.0, 1.0])),
        &m4_mul(&m4_escala([1.0 / s, 1.0 / s, 1.0 / s]), &m4_ry(-giro)),
    );
    let g = m4_mul(&m4_mul(&e_inv, &a), &e);
    // A raiz com giro próprio: só a escala.
    if l[3].abs() > 1e-4 || l[4].abs() > 1e-4 || l[5].abs() > 1e-4 {
        let mut p = PartPose::offset_and_rotation(l[0], l[1], l[2], l[3], l[4], l[5]);
        let m = (v.escala[0] + v.escala[1] + v.escala[2]) / 3.0;
        p.x_scale = l[6] * m;
        p.y_scale = l[7] * m;
        p.z_scale = l[8] * m;
        event.model.set_pose(i, p);
        return;
    }
    // L = Rm * S': a rotação sai dividindo cada coluna pela escala.
    let r: [f32; 9] = std::array::from_fn(|k| {
        let (col, lin) = (k / 3, k % 3);
        g[col * 4 + lin] / esc[col].max(1e-4)
    });
    let rr = |lin: usize, col: usize| r[col * 3 + lin];
    let ry = (-rr(2, 0)).clamp(-1.0, 1.0).asin();
    let rx = rr(2, 1).atan2(rr(2, 2));
    let rz = rr(1, 0).atan2(rr(0, 0));
    let o = [l[0] / 16.0, l[1] / 16.0, l[2] / 16.0];
    let t = [
        g[12] + g[0] * o[0] + g[4] * o[1] + g[8] * o[2],
        g[13] + g[1] * o[0] + g[5] * o[1] + g[9] * o[2],
        g[14] + g[2] * o[0] + g[6] * o[1] + g[10] * o[2],
    ];
    let mut p = PartPose::offset_and_rotation(t[0] * 16.0, t[1] * 16.0, t[2] * 16.0, rx, ry, rz);
    p.x_scale = l[6] * esc[0];
    p.y_scale = l[7] * esc[1];
    p.z_scale = l[8] * esc[2];
    if [p.x, p.y, p.z, p.x_rot, p.y_rot, p.z_rot, p.x_scale, p.y_scale, p.z_scale].iter().all(|v| v.is_finite()) {
        event.model.set_pose(i, p);
    }
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn vertice(out: &mut Vec<u8>, p: [f32; 3], uv: [f32; 2], cor: [u8; 4]) {
    for c in p {
        out.extend_from_slice(&c.to_le_bytes());
    }
    out.extend_from_slice(&uv[0].to_le_bytes());
    out.extend_from_slice(&uv[1].to_le_bytes());
    out.extend_from_slice(&cor);
}

fn r3(m: &[f32; 9], v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r] * v[0] + m[3 + r] * v[1] + m[6 + r] * v[2])
}

/// `PeleEnergia.emitir`: as duas camadas de energia em volta do corpo, um pouco infladas pelas
/// normais soldadas dos cantos.
fn pele_do_mob(host: &dyn ClientHost, id: i32, cam: [f64; 3], out: &mut Vec<u8>) {
    let Some(v) = crate::tk::visual(id) else { return };
    if v.pele <= 0.003 {
        return;
    }
    let Some((pos, quads)) = crate::po::corpo(host, id as u32) else { return };
    let c = [0.0, v.meia_altura, 0.0];
    let mut pts: Vec<[f32; 3]> = Vec::with_capacity(quads.len() * 4);
    let mut nrm: Vec<[f32; 3]> = Vec::with_capacity(quads.len() * 4);
    for q in &quads {
        let n = r3(&v.rot, q.n);
        for p in q.p {
            let d = [(p[0] - c[0]) * v.escala[0], (p[1] - c[1]) * v.escala[1], (p[2] - c[2]) * v.escala[2]];
            let r = r3(&v.rot, d);
            pts.push([c[0] + v.desvio[0] + r[0], c[1] + v.desvio[1] + r[1], c[2] + v.desvio[2] + r[2]]);
            nrm.push(n);
        }
    }
    // A solda: cada canto soma as normais diferentes que se encontram nele (até 4).
    let chave = |p: [f32; 3]| ((p[0] * 512.0).round() as i32, (p[1] * 512.0).round() as i32, (p[2] * 512.0).round() as i32);
    let mut solda: HashMap<(i32, i32, i32), Vec<[f32; 3]>> = HashMap::with_capacity(pts.len());
    for (p, n) in pts.iter().zip(&nrm) {
        let lista = solda.entry(chave(*p)).or_default();
        if lista.len() < 4 && !lista.iter().any(|a| a[0] * n[0] + a[1] * n[1] + a[2] * n[2] > 0.95) {
            lista.push(*n);
        }
    }
    let des: Vec<[f32; 3]> = pts
        .iter()
        .map(|p| {
            let s = solda[&chave(*p)].iter().fold([0.0; 3], |a, n| [a[0] + n[0], a[1] + n[1], a[2] + n[2]]);
            let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
            if l > 1.8 { [s[0] * 1.8 / l, s[1] * 1.8 / l, s[2] * 1.8 / l] } else { s }
        })
        .collect();
    let t = v.tempo;
    let pulso = 0.82 + 0.18 * (t * 7.3).sin() * (t * 2.9 + 1.1).sin();
    let rel = [(pos[0] - cam[0]) as f32, (pos[1] - cam[1]) as f32, (pos[2] - cam[2]) as f32];
    let camadas = [
        (v.inflar, 3.0, 0.13 * t, 0.07 * t, v.pele * pulso * 0.85),
        (v.inflar * 2.1, 2.0, -0.05 * t, -0.11 * t, v.pele * pulso * 0.45),
    ];
    for (d, esc_uv, du, dv, b) in camadas {
        if b <= 0.002 {
            continue;
        }
        let cor = [byte(COR_PELE[0] * b), byte(COR_PELE[1] * b), byte(COR_PELE[2] * b), 255];
        for (qi, q) in quads.iter().enumerate() {
            for k in 0..4 {
                let i = qi * 4 + k;
                let p = [rel[0] + pts[i][0] + des[i][0] * d, rel[1] + pts[i][1] + des[i][1] * d, rel[2] + pts[i][2] + des[i][2] * d];
                vertice(out, p, [q.u[k][0] * esc_uv + du, q.u[k][1] * esc_uv + dv], cor);
            }
        }
    }
}

/// `TelecineseCliente.brilho`: um quad de frente para a câmera.
pub fn brilho_tela(out: &mut Vec<u8>, p: [f32; 3], tam: f32, cor: [f32; 3], dir: [f32; 3], cima: [f32; 3]) {
    if cor[0] + cor[1] + cor[2] <= 0.003 {
        return;
    }
    let c = [byte(cor[0]), byte(cor[1]), byte(cor[2]), 255];
    for (a, b, u, v) in [(-1.0, -1.0, 0.0, 1.0), (1.0, -1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 0.0), (-1.0, 1.0, 0.0, 0.0)] {
        let q = [
            p[0] + (dir[0] * a + cima[0] * b) * tam,
            p[1] + (dir[1] * a + cima[1] * b) * tam,
            p[2] + (dir[2] * a + cima[2] * b) * tam,
        ];
        vertice(out, q, [u, v], c);
    }
}

/// O mundo da Telecinese: a pele de energia dos mobs presos, as partículas e os estouros.
pub fn desenhar(host: &dyn ClientHost, view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let (energia, particula) = {
        let e = estado();
        (e.energia, e.particula)
    };
    let cam = view.camera_position();
    let le = view.camera_left();
    let dir = [-le[0], -le[1], -le[2]];
    let cima = view.camera_up();
    let parcial = view.partial_tick;
    let (tex_energia, tex_brilho, tex_glow) = (id(TEX_ENERGIA), id(TEX_BRILHO), id(TEX_GLOW));
    // A pele de energia.
    if let Some(pipe) = energia {
        let mut pele = Vec::new();
        for id in crate::tk::presas_ids() {
            pele_do_mob(host, id, cam, &mut pele);
        }
        if !pele.is_empty() {
            let b = mod_api::DrawBindings::new().texture("Energia", mod_api::TextureSource::StandaloneTexture(&tex_energia));
            let _ = draw.draw_vertices(pipe, &[&pele], None, mod_api::MeshDraw::vertices(0..(pele.len() / 24) as u32), &b);
        }
        // Os estouros (`TelecineseCliente.desenhar`).
        let mut est = Vec::new();
        for (pos, t, tam) in crate::tk::estouros() {
            if t > 0.5 {
                continue;
            }
            let p = [(pos[0] - cam[0]) as f32, (pos[1] - cam[1]) as f32, (pos[2] - cam[2]) as f32];
            let tam = tam.max(0.6);
            let h = (1.0 - t / 0.5) * (1.0 - t / 0.5);
            brilho_tela(&mut est, p, tam * (1.4 + 1.4 * t / 0.5), [VERMELHO[0] * h, VERMELHO[1] * h, VERMELHO[2] * h], dir, cima);
            let n = if t < 0.05 { t / 0.05 } else { (-(t - 0.05) / 0.09).exp() };
            brilho_tela(&mut est, p, tam * (0.35 + 0.6 * (t / 0.05).min(1.0)), [n, 0.82 * n, 0.9 * n], dir, cima);
        }
        if !est.is_empty() {
            let b = mod_api::DrawBindings::new().texture("Energia", mod_api::TextureSource::StandaloneTexture(&tex_brilho));
            let _ = draw.draw_vertices(pipe, &[&est], None, mod_api::MeshDraw::vertices(0..(est.len() / 24) as u32), &b);
        }
    }
    // As partículas.
    let pts = crate::tk::particulas();
    let itens: Vec<([f64; 3], f32, [f32; 4])> = pts
        .iter()
        .map(|pt| {
            let w = [
                pt.antes[0] + (pt.pos[0] - pt.antes[0]) * parcial as f64,
                pt.antes[1] + (pt.pos[1] - pt.antes[1]) * parcial as f64,
                pt.antes[2] + (pt.pos[2] - pt.antes[2]) * parcial as f64,
            ];
            // `TelecineseParticula.getQuadSize`: menores perto da câmera.
            let tam = pt.tam * (dist(w, cam) / 5.0).clamp(0.08, 1.0) as f32;
            (w, tam, [pt.cor[0], pt.cor[1], pt.cor[2], pt.alfa])
        })
        .collect();
    let _ = (tex_glow, particula);
    billboards(view, draw, &itens);
}

/// Pontos de luz de frente para a câmera com o sprite `glow` (translúcidos e acesos), como as
/// partículas `TelecineseParticula` e `FaiscaParticula` se desenham: (lugar, tamanho, cor rgba).
pub fn billboards(view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext, itens: &[([f64; 3], f32, [f32; 4])]) {
    if itens.is_empty() {
        return;
    }
    let (energia, particula) = {
        let e = estado();
        (e.energia, e.particula)
    };
    let cam = view.camera_position();
    let le = view.camera_left();
    let dir = [-le[0], -le[1], -le[2]];
    let cima = view.camera_up();
    let mut out = Vec::with_capacity(itens.len() * 96);
    for (w, tam, c) in itens {
        let p = [(w[0] - cam[0]) as f32, (w[1] - cam[1]) as f32, (w[2] - cam[2]) as f32];
        let cor = [byte(c[0]), byte(c[1]), byte(c[2]), byte(c[3])];
        for (a, b, u, v) in [(-1.0, -1.0, 1.0, 1.0), (-1.0, 1.0, 1.0, 0.0), (1.0, 1.0, 0.0, 0.0), (1.0, -1.0, 0.0, 1.0)] {
            let q = [
                p[0] + (dir[0] * a + cima[0] * b) * tam,
                p[1] + (dir[1] * a + cima[1] * b) * tam,
                p[2] + (dir[2] * a + cima[2] * b) * tam,
            ];
            vertice(&mut out, q, [u, v], cor);
        }
    }
    let n = (out.len() / 24) as u32;
    let (tex_glow, tex_brilho) = (id(TEX_GLOW), id(TEX_BRILHO));
    let desenhou = particula.is_some_and(|pipe| {
        let b = mod_api::DrawBindings::new().texture("Brilho", mod_api::TextureSource::StandaloneTexture(&tex_glow));
        draw.draw_vertices(pipe, &[&out], None, mod_api::MeshDraw::vertices(0..n), &b).is_ok()
    });
    if !desenhou && let Some(pipe) = energia {
        // Sem o sprite `glow`: o brilho da Telecinese, aditivo.
        let b = mod_api::DrawBindings::new().texture("Energia", mod_api::TextureSource::StandaloneTexture(&tex_brilho));
        let _ = draw.draw_vertices(pipe, &[&out], None, mod_api::MeshDraw::vertices(0..n), &b);
    }
}
