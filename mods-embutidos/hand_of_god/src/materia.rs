//! Manipulação da Matéria no servidor (`Desintegracao.java`): o estalo de dedos que desfaz o mob
//! na mira, ou metade dos mobs em volta com Shift, em pó levado pelo vento.
use crate::comum::*;
use crate::rede::{self, Desintegrar, Estalo};
use mod_api::{EntityRef, LevelRef, PlayerRef, ServerHost, Text};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.DESINT_*` (os valores padrão do jar).
const ALCANCE: f64 = 64.0;
const RAIO_AREA: f64 = 48.0;
const PORCENTAGEM: f64 = 50.0;
const JOGADORES: bool = false;
const EXCLUSAO: [&str; 2] = ["minecraft:ender_dragon", "minecraft:wither"];
const PAUSA: f32 = 1.0;
const ESPALHAR: f32 = 2.0;
const VENTO_DIRECAO: f64 = 90.0;
const VENTO_FORCA: f32 = 2.2;
const DURACAO_FRENTE: f32 = 2.5;
/// `Config.REALIDADE_INCLINACAO`: o estalo em área pede o olhar no céu ou no horizonte.
const INCLINACAO: f32 = 45.0;

struct Agendada {
    level: LevelRef,
    alvo: EntityRef,
    tick: i64,
    grupo: i32,
}

#[derive(Default)]
struct Estado {
    agendadas: Vec<Agendada>,
    ultimo: HashMap<u128, i64>,
    rnd: u64,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| Mutex::new(Estado { rnd: 0x9E37_79B9_7F4A_7C15, ..Default::default() }));

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

fn sorteio(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    // `Motivos.de`: uma frase com chave vira a chave; as outras vão como estão.
    let razao = match motivo {
        "espere" | "desligado" | "espectador" | "mao_vazia" | "corpo_fora" | "voce" | "nao_mob" | "jogadores_alvo"
        | "jogador_criativo" | "chefes" | "longe" | "sem_visao" | "mob_sumiu" | "nenhum_mob" => {
            Text::translate(format!("hand_of_god.motivo.{motivo}"), vec![])
        }
        outro => Text::literal(outro),
    };
    let texto = Text::translate(
        "hand_of_god.recusa",
        vec![Text::translate("poder.hand_of_god.materia", vec![]), razao],
    );
    let _ = p.action_bar(host, texto);
}

/// `Desintegracao.motivoRecusa`.
fn motivo_recusa(host: &dyn ServerHost, p: PlayerRef, level: LevelRef) -> Option<&'static str> {
    if !crate::progressao::liberado(host, p, Poder::Materia) || !crate::servidor::escolheu(p, Poder::Materia) {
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

fn nome_tipo(host: &dyn ServerHost, e: EntityRef) -> Option<String> {
    e.kind(host).and_then(|k| k.id(host)).map(|n| n.to_string())
}

/// `Desintegracao.alvoInvalido`.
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
    if let Some(nome) = nome_tipo(host, e) {
        let id = if nome.contains(':') { nome.to_string() } else { format!("minecraft:{nome}") };
        if EXCLUSAO.contains(&id.as_str()) {
            return Some(format!("{id} está na lista de exclusão"));
        }
    }
    None
}

fn centro(host: &dyn ServerHost, e: EntityRef) -> Option<V3> {
    e.bounding_box(host).map(|b| mul(add(b[0], b[1]), 0.5))
}

/// `Desintegracao.pedido`.
pub fn pedido(host: &mut dyn ServerHost, p: PlayerRef, acao: u8, alvo_id: i32) {
    let Some(level) = p.entity().level(host) else { return };
    let agora = level.game_time(host).unwrap_or(0);
    let mut m = motivo_recusa(host, p, level).map(String::from);
    if m.is_none() && estado().ultimo.get(&p.uuid()).is_some_and(|u| agora - u < 8) {
        m = Some("espere".into());
    }
    if let Some(m) = m {
        recusar(host, p, &m);
        return;
    }
    let area = acao == 1;
    let mut alvos: Vec<EntityRef> = Vec::new();
    if !area {
        let e = host.entity(alvo_id.max(0) as u32);
        let mut r = match e {
            None => Some("mob_sumiu".to_string()),
            Some(e) => alvo_invalido(host, p, e),
        };
        if r.is_none()
            && let (Some(e), Some(olho)) = (e, p.entity().eye_position(host))
        {
            let d = dist(olho, centro(host, e).unwrap_or(olho));
            if d > ALCANCE + 4.0 {
                r = Some("longe".into());
            } else if !host.living(p.entity()).and_then(|l| l.has_line_of_sight(host, e)).unwrap_or(true) {
                r = Some("sem_visao".into());
            }
        }
        if let Some(r) = r {
            recusar(host, p, &r);
            return;
        }
        alvos.extend(e);
    } else {
        if !p.entity().is_crouching(host).unwrap_or(false) {
            recusar(host, p, "segure Shift para o estalo em área");
            return;
        }
        let pitch = p.entity().rotation(host).map_or(0.0, |r| r[1]);
        if pitch >= INCLINACAO {
            recusar(host, p, "olhe para o céu ou o horizonte");
            return;
        }
        let pos = p.entity().position(host).unwrap_or([0.0; 3]);
        let mut perto = Vec::new();
        let mn = sub(pos, [RAIO_AREA; 3]);
        let mx = add(pos, [RAIO_AREA; 3]);
        let mut vistos = Vec::new();
        let _ = level.visit_entities_in(host, mn, mx, &mut |e| {
            vistos.push(e);
            std::ops::ControlFlow::Continue(())
        });
        for e in vistos {
            let Some(q) = e.position(host) else { continue };
            if dist(q, pos) > RAIO_AREA || alvo_invalido(host, p, e).is_some() {
                continue;
            }
            perto.push(e);
        }
        {
            let mut s = estado();
            for i in (1..perto.len()).rev() {
                let j = (sorteio(&mut s.rnd) % (i as u64 + 1)) as usize;
                perto.swap(i, j);
            }
        }
        let n = if perto.is_empty() { 0 } else { ((perto.len() as f64 * PORCENTAGEM / 100.0).round() as usize).max(1) };
        alvos.extend(perto.into_iter().take(n));
        if alvos.is_empty() {
            recusar(host, p, "nenhum_mob");
        }
    }
    estado().ultimo.insert(p.uuid(), agora);
    // O estalo vai para quem vê o jogador (e para ele).
    let pos = p.entity().position(host).unwrap_or([0.0; 3]);
    let msg = Estalo { jogador: p.entity().id() as i32, pausa: PAUSA };
    enviar(host, level, pos, |c, host, q| {
        let _ = c.estalo.send(host, q, &msg);
    });
    let t0 = agora + (PAUSA * 20.0).round() as i64;
    let espalhar = if area { (ESPALHAR * 20.0).round() as u64 } else { 0 };
    let grupo = alvos.len() as i32;
    let mut s = estado();
    for e in alvos {
        let extra = if espalhar > 0 { sorteio(&mut s.rnd) % (espalhar + 1) } else { 0 };
        s.agendadas.push(Agendada { level, alvo: e, tick: t0 + extra as i64, grupo });
    }
}

/// Manda para os jogadores a até 160 blocos de `pos` (quem acompanha a entidade).
fn enviar(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: V3,
    mut f: impl FnMut(&rede::Canais, &mut dyn ServerHost, PlayerRef),
) {
    let mut alvos = Vec::new();
    let _ = level.visit_online_players(host, &mut |p| {
        if p.entity().position(host).is_some_and(|q| dist(q, pos) < 160.0) {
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

/// `Desintegracao.aoTick`.
pub fn tick(host: &mut dyn ServerHost) {
    let prontas: Vec<Agendada> = {
        let mut s = estado();
        if s.agendadas.is_empty() {
            return;
        }
        let mut prontas = Vec::new();
        let mut i = 0;
        while i < s.agendadas.len() {
            let a = &s.agendadas[i];
            if a.level.game_time(host).unwrap_or(i64::MAX) >= a.tick {
                prontas.push(s.agendadas.swap_remove(i));
            } else {
                i += 1;
            }
        }
        prontas
    };
    for a in prontas {
        let e = a.alvo;
        if host.living(e).is_none() || !e.is_alive(host).unwrap_or(false) {
            continue;
        }
        desfazer(host, a.level, e, a.grupo);
    }
}

/// `Desintegracao.desfazer`: avisa os clientes (que capturam o corpo) e tira o mob do mundo.
fn desfazer(host: &mut dyn ServerHost, level: LevelRef, e: EntityRef, grupo: i32) {
    let ang = VENTO_DIRECAO.to_radians();
    let semente = sorteio(&mut estado().rnd);
    let msg = Desintegrar {
        entidade: e.id() as i32,
        semente,
        vento_x: (-ang.sin()) as f32,
        vento_z: ang.cos() as f32,
        vento_forca: VENTO_FORCA,
        duracao_frente: DURACAO_FRENTE,
        grupo,
    };
    let pos = e.position(host).unwrap_or([0.0; 3]);
    enviar(host, level, pos, |c, host, q| {
        let _ = c.desintegrar.send(host, q, &msg);
    });
    if host.living(e).and_then(|l| l.player(host)).is_some() {
        let _ = e.hurt(host, "minecraft:generic_kill", f32::MAX, None, None);
    } else {
        let _ = e.discard(host);
    }
}

pub fn parar() {
    let mut s = estado();
    s.agendadas.clear();
    s.ultimo.clear();
}
