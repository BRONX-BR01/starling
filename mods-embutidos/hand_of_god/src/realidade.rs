//! A Manipulação da Realidade (`realidade/Realidade.java`, `Planejador`, `Transformacao`,
//! `RealidadeCliente`): segurando Y com a mão vazia olhando para o chão, depois de um segundo uma
//! onda sai do jogador e reescreve o bioma, o chão e a vegetação num raio; depois de
//! `DURACAO` segundos (ou o mesmo gesto de novo) a onda volta e desfaz tudo.
//!
//! Diferente do jar: o chão novo vem de uma paleta por bioma (o jar roda as regras de superfície
//! do gerador), as árvores velhas ficam, e a transformação não sobrevive a reabrir o mundo
//! (ela é desfeita ao fechar).
use crate::comum::*;
use crate::rede::{self, RealidadeEstado};
use mod_api::{BlockState, ClientHost, LevelRef, PlayerRef, ServerHost, SoundPlay, SoundSource, Text};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

/// `Config.REALIDADE_*` (os valores padrão do jar).
const RAIO: i32 = 64;
const VELOCIDADE: f32 = 40.0;
const DURACAO: f32 = 60.0;
const BLOCOS_POR_TICK: usize = 6000;
const TEMPO_CARGA: f32 = 1.0;
const INCLINACAO: f32 = 45.0;
const ALEATORIOS: [&str; 8] = [
    "minecraft:desert",
    "minecraft:badlands",
    "minecraft:snowy_plains",
    "minecraft:ice_spikes",
    "minecraft:mushroom_fields",
    "minecraft:jungle",
    "minecraft:swamp",
    "minecraft:cherry_grove",
];

/// O chão de cada bioma: (topo, enchimento, neve por cima, congela a água) e as features com a
/// chance por coluna.
struct Paleta {
    topo: &'static str,
    enchimento: &'static str,
    neve: bool,
    gelo: bool,
    features: &'static [(&'static str, u32)],
}

fn paleta(bioma: &str) -> Paleta {
    match bioma {
        "minecraft:desert" => Paleta {
            topo: "minecraft:sand",
            enchimento: "minecraft:sandstone",
            neve: false,
            gelo: false,
            features: &[("minecraft:patch_cactus_desert", 220), ("minecraft:patch_dead_bush_2", 160)],
        },
        "minecraft:badlands" => Paleta {
            topo: "minecraft:red_sand",
            enchimento: "minecraft:orange_terracotta",
            neve: false,
            gelo: false,
            features: &[("minecraft:patch_dead_bush_badlands", 140), ("minecraft:patch_cactus_decorated", 380)],
        },
        "minecraft:snowy_plains" => Paleta {
            topo: "minecraft:snow_block",
            enchimento: "minecraft:dirt",
            neve: true,
            gelo: true,
            features: &[("minecraft:trees_snowy", 260)],
        },
        "minecraft:ice_spikes" => Paleta {
            topo: "minecraft:snow_block",
            enchimento: "minecraft:snow_block",
            neve: false,
            gelo: true,
            features: &[("minecraft:ice_spike", 320), ("minecraft:ice_patch", 300)],
        },
        "minecraft:mushroom_fields" => Paleta {
            topo: "minecraft:mycelium",
            enchimento: "minecraft:dirt",
            neve: false,
            gelo: false,
            features: &[("minecraft:mushroom_island_vegetation", 140)],
        },
        "minecraft:jungle" => Paleta {
            topo: "minecraft:grass_block",
            enchimento: "minecraft:dirt",
            neve: false,
            gelo: false,
            features: &[("minecraft:trees_jungle", 55), ("minecraft:patch_grass_jungle", 30), ("minecraft:patch_melon", 700)],
        },
        "minecraft:swamp" => Paleta {
            topo: "minecraft:grass_block",
            enchimento: "minecraft:dirt",
            neve: false,
            gelo: false,
            features: &[("minecraft:trees_swamp", 150), ("minecraft:patch_waterlily", 120), ("minecraft:flower_swamp", 150)],
        },
        _ => Paleta {
            topo: "minecraft:grass_block",
            enchimento: "minecraft:dirt",
            neve: false,
            gelo: false,
            features: &[("minecraft:trees_cherry", 110), ("minecraft:flower_cherry", 40), ("minecraft:patch_grass_plain", 40)],
        },
    }
}

/// A cor dominante do bioma novo (`RealidadeCliente.cor`): a costura e a neblina.
fn cor_bioma(b: &str) -> [f32; 3] {
    match b {
        "minecraft:desert" => [0.86, 0.78, 0.52],
        "minecraft:badlands" => [0.82, 0.45, 0.24],
        "minecraft:snowy_plains" => [0.88, 0.93, 1.0],
        "minecraft:ice_spikes" => [0.66, 0.84, 1.0],
        "minecraft:mushroom_fields" => [0.66, 0.52, 0.68],
        "minecraft:jungle" => [0.32, 0.72, 0.26],
        "minecraft:swamp" => [0.42, 0.50, 0.32],
        _ => [0.96, 0.66, 0.82],
    }
}

/// `Planejador.superficieNatural` e `camadaDeBioma`.
fn chao_natural(nome: &str) -> bool {
    matches!(
        nome,
        "minecraft:grass_block"
            | "minecraft:dirt"
            | "minecraft:coarse_dirt"
            | "minecraft:rooted_dirt"
            | "minecraft:podzol"
            | "minecraft:mycelium"
            | "minecraft:sand"
            | "minecraft:red_sand"
            | "minecraft:sandstone"
            | "minecraft:red_sandstone"
            | "minecraft:gravel"
            | "minecraft:snow_block"
            | "minecraft:mud"
            | "minecraft:clay"
            | "minecraft:moss_block"
            | "minecraft:terracotta"
            | "minecraft:orange_terracotta"
            | "minecraft:red_terracotta"
            | "minecraft:yellow_terracotta"
            | "minecraft:white_terracotta"
            | "minecraft:brown_terracotta"
            | "minecraft:light_gray_terracotta"
    )
}

/// `Planejador.vegetacao`: o que cresce solto no chão.
fn vegetacao(nome: &str) -> bool {
    matches!(
        nome,
        "minecraft:short_grass"
            | "minecraft:grass"
            | "minecraft:tall_grass"
            | "minecraft:fern"
            | "minecraft:large_fern"
            | "minecraft:dead_bush"
            | "minecraft:snow"
            | "minecraft:sweet_berry_bush"
            | "minecraft:brown_mushroom"
            | "minecraft:red_mushroom"
            | "minecraft:dandelion"
            | "minecraft:poppy"
            | "minecraft:blue_orchid"
            | "minecraft:allium"
            | "minecraft:azure_bluet"
            | "minecraft:red_tulip"
            | "minecraft:orange_tulip"
            | "minecraft:white_tulip"
            | "minecraft:pink_tulip"
            | "minecraft:oxeye_daisy"
            | "minecraft:cornflower"
            | "minecraft:lily_of_the_valley"
            | "minecraft:sunflower"
            | "minecraft:lilac"
            | "minecraft:rose_bush"
            | "minecraft:peony"
            | "minecraft:pink_petals"
            | "minecraft:cactus"
            | "minecraft:lily_pad"
            | "minecraft:seagrass"
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Fase {
    Onda,
    Ativa,
    Desfazendo,
}

struct Mudanca {
    dist: f32,
    pos: [i32; 3],
    fin: Option<BlockState>,
}

struct Transformacao {
    dono: u128,
    level: LevelRef,
    centro: [i32; 3],
    bioma: String,
    /// Os blocos novos, pela distância.
    mudancas: Vec<Mudanca>,
    /// O que havia antes de cada bloco mexido (o primeiro estado visto).
    orig: HashMap<[i32; 3], BlockState>,
    ordem: Vec<[i32; 3]>,
    biomas: Vec<(f32, [i32; 3], String)>,
    features: Vec<(f32, [i32; 3], &'static str)>,
    i_mud: usize,
    i_bio: usize,
    i_feat: usize,
    frente: f32,
    fase: Fase,
    ticks: i64,
}

#[derive(Default)]
struct Servidor {
    ativas: Vec<Transformacao>,
    /// Gravando as mudanças de bloco das features que a onda planta (`block_changed`).
    capturando: Option<Vec<([i32; 3], BlockState)>>,
}

static SERVIDOR: LazyLock<Mutex<Servidor>> = LazyLock::new(|| Mutex::new(Servidor::default()));

fn servidor() -> std::sync::MutexGuard<'static, Servidor> {
    SERVIDOR.lock().unwrap_or_else(|e| e.into_inner())
}

/// O hook `block_changed`, enquanto uma feature é plantada.
pub fn bloco(pos: [i32; 3], antigo: BlockState) {
    if let Some(c) = servidor().capturando.as_mut() {
        c.push((pos, antigo));
    }
}

pub fn alterada() -> bool {
    !servidor().ativas.is_empty()
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let razao = if motivo.contains(' ') { Text::literal(motivo) } else { Text::translate(format!("hand_of_god.motivo.{motivo}"), vec![]) };
    let texto = Text::translate("hand_of_god.recusa", vec![Text::translate("poder.hand_of_god.realidade", vec![]), razao]);
    let _ = p.action_bar(host, texto);
}

fn nome(host: &dyn ServerHost, s: BlockState) -> String {
    s.block().id(host).unwrap_or("").to_string()
}

fn estado_de(host: &dyn ServerHost, nome: &str) -> Option<BlockState> {
    host.block_state_id(nome)
}

/// `Realidade.pedido`: o gesto carregado (ou desfazer a que já existe).
pub fn pedido(host: &mut dyn ServerHost, p: PlayerRef) {
    if !crate::progressao::liberado(host, p, Poder::Realidade) || !crate::servidor::escolheu(p, Poder::Realidade) {
        recusar(host, p, "desligado");
        return;
    }
    if !crate::servidor::mao_vazia(host, p) {
        recusar(host, p, "mao_vazia");
        return;
    }
    let Some(level) = p.entity().level(host) else { return };
    let Some(pos) = p.entity().position(host) else { return };
    let centro = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
    // O mesmo gesto dentro de uma realidade desfaz.
    {
        let mut s = servidor();
        if let Some(t) = s.ativas.iter_mut().find(|t| {
            t.level == level && {
                let dx = (t.centro[0] - centro[0]) as f32;
                let dz = (t.centro[2] - centro[2]) as f32;
                (dx * dx + dz * dz).sqrt() <= RAIO as f32 * 2.0
            }
        }) {
            if t.fase != Fase::Desfazendo {
                t.fase = Fase::Desfazendo;
                t.frente = 0.0;
                t.i_mud = 0;
                t.i_bio = 0;
            }
            drop(s);
            som(host, level, pos, "hand_of_god:realidade_desfeita");
            return;
        }
    }
    if level.dimension() != mod_api::DimensionKey::OVERWORLD {
        recusar(host, p, "overworld");
        return;
    }
    let semente = level.game_time(host).unwrap_or(0) as u64 ^ p.uuid() as u64;
    let mut bioma = ALEATORIOS[(semente % ALEATORIOS.len() as u64) as usize].to_string();
    if level.biome_at(host, centro).as_deref() == Some(bioma.as_str()) {
        bioma = ALEATORIOS[((semente + 1) % ALEATORIOS.len() as u64) as usize].to_string();
    }
    let t0 = Instant::now();
    let Some(t) = planejar(host, level, centro, &bioma, p.uuid(), semente) else {
        recusar(host, p, "nada para reescrever aqui");
        return;
    };
    registro!(
        "[Hand of God] REALIDADE {} em ({}, {}, {}): {} blocos, {} células de bioma, {} features, plano {:.1} ms",
        bioma,
        centro[0],
        centro[1],
        centro[2],
        t.mudancas.len(),
        t.biomas.len(),
        t.features.len(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    servidor().ativas.push(t);
    som(host, level, pos, "hand_of_god:realidade_onda");
}

fn som(host: &mut dyn ServerHost, level: LevelRef, pos: V3, nome: &str) {
    let _ = level.play_sound(host, nome, pos, mod_api::SoundSource::Players, 2.0, 1.0, None);
}

/// `Planejador.planejar`, com a paleta no lugar das regras de superfície.
fn planejar(host: &dyn ServerHost, level: LevelRef, centro: [i32; 3], bioma: &str, dono: u128, semente: u64) -> Option<Transformacao> {
    let pal = paleta(bioma);
    let topo = estado_de(host, pal.topo)?;
    let enchimento = estado_de(host, pal.enchimento)?;
    let neve = estado_de(host, "minecraft:snow");
    let gelo = estado_de(host, "minecraft:ice");
    let ar = estado_de(host, "minecraft:air")?;
    let mut colunas = Vec::new();
    for dx in -RAIO..=RAIO {
        for dz in -RAIO..=RAIO {
            if dx * dx + dz * dz <= RAIO * RAIO {
                colunas.push((centro[0] + dx, centro[2] + dz));
            }
        }
    }
    let mut alturas: Vec<((i32, i32), i32)> = Vec::with_capacity(colunas.len());
    let _ = level.visit_surface_heights(host, &colunas, mod_api::Heightmap::MotionBlockingNoLeaves, &mut |c, h| {
        if let Some(h) = h {
            alturas.push((c, h));
        }
        std::ops::ControlFlow::Continue(())
    });
    let mut r = semente | 1;
    let mut rnd = move || {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        r
    };
    let mut mudancas = Vec::new();
    let mut features = Vec::new();
    let mut celulas: HashMap<[i32; 3], f32> = HashMap::new();
    for ((x, z), h) in alturas {
        let dist = (((x - centro[0]) as f32).powi(2) + ((z - centro[2]) as f32).powi(2)).sqrt();
        let y = h - 1;
        let Some(s_topo) = level.block_state(host, [x, y, z]) else { continue };
        let n_topo = nome(host, s_topo);
        // A vegetação solta em cima sai.
        for k in 1..=2 {
            if let Some(s) = level.block_state(host, [x, y + k, z])
                && vegetacao(&nome(host, s))
            {
                mudancas.push(Mudanca { dist, pos: [x, y + k, z], fin: Some(ar) });
            }
        }
        let mut chao_y = y;
        if vegetacao(&n_topo) {
            mudancas.push(Mudanca { dist, pos: [x, y, z], fin: Some(ar) });
            chao_y = y - 1;
        }
        let n_chao = if chao_y == y { n_topo.clone() } else { level.block_state(host, [x, chao_y, z]).map(|s| nome(host, s)).unwrap_or_default() };
        if n_chao == "minecraft:water" {
            if pal.gelo
                && let Some(g) = gelo
            {
                mudancas.push(Mudanca { dist, pos: [x, chao_y, z], fin: Some(g) });
            }
        } else if chao_natural(&n_chao) {
            mudancas.push(Mudanca { dist, pos: [x, chao_y, z], fin: Some(topo) });
            for k in 1..=3 {
                if let Some(s) = level.block_state(host, [x, chao_y - k, z])
                    && chao_natural(&nome(host, s))
                {
                    mudancas.push(Mudanca { dist, pos: [x, chao_y - k, z], fin: Some(enchimento) });
                }
            }
            if pal.neve
                && let Some(n) = neve
            {
                mudancas.push(Mudanca { dist, pos: [x, chao_y + 1, z], fin: Some(n) });
            }
            for (f, chance) in pal.features {
                if rnd() % *chance as u64 == 0 {
                    features.push((dist + 1.5, [x, chao_y + 1, z], *f));
                }
            }
        }
        for dy in [-8, -4, 0, 4, 8, 12] {
            let c = [x.div_euclid(4) * 4, (chao_y + dy).div_euclid(4) * 4, z.div_euclid(4) * 4];
            celulas.entry(c).or_insert(dist);
        }
    }
    if mudancas.is_empty() {
        return None;
    }
    mudancas.sort_by(|a, b| a.dist.total_cmp(&b.dist));
    features.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut biomas: Vec<(f32, [i32; 3], String)> = celulas
        .into_iter()
        .filter_map(|(c, d)| level.biome_at(host, c).map(|b| (d, c, b)))
        .filter(|(_, _, b)| b != bioma)
        .collect();
    biomas.sort_by(|a, b| a.0.total_cmp(&b.0));
    Some(Transformacao {
        dono,
        level,
        centro,
        bioma: bioma.to_string(),
        mudancas,
        orig: HashMap::new(),
        ordem: Vec::new(),
        biomas,
        features,
        i_mud: 0,
        i_bio: 0,
        i_feat: 0,
        frente: 0.0,
        fase: Fase::Onda,
        ticks: (DURACAO * 20.0) as i64,
    })
}

fn guardar(t: &mut Transformacao, pos: [i32; 3], antes: BlockState) {
    if let std::collections::hash_map::Entry::Vacant(v) = t.orig.entry(pos) {
        v.insert(antes);
        t.ordem.push(pos);
    }
}

/// `Realidade.aoTick`: a frente da onda anda e escreve o que alcançou.
pub fn tick(host: &mut dyn ServerHost) {
    let n = servidor().ativas.len();
    if n == 0 {
        return;
    }
    let mut i = 0;
    while i < servidor().ativas.len() {
        let mut t = servidor().ativas.remove(i);
        let segue = passo(host, &mut t);
        estado_aos_jogadores(host, &t, segue);
        if segue {
            servidor().ativas.insert(i, t);
            i += 1;
        } else {
            registro!("[Hand of God] REALIDADE desfeita ({})", t.bioma);
        }
    }
}

fn passo(host: &mut dyn ServerHost, t: &mut Transformacao) -> bool {
    let flags = mod_api::BlockUpdateFlags::CLIENTS;
    match t.fase {
        Fase::Onda => {
            t.frente += VELOCIDADE / 20.0;
            let mut feitos = 0;
            while t.i_bio < t.biomas.len() && t.biomas[t.i_bio].0 <= t.frente + 4.0 {
                let c = t.biomas[t.i_bio].1;
                let _ = t.level.set_biome(host, c, &t.bioma.clone());
                t.i_bio += 1;
            }
            while t.i_mud < t.mudancas.len() && t.mudancas[t.i_mud].dist <= t.frente && feitos < BLOCOS_POR_TICK {
                let m = &t.mudancas[t.i_mud];
                let (pos, fin) = (m.pos, m.fin);
                t.i_mud += 1;
                let Some(antes) = t.level.block_state(host, pos) else { continue };
                let Some(fin) = fin else { continue };
                if antes == fin {
                    continue;
                }
                guardar(t, pos, antes);
                let _ = t.level.set_block(host, pos, fin, flags);
                feitos += 1;
            }
            while t.i_feat < t.features.len() && t.features[t.i_feat].0 <= t.frente && feitos < BLOCOS_POR_TICK {
                let (_, pos, f) = t.features[t.i_feat];
                t.i_feat += 1;
                servidor().capturando = Some(Vec::new());
                let _ = t.level.place_placed_feature(host, f, pos);
                let mexidos = servidor().capturando.take().unwrap_or_default();
                feitos += mexidos.len();
                for (p, antes) in mexidos {
                    guardar(t, p, antes);
                }
            }
            if t.i_mud >= t.mudancas.len() && t.i_feat >= t.features.len() && t.i_bio >= t.biomas.len() {
                t.fase = Fase::Ativa;
            }
            true
        }
        Fase::Ativa => {
            t.ticks -= 1;
            if t.ticks <= 0 {
                t.fase = Fase::Desfazendo;
                t.frente = 0.0;
                t.i_bio = 0;
                if let Some(c) = t.ordem.first().copied() {
                    let p = [c[0] as f64, c[1] as f64, c[2] as f64];
                    som(host, t.level, p, "hand_of_god:realidade_desfeita");
                }
            }
            true
        }
        Fase::Desfazendo => {
            t.frente += VELOCIDADE / 20.0;
            let centro = t.centro;
            let dist = |p: [i32; 3]| (((p[0] - centro[0]) as f32).powi(2) + ((p[2] - centro[2]) as f32).powi(2)).sqrt();
            // Os biomas voltam.
            while t.i_bio < t.biomas.len() && t.biomas[t.i_bio].0 <= t.frente + 4.0 {
                let (_, c, b) = t.biomas[t.i_bio].clone();
                let _ = t.level.set_biome(host, c, &b);
                t.i_bio += 1;
            }
            // Os blocos voltam (o último mexido primeiro, dentro do alcance da frente).
            let mut feitos = 0;
            let mut k = t.ordem.len();
            while k > 0 && feitos < BLOCOS_POR_TICK {
                k -= 1;
                let p = t.ordem[k];
                if dist(p) > t.frente {
                    continue;
                }
                if let Some(antes) = t.orig.remove(&p) {
                    let _ = t.level.set_block(host, p, antes, flags);
                    feitos += 1;
                }
                t.ordem.remove(k);
            }
            !(t.ordem.is_empty() && t.i_bio >= t.biomas.len())
        }
    }
}

fn estado_aos_jogadores(host: &mut dyn ServerHost, t: &Transformacao, viva: bool) {
    let mut alvos = Vec::new();
    let _ = t.level.visit_online_players(host, &mut |p| {
        alvos.push(p);
        std::ops::ControlFlow::Continue(())
    });
    let msg = RealidadeEstado {
        centro: [t.centro[0] as f64 + 0.5, t.centro[1] as f64, t.centro[2] as f64 + 0.5],
        raio: RAIO as f32,
        frente: if viva { t.frente } else { -1.0 },
        fase: match (viva, t.fase) {
            (false, _) => 0,
            (_, Fase::Onda) => 1,
            (_, Fase::Ativa) => 2,
            (_, Fase::Desfazendo) => 3,
        },
        cor: cor_bioma(&t.bioma),
    };
    if let Some(c) = rede::canais() {
        for p in alvos {
            let _ = c.realidade_estado.send(host, p, &msg);
        }
    }
}

/// Ao fechar o mundo, tudo volta (o jar guarda; aqui a realidade não sobrevive ao reabrir).
pub fn desfazer_tudo(host: &mut dyn ServerHost) -> usize {
    let ativas = std::mem::take(&mut servidor().ativas);
    let n = ativas.len();
    for mut t in ativas {
        for (_, c, b) in t.biomas.drain(..) {
            let _ = t.level.set_biome(host, c, &b);
        }
        for p in t.ordem.iter().rev() {
            if let Some(antes) = t.orig.get(p) {
                let _ = t.level.set_block(host, *p, *antes, mod_api::BlockUpdateFlags::CLIENTS);
            }
        }
        let _ = t.dono;
    }
    n
}

// ---- O cliente (`RealidadeCliente`) -----------------------------------------------------------

#[derive(Default)]
struct Cliente {
    /// Desde quando o gesto está carregando (`BracoCliente.extensao` com `carregando`).
    gesto: Option<Instant>,
    carga: f32,
    enviado: bool,
    som: Option<mod_api::SoundRef>,
    onda: Option<(V3, f32, f32, u8)>,
    /// Para a tela: cor, quando chegou o pacote, a neblina e a costura suaves.
    cor: [f32; 3],
    pacote: Option<Instant>,
    nevoa: f32,
    costura: f32,
    quadro: Option<Instant>,
    fim: Option<(V3, f32)>,
}

static CLIENTE: LazyLock<Mutex<Cliente>> = LazyLock::new(|| Mutex::new(Cliente::default()));

fn cliente() -> std::sync::MutexGuard<'static, Cliente> {
    CLIENTE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `Rede.RealidadeEstado`.
pub fn estado(m: RealidadeEstado) {
    let mut c = cliente();
    if m.fase == 0 {
        if let Some((centro, raio, _, _)) = c.onda {
            c.fim = Some((centro, raio));
        }
        c.onda = None;
    } else {
        c.onda = Some((m.centro, m.raio, m.frente, m.fase));
        c.cor = m.cor;
        c.pacote = Some(Instant::now());
    }
}

/// `RealidadeCliente.capturar`: (centro - câmera, frente), (cor, costura), (raio, neblina, chão - câmera.y, desfeita).
pub fn uniformes(cam: V3) -> Option<[[f32; 4]; 3]> {
    let mut c = cliente();
    let agora = Instant::now();
    let dt = c.quadro.map_or(0.0, |q| (agora - q).as_secs_f32().min(0.1));
    c.quadro = Some(agora);
    let (centro, raio, frente, fase) = match c.onda {
        Some((centro, raio, frente, fase)) => {
            let el = c.pacote.map_or(0.0, |p| p.elapsed().as_secs_f32().min(0.2));
            let f = if fase == 1 || fase == 3 { (frente + el * VELOCIDADE).min(raio + 2.0) } else { frente };
            (centro, raio, f, fase)
        }
        None => match c.fim {
            Some((centro, raio)) => (centro, raio, raio, 4),
            None => return None,
        },
    };
    let alvo_nevoa = match fase {
        1 | 3 => (frente / raio.max(1.0)).clamp(0.0, 1.0),
        2 => 1.0,
        _ => 0.0,
    };
    let k = if fase == 4 { 3.0 } else { 6.0 };
    c.nevoa += (alvo_nevoa - c.nevoa) * (dt * k).min(1.0);
    let alvo_costura = if fase == 1 || fase == 3 { 1.0 } else { 0.0 };
    c.costura += (alvo_costura - c.costura) * (dt * 4.0).min(1.0);
    if fase == 4 && c.nevoa < 0.01 {
        c.fim = None;
        c.nevoa = 0.0;
        return None;
    }
    let cor = c.cor;
    // A neblina esconde a borda da área para quem está dentro dela; quem saiu (voando, teleportado)
    // veria o mundo inteiro coberto na cor do bioma novo.
    let fora = ((cam[0] - centro[0]).powi(2) + (cam[2] - centro[2]).powi(2)).sqrt() as f32 - raio;
    let dentro = 1.0 - ((fora / 24.0).clamp(0.0, 1.0));
    Some([
        [(centro[0] - cam[0]) as f32, (centro[1] - cam[1]) as f32, (centro[2] - cam[2]) as f32, frente],
        [cor[0], cor[1], cor[2], c.costura],
        [raio, c.nevoa * dentro, (centro[1] - cam[1]) as f32, if fase == 3 { 1.0 } else { 0.0 }],
    ])
}

/// `RealidadeCliente.aoTick`: segurar Y olhando para o chão carrega; cheio, pede a onda.
pub fn tick_cliente(host: &mut dyn ClientHost, tecla: bool) {
    let olhando_chao = host
        .camera_entity()
        .and_then(|e| e.rotation(host))
        .is_some_and(|r| r[1] >= INCLINACAO);
    let (pedir, comecou, parou) = {
        let mut c = cliente();
        let antes = c.carga;
        if tecla && olhando_chao && !c.enviado {
            c.carga += 0.05 / TEMPO_CARGA;
        } else {
            c.carga = 0.0;
        }
        if !tecla {
            c.enviado = false;
        }
        if c.carga > 0.0 {
            c.gesto.get_or_insert_with(Instant::now);
        } else {
            c.gesto = None;
        }
        let pedir = c.carga >= 1.0 && !c.enviado;
        if pedir {
            c.enviado = true;
            c.carga = 0.0;
        }
        (pedir, antes <= 0.0 && c.carga > 0.0, antes > 0.0 && c.carga <= 0.0)
    };
    if comecou {
        let mut s = SoundPlay::ui("hand_of_god:realidade_carga").with_volume(0.8);
        s.source = SoundSource::Players;
        cliente().som = host.play_local_sound(&s, 0);
    }
    if parou
        && let Some(s) = cliente().som.take()
    {
        s.fade(host, 0.0, 3);
    }
    if pedir && let Some(c) = rede::canais() {
        let _ = c.realidade_pedido.send(host, &rede::RealidadePedido { acao: 0 });
    }
    // As partículas leves na frente da onda.
    let onda = cliente().onda;
    if let Some((centro, raio, frente, fase)) = onda
        && (fase == 1 || fase == 3)
        && frente >= 0.0
        && frente <= raio + 2.0
    {
        let cam = host.camera().map_or(centro, |c| c.position);
        let n = 24;
        for k in 0..n {
            let a = (k as f64 / n as f64) * std::f64::consts::TAU + frente as f64 * 0.37;
            let p = [centro[0] + a.cos() * frente as f64, cam[1].min(centro[1] + 8.0).max(centro[1] - 8.0), centro[2] + a.sin() * frente as f64];
            if dist(p, cam) < 48.0 {
                let nome = if fase == 1 { "minecraft:end_rod" } else { "minecraft:reverse_portal" };
                crate::laser_cli::particula_vanilla(host, nome, p, [0.0, 0.04, 0.0]);
            }
        }
    }
}

/// `BracoCliente.extensao`: o braço sobe em 0,25 s enquanto o gesto carrega.
pub fn extensao() -> f32 {
    let Some(g) = cliente().gesto else { return 0.0 };
    let p = (g.elapsed().as_secs_f32() / 0.25).clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

/// O quanto a carga encheu (para o HUD), de 0 a 1.
#[allow(dead_code)]
pub fn carga() -> f32 {
    cliente().carga
}

pub fn limpar() {
    *cliente() = Cliente::default();
}
