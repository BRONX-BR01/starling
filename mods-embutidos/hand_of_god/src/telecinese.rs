//! A Telecinese no servidor (`telecinese/Telecinese.java`): agarrar um mob com a mira, segurá-lo
//! numa mola na frente do jogador, arremessar (ou largar com o mouse parado), implodir (botão
//! esquerdo) e desmembrar (botão direito). O mob preso fica sem IA, como no `MobMixin` do jar.
use crate::comum::*;
use crate::rede::{self, TelecineseEstado};
use mod_api::{EntityRef, LevelRef, MoveCause, PlayerRef, ServerHost, Text};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{LazyLock, Mutex};

// Config.java, seção telecinese.
const TK_LIGADA: bool = true;
const TK_ALCANCE: f64 = 32.0;
const TK_JOGADORES: bool = false;
const TK_TAMANHO_MAXIMO: f64 = 3.0;
const TK_DISTANCIA_MIN: f64 = 2.5;
const TK_DISTANCIA_MAX: f64 = 14.0;
const TK_FORCA_MOLA: f64 = 0.12;
const TK_AMORTECIMENTO: f64 = 0.42;
const TK_IMPULSO: f64 = 30.0;
const TK_VELOCIDADE_MAXIMA: f64 = 70.0;
const TK_MOUSE_PARADO: f32 = 1.5;
const TK_DANO: f64 = 0.5;
const TK_LIMIAR_DANO: f64 = 6.0;
pub const TK_DURACAO_IMPLOSAO: f64 = 1.2;
const TK_DROPS_IMPLOSAO: bool = false;
const TK_DROPS_DESMEMBRAR: bool = false;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fase {
    Segurando,
    Implodindo,
    Pedacos,
}

struct Pegada {
    dono: PlayerRef,
    level: LevelRef,
    alvo: Option<EntityRef>,
    sem_ia_antes: bool,
    distancia: f64,
    vel: V3,
    fase: Fase,
    ticks: i32,
    ticks_fase: i32,
    mira: VecDeque<[f32; 2]>,
    pos_pedacos: Option<V3>,
}

struct Voo {
    e: EntityRef,
    level: LevelRef,
    dono: PlayerRef,
    sem_ia_antes: bool,
    ultima: V3,
    ticks: i32,
    atingidos: HashSet<u32>,
}

#[derive(Default)]
struct Estado {
    pegadas: HashMap<u128, Pegada>,
    voos: HashMap<u32, Voo>,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| Mutex::new(Estado::default()));

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn centro(host: &dyn ServerHost, e: EntityRef) -> Option<V3> {
    e.bounding_box(host).map(|b| mul(add(b[0], b[1]), 0.5))
}

fn sem_ia(host: &mut dyn ServerHost, e: EntityRef, sim: bool) {
    if let Some(m) = host.mob(e) {
        let _ = m.set_no_ai(host, sim);
        if sim {
            let _ = m.set_target(host, None);
        }
    }
}

fn eh_sem_ia(host: &dyn ServerHost, e: EntityRef) -> bool {
    host.mob(e).and_then(|m| m.no_ai(host)).unwrap_or(false)
}

/// `Telecinese.enviar`: a quem está a até 160 blocos.
fn enviar(host: &mut dyn ServerHost, level: LevelRef, pos: V3, msg: TelecineseEstado) {
    let mut alvos = Vec::new();
    let _ = level.visit_online_players(host, &mut |p| {
        if p.entity().position(host).is_some_and(|q| dist(q, pos) < 160.0) {
            alvos.push(p);
        }
        std::ops::ControlFlow::Continue(())
    });
    if let Some(c) = rede::canais() {
        for p in alvos {
            let _ = c.tk_estado.send(host, p, &msg);
        }
    }
}

fn msg(tipo: u8, jogador: PlayerRef, alvo: Option<EntityRef>, pos: V3, valor: f32, semente: u64) -> TelecineseEstado {
    TelecineseEstado {
        tipo,
        jogador: jogador.entity().id() as i32,
        alvo: alvo.map_or(-1, |e| e.id() as i32),
        pos,
        valor,
        semente,
    }
}

pub fn pedido(host: &mut dyn ServerHost, p: PlayerRef, acao: u8, alvo: i32) {
    match acao {
        0 => agarrar(host, p, alvo),
        1 => soltar(host, p),
        2 => fechar(host, p),
        3 => abrir(host, p),
        _ => {}
    }
}

/// `Telecinese.motivoRecusa`, com as chaves de `Motivos`.
fn motivo_recusa(host: &dyn ServerHost, p: PlayerRef, level: LevelRef) -> Option<&'static str> {
    if !TK_LIGADA {
        return Some("desligado");
    }
    if !crate::progressao::liberado(host, p, Poder::Telecinese) || !crate::servidor::escolheu(p, Poder::Telecinese) {
        return Some("desligado");
    }
    if p.is_spectator(host).unwrap_or(false) {
        return Some("espectador");
    }
    if !crate::servidor::mao_vazia(host, p) {
        return Some("mao_vazia");
    }
    if crate::servidor::sol_fora_em(level) {
        return Some("corpo_fora");
    }
    if estado().pegadas.contains_key(&p.uuid()) {
        return Some("ja_segurando");
    }
    None
}

/// `Telecinese.alvoInvalido`.
fn alvo_invalido(host: &dyn ServerHost, p: PlayerRef, e: EntityRef) -> Option<&'static str> {
    if e == p.entity() {
        return Some("voce");
    }
    let Some(l) = host.living(e) else { return Some("nao_mob") };
    if !e.is_alive(host).unwrap_or(false) {
        return Some("nao_mob");
    }
    if let Some(jog) = l.player(host) {
        if !TK_JOGADORES {
            return Some("jogadores_agarrar");
        }
        if jog.is_creative(host).unwrap_or(false) || jog.is_spectator(host).unwrap_or(false) {
            return Some("jogador_criativo");
        }
    } else if host.mob(e).is_none() {
        return Some("nao_mob");
    }
    if e.is_multipart(host).unwrap_or(false) {
        return Some("chefes");
    }
    let [w, h] = e.dimensions(host).unwrap_or([0.6, 1.8]);
    if w.max(h) > TK_TAMANHO_MAXIMO + 1.0e-6 {
        return Some("longe");
    }
    if e.is_passenger(host).unwrap_or(false) || e.is_vehicle(host).unwrap_or(false) {
        return Some("montado");
    }
    if estado().pegadas.values().any(|pg| pg.alvo == Some(e)) {
        return Some("ja_preso");
    }
    None
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let texto = Text::translate(
        "hand_of_god.recusa",
        vec![
            Text::translate("poder.hand_of_god.telecinese", vec![]),
            Text::translate(format!("hand_of_god.motivo.{motivo}"), vec![]),
        ],
    );
    let _ = p.action_bar(host, texto);
    let pos = p.entity().position(host).unwrap_or([0.0; 3]);
    if let Some(c) = rede::canais() {
        let _ = c.tk_estado.send(host, p, &msg(7, p, None, pos, 0.0, 0));
    }
}

fn agarrar(host: &mut dyn ServerHost, p: PlayerRef, alvo_id: i32) {
    let Some(level) = p.entity().level(host) else { return };
    let mut m = motivo_recusa(host, p, level);
    let e = host.entity(alvo_id.max(0) as u32);
    if m.is_none() {
        m = match e {
            None => Some("mob_sumiu"),
            Some(e) => alvo_invalido(host, p, e),
        };
    }
    let (Some(olho), Some(e)) = (p.entity().eye_position(host), e) else {
        recusar(host, p, m.unwrap_or("indisponivel"));
        return;
    };
    if m.is_none() {
        let c = centro(host, e).unwrap_or(olho);
        if dist(olho, c) > TK_ALCANCE + 4.0 {
            m = Some("longe");
        } else if !host.living(p.entity()).and_then(|l| l.has_line_of_sight(host, e)).unwrap_or(true) {
            m = Some("sem_visao");
        }
    }
    if let Some(m) = m {
        recusar(host, p, m);
        return;
    }
    let c = centro(host, e).unwrap_or(olho);
    let d = dist(olho, c);
    let largura = e.dimensions(host).map_or(0.6, |x| x[0]);
    let min = TK_DISTANCIA_MIN.max(largura * 0.5 + 1.6);
    let max = min.max(TK_DISTANCIA_MAX);
    let sem_ia_antes = estado().voos.remove(&e.id()).map_or_else(|| eh_sem_ia(host, e), |v| v.sem_ia_antes);
    let vel = e.velocity(host).unwrap_or([0.0; 3]);
    estado().pegadas.insert(
        p.uuid(),
        Pegada {
            dono: p,
            level,
            alvo: Some(e),
            sem_ia_antes,
            distancia: clamp(d, min, max),
            vel,
            fase: Fase::Segurando,
            ticks: 0,
            ticks_fase: 0,
            mira: VecDeque::new(),
            pos_pedacos: None,
        },
    );
    sem_ia(host, e, true);
    let dist_seg = clamp(d, min, max) as f32;
    enviar(host, level, c, msg(0, p, Some(e), c, dist_seg, 0));
    registro!("[Hand of God] telecinese: agarrou {} a {:.1} blocos", e.id(), d);
}

/// `Telecinese.giroMira`: quanto a mira girou por tick nos últimos ticks.
fn giro_mira(pg: &Pegada) -> f32 {
    let mut max = 0.0f32;
    let mut ant: Option<[f32; 2]> = None;
    for m in &pg.mira {
        if let Some(a) = ant {
            let dy = (m[0] - a[0] + 180.0).rem_euclid(360.0) - 180.0;
            let dp = m[1] - a[1];
            max = max.max((dy * dy + dp * dp).sqrt());
        }
        ant = Some(*m);
    }
    max
}

fn soltar(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(pg) = estado().pegadas.remove(&p.uuid()) else { return };
    match pg.fase {
        Fase::Segurando => {
            let Some(e) = pg.alvo else { return };
            let giro = giro_mira(&pg);
            let pos = centro(host, e).unwrap_or([0.0; 3]);
            if giro < TK_MOUSE_PARADO {
                sem_ia(host, e, pg.sem_ia_antes);
                let _ = e.set_velocity(host, mul(pg.vel, 0.5));
                enviar(host, pg.level, pos, msg(1, p, Some(e), pos, 0.0, 0));
                return;
            }
            let olhar = p.entity().view_vector(host).unwrap_or([0.0, 0.0, 1.0]);
            let mut v = add(pg.vel, mul(olhar, TK_IMPULSO / 20.0));
            let max = TK_VELOCIDADE_MAXIMA / 20.0;
            if len(v) > max {
                v = mul(norm(v), max);
            }
            let _ = e.set_velocity(host, v);
            let _ = e.reset_fall_distance(host);
            estado().voos.insert(
                e.id(),
                Voo {
                    e,
                    level: pg.level,
                    dono: p,
                    sem_ia_antes: pg.sem_ia_antes,
                    ultima: v,
                    ticks: 0,
                    atingidos: HashSet::new(),
                },
            );
            enviar(host, pg.level, pos, msg(1, p, Some(e), pos, (len(v) * 20.0) as f32, 0));
        }
        Fase::Implodindo => {
            estado().pegadas.insert(p.uuid(), pg);
        }
        Fase::Pedacos => {
            let pos = pg.pos_pedacos.unwrap_or([0.0; 3]);
            enviar(host, pg.level, pos, msg(5, p, None, pos, 0.0, 0));
        }
    }
}

fn fechar(host: &mut dyn ServerHost, p: PlayerRef) {
    let (e, level) = {
        let mut s = estado();
        let Some(pg) = s.pegadas.get_mut(&p.uuid()) else { return };
        if pg.fase != Fase::Segurando {
            return;
        }
        pg.fase = Fase::Implodindo;
        pg.ticks_fase = 0;
        (pg.alvo, pg.level)
    };
    let Some(e) = e else { return };
    let pos = centro(host, e).unwrap_or([0.0; 3]);
    enviar(host, level, pos, msg(2, p, Some(e), pos, TK_DURACAO_IMPLOSAO as f32, 0));
}

fn abrir(host: &mut dyn ServerHost, p: PlayerRef) {
    let (e, level) = {
        let mut s = estado();
        let Some(pg) = s.pegadas.get_mut(&p.uuid()) else { return };
        if pg.fase != Fase::Segurando {
            return;
        }
        pg.fase = Fase::Pedacos;
        pg.ticks_fase = 0;
        (pg.alvo, pg.level)
    };
    let Some(e) = e else { return };
    let c = centro(host, e).unwrap_or([0.0; 3]);
    let pes = e.position(host).unwrap_or(c);
    if let Some(pg) = estado().pegadas.get_mut(&p.uuid()) {
        pg.pos_pedacos = Some(c);
    }
    let semente = (host_tempo(host, level) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ e.id() as u64;
    enviar(host, level, pes, msg(4, p, Some(e), pes, 0.0, semente));
    remover(host, e, p, TK_DROPS_DESMEMBRAR);
}

fn host_tempo(host: &dyn ServerHost, level: LevelRef) -> i64 {
    level.game_time(host).unwrap_or(0)
}

/// `Telecinese.remover`: o mob sai do mundo (sem drops, como no padrão da config).
fn remover(host: &mut dyn ServerHost, e: EntityRef, quem: PlayerRef, drops: bool) {
    estado().voos.remove(&e.id());
    let jogador = host.living(e).and_then(|l| l.player(host));
    if drops || jogador.is_some() {
        let _ = e.hurt(host, "minecraft:generic_kill", f32::MAX, None, Some(quem.entity()));
    } else {
        let _ = e.discard(host);
    }
}

pub fn tick(host: &mut dyn ServerHost) {
    let chaves: Vec<u128> = estado().pegadas.keys().copied().collect();
    for k in chaves {
        if let Some(fim) = passo(host, k) {
            let Some(pg) = estado().pegadas.remove(&k) else { continue };
            if let Some(e) = pg.alvo
                && e.is_alive(host).unwrap_or(false)
            {
                sem_ia(host, e, pg.sem_ia_antes);
            }
            let pos = pg
                .alvo
                .and_then(|e| centro(host, e))
                .or(pg.pos_pedacos)
                .or_else(|| pg.dono.entity().position(host))
                .unwrap_or([0.0; 3]);
            let tipo = if pg.fase == Fase::Pedacos { 5 } else { 6 };
            enviar(host, pg.level, pos, msg(tipo, pg.dono, pg.alvo, pos, 0.0, 0));
            registro!("[Hand of God] telecinese terminou: {fim}");
        }
    }
    voos(host);
}

/// `Telecinese.passo`: a mola que segura o mob na frente do jogador.
fn passo(host: &mut dyn ServerHost, k: u128) -> Option<&'static str> {
    let (p, level, alvo, fase, ticks_fase, distancia, vel) = {
        let mut s = estado();
        let pg = s.pegadas.get_mut(&k)?;
        pg.ticks += 1;
        pg.ticks_fase += 1;
        (pg.dono, pg.level, pg.alvo, pg.fase, pg.ticks_fase, pg.distancia, pg.vel)
    };
    let pe = p.entity();
    if !pe.is_alive(host).unwrap_or(false) || p.is_spectator(host).unwrap_or(true) || pe.level(host) != Some(level) {
        return Some("jogador_saiu");
    }
    if fase == Fase::Pedacos {
        return (ticks_fase > 2400).then_some("pedaços presos por tempo demais");
    }
    let e = alvo?;
    if !e.is_alive(host).unwrap_or(false) || e.level(host) != Some(level) {
        return Some("mob_sumiu");
    }
    if fase == Fase::Segurando && crate::servidor::sol_fora_em(level) {
        return Some("corpo_saiu");
    }
    let rot = pe.rotation(host).unwrap_or([0.0; 2]);
    if let Some(pg) = estado().pegadas.get_mut(&k) {
        pg.mira.push_back(rot);
        while pg.mira.len() > 4 {
            pg.mira.pop_front();
        }
    }
    let c = centro(host, e)?;
    let olho = pe.eye_position(host)?;
    let olhar = pe.view_vector(host)?;
    let alvo_p = add(olho, mul(olhar, distancia));
    let a = sub(mul(sub(alvo_p, c), TK_FORCA_MOLA), mul(vel, TK_AMORTECIMENTO));
    let mut v = add(vel, a);
    if len(v) > 3.0 {
        v = mul(norm(v), 3.0);
    }
    let antes = e.position(host).unwrap_or(c);
    let _ = e.move_by(host, v, MoveCause::SelfMovement);
    let andou = sub(e.position(host).unwrap_or(antes), antes);
    let mut nova = v;
    for i in 0..3 {
        if andou[i].abs() < v[i].abs() * 0.5 {
            nova[i] = andou[i];
        }
    }
    let _ = e.set_velocity(host, nova);
    let _ = e.reset_fall_distance(host);
    if let Some(pg) = estado().pegadas.get_mut(&k) {
        pg.vel = nova;
    }
    if fase == Fase::Implodindo && ticks_fase as f64 >= (TK_DURACAO_IMPLOSAO * 20.0).round() {
        let pos = centro(host, e).unwrap_or(c);
        enviar(host, level, pos, msg(3, p, Some(e), pos, 0.0, 0));
        remover(host, e, p, TK_DROPS_IMPLOSAO);
        if let Some(pg) = estado().pegadas.get_mut(&k) {
            pg.alvo = None;
            pg.pos_pedacos = Some(pos);
        }
        return Some("implosao");
    }
    None
}

/// `Telecinese.voos`: o mob arremessado bate nos outros, na parede e no chão.
fn voos(host: &mut dyn ServerHost) {
    let ids: Vec<u32> = estado().voos.keys().copied().collect();
    for id in ids {
        let Some((e, level, dono, sem_ia_antes, ultima, ticks)) = estado().voos.get_mut(&id).map(|v| {
            v.ticks += 1;
            (v.e, v.level, v.dono, v.sem_ia_antes, v.ultima, v.ticks)
        }) else {
            continue;
        };
        if !e.is_alive(host).unwrap_or(false) {
            estado().voos.remove(&id);
            continue;
        }
        // Sem IA, o mob não anda sozinho: o jar move ele à mão.
        let v0 = e.velocity(host).unwrap_or(ultima);
        let _ = e.move_by(host, v0, MoveCause::SelfMovement);
        let no_chao = e.on_ground(host).unwrap_or(false);
        let mut agora = e.velocity(host).unwrap_or(ultima);
        if no_chao {
            agora = [agora[0] * 0.6, agora[1], agora[2] * 0.6];
        }
        let vel = (len(ultima) * 20.0).min(TK_VELOCIDADE_MAXIMA);
        if vel > TK_LIMIAR_DANO
            && let Some(bb) = e.bounding_box(host)
        {
            let meio = mul(ultima, 0.5);
            let mn = [bb[0][0] - 0.3 + meio[0].min(0.0), bb[0][1] - 0.3 + meio[1].min(0.0), bb[0][2] - 0.3 + meio[2].min(0.0)];
            let mx = [bb[1][0] + 0.3 + meio[0].max(0.0), bb[1][1] + 0.3 + meio[1].max(0.0), bb[1][2] + 0.3 + meio[2].max(0.0)];
            let mut outros = Vec::new();
            let _ = level.visit_entities_in(host, mn, mx, &mut |o| {
                outros.push(o);
                std::ops::ControlFlow::Continue(())
            });
            for o in outros {
                if o == e || o == dono.entity() || host.living(o).is_none() || !o.is_alive(host).unwrap_or(false) {
                    continue;
                }
                let ja = estado().voos.get_mut(&id).is_none_or(|v| !v.atingidos.insert(o.id()));
                if ja {
                    continue;
                }
                let dano = ((vel - TK_LIMIAR_DANO) * TK_DANO) as f32;
                let _ = o.hurt(host, "minecraft:mob_projectile", dano, Some(e), Some(dono.entity()));
                let d = norm(ultima);
                if let Some(l) = host.living(o) {
                    let _ = l.knockback(host, (vel / 14.0).min(2.5), [-d[0], -d[2]]);
                }
                let _ = e.hurt(host, "minecraft:fly_into_wall", dano * 0.5, None, None);
                agora = mul(agora, 0.45);
                let _ = e.set_velocity(host, agora);
            }
        }
        let hc = e.horizontal_collision(host).unwrap_or(false);
        let vc = e.vertical_collision(host).unwrap_or(false);
        if hc || vc {
            let h2 = if hc { ultima[0] * ultima[0] + ultima[2] * ultima[2] } else { 0.0 };
            let v2 = if vc && ultima[1] < 0.0 { ultima[1] * ultima[1] } else { 0.0 };
            let perdida = ((h2 + v2).sqrt() * 20.0).min(TK_VELOCIDADE_MAXIMA);
            if perdida > TK_LIMIAR_DANO {
                let dano = ((perdida - TK_LIMIAR_DANO) * TK_DANO) as f32;
                let _ = e.hurt(host, "minecraft:fly_into_wall", dano, None, None);
            }
        }
        let _ = e.reset_fall_distance(host);
        let na_agua = e.is_in_water(host).unwrap_or(false);
        if !no_chao && !na_agua {
            agora = [
                if hc { agora[0] } else { ultima[0] * 0.98 },
                if vc { agora[1] } else { (ultima[1] - 0.08) * 0.98 },
                if hc { agora[2] } else { ultima[2] * 0.98 },
            ];
        }
        let _ = e.set_velocity(host, agora);
        if let Some(v) = estado().voos.get_mut(&id) {
            v.ultima = agora;
        }
        let parado = no_chao && (agora[0] * agora[0] + agora[2] * agora[2]) < 0.06 && ticks > 4;
        if parado || ticks > 200 || na_agua {
            estado().voos.remove(&id);
            sem_ia(host, e, sem_ia_antes);
        }
    }
}

/// `Telecinese.presa`: o mob está na mão de alguém ou voando arremessado.
pub fn presa_servidor(e: EntityRef) -> bool {
    let s = estado();
    s.voos.contains_key(&e.id()) || s.pegadas.values().any(|p| p.alvo == Some(e))
}

/// `Telecinese.segurando`: o jogador está com um mob (ou pedaços) na mão.
pub fn segurando(p: PlayerRef) -> bool {
    estado().pegadas.contains_key(&p.uuid())
}

pub fn soltar_tudo(host: &mut dyn ServerHost, p: PlayerRef) {
    if estado().pegadas.get(&p.uuid()).is_some_and(|pg| pg.fase == Fase::Segurando) {
        if let Some(pg) = estado().pegadas.remove(&p.uuid())
            && let Some(e) = pg.alvo
        {
            sem_ia(host, e, pg.sem_ia_antes);
        }
    } else {
        estado().pegadas.remove(&p.uuid());
    }
}

pub fn parar() {
    let mut s = estado();
    s.pegadas.clear();
    s.voos.clear();
}
