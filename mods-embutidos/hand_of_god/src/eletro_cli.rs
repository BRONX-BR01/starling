//! A Eletrocinese no cliente (`EletroCliente`, `Relampago`, `Lichtenberg`, `MaoEletrica`): a tecla
//! J (segurar olhando para o céu invoca; carregado, cada toque lança), os relâmpagos (caminho
//! fractal com galhos, aditivo e piscando), o clarão, os sons, as estátuas de carvão e as marcas
//! de Lichtenberg queimadas no chão (a sombra assada do Void no modo 3).
use crate::comum::*;
use crate::rede::{self, EletroArco, EletroEstado, EletroRaio, EletroRajada};
use mod_api::{ClientHost, Identifier, SoundPlay, SoundSource};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

const TEX_BRILHO: &str = "hand_of_god:textures/entity/sombra_brilho.png";
const DURACAO_RAIO: f32 = 0.42;

struct Raio {
    /// Segmentos (de, até, espessura).
    segs: Vec<(V3, V3, f32)>,
    inicio: Instant,
    semente: u64,
}

#[derive(Default)]
struct Cliente {
    tecla_antes: bool,
    /// 0 nada, 1 invocando, 2 carregado.
    fase: u8,
    raios: i32,
    total: i32,
    invoca: Option<Instant>,
    relampagos: Vec<Raio>,
    flashes: Vec<(V3, Instant)>,
    zumbido: Option<mod_api::SoundRef>,
    marcas: i64,
    /// Os raios da rajada ainda por cair: (quando, céu, ponto, semente).
    pendentes: Vec<(Instant, V3, V3, u64)>,
}

/// `EletroCliente.Est`: o braço de cada jogador (2 invocando, 3 carregado).
struct Est {
    fase: u8,
    inicio: Instant,
    carregou: Instant,
    fim: Option<Instant>,
    ultimo_raio: Option<Instant>,
    ceu: V3,
}

static ESTADOS: LazyLock<Mutex<std::collections::HashMap<i32, Est>>> = LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

fn estados() -> std::sync::MutexGuard<'static, std::collections::HashMap<i32, Est>> {
    ESTADOS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `EletroCliente.bracoRaio`: o tranco do braço depois de cada raio.
fn braco_raio(m: &Est) -> f32 {
    let Some(u) = m.ultimo_raio else { return 0.0 };
    let s = u.elapsed().as_secs_f32();
    if s < 0.25 { 1.0 } else { (1.0 - (s - 0.25) / 0.3).max(0.0) }
}

fn sumir(m: &Est, k: f32, dur: f32) -> f32 {
    m.fim.map_or(k, |f| k * (1.0 - f.elapsed().as_secs_f32() / dur).max(0.0))
}

/// `EletroCliente.maoPose`: o braço em terceira pessoa (para o céu invocando; tranco ao lançar).
pub fn mao_pose(id: i32) -> Option<f32> {
    let e = estados();
    let m = e.get(&id)?;
    let k = if m.fase == 2 { (m.inicio.elapsed().as_secs_f32() / 0.22).min(1.0) } else { braco_raio(m) };
    let k = sumir(m, k, 0.25);
    (k > 0.0).then_some(k)
}

/// `EletroCliente.maoPose1P`: em primeira pessoa o braço fica à vista enquanto carregado.
pub fn mao_pose_1p(id: i32) -> Option<f32> {
    let e = estados();
    let m = e.get(&id)?;
    let mut k = if m.fase == 2 { (m.inicio.elapsed().as_secs_f32() / 0.22).min(1.0) } else { braco_raio(m).max(0.35) };
    if m.fase != 2 {
        k *= (m.carregou.elapsed().as_secs_f32() / 0.2 + 0.35).min(1.0);
    }
    let k = sumir(m, k, 1.0);
    (k > 0.01).then_some(k)
}

/// `EletroCliente.alvoBraco`: invocando, o braço aponta para as nuvens.
pub fn alvo_braco(id: i32) -> Option<V3> {
    estados().get(&id).filter(|m| m.fase == 2).map(|m| m.ceu)
}

/// `EletroCliente.arcos`: a força dos arcos elétricos no braço.
pub fn arcos(id: i32) -> f32 {
    let e = estados();
    let Some(m) = e.get(&id) else { return 0.0 };
    if m.fase == 2 {
        return 0.0;
    }
    sumir(m, (m.carregou.elapsed().as_secs_f32() / 0.08).min(1.0), 1.0)
}

static CLIENTE: LazyLock<Mutex<Cliente>> = LazyLock::new(|| Mutex::new(Cliente::default()));

fn cliente() -> std::sync::MutexGuard<'static, Cliente> {
    CLIENTE.lock().unwrap_or_else(|e| e.into_inner())
}

struct Rnd(u64);

impl Rnd {
    fn u(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f64 {
        (self.u() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn s(&mut self) -> f64 {
        self.f() * 2.0 - 1.0
    }
}

fn tocar(host: &mut dyn ClientHost, nome: &str, pos: Option<V3>, vol: f32, tom: f32) -> Option<mod_api::SoundRef> {
    let s = match pos {
        Some(p) => SoundPlay::at(nome, SoundSource::Weather, p).with_volume(vol).with_pitch(tom),
        None => {
            let mut s = SoundPlay::ui(nome).with_volume(vol).with_pitch(tom);
            s.source = SoundSource::Players;
            s
        }
    };
    host.play_local_sound(&s, 0)
}

/// `EletroCliente.mira`: o mob vivo na mira até o alcance.
fn mira(host: &dyn ClientHost) -> Option<mod_api::EntityRef> {
    let eu = host.camera_entity()?;
    let olho = eu.eye_position(host)?;
    let dir = eu.view_vector(host)?;
    let alcance = host.raycast(crate::eletro::ALCANCE as f32).map_or(crate::eletro::ALCANCE, |h| dist(olho, [h.x, h.y, h.z]));
    let fim = add(olho, mul(dir, alcance));
    let level = host.camera().and_then(|c| host.level(&c.dimension))?;
    let mn = [olho[0].min(fim[0]) - 1.5, olho[1].min(fim[1]) - 1.5, olho[2].min(fim[2]) - 1.5];
    let mx = [olho[0].max(fim[0]) + 1.5, olho[1].max(fim[1]) + 1.5, olho[2].max(fim[2]) + 1.5];
    let mut melhor: Option<(f64, mod_api::EntityRef)> = None;
    let _ = level.visit_entities_in(host, mn, mx, &mut |e| {
        if e == eu || !parece_mob(host, e) || crate::po::escondida(e.id() as i32) {
            return std::ops::ControlFlow::Continue(());
        }
        if let Some(b) = e.bounding_box(host) {
            let c = mul(add(b[0], b[1]), 0.5);
            let t = dot(sub(c, olho), dir).clamp(0.0, alcance);
            let d = dist(add(olho, mul(dir, t)), c);
            let r = (b[1][0] - b[0][0]).max(b[1][1] - b[0][1]) * 0.5 + 0.6;
            if d < r && melhor.is_none_or(|m| t < m.0) {
                melhor = Some((t, e));
            }
        }
        std::ops::ControlFlow::Continue(())
    });
    melhor.map(|m| m.1)
}

/// `EletroCliente.aoTick`.
pub fn tick(host: &mut dyn ClientHost, tecla: bool, shift: bool, livre: bool) {
    let (apertou, soltou, fase) = {
        let mut c = cliente();
        let a = tecla && !c.tecla_antes;
        let s = !tecla && c.tecla_antes;
        c.tecla_antes = tecla;
        c.relampagos.retain(|r| r.inicio.elapsed().as_secs_f32() < DURACAO_RAIO);
        c.flashes.retain(|f| f.1.elapsed().as_secs_f32() < 0.3);
        (a, s, c.fase)
    };
    let Some(canais) = rede::canais() else { return };
    let pedir = |host: &mut dyn ClientHost, acao: u8, cadeia: bool, alvo: i32, dir: [f32; 3]| {
        let _ = canais.eletro_pedido.send(host, &rede::EletroPedido { acao, cadeia, alvo, dir });
    };
    // A rajada da invocação: cada raio cai na hora dele.
    let prontos: Vec<(V3, V3, u64)> = {
        let mut c = cliente();
        let agora = Instant::now();
        let (sim, nao): (Vec<_>, Vec<_>) = c.pendentes.drain(..).partition(|p| p.0 <= agora);
        c.pendentes = nao;
        sim.into_iter().map(|p| (p.1, p.2, p.3)).collect()
    };
    for (ceu, ponto, semente) in prontos {
        let mut r = Rnd(semente | 1);
        let origem = [ponto[0] + r.s() * 6.0, ceu[1], ponto[2] + r.s() * 6.0];
        let mut segs = Vec::new();
        caminho(origem, ponto, &mut r, 0.3, true, &mut segs);
        cliente().relampagos.push(Raio { segs, inicio: Instant::now(), semente });
        impacto(host, ponto, semente, true);
    }
    let olhando_baixo = host.camera_entity().and_then(|e| e.rotation(host)).is_some_and(|r| r[1] >= 40.0);
    if apertou && livre {
        if fase == 2 && shift && olhando_baixo {
            // `EletroCliente.podeMergulhar`: voando e olhando para baixo, Shift + J mergulha.
            let d = host.camera_entity().and_then(|e| e.view_vector(host)).unwrap_or([0.0, -1.0, 0.0]);
            pedir(host, 3, false, -1, [d[0] as f32, d[1] as f32, d[2] as f32]);
        } else if fase == 2 {
            let alvo = mira(host).map_or(-1, |e| e.id() as i32);
            let d = host.camera_entity().and_then(|e| e.view_vector(host)).unwrap_or([0.0, 0.0, 1.0]);
            pedir(host, 1, shift, alvo, [d[0] as f32, d[1] as f32, d[2] as f32]);
        } else if fase == 0 {
            pedir(host, 0, false, -1, [0.0; 3]);
        }
    }
    if soltou && fase == 1 {
        pedir(host, 2, false, -1, [0.0; 3]);
    }
    // A mão faísca enquanto carregado (`MaoEletrica`, simplificada).
    if fase == 2
        && let Some(eu) = host.camera_entity()
        && let (Some(olho), Some(d)) = (eu.eye_position(host), eu.view_vector(host))
    {
        let lado = norm([-d[2], 0.0, d[0]]);
        let m = add(add(olho, mul(d, 0.6)), add(mul(lado, -0.35), [0.0, -0.3, 0.0]));
        let mut r = Rnd(Instant::now().elapsed().as_nanos() as u64 | 1);
        let v = [r.s() * 0.02, r.s() * 0.02, r.s() * 0.02];
        crate::laser_cli::particula_vanilla(host, "minecraft:electric_spark", m, v);
    }
}

/// `Rede.EletroEstado`: 0 invocando, 1 carregado, 2 acabou, 3 recusado.
pub fn estado(host: &mut dyn ClientHost, m: EletroEstado) {
    {
        let mut e = estados();
        let agora = Instant::now();
        match m.estado {
            0 => {
                e.insert(m.jogador, Est { fase: 2, inicio: agora, carregou: agora, fim: None, ultimo_raio: None, ceu: m.ceu });
            }
            4 => {
                if let Some(x) = e.get_mut(&m.jogador) {
                    x.ultimo_raio = Some(agora);
                }
            }
            1 => {
                let x = e.entry(m.jogador).or_insert(Est { fase: 3, inicio: agora, carregou: agora, fim: None, ultimo_raio: None, ceu: m.ceu });
                if x.fase != 3 {
                    x.fase = 3;
                    x.carregou = agora;
                }
            }
            _ => {
                if let Some(x) = e.get_mut(&m.jogador)
                    && x.fim.is_none()
                {
                    x.fim = Some(agora);
                }
            }
        }
        e.retain(|_, x| x.fim.is_none_or(|f| f.elapsed().as_secs_f32() < 1.5));
    }
    let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
    if m.jogador != eu {
        if m.estado == 0 {
            let _ = tocar(host, "hand_of_god:eletro_carga", Some(m.ceu), 3.0, 1.0);
        }
        return;
    }
    let antes = {
        let mut c = cliente();
        let a = c.fase;
        c.fase = match m.estado {
            0 => 1,
            1 | 4 => 2,
            _ => 0,
        };
        c.raios = m.raios;
        c.total = m.total;
        if m.estado == 0 {
            c.invoca = Some(Instant::now());
        }
        a
    };
    match m.estado {
        0 => {
            let _ = tocar(host, "hand_of_god:eletro_carga", None, 1.0, 1.0);
        }
        4 => {
            let _ = tocar(host, "hand_of_god:eletro_mergulho", None, 1.0, 1.0);
        }
        1 if antes != 2 => {
            let _ = tocar(host, "hand_of_god:eletro_trovao", None, 0.8, 1.0);
            let mut s = SoundPlay::ui("hand_of_god:eletro_zumbido").with_volume(0.35);
            s.source = SoundSource::Players;
            s.looping = true;
            cliente().zumbido = host.play_local_sound(&s, 0);
        }
        2 | 3 => {
            if let Some(z) = cliente().zumbido.take() {
                z.fade(host, 0.0, 8);
            }
            if m.estado == 2 {
                let _ = tocar(host, "hand_of_god:eletro_descida", None, 0.8, 1.0);
            }
        }
        _ => {}
    }
}

/// `Relampago.gerar`: o caminho fractal de `a` até `b`, com galhos.
fn caminho(a: V3, b: V3, r: &mut Rnd, espessura: f32, galhos: bool, out: &mut Vec<(V3, V3, f32)>) {
    let l = dist(a, b);
    let mut pts = vec![a, b];
    let mut desvio = l * 0.18;
    while pts.len() < 65 && desvio > 0.08 {
        let mut novo = Vec::with_capacity(pts.len() * 2);
        for w in pts.windows(2) {
            novo.push(w[0]);
            let m = mul(add(w[0], w[1]), 0.5);
            novo.push(add(m, [r.s() * desvio, r.s() * desvio, r.s() * desvio]));
        }
        novo.push(*pts.last().expect("ponto"));
        pts = novo;
        desvio *= 0.55;
    }
    for (i, w) in pts.windows(2).enumerate() {
        let k = 1.0 - 0.35 * (i as f32 / pts.len() as f32);
        out.push((w[0], w[1], espessura * k));
        if galhos && i > 2 && i + 3 < pts.len() && r.f() < 0.07 {
            let dir = norm(sub(w[1], w[0]));
            let comp = l * (0.08 + 0.15 * r.f());
            let fim = add(w[1], mul(norm(add(dir, [r.s() * 0.9, r.s() * 0.6 - 0.2, r.s() * 0.9])), comp));
            caminho(w[1], fim, r, espessura * 0.45, false, out);
        }
    }
}

/// `Rede.EletroRaio`: os relâmpagos, as estátuas, as marcas, o clarão e o trovão.
pub fn raio(host: &mut dyn ClientHost, m: EletroRaio) {
    if let Some(x) = estados().get_mut(&m.jogador) {
        x.ultimo_raio = Some(Instant::now());
    }
    let mut r = Rnd(m.semente as u64 | 1);
    let mut segs = Vec::new();
    let do_ceu = m.flags & 8 != 0;
    let mut de = m.de;
    for p in &m.pontos {
        let origem = if do_ceu { [p[0] + r.s() * 6.0, m.de[1], p[2] + r.s() * 6.0] } else { de };
        caminho(origem, *p, &mut r, if do_ceu { 0.32 } else { 0.22 }, true, &mut segs);
        if !do_ceu {
            de = *p;
        }
    }
    let cam = host.camera().map_or(m.de, |c| c.position);
    {
        let mut c = cliente();
        c.relampagos.push(Raio { segs, inicio: Instant::now(), semente: m.semente as u64 });
        for p in &m.pontos {
            c.flashes.push((*p, Instant::now()));
        }
    }
    // Estátuas de carvão.
    for (i, id) in m.ids.iter().enumerate() {
        if *id >= 0 && !crate::po::estatua(host, *id as u32, 5.0 + i as f32 * 0.15, m.semente as u64 ^ (*id as u64) << 17) {
            crate::po::esconder(*id);
        }
    }
    // As marcas de Lichtenberg no chão (onde não foi num mob nem no nada).
    if m.flags & 2 == 0 {
        for (i, p) in m.pontos.iter().enumerate() {
            if m.ids.get(i).is_some_and(|x| *x >= 0) && !do_ceu {
                continue;
            }
            let id = {
                let mut c = cliente();
                c.marcas += 1;
                -(c.marcas + 1_000_000)
            };
            crate::sombra_cli::marca_lichtenberg(host, *p, id, m.semente as u64 ^ (i as u64 * 7919));
        }
    }
    // Som: estalo perto, trovão longe.
    let alvo = m.pontos.first().copied().unwrap_or(m.de);
    let d = dist(cam, alvo);
    if d < 24.0 {
        let _ = tocar(host, "hand_of_god:eletro_golpe", Some(alvo), 2.5, 0.9 + 0.2 * r.f() as f32);
    } else {
        let _ = tocar(host, "hand_of_god:eletro_longe", Some(alvo), 4.0, 1.0);
    }
    let _ = tocar(host, "hand_of_god:eletro_trovao", Some(alvo), 6.0, 0.85 + 0.2 * r.f() as f32);
    for p in &m.pontos {
        for _ in 0..6 {
            crate::laser_cli::particula_vanilla(host, "minecraft:electric_spark", *p, [r.s() * 0.3, r.f() * 0.3, r.s() * 0.3]);
        }
        crate::laser_cli::particula_vanilla(host, "minecraft:large_smoke", *p, [0.0, 0.05, 0.0]);
    }
}

/// Um raio que tocou o chão: clarão, faíscas, fumaça, som e a marca de Lichtenberg.
fn impacto(host: &mut dyn ClientHost, p: V3, semente: u64, marca: bool) {
    let mut r = Rnd(semente | 1);
    cliente().flashes.push((p, Instant::now()));
    let cam = host.camera().map_or(p, |c| c.position);
    let d = dist(cam, p);
    if d < 24.0 {
        let _ = tocar(host, "hand_of_god:eletro_golpe", Some(p), 2.5, 0.9 + 0.2 * r.f() as f32);
    } else {
        let _ = tocar(host, "hand_of_god:eletro_longe", Some(p), 4.0, 1.0);
    }
    let _ = tocar(host, "hand_of_god:eletro_trovao", Some(p), 6.0, 0.85 + 0.2 * r.f() as f32);
    for _ in 0..8 {
        crate::laser_cli::particula_vanilla(host, "minecraft:electric_spark", p, [r.s() * 0.3, r.f() * 0.3, r.s() * 0.3]);
    }
    crate::laser_cli::particula_vanilla(host, "minecraft:large_smoke", p, [0.0, 0.05, 0.0]);
    if marca {
        let id = {
            let mut c = cliente();
            c.marcas += 1;
            -(c.marcas + 1_000_000)
        };
        crate::sombra_cli::marca_lichtenberg(host, p, id, semente);
    }
}

/// `Rede.EletroRajada`: os raios caem em volta, um a um, durante a carga.
pub fn rajada(m: EletroRajada) {
    let agora = Instant::now();
    let mut c = cliente();
    for (i, p) in m.pontos.iter().enumerate() {
        let t = m.tempos.get(i).copied().unwrap_or(0.0).max(0.0);
        c.pendentes.push((agora + std::time::Duration::from_secs_f32(t), m.ceu, *p, (m.semente as u64).wrapping_add(i as u64 * 7919)));
    }
}

/// `Rede.EletroArco`: um arco curto da mão até o mob.
pub fn arco_mob(host: &mut dyn ClientHost, m: EletroArco) {
    let (Some(j), Some(a)) = (host.entity(m.jogador.max(0) as u32), host.entity(m.alvo.max(0) as u32)) else { return };
    let (Some(olho), Some(d), Some(b)) = (j.eye_position(host), j.view_vector(host), a.bounding_box(host)) else { return };
    let lado = norm([-d[2], 0.0, d[0]]);
    let mao = add(add(olho, mul(d, 0.45)), add(mul(lado, -0.36), [0.0, -0.32, 0.0]));
    let alvo = mul(add(b[0], b[1]), 0.5);
    let semente = (m.alvo as u64) << 20 ^ Instant::now().elapsed().as_nanos() as u64 ^ 0x5DEECE66D;
    let mut r = Rnd(semente | 1);
    let mut segs = Vec::new();
    caminho(mao, alvo, &mut r, 0.08, false, &mut segs);
    cliente().relampagos.push(Raio { segs, inicio: Instant::now(), semente });
    let _ = tocar(host, "hand_of_god:eletro_arco", Some(alvo), 1.0, 0.9 + 0.3 * r.f() as f32);
    for _ in 0..4 {
        crate::laser_cli::particula_vanilla(host, "minecraft:electric_spark", alvo, [r.s() * 0.2, r.f() * 0.2, r.s() * 0.2]);
    }
}

/// A força de cada nuvem (sobe com a carga, desce em 3 s) e o centro dela.
fn forcas_nuvem() -> Vec<(V3, f32)> {
    let e = estados();
    e.values()
        .filter_map(|m| {
            let k = if m.fase == 2 { (m.inicio.elapsed().as_secs_f32() / crate::eletro::CARGA.max(0.2)).min(1.0) } else { 1.0 };
            let k = m.fim.map_or(k, |f| k * (1.0 - f.elapsed().as_secs_f32() / 3.0).max(0.0));
            (k > 0.005).then_some((m.ceu, k))
        })
        .collect()
}

/// `EletroCliente.nuvem`: um disco de 44 blocos (10 anéis × 48 fatias, duas camadas) girando em
/// redemoinho, escuro, mais claro no clarão, sumindo na borda.
fn nuvens(cam: V3, out: &mut Vec<u8>) {
    let seg = crate::efeitos::tempo() as f32;
    let luz = clarao_tela(cam).min(1.0);
    for (centro, k) in forcas_nuvem() {
        let raio = 44.0f32;
        for camada in 0..2 {
            let y = (centro[1] - cam[1]) as f32 + camada as f32 * 3.5;
            let giro = seg * if camada == 0 { 0.32 } else { 0.2 };
            let escuro = if camada == 0 { 0.075 } else { 0.12 };
            let cor = [escuro + luz * 0.55, escuro + luz * 0.6, escuro + 0.02 + luz * 0.8];
            let vert = |out: &mut Vec<u8>, r: f32, th: f32| {
                let x = (centro[0] - cam[0]) as f32 + th.cos() * r;
                let z = (centro[2] - cam[2]) as f32 + th.sin() * r;
                let w = r / raio;
                let fi = th + giro * (0.5 + 1.6 * (1.0 - w)) + 2.4 * (1.0 - w) * (1.0 - w);
                let esc = 0.92 * if camada == 0 { 1.0 } else { 0.8 };
                let u = 0.5 + w * esc * 0.5 * fi.cos();
                let v = 0.5 + w * esc * 0.5 * fi.sin();
                let mut borda = 1.0 - ((w - 0.62) / 0.38).clamp(0.0, 1.0);
                borda = borda * borda * (3.0 - 2.0 * borda);
                let a = (k * borda * if camada == 0 { 1.25 } else { 0.9 }).min(1.0);
                let miolo = 1.0 - 0.35 * (1.0 - w / 0.25).max(0.0);
                let g = |c: f32| ((c * miolo).clamp(0.0, 1.0) * 255.0) as u8;
                crate::tkv::vertice(out, [x, y, z], [u, v], [g(cor[0]), g(cor[1]), g(cor[2]), (a * 255.0) as u8]);
            };
            for an in 0..10 {
                let r0 = raio * (an as f32 / 10.0).powf(0.85);
                let r1 = raio * ((an + 1) as f32 / 10.0).powf(0.85);
                for f in 0..48 {
                    let t0 = f as f32 * std::f32::consts::TAU / 48.0;
                    let t1 = (f + 1) as f32 * std::f32::consts::TAU / 48.0;
                    vert(out, r0, t0);
                    vert(out, r0, t1);
                    vert(out, r1, t1);
                    vert(out, r1, t0);
                }
            }
        }
    }
}

/// `EletroCliente.corNeblina`: a neblina escurece sob a nuvem e clareia no clarão.
pub fn cor_neblina(cam: V3, rgb: &mut [f32; 3]) {
    let mut n = 0.0f32;
    for (centro, k) in forcas_nuvem() {
        let d = ((cam[0] - centro[0]).powi(2) + (cam[2] - centro[2]).powi(2)).sqrt();
        n = n.max(k * (1.3 - d / 60.0).clamp(0.0, 1.0) as f32);
    }
    let f = clarao_tela(cam);
    if n <= 0.001 && f <= 0.001 {
        return;
    }
    let k = 1.0 - 0.7 * n;
    rgb[0] = (rgb[0] * k + f * 0.5).min(1.0);
    rgb[1] = (rgb[1] * k + f * 0.55).min(1.0);
    rgb[2] = (rgb[2] * (k + 0.05 * n) + f * 0.7).min(1.0);
}

/// O clarão branco na tela, de 0 a 1.
pub fn clarao_tela(cam: V3) -> f32 {
    let c = cliente();
    let mut f = 0.0f32;
    for (p, t) in &c.flashes {
        let t = t.elapsed().as_secs_f32();
        let k = (1.0 - t / 0.3).max(0.0);
        let d = dist(cam, *p) as f32;
        f = f.max(((0.55 - d / 160.0).clamp(0.08, 0.55)) * k * k);
    }
    f
}

/// `Relampago.desenhar`: fitas viradas para a câmera, núcleo e halo, piscando.
pub fn desenhar(view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let cam = view.camera_position();
    let mut nuvem = Vec::new();
    nuvens(cam, &mut nuvem);
    if !nuvem.is_empty()
        && let Ok(t) = Identifier::parse("hand_of_god:textures/entity/eletro_nuvem.png")
    {
        crate::tkv::translucido(draw, &t, &nuvem);
    }
    let c = cliente();
    if c.relampagos.is_empty() {
        return;
    }
    let mut out = Vec::new();
    for r in &c.relampagos {
        let t = r.inicio.elapsed().as_secs_f32();
        let base = (1.0 - t / DURACAO_RAIO).max(0.0);
        // Pisca: três batidas fortes no começo.
        let pisca = if t < 0.06 || (0.11..0.16).contains(&t) || (0.22..0.26).contains(&t) { 1.0 } else { 0.45 };
        let k = base * pisca * (0.85 + 0.15 * ((r.semente >> 7) % 7) as f32 / 7.0);
        for (a, b, esp) in &r.segs {
            for (larg, cor) in [(*esp * 5.0, [0.35 * k, 0.45 * k, 0.95 * k]), (*esp, [0.95 * k, 0.97 * k, 1.0 * k])] {
                let eixo = sub(*b, *a);
                let meio = mul(add(*a, *b), 0.5);
                let lado = cross(eixo, sub(meio, cam));
                if dot(lado, lado) < 1e-10 {
                    continue;
                }
                let lado = mul(norm(lado), larg as f64 * 0.5);
                let g = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                let cc = [g(cor[0]), g(cor[1]), g(cor[2]), 255];
                for (q, u) in [(sub(*a, lado), 0.0), (add(*a, lado), 1.0), (add(*b, lado), 1.0), (sub(*b, lado), 0.0)] {
                    let p = [(q[0] - cam[0]) as f32, (q[1] - cam[1]) as f32, (q[2] - cam[2]) as f32];
                    crate::tkv::vertice(&mut out, p, [u, 0.5], cc);
                }
            }
        }
    }
    drop(c);
    if let Ok(t) = Identifier::parse(TEX_BRILHO) {
        crate::tkv::aditivo(draw, &t, &out);
    }
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `EletroCliente.contador`: os raios que restam, embaixo da mira.
pub fn hud(draw: &mut dyn mod_api::DrawContext) {
    let (fase, raios, total, invoca) = {
        let c = cliente();
        (c.fase, c.raios, c.total, c.invoca)
    };
    let [w, h] = draw.size();
    let texto = match fase {
        2 => format!("⚡ {raios}/{total}"),
        1 => {
            let t = invoca.map_or(0.0, |i| i.elapsed().as_secs_f32() / crate::eletro::CARGA).min(1.0);
            format!("⚡ {:.0}%", t * 100.0)
        }
        _ => return,
    };
    let tw = draw.text_width(&texto);
    draw.text(&texto, [(w - tw) / 2.0, h - 84.0], 0xFFB8D8FF, true);
}

pub fn limpar(host: &mut dyn ClientHost) {
    let z = {
        let mut c = cliente();
        let z = c.zumbido.take();
        *c = Cliente::default();
        z
    };
    estados().clear();
    if let Some(z) = z {
        z.stop(host);
    }
}
