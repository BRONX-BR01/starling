//! A Manipulação Temporal, acelerar (`tempo/Acelerar.java`, `TempoCliente` e `SonsTempo`):
//! segurando H o dia passa rápido (curva quíntica até `SEGUNDOS_POR_DIA` por dia), o
//! `randomTickSpeed` sobe junto (as plantas crescem) e o fogo para; soltando, desacelera.
//!
//! O céu do cliente segue o horário do servidor por um pacote a cada tick (`TempoCeu`), suave
//! entre os pacotes, pelo mixin `horario` (`HorarioRender.substitutoTempo`).
use crate::comum::*;
use crate::rede::{self, TempoCeu};
use mod_api::{ClientHost, GameRuleValue, LevelRef, PlayerRef, ServerHost, SoundPlay, SoundSource, Text};
use std::collections::HashSet;
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

/// `Config.TEMPO_*` (os valores padrão do jar).
const SEGUNDOS_POR_DIA: f64 = 1.5;
const ACELERACAO: f64 = 1.5;
const DESACELERACAO: f64 = 1.5;
const TETO_RANDOM_TICK: i64 = 900;
const FOGO: bool = false;
const FOV_AUMENTO: f32 = 0.06;

#[derive(Default)]
struct Servidor {
    segurando: HashSet<u128>,
    jogadores: Vec<PlayerRef>,
    level: Option<LevelRef>,
    fracao: f64,
    inicio_fase: f64,
    progresso: f64,
    resto: f64,
    prometida: f64,
    subindo: bool,
    ativo: bool,
    jogador: i32,
    /// O `randomTickSpeed` e o `doFireTick` de antes (`TempoDados`).
    original: Option<(i32, bool)>,
}

static SERVIDOR: LazyLock<Mutex<Servidor>> = LazyLock::new(|| Mutex::new(Servidor { progresso: 1.0, jogador: -1, ..Default::default() }));

fn servidor() -> std::sync::MutexGuard<'static, Servidor> {
    SERVIDOR.lock().unwrap_or_else(|e| e.into_inner())
}

fn extra_max() -> f64 {
    (24000.0 / (SEGUNDOS_POR_DIA * 20.0) - 1.0).max(0.0)
}

fn passo_fase(segura: bool) -> f64 {
    0.05 / if segura { ACELERACAO } else { DESACELERACAO }
}

fn quintica(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (u * (u * 6.0 - 15.0) + 10.0)
}

fn fracao_em(s: &Servidor, segura: bool, u: f64) -> f64 {
    if segura {
        s.inicio_fase + (1.0 - s.inicio_fase) * quintica(u)
    } else if u >= 1.0 {
        0.0
    } else {
        s.inicio_fase * (1.0 - quintica(u))
    }
}

fn eh_overworld(host: &dyn ServerHost, level: LevelRef) -> bool {
    let _ = host;
    level.dimension() == mod_api::DimensionKey::OVERWORLD
}

/// `Acelerar.motivoRecusa`.
fn motivo_recusa(host: &dyn ServerHost, p: PlayerRef) -> Option<&'static str> {
    if !crate::progressao::liberado(host, p, Poder::Temporal) || !crate::servidor::escolheu(p, Poder::Temporal) {
        return Some("desligado");
    }
    let level = p.entity().level(host)?;
    if !eh_overworld(host, level) {
        return Some("overworld");
    }
    if crate::servidor::sol_fora_em(level) {
        return Some("corpo_fora");
    }
    if crate::lenta::algum_ativo() {
        return Some("supervelocidade_ativa");
    }
    if crate::volta::rebobinando_algum() {
        return Some("tempo_voltando");
    }
    None
}

/// `Rede.TempoTecla`: 0 segurou H, 1 soltou, 2 a tecla G (marcador / rebobinar).
pub fn tecla(host: &mut dyn ServerHost, p: PlayerRef, acao: u8) {
    match acao {
        0 => {
            if let Some(m) = motivo_recusa(host, p) {
                let texto = Text::translate(
                    "hand_of_god.recusa",
                    vec![Text::translate("poder.hand_of_god.temporal", vec![]), Text::translate(format!("hand_of_god.motivo.{m}"), vec![])],
                );
                let _ = p.action_bar(host, texto);
                return;
            }
            let level = p.entity().level(host);
            let mut s = servidor();
            s.segurando.insert(p.uuid());
            if !s.jogadores.contains(&p) {
                s.jogadores.push(p);
            }
            s.jogador = p.entity().id() as i32;
            if s.level.is_none() {
                s.level = level;
            }
        }
        1 => {
            servidor().segurando.remove(&p.uuid());
        }
        _ => crate::volta::tecla(host, p),
    }
}

/// `Acelerar.aoTick`.
pub fn tick(host: &mut dyn ServerHost) {
    let Some(ow) = servidor().level else { return };
    // Quem saiu, morreu ou mudou de mundo para de segurar.
    let jogadores = servidor().jogadores.clone();
    for p in jogadores {
        let fora = !p.entity().is_alive(host).unwrap_or(false) || p.entity().level(host) != Some(ow);
        if fora {
            let mut s = servidor();
            s.segurando.remove(&p.uuid());
            s.jogadores.retain(|q| *q != p);
        }
    }
    let mut segura = !servidor().segurando.is_empty();
    if segura && (crate::servidor::sol_fora_em(ow) || crate::volta::rebobinando_algum()) {
        servidor().segurando.clear();
        segura = false;
    }
    let (fracao, proxima, depois, comecar, terminar) = {
        let mut s = servidor();
        if segura != s.subindo && (segura || s.fracao > 0.0) {
            s.subindo = segura;
            s.inicio_fase = if s.ativo { s.prometida } else { s.fracao };
            s.progresso = 0.0;
        }
        if segura || s.fracao > 0.0 {
            s.progresso = (s.progresso + passo_fase(segura)).min(1.0);
            s.fracao = fracao_em(&s, segura, s.progresso);
        }
        let proxima = fracao_em(&s, segura, (s.progresso + passo_fase(segura)).min(1.0));
        let depois = fracao_em(&s, segura, (s.progresso + 2.0 * passo_fase(segura)).min(1.0));
        s.prometida = proxima;
        let terminar = s.fracao <= 0.0 && s.ativo;
        let comecar = s.fracao > 0.0 && !s.ativo;
        (s.fracao, proxima, depois, comecar, terminar)
    };
    if terminar {
        fim(host, ow);
        return;
    }
    if fracao <= 0.0 {
        return;
    }
    if comecar {
        inicio(host, ow);
    }
    let v_max = extra_max();
    let v = v_max * fracao;
    let passo = {
        let mut s = servidor();
        s.resto += v;
        let p = s.resto.floor();
        s.resto -= p;
        p as i64
    };
    let dia = ow.day_time(host).unwrap_or(0);
    let _ = ow.set_clock_time(host, dia + passo);
    let base = servidor().original.map_or(3, |o| o.0) as i64;
    let rts = TETO_RANDOM_TICK.min(base.max((base as f64 * (1.0 + v)).round() as i64)) as i32;
    if ow.game_rule(host, "randomTickSpeed").ok().flatten() != Some(GameRuleValue::Int(rts)) {
        let _ = ow.set_game_rule(host, "randomTickSpeed", GameRuleValue::Int(rts));
    }
    let (resto, jogador) = {
        let s = servidor();
        (s.resto, s.jogador)
    };
    let msg = TempoCeu {
        dia: (dia + passo) as f64 + resto,
        por_tick: (1.0 + v_max * proxima) as f32,
        variacao: (v_max * (depois - proxima)) as f32,
        fracao: fracao as f32,
        pico: (1.0 + v_max) as f32,
        jogador,
    };
    enviar(host, ow, &msg);
}

fn enviar(host: &mut dyn ServerHost, ow: LevelRef, msg: &TempoCeu) {
    let mut alvos = Vec::new();
    let _ = ow.visit_online_players(host, &mut |p| {
        alvos.push(p);
        std::ops::ControlFlow::Continue(())
    });
    if let Some(c) = rede::canais() {
        for p in alvos {
            let _ = c.tempo_ceu.send(host, p, msg);
        }
    }
}

/// `Acelerar.comecar`: guarda as regras do mundo e desliga o fogo.
fn inicio(host: &mut dyn ServerHost, ow: LevelRef) {
    let rts = match ow.game_rule(host, "randomTickSpeed") {
        Ok(Some(GameRuleValue::Int(i))) => i,
        _ => 3,
    };
    let fogo = !matches!(ow.game_rule(host, "doFireTick"), Ok(Some(GameRuleValue::Bool(false))));
    {
        let mut s = servidor();
        s.ativo = true;
        if s.original.is_none() {
            s.original = Some((rts, fogo));
        }
    }
    if !FOGO {
        let _ = ow.set_game_rule(host, "doFireTick", GameRuleValue::Bool(false));
    }
    registro!("[Hand of God] TEMPO acelerando: randomTickSpeed original {rts}, doFireTick original {fogo}");
}

/// `Acelerar.terminar` e `restaurar`.
fn fim(host: &mut dyn ServerHost, ow: LevelRef) {
    restaurar(host, ow);
    let jogador = {
        let mut s = servidor();
        s.ativo = false;
        s.resto = 0.0;
        s.jogador
    };
    let dia = ow.day_time(host).unwrap_or(0);
    let msg = TempoCeu { dia: dia as f64, por_tick: 1.0, variacao: 0.0, fracao: 0.0, pico: (1.0 + extra_max()) as f32, jogador };
    enviar(host, ow, &msg);
}

fn restaurar(host: &mut dyn ServerHost, ow: LevelRef) {
    let Some((rts, fogo)) = servidor().original.take() else { return };
    let _ = ow.set_game_rule(host, "randomTickSpeed", GameRuleValue::Int(rts));
    let _ = ow.set_game_rule(host, "doFireTick", GameRuleValue::Bool(fogo));
    registro!("[Hand of God] TEMPO restaurado: randomTickSpeed {rts}, doFireTick {fogo}");
}

pub fn ativo() -> bool {
    servidor().ativo
}

/// `Acelerar.aoParar`.
pub fn parar(host: &mut dyn ServerHost) {
    let ow = servidor().level;
    if let Some(ow) = ow {
        restaurar(host, ow);
    }
    *servidor() = Servidor { progresso: 1.0, jogador: -1, ..Default::default() };
}

// ---- O cliente (`TempoCliente` e `SonsTempo`) --------------------------------------------------

struct Cliente {
    enviado: bool,
    pkt_dia: f64,
    pkt_por_tick: f32,
    pkt_variacao: f32,
    pkt_fracao: f32,
    pkt_pico: f32,
    pkt: Option<Instant>,
    ceu_ativo: bool,
    ceu_fim: Option<Instant>,
    mostrado: f64,
    mostrado_antes: f64,
    ritmo: f64,
    quadro: Option<Instant>,
    fracao_suave: f32,
    velocidade: f32,
    som: Option<mod_api::SoundRef>,
    /// O relógio no chão (`TempoCliente.relogio`), quem acelera e onde estão os pés dele.
    relogio: f32,
    jogador: i32,
    pes: Option<V3>,
    eu: Option<V3>,
    ritmo_sinal: f32,
}

static CLIENTE: LazyLock<Mutex<Cliente>> = LazyLock::new(|| {
    Mutex::new(Cliente {
        enviado: false,
        pkt_dia: 0.0,
        pkt_por_tick: 1.0,
        pkt_variacao: 0.0,
        pkt_fracao: 0.0,
        pkt_pico: 1.0,
        pkt: None,
        ceu_ativo: false,
        ceu_fim: None,
        mostrado: f64::NAN,
        mostrado_antes: f64::NAN,
        ritmo: 1.0,
        quadro: None,
        fracao_suave: 0.0,
        velocidade: 0.0,
        som: None,
        relogio: 0.0,
        jogador: -1,
        pes: None,
        eu: None,
        ritmo_sinal: 1.0,
    })
});

fn cliente() -> std::sync::MutexGuard<'static, Cliente> {
    CLIENTE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `Rede.TempoCeu`.
pub fn ceu(m: TempoCeu) {
    let mut c = cliente();
    let agora = Instant::now();
    c.pkt_dia = m.dia;
    c.pkt_por_tick = m.por_tick;
    c.pkt_variacao = m.variacao;
    c.pkt_fracao = m.fracao;
    if m.pico > 1.0 {
        c.pkt_pico = m.pico;
    }
    c.pkt = Some(agora);
    c.jogador = m.jogador;
    if !c.ceu_ativo {
        c.ceu_ativo = true;
        c.mostrado = m.dia;
    }
    c.ceu_fim = if m.fracao <= 0.0 { Some(agora) } else { None };
}

/// `TempoCliente.aoTick`: a tecla H (segurar) e a G.
pub fn tick_cliente(host: &mut dyn ClientHost, acelerar: bool, voltar_apertou: bool) {
    let mudou = {
        let mut c = cliente();
        let m = acelerar != c.enviado;
        c.enviado = acelerar;
        m
    };
    if let Some(canais) = rede::canais() {
        if mudou {
            let _ = canais.tempo_tecla.send(host, &rede::TempoTecla { acao: if acelerar { 0 } else { 1 } });
        }
        if voltar_apertou {
            let _ = canais.tempo_tecla.send(host, &rede::TempoTecla { acao: 2 });
        }
    }
    // `SonsTempo.aoTick`: o laço que sobe de tom com a velocidade.
    let (curva, som) = {
        let c = cliente();
        (c.fracao_suave, c.som)
    };
    if curva > 0.01 && som.is_none() {
        let mut s = SoundPlay::ui("hand_of_god:tempo_acelera").with_volume(0.01).with_pitch(0.75 + 0.85 * curva);
        s.source = SoundSource::Players;
        s.looping = true;
        cliente().som = host.play_local_sound(&s, 0);
    }
    if let Some(s) = som {
        if curva <= 0.01 {
            s.fade(host, 0.0, 4);
            cliente().som = None;
        } else {
            s.fade(host, 0.85 * curva.powf(0.8), 2);
            s.set_pitch(host, 0.75 + 0.85 * curva);
        }
    }
}

fn seguir(atual: f64, alvo: f64, por_segundo: f64, dt: f64, salto: f64) -> f64 {
    let erro = alvo - atual;
    if atual.is_nan() || erro.abs() > salto {
        return alvo;
    }
    atual + (por_segundo + 2.5 * erro) * dt
}

/// `TempoCliente.aoQuadro`: o horário mostrado segue o do servidor, suave.
pub fn quadro(host: &dyn ClientHost) {
    let mut c = cliente();
    let agora = Instant::now();
    let dt = c.quadro.map_or(0.0, |q| (agora - q).as_secs_f64().min(0.1));
    c.quadro = Some(agora);
    if c.ceu_ativo
        && let Some(pkt) = c.pkt
    {
        let el = ((agora - pkt).as_secs_f64() / 0.05).clamp(0.0, 3.0);
        let alvo = c.pkt_dia + c.pkt_por_tick as f64 * el + c.pkt_variacao as f64 * (el * el - el) * 0.5;
        let por_tick = (c.pkt_por_tick as f64 + c.pkt_variacao as f64 * (el - 0.5)).max(0.0);
        let novo = seguir(c.mostrado, alvo, por_tick * 20.0, dt, 6000f64.max(c.pkt_por_tick as f64 * 10.0));
        c.mostrado = if c.mostrado.is_nan() { novo } else { (c.mostrado + por_tick * 20.0 * dt * 0.5).max(novo) };
        if c.ceu_fim.is_some_and(|f| f.elapsed().as_secs_f32() > 1.0) {
            c.ceu_ativo = false;
            c.ceu_fim = None;
        }
    }
    if !c.ceu_ativo && !c.mostrado.is_nan() {
        c.mostrado = f64::NAN;
        c.mostrado_antes = f64::NAN;
        crate::ceu::definir_deslocamento_tempo(0);
    }
    let mut alvo_ritmo = 1.0;
    if !c.mostrado.is_nan() && !c.mostrado_antes.is_nan() && dt > 0.0 {
        alvo_ritmo = (c.mostrado - c.mostrado_antes) / (dt * 20.0);
    }
    c.mostrado_antes = c.mostrado;
    c.ritmo += (alvo_ritmo - c.ritmo) * (dt * 8.0).min(1.0);
    c.velocidade = ((c.ritmo.abs() - 1.0) / (c.pkt_pico as f64 - 1.0).max(1.0)).clamp(0.0, 1.0) as f32;
    let alvo_fracao = if c.ceu_ativo { c.pkt_fracao } else { 0.0 };
    c.fracao_suave += (alvo_fracao - c.fracao_suave) * (dt * 12.0).min(1.0) as f32;
    if c.fracao_suave < 5.0e-4 {
        c.fracao_suave = 0.0;
    }
    // O relógio no chão segue a curva de quem acelera.
    let alvo_rel = if c.ceu_ativo { c.pkt_fracao } else { 0.0 };
    c.relogio += (alvo_rel - c.relogio) * (dt as f32 * 6.0).min(1.0);
    if c.relogio < 0.003 {
        c.relogio = 0.0;
    }
    c.ritmo_sinal = if c.ritmo < 0.0 { -1.0 } else { 1.0 };
    c.pes = if c.jogador >= 0 { host.entity(c.jogador as u32).and_then(|e| e.position(host)) } else { None };
    c.eu = host.camera_entity().and_then(|e| e.position(host));
    // O mixin `horario` soma a diferença ao horário do cliente.
    if !c.mostrado.is_nan() {
        let real = host.camera().and_then(|cam| host.level(&cam.dimension)).and_then(|l| l.day_time(host));
        if let Some(real) = real {
            crate::ceu::definir_deslocamento_tempo(c.mostrado.floor() as i64 - real);
        }
    }
}

/// `TempoCliente.capturar`: os uniformes Tempo1..4 da tela (relógio, rastro do céu, sépia e
/// ondas da volta, câmera lenta).
pub fn uniformes(cam: V3, sepia: f32, lenta: f32) -> [[f32; 4]; 4] {
    let c = cliente();
    let mut t1 = [0.0f32; 4];
    if c.relogio > 0.003
        && let Some(p) = c.pes
    {
        t1 = [(p[0] - cam[0]) as f32, (p[1] + 0.02 - cam[1]) as f32, (p[2] - cam[2]) as f32, c.relogio * 0.6];
    }
    let omega_pico = c.pkt_pico as f64 / 24000.0 * std::f64::consts::TAU * 20.0;
    let ang_pico = (omega_pico * 0.06).clamp(6f64.to_radians(), 12f64.to_radians());
    let ang = ang_pico * c.velocidade as f64 * c.ritmo_sinal as f64;
    let t2 = [0.0, 0.0, 1.0, ang as f32];
    let dia = if c.mostrado.is_nan() { 6000.0 } else { c.mostrado };
    let ponteiro = ((dia / 24000.0).rem_euclid(1.0) * std::f64::consts::TAU - std::f64::consts::PI) as f32;
    let t3 = [sepia, sepia, ponteiro, crate::efeitos::tempo() as f32];
    let t4 = match c.eu {
        Some(p) => [(p[0] - cam[0]) as f32, (p[1] - cam[1]) as f32, (p[2] - cam[2]) as f32, lenta],
        None => [0.0, 0.0, 0.0, lenta],
    };
    [t1, t2, t3, t4]
}

/// `TempoCliente.fov`: o campo de visão abre um pouco com a velocidade.
pub fn fov(graus: &mut f32) {
    let v = cliente().velocidade;
    if v > 0.0 {
        *graus *= 1.0 + FOV_AUMENTO * v;
    }
}

pub fn limpar(host: &mut dyn ClientHost) {
    let som = {
        let mut c = cliente();
        c.ceu_ativo = false;
        c.mostrado = f64::NAN;
        c.fracao_suave = 0.0;
        c.velocidade = 0.0;
        c.enviado = false;
        c.som.take()
    };
    if let Some(s) = som {
        s.stop(host);
    }
    crate::ceu::definir_deslocamento_tempo(0);
}
