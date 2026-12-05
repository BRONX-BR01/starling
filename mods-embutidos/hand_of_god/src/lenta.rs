//! Supervelocidade (`tempo/CameraLenta.java` e `CameraLentaCliente`): a tecla liga e desliga uma
//! bolha em volta do jogador onde o mundo anda cinco vezes mais devagar. O servidor só deixa os
//! mobs da bolha darem um tick a cada cinco (o relógio de `velocidade`, que sobe e desce em rampa),
//! o cliente faz o mesmo com as entidades que ele simula, e a tela fica azulada e com vinheta.
use crate::comum::*;
use crate::rede::{self, LentaEstado};
use mod_api::{ClientHost, PlayerRef, ServerHost};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.LENTA_*` (os valores padrão do jar).
const DURACAO: f64 = 120.0;
const RECARGA: f64 = 10.0;
const VELOCIDADE: f64 = 0.2;
const RAIO: f64 = 64.0;
/// `CameraLenta.RAMPA`: ticks para entrar e sair da lentidão.
const RAMPA: f64 = 4.0;

#[derive(Clone, Copy)]
struct Uso {
    ativo: bool,
    saindo: bool,
    inicio: i64,
    recarga_ate: i64,
    jogador: u32,
    dimensao_ok: bool,
}

struct Servidor {
    usos: HashMap<u128, (PlayerRef, Uso)>,
    algum: bool,
    velocidade: f64,
    relogio: i64,
    tick_lento: bool,
}

static SERVIDOR: LazyLock<Mutex<Servidor>> =
    LazyLock::new(|| Mutex::new(Servidor { usos: HashMap::new(), algum: false, velocidade: 1.0, relogio: 0, tick_lento: false }));

fn servidor() -> std::sync::MutexGuard<'static, Servidor> {
    SERVIDOR.lock().unwrap_or_else(|e| e.into_inner())
}

fn recusar(host: &mut dyn ServerHost, p: PlayerRef, motivo: &str) {
    let texto = mod_api::Text::translate(
        "hand_of_god.recusa",
        vec![mod_api::Text::translate("poder.hand_of_god.supervelocidade", vec![]), mod_api::Text::literal(motivo)],
    );
    let _ = p.action_bar(host, texto);
}

/// `CameraLenta.tecla`: liga, ou desliga se já estiver ligada.
pub fn pedido(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(level) = p.entity().level(host) else { return };
    let agora = level.game_time(host).unwrap_or(0);
    let atual = servidor().usos.get(&p.uuid()).map(|u| u.1);
    if atual.is_some_and(|u| u.ativo) {
        desligar(host, p, agora);
        return;
    }
    let motivo = if !crate::progressao::liberado(host, p, Poder::Supervelocidade) || !crate::servidor::escolheu(p, Poder::Supervelocidade) {
        Some("desligado".to_string())
    } else if !p.entity().is_alive(host).unwrap_or(false) || p.is_spectator(host).unwrap_or(false) {
        Some("jogador indisponível".to_string())
    } else if let Some(u) = atual
        && agora < u.recarga_ate
    {
        Some(format!("recarregando ({:.1} s)", (u.recarga_ate - agora) as f64 / 20.0).replace('.', ","))
    } else if crate::servidor::sol_fora_em(level) {
        Some("um corpo celeste está fora do céu".to_string())
    } else if crate::tempo::ativo() {
        Some("o tempo está acelerado".to_string())
    } else {
        None
    };
    if let Some(m) = motivo {
        recusar(host, p, &m);
        return;
    }
    let mut s = servidor();
    s.algum = true;
    s.usos.insert(
        p.uuid(),
        (p, Uso { ativo: true, saindo: false, inicio: agora, recarga_ate: 0, jogador: p.entity().id(), dimensao_ok: true }),
    );
}

fn desligar(_host: &mut dyn ServerHost, p: PlayerRef, agora: i64) {
    let mut s = servidor();
    let Some((_, u)) = s.usos.get_mut(&p.uuid()) else { return };
    if !u.ativo {
        return;
    }
    u.ativo = false;
    u.saindo = true;
    u.recarga_ate = agora + (RECARGA * 20.0).round() as i64;
}

/// `CameraLenta.aoTick`: a rampa da velocidade, o relógio dos ticks lentos, a duração máxima e o
/// estado mandado a cada jogador.
pub fn tick(host: &mut dyn ServerHost) {
    let usos: Vec<(u128, PlayerRef, Uso)> = {
        let s = servidor();
        if !s.algum {
            return;
        }
        s.usos.iter().map(|(k, (p, u))| (*k, *p, *u)).collect()
    };
    for (_, p, u) in &usos {
        let Some(level) = p.entity().level(host) else { continue };
        let agora = level.game_time(host).unwrap_or(0);
        let vivo = p.entity().is_alive(host).unwrap_or(false);
        if u.ativo && (!vivo || agora - u.inicio >= (DURACAO * 20.0).round() as i64) {
            desligar(host, *p, agora);
        }
    }
    let (ativo, velocidade) = {
        let mut s = servidor();
        let ativo = s.usos.values().any(|u| u.1.ativo);
        let alvo = if ativo { VELOCIDADE } else { 1.0 };
        let passo = (1.0 - VELOCIDADE) / RAMPA;
        s.velocidade = if alvo < s.velocidade { (s.velocidade - passo).max(alvo) } else { (s.velocidade + passo).min(alvo) };
        let antes = s.relogio;
        s.relogio += (s.velocidade * 1000.0).round() as i64;
        s.tick_lento = s.relogio / 1000 != antes / 1000;
        if !ativo && s.velocidade >= 0.999 {
            s.algum = false;
            s.velocidade = 1.0;
            s.tick_lento = false;
            for (_, u) in s.usos.values_mut() {
                u.saindo = false;
            }
        }
        (ativo, s.velocidade)
    };
    // O estado de cada jogador (`Rede.LentaEstado`).
    let (centros, tick_lento, usos_atuais) = {
        let s = servidor();
        let c: Vec<i32> = if s.algum { s.usos.values().filter(|u| u.1.ativo || u.1.saindo).map(|u| u.1.jogador as i32).collect() } else { Vec::new() };
        (c, s.tick_lento, s.usos.iter().map(|(k, v)| (*k, v.1)).collect::<HashMap<u128, Uso>>())
    };
    let mut jogadores = Vec::new();
    for (_, p, _) in &usos {
        if let Some(level) = p.entity().level(host) {
            let _ = level.visit_online_players(host, &mut |q| {
                if !jogadores.contains(&q) {
                    jogadores.push(q);
                }
                std::ops::ControlFlow::Continue(())
            });
        }
    }
    let Some(canais) = rede::canais() else { return };
    for q in jogadores {
        let agora = q.entity().level(host).and_then(|l| l.game_time(host)).unwrap_or(0);
        let (meu, fracao) = match usos_atuais.get(&q.uuid()) {
            Some(u) if u.ativo => (1u8, (DURACAO - (agora - u.inicio) as f64 / 20.0).max(0.0) as f32),
            Some(u) if agora < u.recarga_ate => (2u8, (u.recarga_ate - agora) as f32 / 20.0),
            _ => (0u8, 0.0),
        };
        let m = LentaEstado {
            velocidade: if ativo || velocidade < 0.999 { velocidade as f32 } else { 1.0 },
            tick: tick_lento,
            centros: centros.clone(),
            raio: RAIO as f32,
            meu,
            fracao,
        };
        let _ = canais.lenta_estado.send(host, q, &m);
    }
}

/// `CameraLenta.pular`: o mob dentro da bolha só dá um tick quando o relógio lento vira.
pub fn pular_servidor(host: &dyn ServerHost, entidade: u32) -> bool {
    let (centros, tick_lento) = {
        let s = servidor();
        if !s.algum || s.tick_lento {
            return false;
        }
        (s.usos.values().filter(|u| (u.1.ativo || u.1.saindo) && u.1.dimensao_ok).map(|u| u.1.jogador).collect::<Vec<u32>>(), s.tick_lento)
    };
    let _ = tick_lento;
    let Some(e) = host.entity(entidade) else { return false };
    if host.living(e).and_then(|l| l.player(host)).is_some() || crate::telecinese::presa_servidor(e) {
        return false;
    }
    let Some(p) = e.position(host) else { return false };
    let el = e.level(host);
    centros.iter().any(|c| {
        host.entity(*c).is_some_and(|ce| ce.level(host) == el && ce.position(host).is_some_and(|q| dist(p, q) <= RAIO))
    })
}

pub fn parar() {
    let mut s = servidor();
    s.usos.clear();
    s.algum = false;
    s.velocidade = 1.0;
    s.tick_lento = false;
}

// ---- O cliente (`CameraLentaCliente`) -------------------------------------------------------

#[derive(Default)]
struct Cliente {
    velocidade: f32,
    centros: Vec<i32>,
    raio: f32,
    meu: u8,
    fracao: f32,
    relogio: i64,
    tick_lento: bool,
    /// A força do efeito da tela, que sobe e desce suave.
    tela: f32,
    tecla_antes: bool,
    recebido: Option<std::time::Instant>,
}

static CLIENTE: LazyLock<Mutex<Cliente>> = LazyLock::new(|| Mutex::new(Cliente { velocidade: 1.0, ..Default::default() }));

fn cliente() -> std::sync::MutexGuard<'static, Cliente> {
    CLIENTE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn estado_pacote(m: LentaEstado) {
    let mut c = cliente();
    c.velocidade = m.velocidade;
    c.centros = m.centros;
    c.raio = m.raio;
    c.meu = m.meu;
    c.fracao = m.fracao;
    c.recebido = Some(std::time::Instant::now());
}

/// O tick do cliente: a tecla (liga e desliga a cada aperto), o relógio lento e a cor da tela.
pub fn tick_cliente(host: &mut dyn ClientHost, tecla: bool) {
    let apertou = {
        let mut c = cliente();
        let a = tecla && !c.tecla_antes;
        c.tecla_antes = tecla;
        // Sem notícia do servidor por um segundo: a bolha acabou.
        if c.recebido.is_some_and(|r| r.elapsed().as_secs_f32() > 1.0) {
            c.velocidade = 1.0;
            c.centros.clear();
            c.meu = 0;
            c.recebido = None;
        }
        let antes = c.relogio;
        c.relogio += (c.velocidade as f64 * 1000.0).round() as i64;
        c.tick_lento = c.relogio / 1000 != antes / 1000;
        let alvo = ((1.0 - c.velocidade) / (1.0 - VELOCIDADE as f32)).clamp(0.0, 1.0);
        c.tela += (alvo - c.tela) * 0.25;
        a
    };
    if apertou && let Some(canais) = rede::canais() {
        let _ = canais.lenta_pedido.send(host, &rede::LentaPedido { acao: 0 });
    }
}

/// O cliente também só simula as entidades da bolha a cada tick lento (o jogador fica de fora).
pub fn pular_cliente(host: &dyn ClientHost, entidade: u32) -> bool {
    let (centros, raio) = {
        let c = cliente();
        if c.centros.is_empty() || c.tick_lento {
            return false;
        }
        (c.centros.clone(), c.raio as f64)
    };
    let Some(e) = host.entity(entidade) else { return false };
    if host.camera_entity() == Some(e) || e.kind(host).and_then(|k| k.id(host)).is_some_and(|n| n.to_string().ends_with("player")) {
        return false;
    }
    let Some(p) = e.position(host) else { return false };
    centros.iter().any(|c| host.entity((*c).max(0) as u32).and_then(|ce| ce.position(host)).is_some_and(|q| dist(p, q) <= raio))
}

/// A força do azulado e da vinheta (0 a 1), para a passada da tela.
pub fn forca_tela() -> f32 {
    cliente().tela
}

/// A HUD: o tempo que falta, ou a recarga (`hud.hand_of_god.supervelocidade`).
pub fn hud(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext) {
    let (meu, fracao, tela) = {
        let c = cliente();
        (c.meu, c.fracao, c.tela)
    };
    let [w, h] = draw.size();
    // Sem a passada da tela (o Starling oficial), um véu azul leve.
    if tela > 0.01 && !crate::efeitos::tela_ativa() {
        let a = (tela * 60.0) as u32;
        draw.fill([0.0, 0.0, w, h], (a << 24) | 0x002A4060);
    }
    let chave = match meu {
        1 => "hud.hand_of_god.supervelocidade",
        2 if fracao > 0.05 => "hud.hand_of_god.supervelocidade_recarga",
        _ => return,
    };
    let num = format!("{fracao:.1}").replace('.', ",");
    let texto = host.translate(chave).map_or_else(|| format!("◴ {num} s"), |t| t.replacen("%s", &num, 1));
    let tw = draw.text_width(&texto);
    draw.text(&texto, [(w - tw) / 2.0, h - 70.0], 0xFF9FC8FF, true);
}

pub fn limpar() {
    let mut c = cliente();
    *c = Cliente { velocidade: 1.0, ..Default::default() };
}

/// `CameraLenta.algumAtivo`: alguém está com a Supervelocidade ligada.
pub fn algum_ativo() -> bool {
    servidor().usos.values().any(|(_, u)| u.ativo)
}
