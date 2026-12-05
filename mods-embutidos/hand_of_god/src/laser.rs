//! A Visão Térmica no servidor (`laser/Laser.java` e `Geometria.java`): segurando a tecla, os olhos
//! carregam e dois feixes de calor saem da cabeça; o ponto que eles tocam aquece o bloco até ele
//! se desfazer (com a rachadura do bloco subindo), o feixe raspa os mobs (dano e fogo) e corta ao
//! meio os que ele atravessa pelo meio da caixa.
use crate::comum::*;
use crate::rede::{self, LaserCorte, LaserEstado};
use mod_api::{
    BlockFace, BlockState, ClipBlock, ClipFluid, ClipOutcome, CollisionContext, EntityRef, HostBlockStates, LevelRef,
    PlayerRef, ServerHost,
};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.VT_*` (os valores padrão do jar).
const ALCANCE: f64 = 64.0;
const CARGA: f32 = 0.3;
const TEMPOS_QUEBRA: [(f32, f32); 7] = [(0.0, 0.05), (0.3, 0.12), (0.5, 0.3), (1.5, 0.8), (3.0, 1.2), (10.0, 2.2), (50.0, 4.0)];
const FATOR_INFLAMAVEIS: f32 = 0.22;
const ESCALA_TEMPO: f32 = 1.0;
const DROPS_BLOCOS: bool = false;
const FOGO: bool = true;
const CHANCE_FOGO: f64 = 0.25;
const CORTE_MIN: f64 = 0.15;
const CORTE_MAX: f64 = 0.85;
const DANO_RASPAO: f32 = 4.0;
const FOGO_RASPAO: i32 = 4;
const JOGADORES: bool = false;
const EXCLUSAO: [&str; 2] = ["minecraft:ender_dragon", "minecraft:wither"];

struct Feixe {
    dono: PlayerRef,
    level: LevelRef,
    ticks: i32,
    ligado: bool,
    ultimo: Option<V3>,
    varredura: V3,
}

struct Calor {
    level: LevelRef,
    id: i32,
    estado: BlockState,
    seg: f32,
    precisa: f32,
    estagio: i32,
    tocado: i64,
}

struct Estado {
    feixes: HashMap<u128, Feixe>,
    calor: HashMap<[i32; 3], Calor>,
    proximo_id: i32,
    rnd: u64,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| {
    Mutex::new(Estado { feixes: HashMap::new(), calor: HashMap::new(), proximo_id: -700_000, rnd: 0x2545_F491_4F6C_DD1D })
});

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn aleatorio() -> f64 {
    let mut e = estado();
    e.rnd ^= e.rnd << 13;
    e.rnd ^= e.rnd >> 7;
    e.rnd ^= e.rnd << 17;
    (e.rnd >> 11) as f64 / (1u64 << 53) as f64
}

/// `Rede.LaserPedido`: 0 ligar, 1 desligar.
pub fn pedido(host: &mut dyn ServerHost, p: PlayerRef, acao: u8) {
    match acao {
        0 => ligar(host, p),
        1 => desligar(host, p),
        _ => {}
    }
}

fn motivo_recusa(host: &dyn ServerHost, p: PlayerRef, level: LevelRef) -> Option<&'static str> {
    if !crate::progressao::liberado(host, p, Poder::VisaoTermica) || !crate::servidor::escolheu(p, Poder::VisaoTermica) {
        return Some("desligado");
    }
    if p.is_spectator(host).unwrap_or(false) {
        return Some("espectador");
    }
    if crate::servidor::sol_fora_em(level) {
        return Some("corpo_fora");
    }
    if crate::telecinese::segurando(p) {
        return Some("ja_segurando");
    }
    None
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let texto = mod_api::Text::translate(
        "hand_of_god.recusa",
        vec![
            mod_api::Text::translate("poder.hand_of_god.visao_termica", vec![]),
            mod_api::Text::translate(format!("hand_of_god.motivo.{motivo}"), vec![]),
        ],
    );
    let _ = p.action_bar(host, texto);
}

/// Manda a todos os jogadores do mundo a até 192 blocos (`Laser.enviar`).
fn para_perto(host: &mut dyn ServerHost, level: LevelRef, pos: V3, mut mandar: impl FnMut(&mut dyn ServerHost, PlayerRef)) {
    let mut alvos = Vec::new();
    let _ = level.visit_online_players(host, &mut |p| {
        if p.entity().position(host).is_some_and(|q| dist(q, pos) < 192.0) {
            alvos.push(p);
        }
        std::ops::ControlFlow::Continue(())
    });
    for p in alvos {
        mandar(host, p);
    }
}

fn enviar_estado(host: &mut dyn ServerHost, level: LevelRef, pos: V3, m: LaserEstado) {
    let Some(c) = rede::canais() else { return };
    para_perto(host, level, pos, |host, p| {
        let _ = c.laser_estado.send(host, p, &m);
    });
}

fn ligar(host: &mut dyn ServerHost, p: PlayerRef) {
    if estado().feixes.contains_key(&p.uuid()) {
        return;
    }
    let Some(level) = p.entity().level(host) else { return };
    if let Some(m) = motivo_recusa(host, p, level) {
        recusar(host, p, m);
        if let Some(c) = rede::canais() {
            let _ = c.laser_estado.send(host, p, &LaserEstado { jogador: p.entity().id() as i32, estado: 3, valor: 0.0 });
        }
        return;
    }
    estado().feixes.insert(p.uuid(), Feixe { dono: p, level, ticks: 0, ligado: false, ultimo: None, varredura: [0.0; 3] });
    let pos = p.entity().position(host).unwrap_or([0.0; 3]);
    enviar_estado(host, level, pos, LaserEstado { jogador: p.entity().id() as i32, estado: 0, valor: CARGA });
}

fn desligar(host: &mut dyn ServerHost, p: PlayerRef) {
    let f = estado().feixes.remove(&p.uuid());
    if let Some(f) = f {
        fim(host, &f);
    }
}

fn fim(host: &mut dyn ServerHost, f: &Feixe) {
    let pos = f.dono.entity().position(host).unwrap_or([0.0; 3]);
    enviar_estado(host, f.level, pos, LaserEstado { jogador: f.dono.entity().id() as i32, estado: 2, valor: 0.0 });
}

fn valido(host: &dyn ServerHost, f: &Feixe) -> bool {
    let e = f.dono.entity();
    e.is_alive(host).unwrap_or(false)
        && !f.dono.is_spectator(host).unwrap_or(false)
        && e.level(host) == Some(f.level)
        && !crate::servidor::sol_fora_em(f.level)
        && !crate::telecinese::segurando(f.dono)
}

/// `Laser.aoTick`.
pub fn tick(host: &mut dyn ServerHost) {
    let chaves: Vec<u128> = estado().feixes.keys().copied().collect();
    for k in chaves {
        let Some(mut f) = estado().feixes.remove(&k) else { continue };
        if !valido(host, &f) {
            fim(host, &f);
            continue;
        }
        f.ticks += 1;
        if !f.ligado {
            if f.ticks >= (CARGA * 20.0).round() as i32 {
                f.ligado = true;
                let pos = f.dono.entity().position(host).unwrap_or([0.0; 3]);
                enviar_estado(host, f.level, pos, LaserEstado { jogador: f.dono.entity().id() as i32, estado: 1, valor: 0.0 });
            }
        } else {
            passo(host, &mut f);
        }
        estado().feixes.insert(k, f);
    }
    esfriar(host);
}

/// `Laser.passo`: o feixe deste tick.
fn passo(host: &mut dyn ServerHost, f: &mut Feixe) {
    let e = f.dono.entity();
    let (Some(olho), Some(dir)) = (e.eye_position(host), e.view_vector(host)) else { return };
    let fim_raio = add(olho, mul(dir, ALCANCE));
    let hit = match f.level.clip(host, olho, fim_raio, ClipBlock::Outline, ClipFluid::None, CollisionContext::Entity(e)) {
        Ok(ClipOutcome::Hit(h)) if !h.miss => Some(h),
        _ => None,
    };
    let b = hit.map_or(fim_raio, |h| h.location);
    let a = f.ultimo.unwrap_or(b);
    f.varredura = sub(b, a);
    cortar_entidades(host, f, olho, a, b, dir);
    if let Some(h) = hit {
        aquecer(host, f, h.block, h.face);
    }
    f.ultimo = Some(b);
}

fn cruz(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn ponto(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `Geometria.trianguloCruzaCaixa`: recorta o triângulo pelos seis planos da caixa.
fn triangulo_cruza_caixa(a: V3, b: V3, c: V3, caixa: [V3; 2]) -> bool {
    let mut pol = vec![a, b, c];
    for eixo in 0..3 {
        for min in [true, false] {
            if pol.is_empty() {
                return false;
            }
            let valor = if min { caixa[0][eixo] } else { caixa[1][eixo] };
            let s = if min { 1.0 } else { -1.0 };
            let mut saida = Vec::with_capacity(pol.len() + 2);
            for i in 0..pol.len() {
                let p = pol[i];
                let q = pol[(i + 1) % pol.len()];
                let dp = s * (p[eixo] - valor);
                let dq = s * (q[eixo] - valor);
                if dp >= 0.0 {
                    saida.push(p);
                }
                if (dp >= 0.0) != (dq >= 0.0) {
                    let t = dp / (dp - dq);
                    saida.push(add(p, mul(sub(q, p), t)));
                }
            }
            pol = saida;
        }
    }
    !pol.is_empty()
}

fn segmento_cruza_caixa(o: V3, fim: V3, b: [V3; 2]) -> bool {
    let d = sub(fim, o);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for i in 0..3 {
        if d[i].abs() < 1e-12 {
            if o[i] < b[0][i] || o[i] > b[1][i] {
                return false;
            }
            continue;
        }
        let (a, c) = ((b[0][i] - o[i]) / d[i], (b[1][i] - o[i]) / d[i]);
        t0 = t0.max(a.min(c));
        t1 = t1.min(a.max(c));
    }
    t0 <= t1
}

fn nome_tipo(host: &dyn ServerHost, e: EntityRef) -> Option<String> {
    e.kind(host).and_then(|k| k.id(host)).map(|n| n.to_string())
}

/// `Laser.cortarEntidades`: o plano varrido pelo feixe entre o tick anterior e este.
fn cortar_entidades(host: &mut dyn ServerHost, f: &mut Feixe, e: V3, a: V3, b: V3, dir: V3) {
    let mut n = cruz(sub(a, e), sub(b, e));
    let parado = ponto(sub(a, b), sub(a, b)) < 0.0064 || ponto(n, n) < 1e-6;
    if parado {
        n = cruz(dir, [0.0, 1.0, 0.0]);
        if ponto(n, n) < 1e-6 {
            n = [1.0, 0.0, 0.0];
        }
    }
    let l = ponto(n, n).sqrt();
    n = mul(n, 1.0 / l);
    let mn = [e[0].min(a[0]).min(b[0]) - 0.5, e[1].min(a[1]).min(b[1]) - 0.5, e[2].min(a[2]).min(b[2]) - 0.5];
    let mx = [e[0].max(a[0]).max(b[0]) + 0.5, e[1].max(a[1]).max(b[1]) + 0.5, e[2].max(a[2]).max(b[2]) + 0.5];
    let dono = f.dono.entity();
    let mut achados = Vec::new();
    let _ = f.level.visit_entities_in(host, mn, mx, &mut |o| {
        if o != dono {
            achados.push(o);
        }
        std::ops::ControlFlow::Continue(())
    });
    for o in achados {
        let Some(l) = host.living(o) else { continue };
        if !o.is_alive(host).unwrap_or(false) {
            continue;
        }
        let jogador = l.player(host);
        if let Some(pl) = jogador
            && (!JOGADORES || pl.is_creative(host).unwrap_or(false) || pl.is_spectator(host).unwrap_or(false))
        {
            continue;
        }
        let Some(bb) = o.bounding_box(host) else { continue };
        let cruza = if parado {
            (0..3).all(|i| e[i] >= bb[0][i] && e[i] <= bb[1][i]) || segmento_cruza_caixa(e, b, bb)
        } else {
            triangulo_cruza_caixa(e, a, b, bb)
        };
        if !cruza {
            continue;
        }
        let (mut dmin, mut dmax) = (f64::MAX, f64::MIN);
        for k in 0..8 {
            let c = [bb[k & 1][0], bb[(k >> 1) & 1][1], bb[(k >> 2) & 1][2]];
            let d = ponto(sub(c, e), n);
            dmin = dmin.min(d);
            dmax = dmax.max(d);
        }
        let frac = if dmax - dmin < 1e-6 { 0.5 } else { -dmin / (dmax - dmin) };
        let excluido = o.is_multipart(host).unwrap_or(false)
            || nome_tipo(host, o).is_some_and(|nm| {
                let id = if nm.contains(':') { nm } else { format!("minecraft:{nm}") };
                EXCLUSAO.contains(&id.as_str())
            });
        let pode_cortar = jogador.is_none() && host.mob(o).is_some() && !excluido;
        if pode_cortar && (CORTE_MIN..=CORTE_MAX).contains(&frac) {
            cortar(host, f, o, e, n);
        } else {
            raspar(host, f, o);
        }
    }
}

/// `Laser.cortar`: manda o corte para os clientes e o mob morre (com os itens e a experiência).
fn cortar(host: &mut dyn ServerHost, f: &Feixe, o: EntityRef, ponto_plano: V3, n: V3) {
    let Some(bb) = o.bounding_box(host) else { return };
    let c = mul(add(bb[0], bb[1]), 0.5);
    let d = ponto(sub(c, ponto_plano), n);
    let no_plano = sub(c, mul(n, d));
    let pos = o.position(host).unwrap_or(c);
    let m = LaserCorte { entidade: o.id() as i32, ponto: no_plano, normal: n, varredura: f.varredura, jogador: f.dono.entity().id() as i32 };
    if let Some(canais) = rede::canais() {
        para_perto(host, f.level, pos, |host, p| {
            let _ = canais.laser_corte.send(host, p, &m);
        });
    }
    let dono = f.dono.entity();
    let _ = o.hurt(host, "minecraft:player_attack", 1.0e6, Some(dono), Some(dono));
    if o.is_alive(host).unwrap_or(false) {
        let _ = o.kill(host);
    }
}

/// `Laser.raspar`: dano e fogo, no máximo a cada meio segundo.
fn raspar(host: &mut dyn ServerHost, f: &Feixe, o: EntityRef) {
    if o.invulnerable_time(host).unwrap_or(0) > 10 {
        return;
    }
    let dono = f.dono.entity();
    if DANO_RASPAO > 0.0 {
        let _ = o.hurt(host, "minecraft:player_attack", DANO_RASPAO, Some(dono), Some(dono));
    }
    if FOGO_RASPAO > 0 {
        let _ = o.set_remaining_fire_ticks(host, FOGO_RASPAO * 20);
    }
}

fn inflamavel(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], s: BlockState) -> bool {
    level.fire_odds(host, pos, s, mod_api::Direction::Up).is_ok_and(|(a, b)| a > 0 || b > 0)
}

/// `Laser.tempoQuebra`: segundos de feixe pela dureza do bloco (a tabela, interpolada).
pub fn tempo_quebra(host: &dyn mod_api::Host, s: BlockState, inflamavel: bool) -> f32 {
    if host.block_states().is_air(s).unwrap_or(true) {
        return -1.0;
    }
    let h = host.block_states().destroy_speed(s).unwrap_or(-1.0);
    if h < 0.0 {
        return -1.0;
    }
    let t = &TEMPOS_QUEBRA;
    let mut seg = if h <= t[0].0 {
        t[0].1
    } else if h >= t[t.len() - 1].0 {
        t[t.len() - 1].1
    } else {
        let mut i = 1;
        while i < t.len() - 1 && h > t[i].0 {
            i += 1;
        }
        let u = (h - t[i - 1].0) / (t[i].0 - t[i - 1].0).max(1e-6);
        t[i - 1].1 + (t[i].1 - t[i - 1].1) * u
    };
    if inflamavel {
        seg *= FATOR_INFLAMAVEIS;
    }
    (seg * ESCALA_TEMPO).max(0.05)
}

fn face_vetor(f: BlockFace) -> [i32; 3] {
    match f {
        BlockFace::Down => [0, -1, 0],
        BlockFace::Up => [0, 1, 0],
        BlockFace::North => [0, 0, -1],
        BlockFace::South => [0, 0, 1],
        BlockFace::West => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

/// `Laser.aquecer`: o bloco tocado esquenta (a rachadura sobe) até se desfazer.
fn aquecer(host: &mut dyn ServerHost, f: &Feixe, pos: [i32; 3], _face: BlockFace) {
    let level = f.level;
    let Some(s) = level.block_state(host, pos) else { return };
    let agora = level.game_time(host).unwrap_or(0);
    let precisa = tempo_quebra(host, s, inflamavel(host, level, pos, s));
    if precisa < 0.0 {
        return;
    }
    let (id, estagio_novo, quebra, limpar_antigo) = {
        let mut e = estado();
        let mut antigo = None;
        let novo = match e.calor.get(&pos) {
            Some(c) if c.estado == s => false,
            Some(c) => {
                antigo = Some(c.id);
                true
            }
            None => true,
        };
        if novo {
            let id = e.proximo_id;
            e.proximo_id -= 1;
            e.calor.insert(pos, Calor { level, id, estado: s, seg: 0.0, precisa, estagio: -1, tocado: agora });
        }
        let c = e.calor.get_mut(&pos).expect("calor");
        c.seg += 0.05;
        c.tocado = agora;
        let estagio = ((c.seg / c.precisa * 10.0) as i32).min(9);
        let mudou = estagio != c.estagio;
        c.estagio = estagio;
        let quebra = c.seg >= c.precisa - 1e-4;
        let id = c.id;
        if quebra {
            e.calor.remove(&pos);
        }
        (id, mudou.then_some(estagio), quebra, antigo)
    };
    if let Some(a) = limpar_antigo {
        let _ = level.set_break_progress(host, a, pos, -1);
    }
    if quebra {
        let _ = level.set_break_progress(host, id, pos, -1);
        quebrar(host, f, pos);
    } else if let Some(est) = estagio_novo {
        let _ = level.set_break_progress(host, id, pos, est);
    }
}

/// `Laser.quebrar`: o bloco some (sem itens) e, ao lado de um inflamável, pode pegar fogo.
fn quebrar(host: &mut dyn ServerHost, f: &Feixe, pos: [i32; 3]) {
    let level = f.level;
    let _ = level.destroy_block(host, pos, DROPS_BLOCOS, None, Some(f.dono.entity()), false);
    if !FOGO || aleatorio() >= CHANCE_FOGO {
        return;
    }
    let Some(fogo) = host.block_state_id("minecraft:fire") else { return };
    for face in [BlockFace::Down, BlockFace::Up, BlockFace::North, BlockFace::South, BlockFace::West, BlockFace::East] {
        let d = face_vetor(face);
        let v = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
        let Some(vs) = level.block_state(host, v) else { continue };
        if host.block_states().is_air(vs).unwrap_or(true) || !inflamavel(host, level, v, vs) {
            continue;
        }
        let _ = level.set_block(host, pos, fogo, mod_api::BlockUpdateFlags::NEIGHBORS | mod_api::BlockUpdateFlags::CLIENTS);
        break;
    }
}

/// `Laser.esfriar`: o bloco que o feixe largou esfria e a rachadura desce.
fn esfriar(host: &mut dyn ServerHost) {
    let mut mudancas: Vec<(LevelRef, i32, [i32; 3], i32)> = Vec::new();
    {
        let mut e = estado();
        if e.calor.is_empty() {
            return;
        }
        let posicoes: Vec<[i32; 3]> = e.calor.keys().copied().collect();
        for pos in posicoes {
            let c = e.calor.get_mut(&pos).expect("calor");
            let agora = c.level.game_time(host).unwrap_or(0);
            if c.tocado == agora {
                continue;
            }
            c.seg -= 0.03;
            let mesmo = c.level.block_state(host, pos) == Some(c.estado);
            if c.seg <= 0.0 || !mesmo {
                mudancas.push((c.level, c.id, pos, -1));
                e.calor.remove(&pos);
                continue;
            }
            let est = ((c.seg / c.precisa * 10.0) as i32).min(9);
            if est != c.estagio {
                c.estagio = est;
                mudancas.push((c.level, c.id, pos, est));
            }
        }
    }
    for (level, id, pos, est) in mudancas {
        let _ = level.set_break_progress(host, id, pos, est);
    }
}

/// `Laser.resetar` (o servidor parou).
pub fn parar() {
    let mut e = estado();
    e.feixes.clear();
    e.calor.clear();
}
