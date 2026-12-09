//! A Manipulação Temporal, voltar (`tempo/Volta.java`, `Marcador`, `Gravador`): a tecla G põe um
//! marcador e grava, numa bolha em volta do jogador, o caminho dele, o horário, os blocos que
//! mudam, os mobs que morrem e os que nascem; G de novo (ou morrer com o marcador ativo)
//! rebobina tudo até o marcador, `VELOCIDADE` vezes mais rápido, com a tela em sépia.
//!
//! Diferente do jar: só no Overworld, sem retratos completos (baús e o inventário do jogador não
//! voltam) e os mobs revivem pelos dados de quando morreram.
use crate::comum::*;
use crate::rede::{self, VoltaEstado};
use mod_api::{BlockState, ClientHost, Compound, EntityRef, LevelRef, PlayerRef, ServerHost, SoundPlay, SoundSource, Text};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.VOLTA_*` (os valores padrão do jar).
const RAIO: f64 = 48.0;
const SEGUNDOS: f64 = 60.0;
const VELOCIDADE: usize = 3;
const AO_MORRER: bool = true;
const LIMITE_BLOCOS: usize = 2_000_000;
const BLOCOS_POR_TICK: usize = 8000;

struct Quadro {
    tick: i64,
    pos: V3,
    rot: [f32; 2],
    dia: i64,
    saude: f32,
}

struct Morto {
    tick: i64,
    kind: String,
    pos: V3,
    nbt: Option<Compound>,
}

struct Marcador {
    dono: PlayerRef,
    level: LevelRef,
    centro: V3,
    quadros: Vec<Quadro>,
    blocos: Vec<(i64, [i32; 3], BlockState)>,
    mortos: Vec<Morto>,
    nascidos: Vec<(i64, EntityRef)>,
}

struct Rebobinar {
    m: Marcador,
    cursor: usize,
}

#[derive(Default)]
struct Servidor {
    marcadores: HashMap<u128, Marcador>,
    rebobinando: HashMap<u128, Rebobinar>,
    /// As mudanças de bloco do tick (o hook não tem o host do servidor).
    fila: Vec<([i32; 3], BlockState)>,
    /// Enquanto rebobina, as mudanças feitas por nós não são gravadas.
    mexendo: bool,
}

static SERVIDOR: LazyLock<Mutex<Servidor>> = LazyLock::new(|| Mutex::new(Servidor::default()));

fn servidor() -> std::sync::MutexGuard<'static, Servidor> {
    SERVIDOR.lock().unwrap_or_else(|e| e.into_inner())
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let razao = if motivo.contains(' ') { Text::literal(motivo) } else { Text::translate(format!("hand_of_god.motivo.{motivo}"), vec![]) };
    let texto = Text::translate("hand_of_god.recusa", vec![Text::translate("poder.hand_of_god.temporal", vec![]), razao]);
    let _ = p.action_bar(host, texto);
}

fn enviar(host: &mut dyn ServerHost, p: PlayerRef, estado: u8, gravados: i32, dia: f64) {
    if let Some(c) = rede::canais() {
        let limite = (SEGUNDOS * 20.0) as i32;
        let _ = c.volta_estado.send(host, p, &VoltaEstado { estado, gravados, limite, dia });
    }
}

pub fn rebobinando_algum() -> bool {
    !servidor().rebobinando.is_empty()
}

/// `Volta.tecla`: marca, ou rebobina até o marcador.
pub fn tecla(host: &mut dyn ServerHost, p: PlayerRef) {
    if servidor().rebobinando.contains_key(&p.uuid()) {
        return;
    }
    let tem = servidor().marcadores.contains_key(&p.uuid());
    let r = if tem { rebobinar(host, p) } else { marcar(host, p) };
    if let Some(m) = r {
        recusar(host, p, m);
    }
}

/// `Volta.marcar`.
fn marcar(host: &mut dyn ServerHost, p: PlayerRef) -> Option<&'static str> {
    if !crate::progressao::liberado(host, p, Poder::Temporal) || !crate::servidor::escolheu(p, Poder::Temporal) {
        return Some("desligado");
    }
    if p.is_spectator(host).unwrap_or(false) || !p.entity().is_alive(host).unwrap_or(false) {
        return Some("indisponivel");
    }
    let level = p.entity().level(host)?;
    if level.dimension() != mod_api::DimensionKey::OVERWORLD {
        return Some("overworld");
    }
    if crate::realidade::alterada() {
        return Some("realidade_alterada");
    }
    let centro = p.entity().position(host)?;
    let mut m = Marcador { dono: p, level, centro, quadros: Vec::new(), blocos: Vec::new(), mortos: Vec::new(), nascidos: Vec::new() };
    gravar_quadro(host, &mut m);
    servidor().marcadores.insert(p.uuid(), m);
    enviar(host, p, 1, 0, 0.0);
    registro!("[Hand of God] VOLTA marcador em ({:.0}, {:.0}, {:.0})", centro[0], centro[1], centro[2]);
    None
}

fn gravar_quadro(host: &dyn ServerHost, m: &mut Marcador) {
    let e = m.dono.entity();
    let tick = m.level.game_time(host).unwrap_or(0);
    let pos = e.position(host).unwrap_or(m.centro);
    let r = e.rotation(host).unwrap_or([0.0, 0.0]);
    let saude = host.living(e).and_then(|l| l.health(host)).unwrap_or(20.0);
    let dia = m.level.day_time(host).unwrap_or(0);
    m.quadros.push(Quadro { tick, pos, rot: r, dia, saude });
}

fn dentro(m: &Marcador, p: V3) -> bool {
    dist(p, m.centro) <= RAIO
}

/// `Volta.rebobinar`.
fn rebobinar(host: &mut dyn ServerHost, p: PlayerRef) -> Option<&'static str> {
    let Some(m) = servidor().marcadores.remove(&p.uuid()) else { return Some("sem_marcador") };
    let n = m.quadros.len();
    let _ = p.entity().set_no_gravity(host, true);
    registro!(
        "[Hand of God] VOLTA rebobinando {} ticks, {} blocos, {} mortos, {} nascidos",
        n,
        m.blocos.len(),
        m.mortos.len(),
        m.nascidos.len()
    );
    servidor().rebobinando.insert(p.uuid(), Rebobinar { m, cursor: n.saturating_sub(1) });
    enviar(host, p, 2, n as i32, 0.0);
    None
}

/// `Volta.aoMorrer`: com o marcador ativo, a morte do dono vira o rebobinar.
pub fn ao_morrer(host: &mut dyn ServerHost, entidade: u32, kind: &str) -> bool {
    let Some(e) = host.entity(entidade) else { return false };
    if AO_MORRER
        && let Some(p) = host.living(e).and_then(|l| l.player(host))
        && servidor().marcadores.contains_key(&p.uuid())
    {
        let _ = host.living(e).map(|l| l.set_health(host, 1.0));
        let _ = rebobinar(host, p);
        return true;
    }
    if servidor().rebobinando.values().any(|r| r.m.dono.entity() == e) {
        let _ = host.living(e).map(|l| l.set_health(host, 1.0));
        return true;
    }
    // Um mob que morre dentro de uma bolha gravada.
    if host.living(e).and_then(|l| l.player(host)).is_none() && !servidor().marcadores.is_empty() {
        let pos = e.position(host).unwrap_or([0.0; 3]);
        let level = e.level(host);
        let nbt = e.nbt(host);
        let mut s = servidor();
        for m in s.marcadores.values_mut() {
            if Some(m.level) == level && dentro(m, pos) {
                let tick = m.level.game_time(host).unwrap_or(0);
                m.mortos.push(Morto { tick, kind: kind.to_string(), pos, nbt: nbt.clone() });
            }
        }
    }
    false
}

/// `Marcador.nasceu`: o que nasce dentro da bolha some ao rebobinar até antes dele.
pub fn nasceu(host: &dyn ServerHost, e: EntityRef, pos: V3, de_disco: bool) {
    if de_disco || servidor().mexendo {
        return;
    }
    let level = e.level(host);
    let mut s = servidor();
    if s.marcadores.is_empty() {
        return;
    }
    for m in s.marcadores.values_mut() {
        if Some(m.level) == level && dentro(m, pos) && m.dono.entity() != e {
            let tick = m.level.game_time(host).unwrap_or(0);
            m.nascidos.push((tick, e));
        }
    }
}

/// O hook `block_changed` (só a fila; o tick filtra pela bolha).
pub fn bloco(pos: [i32; 3], antigo: BlockState) {
    let mut s = servidor();
    if s.mexendo || s.marcadores.is_empty() {
        return;
    }
    if s.fila.len() < 200_000 {
        s.fila.push((pos, antigo));
    }
}

/// `Volta.aoTick` e `Gravador`.
pub fn tick(host: &mut dyn ServerHost) {
    // A gravação.
    let fila = std::mem::take(&mut servidor().fila);
    let donos: Vec<u128> = servidor().marcadores.keys().copied().collect();
    for k in donos {
        let Some(mut m) = servidor().marcadores.remove(&k) else { continue };
        let vivo = m.dono.entity().is_alive(host).unwrap_or(false) && m.dono.entity().level(host) == Some(m.level);
        if !vivo {
            registro!("[Hand of God] VOLTA marcador descartado (jogador saiu do mundo)");
            enviar(host, m.dono, 0, 0, 0.0);
            continue;
        }
        let tick = m.level.game_time(host).unwrap_or(0);
        for (pos, antigo) in &fila {
            let c = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
            if m.blocos.len() < LIMITE_BLOCOS && dentro(&m, c) && m.level.dimension() == mod_api::DimensionKey::OVERWORLD {
                m.blocos.push((tick, *pos, *antigo));
            }
        }
        gravar_quadro(host, &mut m);
        // A janela: depois de `SEGUNDOS`, o marcador anda junto.
        let max = (SEGUNDOS * 20.0) as usize;
        if m.quadros.len() > max {
            let corte = m.quadros.len() - max;
            m.quadros.drain(..corte);
            let t0 = m.quadros[0].tick;
            m.blocos.retain(|b| b.0 >= t0);
            m.mortos.retain(|b| b.tick >= t0);
            m.nascidos.retain(|b| b.0 >= t0);
        }
        servidor().marcadores.insert(k, m);
    }
    // O rebobinar.
    let donos: Vec<u128> = servidor().rebobinando.keys().copied().collect();
    for k in donos {
        let Some(mut r) = servidor().rebobinando.remove(&k) else { continue };
        if passo(host, &mut r) {
            servidor().rebobinando.insert(k, r);
        }
    }
}

/// Um tick do rebobinar: o cursor volta `VELOCIDADE` quadros. Falso quando terminou.
fn passo(host: &mut dyn ServerHost, r: &mut Rebobinar) -> bool {
    let p = r.m.dono;
    if !p.entity().is_alive(host).unwrap_or(false) {
        return false;
    }
    let alvo = r.cursor.saturating_sub(VELOCIDADE);
    let t = r.m.quadros[alvo].tick;
    servidor().mexendo = true;
    // Os blocos, do mais novo para o mais velho.
    let mut feitos = 0;
    while let Some(b) = r.m.blocos.last() {
        if b.0 <= t || feitos >= BLOCOS_POR_TICK {
            break;
        }
        let (_, pos, antigo) = r.m.blocos.pop().expect("bloco");
        let _ = r.m.level.set_block(host, pos, antigo, mod_api::BlockUpdateFlags::CLIENTS);
        feitos += 1;
    }
    let atrasado = r.m.blocos.last().is_some_and(|b| b.0 > t);
    // Os que nasceram depois somem; os que morreram depois voltam.
    while r.m.nascidos.last().is_some_and(|n| n.0 > t) {
        let (_, e) = r.m.nascidos.pop().expect("nascido");
        if e.is_alive(host).unwrap_or(false) || host.living(e).is_none() {
            let _ = e.discard(host);
        }
    }
    while r.m.mortos.last().is_some_and(|m| m.tick > t) {
        let m = r.m.mortos.pop().expect("morto");
        reviver(host, r.m.level, m);
    }
    servidor().mexendo = false;
    if atrasado {
        // Blocos demais neste tick: o cursor espera.
        return true;
    }
    r.cursor = alvo;
    let q = &r.m.quadros[alvo];
    let _ = p.entity().teleport_to(host, q.pos, Some(q.rot));
    let _ = p.entity().set_velocity(host, [0.0; 3]);
    let _ = p.entity().reset_fall_distance(host);
    let _ = r.m.level.set_clock_time(host, q.dia);
    enviar(host, p, 2, alvo as i32, q.dia as f64);
    if alvo == 0 {
        let saude = q.saude;
        let _ = host.living(p.entity()).map(|l| l.set_health(host, saude.max(1.0)));
        let _ = p.entity().set_no_gravity(host, false);
        enviar(host, p, 3, 0, 0.0);
        registro!("[Hand of God] VOLTA terminou");
        return false;
    }
    true
}

/// O mob volta no lugar e com os dados de quando morreu.
fn reviver(host: &mut dyn ServerHost, level: LevelRef, m: Morto) {
    let Some(e) = level.spawn_mob(host, &m.kind, m.pos, mod_api::SpawnReason::Command) else { return };
    if let Some(mut nbt) = m.nbt {
        nbt.retain(|k, _| {
            let k = k.to_string_lossy();
            !matches!(k.as_str(), "Health" | "DeathTime" | "HurtTime" | "UUID" | "Fire" | "Motion")
        });
        let _ = e.merge_nbt(host, nbt);
    }
    if let Some(l) = host.living(e) {
        let max = l.max_health(host).unwrap_or(20.0);
        let _ = l.set_health(host, max);
    }
}

pub fn parar() {
    *servidor() = Servidor::default();
}

/// O jogador saiu: o marcador dele vai embora.
pub fn soltar(host: &mut dyn ServerHost, p: PlayerRef) {
    let mut s = servidor();
    s.marcadores.remove(&p.uuid());
    if s.rebobinando.remove(&p.uuid()).is_some() {
        drop(s);
        let _ = p.entity().set_no_gravity(host, false);
    }
}

// ---- O cliente (`TempoCliente.estado` e `SonsTempo`) ------------------------------------------

#[derive(Default)]
struct Cliente {
    estado: u8,
    /// Quando o marcador foi posto (para contar os segundos gravados) e o cursor da volta.
    marcado: Option<std::time::Instant>,
    cursor: i32,
    limite: i32,
    sepia: f32,
    quadro: Option<std::time::Instant>,
    som: Option<mod_api::SoundRef>,
}

static CLIENTE: LazyLock<Mutex<Cliente>> = LazyLock::new(|| Mutex::new(Cliente::default()));

fn cliente() -> std::sync::MutexGuard<'static, Cliente> {
    CLIENTE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `Rede.VoltaEstado`: 0 nada, 1 gravando, 2 voltando, 3 terminou.
pub fn estado(host: &mut dyn ClientHost, m: VoltaEstado) {
    let antes = {
        let mut c = cliente();
        if m.estado == 1 && c.estado != 1 {
            c.marcado = Some(std::time::Instant::now());
        }
        if m.estado == 2 {
            c.cursor = m.gravados;
        }
        if m.limite > 0 {
            c.limite = m.limite;
        }
        std::mem::replace(&mut c.estado, m.estado)
    };
    if m.estado == 2 && m.dia > 0.0 {
        let real = host.camera().and_then(|c| host.level(&c.dimension)).and_then(|l| l.day_time(host));
        if let Some(real) = real {
            crate::ceu::definir_deslocamento_tempo(m.dia as i64 - real);
        }
    }
    if antes == m.estado {
        return;
    }
    let tocar = |host: &mut dyn ClientHost, nome: &str| {
        let mut s = SoundPlay::ui(nome).with_volume(0.9);
        s.source = SoundSource::Players;
        let _ = host.play_local_sound(&s, 0);
    };
    match m.estado {
        1 => tocar(host, "hand_of_god:tempo_marcar"),
        2 => {
            tocar(host, "hand_of_god:tempo_volta_inicio");
            let mut s = SoundPlay::ui("hand_of_god:tempo_volta").with_volume(0.8);
            s.source = SoundSource::Players;
            s.looping = true;
            cliente().som = host.play_local_sound(&s, 0);
        }
        3 | 0 => {
            if m.estado == 3 {
                tocar(host, "hand_of_god:tempo_volta_fim");
            }
            if let Some(s) = cliente().som.take() {
                s.fade(host, 0.0, 6);
            }
            crate::ceu::definir_deslocamento_tempo(0);
        }
        _ => {}
    }
}

/// A força da sépia na tela (`TempoCliente.sepia`), suave.
pub fn sepia() -> f32 {
    let mut c = cliente();
    let agora = std::time::Instant::now();
    let dt = c.quadro.map_or(0.0, |q| (agora - q).as_secs_f32().min(0.1));
    c.quadro = Some(agora);
    let alvo = if c.estado == 2 { 1.0 } else { 0.0 };
    let k = if c.estado == 2 { 3.0 } else { 1.8 };
    c.sepia += (alvo - c.sepia) * (dt * k).min(1.0);
    if c.sepia < 0.002 {
        c.sepia = 0.0;
    }
    c.sepia
}

pub fn limpar(host: &mut dyn ClientHost) {
    let s = {
        let mut c = cliente();
        c.estado = 0;
        c.sepia = 0.0;
        c.som.take()
    };
    if let Some(s) = s {
        s.stop(host);
    }
}

/// `TempoCliente.hud`: a linha do marcador (segundos gravados e o que falta) ou da volta.
pub fn texto_hud() -> Option<(&'static str, Vec<f32>)> {
    let c = cliente();
    match c.estado {
        1 => {
            let gravados = c.marcado.map_or(0, |m| (m.elapsed().as_secs_f32() * 20.0) as i32);
            let limite = if c.limite > 0 { c.limite } else { (SEGUNDOS * 20.0) as i32 };
            let gs = gravados.min(limite.max(gravados)) as f32 / 20.0;
            let rs = (limite - gravados).max(0) as f32 / 20.0;
            if rs > 0.05 { Some(("hud.hand_of_god.marcador", vec![gs, rs])) } else { Some(("hud.hand_of_god.marcador_janela", vec![(gs).min(limite as f32 / 20.0)])) }
        }
        2 => Some(("hud.hand_of_god.voltando", vec![c.cursor.max(0) as f32 / VELOCIDADE as f32 / 20.0])),
        _ => None,
    }
}
