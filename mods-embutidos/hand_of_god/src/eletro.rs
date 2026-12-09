//! A Eletrocinese no servidor (`eletro/Eletrocinese.java`, `Clima`, `Voo`): segurando J olhando
//! para o céu, a tempestade se forma em `CARGA` segundos; carregado, o jogador voa e cada toque
//! em J lança um raio na mira (Shift: em cadeia, saltando de mob em mob). Mob atingido vira
//! estátua de carvão; de `ALTURA_GOLPE` blocos para cima, o raio vira um golpe do céu em área.
//!
//! Diferente do jar: a estátua é um efeito do cliente (o mob some no servidor e não volta), sem o
//! mergulho, e o céu escurece pela chuva com trovões do jogo.
use crate::comum::*;
use crate::rede::{self, EletroArco, EletroEstado, EletroRaio, EletroRajada};
use mod_api::{EntityRef, HostBlockStates, LevelRef, PlayerAbilities, PlayerRef, ServerHost, Text};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.EL_*` (os valores padrão do jar).
const INCLINACAO: f32 = 45.0;
pub const CARGA: f32 = 1.5;
pub const ALCANCE: f64 = 64.0;
const SALTOS: usize = 5;
const ALCANCE_SALTO: f64 = 8.0;
pub const DURACAO: f64 = 30.0;
const RAIOS: i32 = 10;
const RECARGA: f64 = 0.3;
const VELOCIDADE_VOO: f32 = 0.09;
const IMUNIDADE_QUEDA: i64 = 100;
const ALTURA_GOLPE: f64 = 10.0;
const RAIO_GOLPE: f64 = 8.0;
const DANO_JOGADORES: f32 = 12.0;
const FOGO: u64 = 33;
const RAIO_AGUA: f64 = 5.0;
const DANO_AGUA: f32 = 8.0;
const DANO_ARCO: f32 = 2.0;
const RAIO_MERGULHO: f64 = 12.0;
const VELOCIDADE_MERGULHO: f64 = 1.8;

#[derive(Clone, Copy, PartialEq)]
enum Fase {
    Invocando,
    Carregado,
    Mergulho,
}

struct Estado {
    p: PlayerRef,
    level: LevelRef,
    fase: Fase,
    carrega_em: i64,
    fim: i64,
    raios: i32,
    proximo: i64,
    ceu: V3,
    habilidades: Option<PlayerAbilities>,
    proximo_arco: i64,
    dir_mergulho: V3,
    mergulho_inicio: i64,
}

#[derive(Default)]
struct Servidor {
    estados: HashMap<u128, Estado>,
    imunes: HashMap<u128, (PlayerRef, i64)>,
    clima: Option<(LevelRef, bool, bool)>,
    /// `Clima.subida`: ticks em que a chuva e o trovão sobem 0,05 por tick.
    subida: i32,
}

static SERVIDOR: LazyLock<Mutex<Servidor>> = LazyLock::new(|| Mutex::new(Servidor::default()));

fn servidor() -> std::sync::MutexGuard<'static, Servidor> {
    SERVIDOR.lock().unwrap_or_else(|e| e.into_inner())
}

static SORTE: Sorte = Sorte::nova(0x9E37_79B9_7F4A_7C15);

fn rnd() -> u64 {
    SORTE.proximo()
}

fn rndf() -> f64 {
    (rnd() >> 11) as f64 / (1u64 << 53) as f64
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let razao = if motivo.contains(' ') { Text::literal(motivo) } else { Text::translate(format!("hand_of_god.motivo.{motivo}"), vec![]) };
    let texto = Text::translate("hand_of_god.recusa", vec![Text::translate("poder.hand_of_god.eletrocinese", vec![]), razao]);
    let _ = p.action_bar(host, texto);
    let olho = p.entity().eye_position(host).unwrap_or([0.0; 3]);
    enviar_a(host, p, &EletroEstado { jogador: p.entity().id() as i32, estado: 3, ceu: olho, carga: 0.0, raios: 0, total: 0 });
}

fn enviar_a(host: &mut dyn ServerHost, p: PlayerRef, m: &EletroEstado) {
    if let Some(c) = rede::canais() {
        let _ = c.eletro_estado.send(host, p, m);
    }
}

fn perto(host: &mut dyn ServerHost, level: LevelRef, pos: V3, raio: f64) -> Vec<PlayerRef> {
    let mut v = Vec::new();
    let _ = level.visit_online_players(host, &mut |p| {
        if p.entity().position(host).is_some_and(|q| dist(q, pos) < raio) {
            v.push(p);
        }
        std::ops::ControlFlow::Continue(())
    });
    v
}

fn estado_perto(host: &mut dyn ServerHost, e: &Estado, estado: u8, carga: f32) {
    let m = EletroEstado { jogador: e.p.entity().id() as i32, estado, ceu: e.ceu, carga, raios: e.raios, total: RAIOS };
    let pos = e.p.entity().position(host).unwrap_or(e.ceu);
    for q in perto(host, e.level, pos, 192.0) {
        enviar_a(host, q, &m);
    }
}

/// `Eletrocinese.motivoRecusa`.
fn motivo_recusa(host: &dyn ServerHost, p: PlayerRef) -> Option<&'static str> {
    if !crate::progressao::liberado(host, p, Poder::Eletrocinese) || !crate::servidor::escolheu(p, Poder::Eletrocinese) {
        return Some("desligado");
    }
    if p.is_spectator(host).unwrap_or(false) {
        return Some("espectador");
    }
    if !crate::servidor::mao_vazia(host, p) {
        return Some("mao_vazia");
    }
    None
}

fn altura_chao(host: &dyn ServerHost, level: LevelRef, x: f64, z: f64) -> Option<i32> {
    let mut h = None;
    let _ = level.visit_surface_heights(host, &[(x.floor() as i32, z.floor() as i32)], mod_api::Heightmap::MotionBlocking, &mut |_, v| {
        h = v;
        std::ops::ControlFlow::Break(())
    });
    h
}

/// `Eletrocinese.pedido`: 0 invocar, 1 lançar, 2 cancelar a invocação.
pub fn pedido(host: &mut dyn ServerHost, p: PlayerRef, acao: u8, cadeia: bool, alvo: i32, dir: [f32; 3]) {
    match acao {
        0 => invocar(host, p),
        3 => mergulhar(host, p, [dir[0] as f64, dir[1] as f64, dir[2] as f64]),
        1 => {
            let pronto = {
                let s = servidor();
                s.estados.get(&p.uuid()).map(|e| (e.fase, e.proximo, e.level))
            };
            let Some((Fase::Carregado, proximo, level)) = pronto else { return };
            if level.game_time(host).unwrap_or(0) < proximo {
                return;
            }
            lancar(host, p, cadeia, alvo, [dir[0] as f64, dir[1] as f64, dir[2] as f64]);
        }
        _ => {
            let invocando = servidor().estados.get(&p.uuid()).is_some_and(|e| e.fase == Fase::Invocando);
            if invocando {
                terminar(host, p, "cancelou a invocação");
            }
        }
    }
}

/// `Eletrocinese.invocar`.
fn invocar(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(level) = p.entity().level(host) else { return };
    let mut m = motivo_recusa(host, p).map(String::from);
    if m.is_none() && servidor().estados.contains_key(&p.uuid()) {
        return;
    }
    let rot = p.entity().rotation(host).unwrap_or([0.0, 0.0]);
    if m.is_none() && -rot[1] < INCLINACAO - 5.0 {
        m = Some("olhe_ceu".into());
    }
    let olho = p.entity().eye_position(host).unwrap_or([0.0; 3]);
    if m.is_none() && altura_chao(host, level, olho[0], olho[2]).is_some_and(|h| h > olho[1].floor() as i32 + 1) {
        m = Some("sem_ceu".into());
    }
    if let Some(m) = m {
        recusar(host, p, &m);
        return;
    }
    let agora = level.game_time(host).unwrap_or(0);
    let ceu = [olho[0], (olho[1] + 40.0).max(olho[1] + 12.0), olho[2]];
    let e = Estado {
        p,
        level,
        fase: Fase::Invocando,
        carrega_em: agora + (CARGA * 20.0).round() as i64,
        fim: 0,
        raios: RAIOS,
        proximo: 0,
        ceu,
        habilidades: None,
        proximo_arco: 0,
        dir_mergulho: [0.0, -1.0, 0.0],
        mergulho_inicio: 0,
    };
    estado_perto(host, &e, 0, CARGA);
    // A rajada: de 5 a 8 raios caindo em volta, cada vez mais perto, durante a carga.
    let n = 5 + (rnd() % 4) as usize;
    let semente = rnd() as i64;
    let frente = (rot[0] as f64).to_radians() + std::f64::consts::FRAC_PI_2;
    let pos = p.entity().position(host).unwrap_or(olho);
    let mut pontos = Vec::with_capacity(n);
    let mut tempos = Vec::with_capacity(n);
    for i in 0..n {
        let f = if n == 1 { 1.0 } else { i as f64 / (n - 1) as f64 };
        let dist = 14.0 + (2.2 - 14.0) * f + rndf() * 1.5;
        let ang = frente + if i % 4 == 3 { std::f64::consts::PI } else { 0.0 } + (rndf() - 0.5) * 2.0;
        let x = pos[0] + ang.cos() * dist;
        let z = pos[2] + ang.sin() * dist;
        let y = altura_chao(host, level, x, z).map_or(pos[1], |h| if (h as f64 - pos[1]).abs() <= 16.0 { h as f64 } else { pos[1] });
        pontos.push([x, y, z]);
        tempos.push(CARGA * (0.06 + 0.8 * f.powf(0.9)) as f32);
    }
    let msg = EletroRajada { jogador: p.entity().id() as i32, semente, ceu, pontos, tempos };
    for q in perto(host, level, pos, 192.0) {
        if let Some(c) = rede::canais() {
            let _ = c.eletro_rajada.send(host, q, &msg);
        }
    }
    servidor().estados.insert(p.uuid(), e);
    // `Clima.comecar`: a tempestade (guarda o tempo de antes).
    let antes = (level.is_raining(host).unwrap_or(false), level.is_thundering(host).unwrap_or(false));
    {
        let mut s = servidor();
        if s.clima.is_none() {
            s.clima = Some((level, antes.0, antes.1));
        }
    }
    let _ = level.set_weather(host, 0, (DURACAO * 20.0) as i32 + 200, true, true);
    servidor().subida = ((CARGA * 20.0).round() as i32).max(1);
    registro!("[Hand of God] eletrocinese: invocando a tempestade");
}

/// `Eletrocinese.carregar` e `Voo.ligar`.
fn carregar(host: &mut dyn ServerHost, k: u128) {
    let Some(mut e) = servidor().estados.remove(&k) else { return };
    let agora = e.level.game_time(host).unwrap_or(0);
    e.fase = Fase::Carregado;
    e.proximo_arco = agora + 4;
    e.fim = agora + (DURACAO * 20.0) as i64;
    e.raios = RAIOS;
    if let Some(h) = e.p.abilities(host) {
        e.habilidades = Some(h);
        let mut n = h;
        n.may_fly = true;
        n.flying = true;
        n.fly_speed = VELOCIDADE_VOO;
        let _ = e.p.set_abilities(host, n);
    }
    let _ = e.p.entity().set_velocity(host, [0.0, 0.5, 0.0]);
    estado_perto(host, &e, 1, 0.0);
    servidor().estados.insert(k, e);
}

/// `Eletrocinese.terminar` e `Voo.desligar`.
fn terminar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let Some(e) = servidor().estados.remove(&p.uuid()) else { return };
    if let Some(h) = e.habilidades {
        let _ = p.set_abilities(host, h);
    }
    let agora = e.level.game_time(host).unwrap_or(0);
    servidor().imunes.insert(p.uuid(), (p, agora + IMUNIDADE_QUEDA));
    estado_perto(host, &e, 2, 0.0);
    if servidor().estados.is_empty() {
        let clima = servidor().clima.take();
        if let Some((level, chuva, trovao)) = clima {
            let _ = level.set_weather(host, if chuva { 0 } else { 6000 }, if chuva { 6000 } else { 0 }, chuva, trovao);
        }
    }
    registro!("[Hand of God] eletrocinese terminou ({motivo})");
}

/// `Eletrocinese.aoTick`.
pub fn tick(host: &mut dyn ServerHost) {
    // `Clima.tick`: durante a carga a chuva e o trovão chegam ao máximo em 1 s, não em 5.
    let subida = {
        let mut s = servidor();
        let c = s.clima;
        if s.subida > 0 {
            s.subida -= 1;
            c.map(|(l, _, _)| l)
        } else {
            None
        }
    };
    if let Some(level) = subida
        && let Some((r, t)) = level.weather(host)
    {
        let _ = level.set_weather_levels(host, (r + 0.05).min(1.0), (t + 0.05).min(1.0));
    }
    let ks: Vec<u128> = servidor().estados.keys().copied().collect();
    for k in ks {
        let Some((p, level, fase, carrega_em, fim)) = servidor().estados.get(&k).map(|e| (e.p, e.level, e.fase, e.carrega_em, e.fim)) else {
            continue;
        };
        let vivo = p.entity().is_alive(host).unwrap_or(false) && p.entity().level(host) == Some(level);
        if !vivo {
            terminar(host, p, "saiu, morreu ou trocou de mundo");
            continue;
        }
        let agora = level.game_time(host).unwrap_or(0);
        match fase {
            Fase::Invocando if agora >= carrega_em => carregar(host, k),
            Fase::Carregado if agora >= fim => terminar(host, p, "o tempo acabou"),
            Fase::Carregado => {
                let _ = p.entity().reset_fall_distance(host);
                let arco = servidor().estados.get(&k).is_some_and(|e| agora >= e.proximo_arco);
                if arco {
                    if let Some(e) = servidor().estados.get_mut(&k) {
                        e.proximo_arco = agora + 3 + (rnd() % 4) as i64;
                    }
                    arco_mob(host, p, level);
                }
            }
            Fase::Mergulho => mergulho(host, k, p, level, agora),
            _ => {}
        }
    }
    let imunes: Vec<(u128, PlayerRef, i64)> = servidor().imunes.iter().map(|(k, (p, t))| (*k, *p, *t)).collect();
    for (k, p, t) in imunes {
        let agora = p.entity().level(host).and_then(|l| l.game_time(host)).unwrap_or(i64::MAX);
        if agora > t {
            servidor().imunes.remove(&k);
        } else {
            let _ = p.entity().reset_fall_distance(host);
        }
    }
}

/// `Eletrocinese.arcoMob`: um arco fraco num mob perto, de vez em quando.
fn arco_mob(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef) {
    if rndf() > 0.55 {
        return;
    }
    let Some(pos) = p.entity().position(host) else { return };
    let mut v = Vec::new();
    let _ = level.visit_entities_in(host, sub(pos, [7.0; 3]), add(pos, [7.0; 3]), &mut |e| {
        v.push(e);
        std::ops::ControlFlow::Continue(())
    });
    let ve = |host: &dyn ServerHost, e: EntityRef| host.living(p.entity()).and_then(|l| l.has_line_of_sight(host, e)).unwrap_or(true);
    let perto: Vec<EntityRef> = v
        .into_iter()
        .filter(|e| host.mob(*e).is_some() && alvo_valido(host, p, *e) && e.position(host).is_some_and(|q| dist(q, pos) <= 7.5) && ve(host, *e))
        .collect();
    if perto.is_empty() {
        return;
    }
    let alvo = perto[(rnd() % perto.len() as u64) as usize];
    let _ = alvo.hurt(host, "minecraft:lightning_bolt", DANO_ARCO, None, Some(p.entity()));
    let msg = EletroArco { jogador: p.entity().id() as i32, alvo: alvo.id() as i32 };
    for q in perto_de(host, level, pos) {
        if let Some(c) = rede::canais() {
            let _ = c.eletro_arco.send(host, q, &msg);
        }
    }
}

fn perto_de(host: &mut dyn ServerHost, level: LevelRef, pos: V3) -> Vec<PlayerRef> {
    perto(host, level, pos, 128.0)
}

/// `Eletrocinese.mergulhar`: voando e olhando para baixo, o jogador desce como um raio.
fn mergulhar(host: &mut dyn ServerHost, p: PlayerRef, dir_cliente: V3) {
    let mut dir = p.entity().view_vector(host).unwrap_or([0.0, -1.0, 0.0]);
    if dir_cliente.iter().all(|x| x.is_finite()) && dot(dir_cliente, dir_cliente) > 0.5 && dot(norm(dir_cliente), dir) > 0.8 {
        dir = norm(dir_cliente);
    }
    let voando = p.abilities(host).is_some_and(|a| a.flying);
    if !voando || dir[1] > -0.6 {
        return;
    }
    let h = [dir[0] * 0.45, 0.0, dir[2] * 0.45];
    let d = norm(add([0.0, -1.0, 0.0], h));
    let agora = p.entity().level(host).and_then(|l| l.game_time(host)).unwrap_or(0);
    let ok = {
        let mut s = servidor();
        match s.estados.get_mut(&p.uuid()) {
            Some(e) if e.fase == Fase::Carregado => {
                e.fase = Fase::Mergulho;
                e.dir_mergulho = d;
                e.mergulho_inicio = agora;
                true
            }
            _ => false,
        }
    };
    if !ok {
        return;
    }
    if let Some(mut a) = p.abilities(host) {
        a.flying = false;
        let _ = p.set_abilities(host, a);
    }
    let (ceu, raios) = servidor().estados.get(&p.uuid()).map_or(([0.0; 3], 0), |e| (e.ceu, e.raios));
    let m = EletroEstado { jogador: p.entity().id() as i32, estado: 4, ceu: mul(d, VELOCIDADE_MERGULHO), carga: 0.0, raios, total: RAIOS };
    let _ = ceu;
    let pos = p.entity().position(host).unwrap_or([0.0; 3]);
    if let Some(level) = p.entity().level(host) {
        for q in perto(host, level, pos, 192.0) {
            enviar_a(host, q, &m);
        }
    }
}

/// O mergulho em andamento: desce reto; ao tocar o chão, o golpe do céu em volta.
fn mergulho(host: &mut dyn ServerHost, k: u128, p: PlayerRef, level: LevelRef, agora: i64) {
    let Some((d, inicio)) = servidor().estados.get(&k).map(|e| (e.dir_mergulho, e.mergulho_inicio)) else { return };
    let chao = p.entity().on_ground(host).unwrap_or(false) || p.entity().is_in_water(host).unwrap_or(false);
    if !chao && agora - inicio < 200 {
        let _ = p.entity().set_velocity(host, mul(d, VELOCIDADE_MERGULHO));
        let _ = p.entity().reset_fall_distance(host);
        return;
    }
    let pos = p.entity().position(host).unwrap_or([0.0; 3]);
    let (de, pontos, ids, flags) = golpe_ceu_raio(host, p, level, pos, RAIO_MERGULHO);
    let semente = rnd() as i64;
    let msg = EletroRaio { jogador: p.entity().id() as i32, semente, de, pontos, ids, flags: flags | 16 };
    for q in perto(host, level, pos, 320.0) {
        if let Some(c) = rede::canais() {
            let _ = c.eletro_raio.send(host, q, &msg);
        }
    }
    let _ = p.entity().reset_fall_distance(host);
    servidor().imunes.insert(p.uuid(), (p, agora + IMUNIDADE_QUEDA));
    let mut acabou = false;
    if let Some(e) = servidor().estados.get_mut(&k) {
        e.fase = Fase::Carregado;
        e.raios -= 1;
        acabou = e.raios <= 0;
    }
    if acabou {
        terminar(host, p, "a carga foi gasta");
        return;
    }
    if let Some(h) = servidor().estados.get(&k).and_then(|e| e.habilidades) {
        let mut n = h;
        n.may_fly = true;
        n.fly_speed = VELOCIDADE_VOO;
        let _ = p.set_abilities(host, n);
    }
    if let Some(e) = servidor().estados.get(&k).map(|e| EletroEstado { jogador: p.entity().id() as i32, estado: 1, ceu: e.ceu, carga: 0.0, raios: e.raios, total: RAIOS }) {
        enviar_a(host, p, &e);
    }
}

/// `Eletrocinese.alvoValido`.
fn alvo_valido(host: &dyn ServerHost, p: PlayerRef, e: EntityRef) -> bool {
    if e == p.entity() || !e.is_alive(host).unwrap_or(false) {
        return false;
    }
    let Some(l) = host.living(e) else { return false };
    if let Some(j) = l.player(host) {
        return !(j.is_creative(host).unwrap_or(false) || j.is_spectator(host).unwrap_or(false));
    }
    host.mob(e).is_some() && !e.is_multipart(host).unwrap_or(false)
}

fn centro(host: &dyn ServerHost, e: EntityRef) -> Option<V3> {
    e.bounding_box(host).map(|b| mul(add(b[0], b[1]), 0.5))
}

fn mao(host: &dyn ServerHost, p: PlayerRef) -> V3 {
    let e = p.entity();
    let olho = e.eye_position(host).unwrap_or([0.0; 3]);
    let d = e.view_vector(host).unwrap_or([0.0, 0.0, 1.0]);
    let dir = norm([-d[2], 0.0, d[0]]);
    add(add(olho, mul(d, 0.45)), add(mul(dir, -0.38), [0.0, -0.32, 0.0]))
}

/// `Eletrocinese.lancar`.
fn lancar(host: &mut dyn ServerHost, p: PlayerRef, cadeia: bool, alvo_cliente: i32, dir_cliente: V3) {
    let Some(level) = p.entity().level(host) else { return };
    let Some(olho) = p.entity().eye_position(host) else { return };
    let mut dir = p.entity().view_vector(host).unwrap_or([0.0, 0.0, 1.0]);
    if dir_cliente.iter().all(|x| x.is_finite()) && dot(dir_cliente, dir_cliente) > 0.5 && dot(norm(dir_cliente), dir) > 25f64.to_radians().cos() {
        dir = norm(dir_cliente);
    }
    let fim = add(olho, mul(dir, ALCANCE));
    let batida = match level.clip(host, olho, fim, mod_api::ClipBlock::Collider, mod_api::ClipFluid::Any, mod_api::CollisionContext::Entity(p.entity())) {
        Ok(mod_api::ClipOutcome::Hit(h)) if !h.miss => Some(h.location),
        _ => None,
    };
    let ate = batida.unwrap_or(fim);
    // O mob na mira: o do cliente, se for válido e estiver no cone; senão, o mais perto da linha.
    let mut alvo: Option<EntityRef> = None;
    if alvo_cliente >= 0
        && let Some(e) = host.entity(alvo_cliente as u32)
        && alvo_valido(host, p, e)
        && let Some(c) = centro(host, e)
    {
        let v = sub(c, olho);
        let d = len(v);
        let ve = host.living(p.entity()).and_then(|l| l.has_line_of_sight(host, e)).unwrap_or(true);
        if ve && d <= ALCANCE + 4.0 && d > 0.001 && dot(mul(v, 1.0 / d), dir) > 20f64.to_radians().cos() {
            alvo = Some(e);
        }
    }
    if alvo.is_none() {
        let mn = [olho[0].min(ate[0]) - 1.0, olho[1].min(ate[1]) - 1.0, olho[2].min(ate[2]) - 1.0];
        let mx = [olho[0].max(ate[0]) + 1.0, olho[1].max(ate[1]) + 1.0, olho[2].max(ate[2]) + 1.0];
        let mut vistos = Vec::new();
        let _ = level.visit_entities_in(host, mn, mx, &mut |e| {
            vistos.push(e);
            std::ops::ControlFlow::Continue(())
        });
        let mut melhor = f64::MAX;
        for e in vistos {
            if !alvo_valido(host, p, e) {
                continue;
            }
            let Some(c) = centro(host, e) else { continue };
            let t = dot(sub(c, olho), dir).clamp(0.0, len(sub(ate, olho)));
            let d = dist(add(olho, mul(dir, t)), c);
            if d < 1.3 && t < melhor {
                melhor = t;
                alvo = Some(e);
            }
        }
    }
    let agora = level.game_time(host).unwrap_or(0);
    {
        let mut s = servidor();
        let Some(e) = s.estados.get_mut(&p.uuid()) else { return };
        e.raios -= 1;
        e.proximo = agora + (RECARGA * 20.0).round() as i64;
    }
    let pe = alvo.and_then(|e| e.position(host)).or(batida);
    let alto = p.entity().position(host).zip(pe).is_some_and(|(a, b)| a[1] - b[1] >= ALTURA_GOLPE);
    let semente = rnd() as i64;
    let (de, pontos, ids, flags) = if !cadeia && alto && let Some(pe) = pe {
        golpe_ceu(host, p, level, pe)
    } else {
        let mut alvos: Vec<(V3, Option<EntityRef>)> = Vec::new();
        let mut flags = 0u8;
        if let Some(e) = alvo {
            alvos.push((centro(host, e).unwrap_or(ate), Some(e)));
            if cadeia {
                flags |= 1;
                let mut atual = e;
                for _ in 0..SALTOS {
                    let Some(c) = centro(host, atual) else { break };
                    let mut prox: Option<(f64, EntityRef)> = None;
                    let _ = level.visit_entities_in(host, sub(c, [ALCANCE_SALTO; 3]), add(c, [ALCANCE_SALTO; 3]), &mut |x| {
                        if alvos.iter().all(|a| a.1 != Some(x)) && alvo_valido(host, p, x)
                            && let Some(cx) = centro(host, x)
                        {
                            let d = dist(cx, c);
                            if d <= ALCANCE_SALTO && prox.is_none_or(|q| d < q.0) {
                                prox = Some((d, x));
                            }
                        }
                        std::ops::ControlFlow::Continue(())
                    });
                    let Some((_, x)) = prox else { break };
                    alvos.push((centro(host, x).unwrap_or(c), Some(x)));
                    atual = x;
                }
            }
        } else if let Some(b) = batida {
            alvos.push((b, None));
        } else {
            flags |= 2;
            alvos.push((fim, None));
        }
        let pontos: Vec<V3> = alvos.iter().map(|a| a.0).collect();
        let ids: Vec<i32> = alvos.iter().map(|a| a.1.map_or(-1, |e| e.id() as i32)).collect();
        for (_, e) in &alvos {
            if let Some(e) = e {
                atingir(host, p, *e);
            }
        }
        (mao(host, p), pontos, ids, flags)
    };
    if flags & 2 == 0
        && let Some(p0) = pontos.first()
    {
        chao(host, level, *p0, p);
    }
    let msg = EletroRaio { jogador: p.entity().id() as i32, semente, de, pontos: pontos.clone(), ids, flags };
    let alvo0 = pontos.first().copied().unwrap_or(de);
    let mut qs = perto(host, level, alvo0, 320.0);
    for q in perto(host, level, de, 320.0) {
        if !qs.contains(&q) {
            qs.push(q);
        }
    }
    if let Some(c) = rede::canais() {
        for q in qs {
            let _ = c.eletro_raio.send(host, q, &msg);
        }
    }
    let (restam, fim_carga) = {
        let s = servidor();
        let r = s.estados.get(&p.uuid()).map_or(0, |e| e.raios);
        (r, r <= 0)
    };
    registro!("[Hand of God] eletrocinese: raio{} até {:?}, {} ponto(s), {restam} restam", if cadeia { " em cadeia" } else { "" }, alvo0, pontos.len());
    if fim_carga {
        terminar(host, p, "a carga foi gasta");
    } else if let Some(e) = servidor().estados.get(&p.uuid()).map(|e| EletroEstado {
        jogador: p.entity().id() as i32,
        estado: 1,
        ceu: e.ceu,
        carga: 0.0,
        raios: e.raios,
        total: RAIOS,
    }) {
        enviar_a(host, p, &e);
    }
}

/// `Eletrocinese.golpeCeu`: raios do céu em volta do ponto, em todo mob da área.
fn golpe_ceu(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, centro_g: V3) -> (V3, Vec<V3>, Vec<i32>, u8) {
    golpe_ceu_raio(host, p, level, centro_g, RAIO_GOLPE)
}

fn golpe_ceu_raio(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef, centro_g: V3, raio_golpe: f64) -> (V3, Vec<V3>, Vec<i32>, u8) {
    let n = 4 + (rnd() % 3) as usize;
    let mut pontos = Vec::new();
    let mut ids = Vec::new();
    let mut ang = rndf() * std::f64::consts::TAU;
    for _ in 0..n {
        ang += std::f64::consts::TAU / n as f64 + (rndf() - 0.5) * 0.7;
        let d = raio_golpe * (0.35 + 0.45 * rndf());
        let x = centro_g[0] + ang.cos() * d;
        let z = centro_g[2] + ang.sin() * d;
        let y = altura_chao(host, level, x, z).map_or(centro_g[1], |h| if (h as f64 - centro_g[1]).abs() <= 16.0 { h as f64 } else { centro_g[1] });
        pontos.push([x, y, z]);
        ids.push(-1);
    }
    let alt = raio_golpe * 0.6 + 2.0;
    let mut area = Vec::new();
    let _ = level.visit_entities_in(host, sub(centro_g, [raio_golpe, alt, raio_golpe]), add(centro_g, [raio_golpe, alt, raio_golpe]), &mut |e| {
        area.push(e);
        std::ops::ControlFlow::Continue(())
    });
    for e in area {
        if !alvo_valido(host, p, e) {
            continue;
        }
        let Some(c) = centro(host, e) else { continue };
        if ((c[0] - centro_g[0]).powi(2) + (c[2] - centro_g[2]).powi(2)).sqrt() > raio_golpe {
            continue;
        }
        pontos.push(c);
        ids.push(e.id() as i32);
        atingir(host, p, e);
    }
    let ceu = [centro_g[0], centro_g[1] + 60.0, centro_g[2]];
    (ceu, pontos, ids, 8)
}

/// `Eletrocinese.atingir`: jogador leva dano; mob vira estátua (aqui: some, e o cliente desenha).
fn atingir(host: &mut dyn ServerHost, dono: PlayerRef, e: EntityRef) {
    if let Some(l) = host.living(e)
        && l.player(host).is_some()
    {
        let _ = e.hurt(host, "minecraft:lightning_bolt", DANO_JOGADORES, None, Some(dono.entity()));
        return;
    }
    if host.mob(e).is_some() {
        let _ = e.discard(host);
    }
}

/// `Eletrocinese.chao`: fogo ao acaso e a água que conduz.
fn chao(host: &mut dyn ServerHost, level: LevelRef, ponto: V3, dono: PlayerRef) {
    let b = [ponto[0].floor() as i32, (ponto[1] - 0.05).floor() as i32, ponto[2].floor() as i32];
    let nome = level.block_state(host, b).and_then(|s| s.block().id(host).map(String::from)).unwrap_or_default();
    if nome == "minecraft:water" {
        let mut v = Vec::new();
        let _ = level.visit_entities_in(host, sub(ponto, [RAIO_AGUA; 3]), add(ponto, [RAIO_AGUA; 3]), &mut |e| {
            v.push(e);
            std::ops::ControlFlow::Continue(())
        });
        for e in v {
            if e != dono.entity() && host.living(e).is_some() && e.is_in_water(host).unwrap_or(false) {
                let _ = e.hurt(host, "minecraft:lightning_bolt", DANO_AGUA, None, Some(dono.entity()));
            }
        }
        return;
    }
    if rnd() % 1000 < FOGO {
        let cima = [b[0], b[1] + 1, b[2]];
        let ar = level.block_state(host, cima).is_some_and(|s| host.block_states().is_air(s).unwrap_or(false));
        if ar && let Some(fogo) = host.block_state_id("minecraft:fire") {
            let _ = level.set_block(host, cima, fogo, mod_api::BlockUpdateFlags::NEIGHBORS | mod_api::BlockUpdateFlags::CLIENTS);
        }
    }
}

pub fn soltar(host: &mut dyn ServerHost, p: PlayerRef) {
    terminar(host, p, "saiu do mundo");
}

pub fn parar() {
    *servidor() = Servidor::default();
}
