//! O Void no servidor (`sombra/Sombras.java`): a tecla N com a mão vazia apaga o mob na mira num
//! clarão (Shift: todos num cone à frente, um depois do outro) e a silhueta dele fica marcada nas
//! superfícies atrás, como as sombras de Hiroshima.
//!
//! O cliente de quem apagou monta a sombra (ele tem o corpo e os blocos) e manda para cá; o
//! servidor confere, guarda e repassa a quem está no mesmo mundo.
use crate::comum::*;
use crate::rede::{self, SombraClarao, SombraDadosPk, SombraGesto, SombraRemover};
use crate::sombra_dados::SombraDados;
use mod_api::{EntityRef, LevelRef, PlayerRef, ServerHost, Text};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.SB_*` (os valores padrão do jar).
pub const ALCANCE: f64 = 48.0;
const ANGULO_AREA: f64 = 60.0;
const ALCANCE_AREA: f64 = 32.0;
pub const INTERVALO_AREA: f64 = 0.1;
const JOGADORES: bool = false;
pub const DISTANCIA_PAREDE: f64 = 4.0;
pub const COMPRIMENTO_MAXIMO: f64 = 48.0;
const ELEVACAO_MINIMA: f64 = 8.0;
const DROPS: bool = false;
const LIMITE: usize = 256;
const EXCLUSAO: [&str; 2] = ["minecraft:ender_dragon", "minecraft:wither"];

struct Agendada {
    level: LevelRef,
    alvo: EntityRef,
    tick: i64,
    dono: PlayerRef,
    indice: i32,
    total: i32,
    sol: V3,
}

struct Pendente {
    level: LevelRef,
    tick: i64,
    dono: u128,
    centro: V3,
    dir: V3,
    modo: u8,
    prazo: i64,
}

struct Salva {
    level: LevelRef,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Estado {
    agendadas: Vec<Agendada>,
    pendentes: HashMap<i64, Pendente>,
    ocupado: HashMap<u128, i64>,
    salvas: Vec<(i64, Salva)>,
    seq: i64,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| Mutex::new(Estado::default()));

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let razao = if motivo.contains(' ') {
        Text::literal(motivo)
    } else {
        Text::translate(format!("hand_of_god.motivo.{motivo}"), vec![])
    };
    let texto = Text::translate("hand_of_god.recusa", vec![Text::translate("poder.hand_of_god.void", vec![]), razao]);
    let _ = p.action_bar(host, texto);
}

/// `Sombras.motivoRecusa`.
fn motivo_recusa(host: &dyn ServerHost, p: PlayerRef, level: LevelRef) -> Option<&'static str> {
    if !crate::progressao::liberado(host, p, Poder::Void) || !crate::servidor::escolheu(p, Poder::Void) {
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
    None
}

/// `Sombras.alvoInvalido`.
fn alvo_invalido(host: &dyn ServerHost, p: PlayerRef, e: EntityRef) -> Option<String> {
    if e == p.entity() {
        return Some("voce".into());
    }
    let Some(l) = host.living(e) else { return Some("nao_mob".into()) };
    if !e.is_alive(host).unwrap_or(false) {
        return Some("nao_mob".into());
    }
    if let Some(jog) = l.player(host) {
        if !JOGADORES {
            return Some("jogadores_alvo".into());
        }
        if jog.is_creative(host).unwrap_or(false) || jog.is_spectator(host).unwrap_or(false) {
            return Some("jogador_criativo".into());
        }
    } else if host.mob(e).is_none() {
        return Some("nao_mob".into());
    }
    if e.is_multipart(host).unwrap_or(false) {
        return Some("chefes".into());
    }
    if let Some(nome) = e.kind(host).and_then(|k| k.id(host)).map(|n| n.to_string()) {
        let id = if nome.contains(':') { nome } else { format!("minecraft:{nome}") };
        if EXCLUSAO.contains(&id.as_str()) {
            return Some(format!("{id} está na lista de exclusão"));
        }
    }
    None
}

fn centro(host: &dyn ServerHost, e: EntityRef) -> Option<V3> {
    e.bounding_box(host).map(|b| mul(add(b[0], b[1]), 0.5))
}

fn ve(host: &dyn ServerHost, p: PlayerRef, e: EntityRef) -> bool {
    host.living(p.entity()).and_then(|l| l.has_line_of_sight(host, e)).unwrap_or(true)
}

/// `Sombras.pedido`: 0 o mob na mira, 1 o cone à frente.
pub fn pedido(host: &mut dyn ServerHost, p: PlayerRef, acao: u8, alvo_id: i32, sol: [f32; 3]) {
    let Some(level) = p.entity().level(host) else { return };
    let agora = level.game_time(host).unwrap_or(0);
    let mut m = motivo_recusa(host, p, level).map(String::from);
    if m.is_none() && estado().ocupado.get(&p.uuid()).is_some_and(|u| agora < *u) {
        m = Some("espere".into());
    }
    if let Some(m) = m {
        recusar(host, p, &m);
        return;
    }
    let Some(olho) = p.entity().eye_position(host) else { return };
    let mut alvos: Vec<EntityRef> = Vec::new();
    if acao != 1 {
        let e = host.entity(alvo_id.max(0) as u32);
        let mut r = match e {
            None => Some("mob_sumiu".to_string()),
            Some(e) => alvo_invalido(host, p, e),
        };
        if r.is_none()
            && let Some(e) = e
        {
            if dist(olho, centro(host, e).unwrap_or(olho)) > ALCANCE + 4.0 {
                r = Some("longe".into());
            } else if !ve(host, p, e) {
                r = Some("sem_visao".into());
            }
        }
        if let Some(r) = r {
            recusar(host, p, &r);
            return;
        }
        alvos.extend(e);
    } else {
        let cos_meio = (ANGULO_AREA * 0.5).to_radians().cos();
        let mira = p.entity().view_vector(host).unwrap_or([0.0, 0.0, 1.0]);
        let mut vistos = Vec::new();
        let _ = level.visit_entities_in(host, sub(olho, [ALCANCE_AREA; 3]), add(olho, [ALCANCE_AREA; 3]), &mut |e| {
            vistos.push(e);
            std::ops::ControlFlow::Continue(())
        });
        let mut com_dist = Vec::new();
        for e in vistos {
            if alvo_invalido(host, p, e).is_some() {
                continue;
            }
            let Some(c) = centro(host, e) else { continue };
            let v = sub(c, olho);
            let d = len(v);
            if d > ALCANCE_AREA || d < 0.001 || dot(mul(v, 1.0 / d), mira) < cos_meio || !ve(host, p, e) {
                continue;
            }
            com_dist.push((d, e));
        }
        com_dist.sort_by(|a, b| a.0.total_cmp(&b.0));
        alvos.extend(com_dist.into_iter().take(64).map(|x| x.1));
        if alvos.is_empty() {
            recusar(host, p, "nenhum mob no cone à frente");
            return;
        }
    }
    let t0 = agora + 2;
    let passo = (INTERVALO_AREA * 20.0).round() as i64;
    let sol = [sol[0] as f64, sol[1] as f64, sol[2] as f64];
    let total = alvos.len() as i32;
    let ids: Vec<i32> = alvos.iter().map(|e| e.id() as i32).collect();
    {
        let mut s = estado();
        for (i, e) in alvos.iter().enumerate() {
            s.agendadas.push(Agendada { level, alvo: *e, tick: t0 + i as i64 * passo, dono: p, indice: i as i32, total, sol });
        }
        let fim = t0 + (alvos.len() as i64 - 1) * passo;
        s.ocupado.insert(p.uuid(), fim + 4);
    }
    let msg = SombraGesto { jogador: p.entity().id() as i32, alvos: ids, passo: passo as i32, atraso: 2 };
    let pos = p.entity().position(host).unwrap_or(olho);
    perto(host, level, pos, 160.0, |c, host, q| {
        let _ = c.sombra_gesto.send(host, q, &msg);
    });
}

fn perto(host: &mut dyn ServerHost, level: LevelRef, pos: V3, raio: f64, mut f: impl FnMut(&rede::Canais, &mut dyn ServerHost, PlayerRef)) {
    let mut alvos = Vec::new();
    let _ = level.visit_online_players(host, &mut |p| {
        if p.entity().position(host).is_some_and(|q| dist(q, pos) < raio) {
            alvos.push(p);
        }
        std::ops::ControlFlow::Continue(())
    });
    if let Some(c) = rede::canais() {
        for p in alvos {
            f(c, host, p);
        }
    }
}

/// `Sombras.projecao`: 0 numa parede logo atrás do mob (na linha do jogador), 1 pelo sol,
/// 2 reto para baixo (sol abaixo do horizonte).
fn projecao(host: &dyn ServerHost, level: LevelRef, olho: V3, e: EntityRef, sol_cliente: V3) -> (u8, V3) {
    if let Some(bb) = e.bounding_box(host) {
        let c = mul(add(bb[0], bb[1]), 0.5);
        let d = sub(c, olho);
        if dot(d, d) > 1.0e-6 {
            let d = norm(d);
            let t = sub(bb[1], bb[0]);
            let sai = t[0] * 0.5 * d[0].abs() + t[1] * 0.5 * d[1].abs() + t[2] * 0.5 * d[2].abs();
            if DISTANCIA_PAREDE > 0.0 {
                let de = add(c, mul(d, sai * 0.9));
                let ate = add(c, mul(d, sai + DISTANCIA_PAREDE));
                let r = level.clip(
                    host,
                    de,
                    ate,
                    mod_api::ClipBlock::Collider,
                    mod_api::ClipFluid::None,
                    mod_api::CollisionContext::Entity(e),
                );
                if matches!(r, Ok(mod_api::ClipOutcome::Hit(h)) if !h.miss) {
                    return (0, d);
                }
            }
        }
    }
    let mut sol = sol_valido(host, level, sol_cliente);
    if sol[1] <= 0.0 {
        return (2, [0.0, -1.0, 0.0]);
    }
    let minimo = ELEVACAO_MINIMA.to_radians().sin();
    if sol[1] < minimo {
        let hz = (sol[0] * sol[0] + sol[2] * sol[2]).sqrt();
        let k = (1.0 - minimo * minimo).sqrt() / hz.max(1.0e-6);
        sol = [sol[0] * k, minimo, sol[2] * k];
    }
    (1, norm(mul(sol, -1.0)))
}

/// `Sombras.solValido`: a direção do sol que o cliente desenhou, se não fugir muito da do jogo.
fn sol_valido(host: &dyn ServerHost, level: LevelRef, cliente: V3) -> V3 {
    let jogo = direcao_sol(level.day_time(host).unwrap_or(6000) as f64);
    if !cliente.iter().all(|x| x.is_finite()) {
        return jogo;
    }
    let l = len(cliente);
    if (l - 1.0).abs() > 0.05 {
        return jogo;
    }
    let c = mul(cliente, 1.0 / l);
    if dot(c, jogo).clamp(-1.0, 1.0).acos().to_degrees() <= 50.0 { c } else { jogo }
}

/// `Sombras.aoTick`.
pub fn tick(host: &mut dyn ServerHost) {
    let prontas: Vec<Agendada> = {
        let mut s = estado();
        if s.agendadas.is_empty() && s.pendentes.is_empty() {
            return;
        }
        let mut prontas = Vec::new();
        let mut i = 0;
        while i < s.agendadas.len() {
            if s.agendadas[i].level.game_time(host).unwrap_or(i64::MAX) >= s.agendadas[i].tick {
                prontas.push(s.agendadas.remove(i));
            } else {
                i += 1;
            }
        }
        prontas
    };
    for a in prontas {
        let e = a.alvo;
        if host.living(e).is_none()
            || !e.is_alive(host).unwrap_or(false)
            || motivo_recusa(host, a.dono, a.level).is_some()
            || alvo_invalido(host, a.dono, e).is_some()
        {
            continue;
        }
        apagar(host, &a, e);
    }
    let pendentes: Vec<(i64, LevelRef, i64)> = estado().pendentes.iter().map(|(k, p)| (*k, p.level, p.prazo)).collect();
    for (k, level, prazo) in pendentes {
        if level.game_time(host).unwrap_or(i64::MAX) > prazo {
            estado().pendentes.remove(&k);
            registro!("[Hand of God] impressão de sombra: o cliente não mandou a sombra a tempo (sem marca)");
        }
    }
}

/// `Sombras.apagar`: o clarão vai aos clientes (o de quem apagou monta a sombra) e o mob some.
fn apagar(host: &mut dyn ServerHost, a: &Agendada, e: EntityRef) {
    let Some(olho) = a.dono.entity().eye_position(host) else { return };
    let (modo, dir) = projecao(host, a.level, olho, e, a.sol);
    let id = {
        let mut s = estado();
        s.seq += 1;
        s.seq
    };
    let c = centro(host, e).unwrap_or(olho);
    let msg = SombraClarao {
        entidade: e.id() as i32,
        sombra: id,
        modo,
        centro: c,
        dir,
        jogador: a.dono.entity().id() as i32,
        indice: a.indice,
        total: a.total,
    };
    let dono = a.dono;
    perto(host, a.level, c, 160.0, |canais, host, q| {
        let _ = canais.sombra_clarao.send(host, q, &msg);
    });
    // Quem apagou recebe mesmo de longe.
    if a.dono.entity().position(host).is_some_and(|q| dist(q, c) >= 160.0)
        && let Some(canais) = rede::canais()
    {
        let _ = canais.sombra_clarao.send(host, dono, &msg);
    }
    let agora = a.level.game_time(host).unwrap_or(0);
    estado().pendentes.insert(
        id,
        Pendente { level: a.level, tick: agora, dono: dono.uuid(), centro: c, dir, modo, prazo: agora + 200 },
    );
    if host.living(e).and_then(|l| l.player(host)).is_some() {
        let _ = e.hurt(host, "minecraft:generic_kill", f32::MAX, None, None);
    } else if DROPS {
        let _ = e.kill(host);
    } else {
        let _ = e.discard(host);
    }
    registro!(
        "[Hand of God] impressão de sombra: apagado em ({:.0}, {:.0}, {:.0}), modo {modo}, {} de {}, sombra {id}",
        c[0],
        c[1],
        c[2],
        a.indice + 1,
        a.total
    );
}

/// `Sombras.recebida`: a sombra montada pelo cliente de quem apagou.
pub fn recebida(host: &mut dyn ServerHost, p: PlayerRef, bytes: Vec<u8>) {
    let Some(mut s) = SombraDados::de_bytes(&bytes) else {
        registro!("[Hand of God] impressão de sombra: bytes inválidos");
        return;
    };
    let r = {
        let e = estado();
        match e.pendentes.get(&s.id) {
            None => Some("sombra não esperada"),
            Some(pd) if pd.dono != p.uuid() => Some("não é de quem apagou"),
            Some(pd) if dist(pd.centro, s.o) > 4.0 => Some("origem longe do mob"),
            Some(pd) if dot([s.d[0] as f64, s.d[1] as f64, s.d[2] as f64], pd.dir) < 0.995 => Some("direção diferente"),
            Some(_) => s
                .faces
                .iter()
                .any(|f| dist([f.pos[0] as f64 + 0.5, f.pos[1] as f64 + 0.5, f.pos[2] as f64 + 0.5], s.o) > 200.0)
                .then_some("face longe demais"),
        }
    };
    if let Some(r) = r {
        registro!("[Hand of God] impressão de sombra: recusada ({r})");
        return;
    }
    let Some(pd) = estado().pendentes.remove(&s.id) else { return };
    s.tick = pd.tick;
    s.modo = pd.modo;
    let bytes = s.para_bytes();
    let fora: Vec<i64> = {
        let mut e = estado();
        e.salvas.push((s.id, Salva { level: pd.level, bytes: bytes.clone() }));
        let mut fora = Vec::new();
        while e.salvas.len() > LIMITE {
            fora.push(e.salvas.remove(0).0);
        }
        fora
    };
    registro!("[Hand of God] impressão de sombra {} guardada: máscara {}x{}, {} faces", s.id, s.w, s.h, s.faces.len());
    let msg = SombraDadosPk { dados: bytes, fim: -1 };
    perto(host, pd.level, s.o, 1.0e9, |c, host, q| {
        let _ = c.sombra_dados.send(host, q, &msg);
    });
    if !fora.is_empty() {
        let msg = SombraRemover { ids: fora };
        perto(host, pd.level, s.o, 1.0e9, |c, host, q| {
            let _ = c.sombra_remover.send(host, q, &msg);
        });
    }
}

/// `Sombras.aoVerChunk`, simplificado: quem entra no mundo recebe as sombras dele.
pub fn ao_entrar(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(level) = p.entity().level(host) else { return };
    let lista: Vec<Vec<u8>> = estado().salvas.iter().filter(|(_, s)| s.level == level).map(|(_, s)| s.bytes.clone()).collect();
    let Some(c) = rede::canais() else { return };
    for dados in lista {
        let _ = c.sombra_dados.send(host, p, &SombraDadosPk { dados, fim: -1 });
    }
}

/// `/handofgod sombras limpar`.
pub fn limpar(host: &mut dyn ServerHost) -> usize {
    let ids: Vec<(i64, LevelRef)> = estado().salvas.drain(..).map(|(i, s)| (i, s.level)).collect();
    let n = ids.len();
    let mut niveis: Vec<LevelRef> = ids.iter().map(|x| x.1).collect();
    niveis.dedup();
    let msg = SombraRemover { ids: ids.into_iter().map(|x| x.0).collect() };
    for l in niveis {
        perto(host, l, [0.0; 3], 1.0e12, |c, host, q| {
            let _ = c.sombra_remover.send(host, q, &msg);
        });
    }
    n
}

pub fn parar() {
    let mut s = estado();
    s.agendadas.clear();
    s.pendentes.clear();
    s.ocupado.clear();
    s.salvas.clear();
}
