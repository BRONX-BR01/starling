//! O lado do servidor da Manipulação Celeste: `GerenteSol`, `SolEntity` (o corpo fora do céu,
//! aqui simulado pelo próprio mod em vez de uma entidade registrada) e `Impacto` (a cratera).
use crate::comum::*;
use crate::config::*;
use crate::rede::{self, CorpoVisto, GestoInicio, GestoResposta, SolFora};
use mod_api::{
    HostBlockStates,
    BlockEdit, BlockRun, BlockState, EntityRef, Heightmap, LevelRef, PlayerRef, ServerHost,
};
use std::collections::{HashMap, VecDeque};
use std::ops::ControlFlow;
use std::sync::{LazyLock, Mutex};

/// O corpo celeste fora do céu (`SolEntity`, sem o estado de teste).
#[derive(Clone, Debug)]
struct SolEnt {
    id: u32,
    estado: Estado,
    idade_estado: i64,
    corpo: Corpo,
    fase: i32,
    dono: Option<PlayerRef>,
    dono_entidade: i32,
    pos: V3,
    raio: f64,
    inicio: V3,
    direcao_ceu: V3,
    angulo_ceu: f64,
    velocidade: V3,
    distancia_voo: f64,
    subida: f32,
    brilho: f32,
    raio_cratera: f32,
    removido: bool,
}

struct Gesto {
    dados: GestoInicio,
    inicio_tick: i64,
    jogador: PlayerRef,
}

struct EstadoNivel {
    level: LevelRef,
    sol: Option<SolEnt>,
    tick_saida: i64,
    tick_volta: i64,
    volta_agendada: i64,
    progresso_na_volta: f32,
    duracao_volta: f64,
    cratera_centro: Option<V3>,
    cratera_raio: f64,
    corpo: Corpo,
    gestos: HashMap<u128, Gesto>,
}

impl EstadoNivel {
    fn novo(level: LevelRef) -> Self {
        Self {
            level,
            sol: None,
            tick_saida: -1,
            tick_volta: -1,
            volta_agendada: -1,
            progresso_na_volta: 0.0,
            duracao_volta: 120.0,
            cratera_centro: None,
            cratera_raio: 0.0,
            corpo: Corpo::Sol,
            gestos: HashMap::new(),
        }
    }
    fn sol_vivo(&self) -> Option<&SolEnt> {
        self.sol.as_ref().filter(|s| !s.removido)
    }
    /// `GerenteSol.solFora`.
    fn sol_fora(&self) -> bool {
        self.sol_vivo().is_some() || self.volta_agendada >= 0
    }
}

/// Um bloco que sai voando da cratera (`Impacto.Voando`).
struct Voando {
    level: LevelRef,
    pos: V3,
    estado: BlockState,
    velocidade: V3,
}

/// `Congelar.Nivel`: o que a lua na mão congelou, para desfazer quando ela sai.
#[derive(Default)]
struct Congelado {
    feitos: Vec<([i32; 3], BlockState)>,
    desfazendo: bool,
}

#[derive(Default)]
struct Servidor {
    congelados: HashMap<LevelRef, Congelado>,
    niveis: HashMap<LevelRef, EstadoNivel>,
    escolhas: HashMap<u128, (Poder, Poder)>,
    proximo_id: u32,
    voando: VecDeque<Voando>,
    /// Quem estava com o braço estendido (para mandar a quem começa a ver o jogador).
    bracos: HashMap<u128, i32>,
}

static SERVIDOR: LazyLock<Mutex<Servidor>> = LazyLock::new(|| Mutex::new(Servidor::default()));

fn servidor() -> std::sync::MutexGuard<'static, Servidor> {
    SERVIDOR.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- Leituras do jogo ------------------------------------------------------------------------

fn agora(host: &dyn ServerHost, level: LevelRef) -> i64 {
    level.game_time(host).unwrap_or(0)
}

fn olho(host: &dyn ServerHost, p: PlayerRef) -> Option<V3> {
    p.entity().eye_position(host)
}

fn olhar(host: &dyn ServerHost, p: PlayerRef) -> Option<V3> {
    p.entity().view_vector(host)
}

fn vivo(host: &dyn ServerHost, p: PlayerRef) -> bool {
    p.entity().is_alive(host).unwrap_or(false) && !p.is_spectator(host).unwrap_or(true)
}

/// A mão principal vazia (`getMainHandItem().isEmpty()`).
pub fn mao_vazia(host: &dyn ServerHost, p: PlayerRef) -> bool {
    let Some(l) = host.living(p.entity()) else {
        return false;
    };
    l.with_hand_item(host, mod_api::Hand::Main, |v| v.count()).unwrap_or(0) == 0
}

fn ponto_segurar(host: &dyn ServerHost, p: PlayerRef) -> Option<V3> {
    Some(add(olho(host, p)?, mul(olhar(host, p)?, DISTANCIA_SEGURAR)))
}

fn altura_chao(host: &dyn ServerHost, level: LevelRef, x: i32, z: i32) -> Option<i32> {
    let mut h = None;
    let _ = level.visit_surface_heights(host, &[(x, z)], Heightmap::MotionBlocking, &mut |_, y| {
        h = y;
        ControlFlow::Break(())
    });
    h
}

fn estado_bloco(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<BlockState> {
    level.block_state(host, pos)
}

fn bloco(host: &dyn ServerHost, nome: &str) -> Option<BlockState> {
    host.block_state_id(nome)
}

fn tem_sol(host: &dyn ServerHost, level: LevelRef) -> bool {
    level
        .dimension_type(host)
        .is_some_and(|d| d.has_skylight && !d.has_fixed_time && !d.has_ceiling)
}

fn dia(host: &dyn ServerHost, level: LevelRef) -> i64 {
    level.day_time(host).unwrap_or(6000)
}

// ---- O gesto ---------------------------------------------------------------------------------

pub fn escolher(p: PlayerRef, a: u8, b: u8) {
    servidor().escolhas.insert(p.uuid(), (Poder::de(a), Poder::de(b)));
}

/// `Selecao` no servidor: o jogador escolheu esse poder no painel.
pub fn escolheu(p: PlayerRef, poder: Poder) -> bool {
    servidor().escolhas.get(&p.uuid()).is_none_or(|(a, b)| *a == poder || *b == poder)
}

/// `GerenteSol.solFora`, para os outros poderes.
pub fn sol_fora_em(level: LevelRef) -> bool {
    servidor().niveis.get(&level).is_some_and(|e| e.sol_fora())
}

fn responder(host: &mut dyn ServerHost, p: PlayerRef, aceito: bool, motivo: &str, carga: f32) {
    if let Some(c) = rede::canais() {
        let _ = c.gesto_resposta.send(
            host,
            p,
            &GestoResposta {
                aceito,
                motivo: motivo.to_owned(),
                tempo_carga: carga,
            },
        );
    }
}

fn braco(host: &mut dyn ServerHost, p: PlayerRef, estendido: bool) {
    let id = p.entity().id() as i32;
    {
        let mut s = servidor();
        if estendido {
            s.bracos.insert(p.uuid(), id);
        } else {
            s.bracos.remove(&p.uuid());
        }
    }
    if let Some(c) = rede::canais() {
        let _ = c.braco.send_tracking_entity(
            host,
            p.entity(),
            true,
            &rede::Braco {
                jogador: id,
                estendido,
            },
        );
    }
}

/// `GerenteSol.validarInicio`: por que o gesto não pode começar, em chave de idioma.
fn validar_inicio(host: &dyn ServerHost, p: PlayerRef, level: LevelRef, g: &GestoInicio) -> Option<&'static str> {
    if !vivo(host, p) {
        return Some("indisponivel");
    }
    if !crate::progressao::liberado(host, p, Poder::Celeste) {
        return Some("desligado");
    }
    if !mao_vazia(host, p) {
        return Some("mao_vazia");
    }
    if !tem_sol(host, level) {
        return Some("sem_sol");
    }
    let s = servidor();
    if let Some(e) = s.niveis.get(&level) {
        if e.sol_fora() {
            return Some("sol_fora");
        }
        if e.gestos.contains_key(&p.uuid()) {
            return Some("gesto_andamento");
        }
    }
    drop(s);
    let dir = norm(g.direcao);
    if !dir[0].is_finite() || dir[1] < 0.02 {
        return Some("horizonte");
    }
    let Some(o) = olho(host, p) else {
        return Some("indisponivel");
    };
    if dist(g.camera, o).powi(2) > 16.0 {
        return Some("camera");
    }
    if let Some(v) = olhar(host, p)
        && angulo(dir, v) > ANGULO_MAXIMO + 5.0
    {
        return Some("mira");
    }
    let sol = direcao_sol(dia(host, level) as f64);
    if Corpo::de(g.corpo) == Corpo::Lua {
        if !LUA_LIGADA {
            return Some("lua_desligada");
        }
        if sol[1] > 0.1 {
            return Some("dia");
        }
        if fase_lua(dia(host, level)) == 4 {
            return Some("lua_nova");
        }
        let lua = mul(sol, -1.0);
        if lua[1] < -0.05 {
            return Some("lua_ceu");
        }
        if angulo(dir, lua) > 60.0 {
            return Some("direcao_lua");
        }
        return None;
    }
    if sol[1] < -0.05 {
        return Some("noite");
    }
    if angulo(dir, sol) > 60.0 {
        return Some("direcao_sol");
    }
    None
}

pub fn iniciar_gesto(host: &mut dyn ServerHost, p: PlayerRef, g: GestoInicio) {
    let Some(level) = p.entity().level(host) else {
        return;
    };
    if let Some(motivo) = validar_inicio(host, p, level, &g) {
        responder(host, p, false, motivo, 0.0);
        return;
    }
    let t = agora(host, level);
    {
        let mut s = servidor();
        let e = s.niveis.entry(level).or_insert_with(|| EstadoNivel::novo(level));
        e.gestos.insert(
            p.uuid(),
            Gesto {
                dados: g,
                inicio_tick: t,
                jogador: p,
            },
        );
    }
    responder(host, p, true, "", TEMPO_CARGA as f32);
    braco(host, p, true);
}

pub fn terminar_gesto(host: &mut dyn ServerHost, p: PlayerRef, cancelar: bool) {
    let Some(level) = p.entity().level(host) else {
        return;
    };
    let mut acao = None;
    let estava_carregando;
    {
        let mut s = servidor();
        let Some(e) = s.niveis.get_mut(&level) else {
            return;
        };
        estava_carregando = e.gestos.remove(&p.uuid()).is_some();
        if let Some(sol) = e.sol.as_ref().filter(|s| !s.removido)
            && sol.dono.is_some_and(|d| d.uuid() == p.uuid())
        {
            if sol.estado == Estado::Segurando && !cancelar {
                acao = Some(true);
            } else if sol.estado.na_mao() {
                acao = Some(false);
            }
        }
    }
    match acao {
        Some(true) => arremessar(host, p, level),
        Some(false) => voltar(host, level),
        None => {}
    }
    if estava_carregando {
        braco(host, p, false);
    }
}

fn arremessar(host: &mut dyn ServerHost, p: PlayerRef, level: LevelRef) {
    let Some(mira) = olhar(host, p) else { return };
    let mut s = servidor();
    let Some(e) = s.niveis.get_mut(&level) else { return };
    let Some(sol) = e.sol.as_mut() else { return };
    let impulso = IMPULSO / 20.0;
    let minima = VELOCIDADE_MINIMA / 20.0;
    let mut v = add(sol.velocidade, mul(norm(mira), impulso));
    if len(v) < minima {
        v = mul(norm(if dot(v, v) < 1.0e-8 { mira } else { v }), minima);
    }
    if len(v) > VELOCIDADE_MAXIMA {
        v = mul(norm(v), VELOCIDADE_MAXIMA);
    }
    sol.velocidade = v;
    sol.distancia_voo = 0.0;
    sol.estado = Estado::Arremessado;
    sol.idade_estado = 0;
    let lua = sol.corpo.lua();
    registro!("[Hand of God] arremessou {} a {:.1} blocos/s.", sol.corpo.nome(), len(v) * 20.0);
    if lua {
        s.congelados.entry(level).or_default().desfazendo = true;
    }
    drop(s);
    braco(host, p, false);
}

/// `GerenteSol.voltar`: o corpo volta ao céu, subindo da mão ou da cratera.
fn voltar(host: &mut dyn ServerHost, level: LevelRef) {
    let (dono, duracao, subida) = {
        let mut s = servidor();
        let Some(e) = s.niveis.get_mut(&level) else { return };
        let Some(sol) = e.sol.as_mut() else { return };
        if sol.estado == Estado::Voltando {
            return;
        }
        let subida = sol.corpo.tempo_subida() as f32;
        let lua = sol.corpo.lua();
        sol.subida = subida;
        sol.velocidade = [0.0; 3];
        sol.estado = Estado::Voltando;
        sol.idade_estado = 0;
        let r = (sol.dono, subida, subida);
        if lua {
            s.congelados.entry(level).or_default().desfazendo = true;
        }
        r
    };
    if let Some(d) = dono {
        braco(host, d, false);
    }
    avisar_volta(host, level, duracao, subida);
}

fn mandar_sol_fora(host: &mut dyn ServerHost, level: LevelRef, msg: SolFora) {
    if let Some(c) = rede::canais() {
        let _ = c.sol_fora.send_in_level(host, level, &msg);
    }
}

/// `GerenteSol.avisarVolta`: o céu começa a clarear.
fn avisar_volta(host: &mut dyn ServerHost, level: LevelRef, duracao: f32, subida: f32) {
    let t = agora(host, level);
    let msg = {
        let mut s = servidor();
        let Some(e) = s.niveis.get_mut(&level) else { return };
        e.progresso_na_volta = progresso_noite(e, t);
        e.tick_volta = t;
        e.duracao_volta = (duracao as f64 * 20.0).max(1.0);
        let id = match e.sol_vivo() {
            Some(sol) if subida > 0.0 => sol.id as i32,
            _ => -1,
        };
        SolFora {
            fora: false,
            entidade: id,
            duracao_escuro: duracao,
            escuridao: ESCURIDAO_FINAL as f32,
            fade_volta: FADE_SOL_VOLTA as f32,
            subida,
            corpo: e.corpo.byte(),
        }
    };
    mandar_sol_fora(host, level, msg);
}

/// `GerenteSol.progressoNoite`: quanto o céu escureceu.
fn progresso_noite(e: &EstadoNivel, agora: i64) -> f32 {
    if e.tick_saida < 0 || e.corpo.lua() {
        return 0.0;
    }
    let dur = (DURACAO_ESCURO * 20.0).max(1.0);
    if e.tick_volta < e.tick_saida {
        return (suave((agora - e.tick_saida) as f64 / dur) * ESCURIDAO_FINAL) as f32;
    }
    (e.progresso_na_volta as f64 * (1.0 - suave((agora - e.tick_volta) as f64 / e.duracao_volta))) as f32
}

/// `GerenteSol.trocar`: o corpo sai do céu e começa a descer até a mão.
fn trocar(host: &mut dyn ServerHost, level: LevelRef, p: PlayerRef, g: &GestoInicio) {
    let dir = norm(g.direcao);
    let d = DISTANCIA_TROCA.min(g.distancia_cliente as f64).max(16.0);
    let pos = add(g.camera, mul(dir, d));
    let corpo = Corpo::de(g.corpo);
    let fase = if corpo.lua() { fase_lua(dia(host, level)) } else { 0 };
    let t = agora(host, level);
    let msg = {
        let mut s = servidor();
        s.proximo_id = s.proximo_id.wrapping_add(1);
        let id = s.proximo_id;
        let Some(e) = s.niveis.get_mut(&level) else { return };
        let tpd = g.tamanho_por_distancia as f64;
        e.sol = Some(SolEnt {
            id,
            estado: Estado::Puxando,
            idade_estado: 0,
            corpo,
            fase,
            dono: Some(p),
            dono_entidade: p.entity().id() as i32,
            pos,
            raio: tpd * d,
            inicio: pos,
            direcao_ceu: dir,
            angulo_ceu: tpd.atan(),
            velocidade: [0.0; 3],
            distancia_voo: 0.0,
            subida: 0.0,
            brilho: 0.0,
            raio_cratera: 0.0,
            removido: false,
        });
        e.corpo = corpo;
        e.tick_saida = t;
        SolFora {
            fora: true,
            entidade: id as i32,
            duracao_escuro: DURACAO_ESCURO as f32,
            escuridao: ESCURIDAO_FINAL as f32,
            fade_volta: FADE_SOL_VOLTA as f32,
            subida: 0.0,
            corpo: corpo.byte(),
        }
    };
    mandar_sol_fora(host, level, msg);
    registro!("[Hand of God] puxou {} a {:.1} blocos.", corpo.nome(), d);
}

// ---- O tick ----------------------------------------------------------------------------------

pub fn tick(host: &mut dyn ServerHost) {
    let niveis: Vec<LevelRef> = servidor().niveis.keys().copied().collect();
    for level in niveis {
        tick_nivel(host, level);
    }
    voar_blocos(host);
    descongelar(host);
}

fn tick_nivel(host: &mut dyn ServerHost, level: LevelRef) {
    let t = agora(host, level);
    // O corpo saiu de vez (sumiu sem avisar a volta).
    let mut avisar = false;
    let mut renascer_agora = false;
    let mut voltar_agora = false;
    {
        let mut s = servidor();
        let Some(e) = s.niveis.get_mut(&level) else { return };
        if e.sol.as_ref().is_some_and(|s| s.removido) {
            if e.tick_volta < e.tick_saida && e.volta_agendada < 0 {
                avisar = true;
            }
            e.sol = None;
        }
        if e.volta_agendada >= 0 && t >= e.volta_agendada {
            e.volta_agendada = -1;
            renascer_agora = true;
        }
        if let Some(sol) = e.sol_vivo()
            && sol.estado == Estado::Renascendo
            && sol.idade_estado >= (sol.brilho * 20.0).round() as i64
        {
            voltar_agora = true;
        }
    }
    if avisar {
        avisar_volta(host, level, DURACAO_ESCURO as f32, 0.0);
    }
    if renascer_agora && !renascer(host, level) {
        avisar_volta(host, level, DURACAO_ESCURO as f32, 0.0);
        registro!("[Hand of God] o sol voltou ao céu depois do impacto (direto).");
    }
    if voltar_agora {
        voltar(host, level);
        registro!("[Hand of God] o sol saiu da cratera e sobe ao céu ({TEMPO_SUBIDA} s).");
    }
    tick_gestos(host, level, t);
    tick_sol(host, level);
    sincronizar(host, level);
}

fn tick_gestos(host: &mut dyn ServerHost, level: LevelRef, t: i64) {
    let gestos: Vec<(u128, PlayerRef, [f64; 3], i64)> = {
        let s = servidor();
        let Some(e) = s.niveis.get(&level) else { return };
        e.gestos
            .iter()
            .map(|(k, g)| (*k, g.jogador, g.dados.direcao, g.inicio_tick))
            .collect()
    };
    for (uuid, p, direcao, inicio) in gestos {
        let mut cancelar = None;
        if !vivo(host, p) || p.entity().level(host) != Some(level) {
            servidor().niveis.get_mut(&level).map(|e| e.gestos.remove(&uuid));
            continue;
        }
        if !mao_vazia(host, p) {
            cancelar = Some("mao_vazia");
        } else if olhar(host, p).is_some_and(|v| angulo(direcao, v) > ANGULO_MAXIMO + 8.0) {
            cancelar = Some("mira");
        } else if servidor().niveis.get(&level).is_some_and(|e| e.sol_fora()) {
            cancelar = Some("sol_fora");
        }
        if let Some(motivo) = cancelar {
            servidor().niveis.get_mut(&level).map(|e| e.gestos.remove(&uuid));
            braco(host, p, false);
            responder(host, p, false, motivo, 0.0);
            continue;
        }
        if t - inicio < (TEMPO_CARGA * 20.0).round() as i64 {
            continue;
        }
        let dados = servidor()
            .niveis
            .get_mut(&level)
            .and_then(|e| e.gestos.remove(&uuid))
            .map(|g| g.dados);
        if let Some(dados) = dados {
            trocar(host, level, p, &dados);
        }
    }
}

/// `SolEntity.tick` no servidor.
fn tick_sol(host: &mut dyn ServerHost, level: LevelRef) {
    let Some(mut sol) = servidor()
        .niveis
        .get(&level)
        .and_then(|e| e.sol_vivo().cloned())
    else {
        return;
    };
    sol.idade_estado += 1;
    let dono_ok = sol
        .dono
        .is_some_and(|d| vivo(host, d) && d.entity().level(host) == Some(level));
    let mut voltar_agora = false;
    let mut bateu: Option<(V3, String)> = None;
    match sol.estado {
        Estado::Puxando => {
            if !dono_ok {
                voltar_agora = true;
            } else if let (Some(o), Some(alvo)) = (
                sol.dono.and_then(|d| olho(host, d)),
                sol.dono.and_then(|d| ponto_segurar(host, d)),
            ) {
                let ticks = (TEMPO_VIAGEM * 20.0).max(1.0);
                let t = (sol.idade_estado as f64 / ticks).min(1.0);
                let e = ease_in_out_cubic(t);
                let p = lerp3(e, sol.inicio, alvo);
                let ang = lerp(e, sol.angulo_ceu, sol.angulo_ceu * sol.corpo.fator_tamanho());
                sol.raio = dist(p, o) * ang.tan();
                mover(host, level, &mut sol, p);
                if t >= 1.0 {
                    sol.estado = Estado::Segurando;
                    sol.idade_estado = 0;
                }
            }
        }
        Estado::Segurando => {
            if !dono_ok {
                voltar_agora = true;
            } else if let Some(alvo) = sol.dono.and_then(|d| ponto_segurar(host, d)) {
                let a = sub(mul(sub(alvo, sol.pos), FORCA_MOLA), mul(sol.velocidade, AMORTECIMENTO_MOLA));
                sol.velocidade = add(sol.velocidade, a);
                sol.raio = raio_na_mao(&sol);
                let p = add(sol.pos, sol.velocidade);
                mover(host, level, &mut sol, p);
            }
        }
        Estado::Arremessado => {
            bateu = voar(host, level, &mut sol);
        }
        Estado::Voltando => {
            if sol.subida > 0.0 {
                if sol.idade_estado >= (sol.subida * 20.0).round() as i64 + 20 {
                    sol.removido = true;
                    registro!("[Hand of God] {} chegou ao céu.", sol.corpo.nome());
                }
            } else {
                sol.pos = add(sol.pos, mul(sol.direcao_ceu, 0.6));
                if sol.idade_estado >= 10 {
                    sol.removido = true;
                }
            }
        }
        Estado::Renascendo => {}
    }
    if let Some(e) = servidor().niveis.get_mut(&level) {
        e.sol = Some(sol.clone());
    }
    if sol.corpo.lua() && sol.estado.na_mao() && !voltar_agora {
        congelar_sob(host, level, &sol);
    }
    if voltar_agora {
        voltar(host, level);
    }
    if let Some((ponto, motivo)) = bateu {
        impacto(host, level, &sol, ponto, &motivo);
    }
}

fn raio_na_mao(sol: &SolEnt) -> f64 {
    DISTANCIA_SEGURAR * (sol.angulo_ceu * sol.corpo.fator_tamanho()).tan()
}

/// `SolEntity.mover`: na mão, o corpo não afunda no chão.
fn mover(host: &dyn ServerHost, level: LevelRef, sol: &mut SolEnt, mut p: V3) {
    if sol.estado != Estado::Voltando && sol.estado != Estado::Arremessado {
        let x = p[0].floor() as i32;
        let z = p[2].floor() as i32;
        if let Some(h) = altura_chao(host, level, x, z) {
            let minimo = h as f64 + sol.raio * 1.1;
            if p[1] < minimo && sol.pos[1] >= minimo - 3.0 {
                p[1] = minimo;
            }
        }
    }
    sol.pos = p;
}

/// `SolEntity.voar`: gravidade, colisão com blocos e entidades, e os limites do voo.
fn voar(host: &dyn ServerHost, level: LevelRef, sol: &mut SolEnt) -> Option<(V3, String)> {
    sol.velocidade = add(sol.velocidade, [0.0, -GRAVIDADE / 400.0, 0.0]);
    let de = sol.pos;
    let l = len(sol.velocidade);
    let passos = ((l / 0.4).ceil() as i32).max(1);
    let r = sol.raio;
    let mut anterior = de;
    for i in 1..=passos {
        let p = add(de, mul(sol.velocidade, i as f64 / passos as f64));
        let bp = [p[0].floor() as i32, p[1].floor() as i32, p[2].floor() as i32];
        if !level.is_loaded(host, bp) {
            sol.pos = anterior;
            return Some((anterior, "saiu dos chunks carregados".into()));
        }
        if let Some(alvo) = colisao(host, level, p, r, sol) {
            sol.pos = p;
            return Some((p, alvo));
        }
        anterior = p;
    }
    sol.pos = add(de, sol.velocidade);
    sol.distancia_voo += l;
    if sol.idade_estado as f64 > TEMPO_MAXIMO_VOO * 20.0 || sol.distancia_voo > DISTANCIA_MAXIMA_VOO {
        return Some((sol.pos, "tempo ou distância máximos (no ar)".into()));
    }
    None
}

fn distancia2(c: V3, b: [[f64; 3]; 2]) -> f64 {
    let mut s = 0.0;
    for i in 0..3 {
        let d = (b[0][i] - c[i]).max(0.0).max(c[i] - b[1][i]);
        s += d * d;
    }
    s
}

/// `SolEntity.colisao`: o primeiro bloco sólido ou ser vivo que a esfera toca.
fn colisao(host: &dyn ServerHost, level: LevelRef, c: V3, r: f64, sol: &SolEnt) -> Option<String> {
    let r2 = r * r;
    let (x0, x1) = ((c[0] - r).floor() as i32, (c[0] + r).floor() as i32);
    let (y0, y1) = ((c[1] - r).floor() as i32, (c[1] + r).floor() as i32);
    let (z0, z1) = ((c[2] - r).floor() as i32, (c[2] + r).floor() as i32);
    for x in x0..=x1 {
        for z in z0..=z1 {
            for y in y0..=y1 {
                let b = [[x as f64, y as f64, z as f64], [x as f64 + 1.0, y as f64 + 1.0, z as f64 + 1.0]];
                if distancia2(c, b) > r2 {
                    continue;
                }
                let Some(st) = estado_bloco(host, level, [x, y, z]) else { continue };
                if host.block_states().is_air(st).unwrap_or(true) {
                    continue;
                }
                let solido = host.block_states().collision(st).is_some_and(|col| match col {
                    mod_api::StateCollision::Fixed(b) | mod_api::StateCollision::Contextual(b) => !b.is_empty(),
                    _ => true,
                });
                if !solido {
                    continue;
                }
                return Some(format!("bloco em {x}, {y}, {z}"));
            }
        }
    }
    let mut alvo = None;
    let _ = level.visit_entities_in(
        host,
        sub(c, [r + 2.0; 3]),
        add(c, [r + 2.0; 3]),
        &mut |ent: EntityRef| {
            if sol.dono.is_some_and(|d| d.entity() == ent) {
                return ControlFlow::Continue(());
            }
            if host.living(ent).is_none() || !ent.is_alive(host).unwrap_or(false) {
                return ControlFlow::Continue(());
            }
            if let Some(bb) = ent.bounding_box(host)
                && distancia2(c, bb) <= r2
            {
                alvo = Some(format!("entidade {}", ent.id()));
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        },
    );
    alvo
}

/// `GerenteSol.impacto`.
fn impacto(host: &mut dyn ServerHost, level: LevelRef, sol: &SolEnt, ponto: V3, motivo: &str) {
    let t = agora(host, level);
    let corpo = sol.corpo;
    let raio = corpo.raio_cratera();
    {
        let mut s = servidor();
        let Some(e) = s.niveis.get_mut(&level) else { return };
        e.sol = None;
        e.corpo = corpo;
        e.volta_agendada = t + (corpo.tempo_noite() * 20.0).round() as i64;
        if e.tick_saida < 0 || e.tick_volta >= e.tick_saida {
            e.tick_saida = t;
        }
        e.cratera_centro = Some(ponto);
        e.cratera_raio = raio.min(64.0);
    }
    registro!(
        "[Hand of God] {} bateu ({motivo}) em ({:.1}, {:.1}, {:.1}).",
        corpo.nome(),
        ponto[0],
        ponto[1],
        ponto[2]
    );
    explodir(host, level, ponto, raio, sol.dono, corpo);
}

/// `GerenteSol.renascer`: a cratera brilha e o corpo sobe de volta ao céu.
fn renascer(host: &mut dyn ServerHost, level: LevelRef) -> bool {
    let (c, raio_c, corpo) = {
        let s = servidor();
        let Some(e) = s.niveis.get(&level) else { return false };
        let Some(c) = e.cratera_centro else { return false };
        (c, e.cratera_raio, e.corpo)
    };
    let bx = c[0].floor() as i32;
    let bz = c[2].floor() as i32;
    if !level.is_loaded(host, [bx, c[1].floor() as i32, bz]) {
        return false;
    }
    let mut alguem_perto = false;
    let _ = level.visit_online_players(host, &mut |p| {
        if let Some(pp) = p.entity().position(host) {
            let (dx, dz) = (pp[0] - c[0], pp[2] - c[2]);
            if dx * dx + dz * dz <= 65536.0 {
                alguem_perto = true;
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    });
    if !alguem_perto {
        return false;
    }
    let mut fundo = altura_chao(host, level, bx, bz).map_or(c[1], |h| h as f64);
    if fundo < c[1] - raio_c * 1.5 {
        fundo = c[1] - raio_c;
    }
    let pos = [c[0], fundo + 0.5, c[2]];
    let mut s = servidor();
    s.proximo_id = s.proximo_id.wrapping_add(1);
    let id = s.proximo_id;
    let Some(e) = s.niveis.get_mut(&level) else { return false };
    e.sol = Some(SolEnt {
        id,
        estado: Estado::Renascendo,
        idade_estado: 0,
        corpo,
        fase: 0,
        dono: None,
        dono_entidade: -1,
        pos,
        raio: 0.25,
        inicio: pos,
        direcao_ceu: [0.0, 1.0, 0.0],
        angulo_ceu: config::tamanho_por_distancia_sol().atan(),
        velocidade: [0.0; 3],
        distancia_voo: 0.0,
        subida: 0.0,
        brilho: corpo.tempo_brilho_cratera() as f32,
        raio_cratera: raio_c as f32,
        removido: false,
    });
    registro!(
        "[Hand of God] a cratera começa a brilhar: {} renasce em ({:.1}, {:.1}, {:.1}).",
        corpo.nome(),
        pos[0],
        pos[1],
        pos[2]
    );
    true
}

use crate::config;

/// Manda o corpo da dimensão a quem está nela (a parte sincronizada de `SolEntity`).
fn sincronizar(host: &mut dyn ServerHost, level: LevelRef) {
    let lista: Vec<CorpoVisto> = {
        let s = servidor();
        let Some(e) = s.niveis.get(&level) else { return };
        e.sol_vivo()
            .map(|sol| CorpoVisto {
                id: sol.id,
                estado: sol.estado.byte(),
                corpo: sol.corpo.byte(),
                fase: sol.fase as u8,
                pos: sol.pos,
                velocidade: sol.velocidade,
                raio: sol.raio as f32,
                dono: sol.dono_entidade,
                angulo_ceu: sol.angulo_ceu.to_degrees() as f32,
                subida: sol.subida,
                brilho: sol.brilho,
                raio_cratera: sol.raio_cratera,
                idade: sol.idade_estado.max(0) as u32,
                direcao_ceu: sol.direcao_ceu,
            })
            .into_iter()
            .collect()
    };
    if let Some(c) = rede::canais() {
        let _ = c.corpos.send_in_level(host, level, &rede::Corpos { lista });
    }
}

// ---- Impacto ---------------------------------------------------------------------------------

/// `Impacto.ruido`: a borda da cratera não é uma esfera perfeita.
fn ruido(x: i32, y: i32, z: i32, fase: f64) -> f64 {
    let a = (x as f64 * 0.31 + fase).sin() * (z as f64 * 0.27 - fase * 0.7).cos();
    let b = ((x + z) as f64 * 0.17 + y as f64 * 0.23 + fase * 1.3).sin();
    clamp(0.5 + 0.3 * a + 0.2 * b, 0.0, 1.0)
}

/// Um número pseudoaleatório 0..1 do jogo; aqui um xorshift semeado pela hora.
struct Sorte(u64);
impl Sorte {
    fn nova(semente: u64) -> Self {
        Sorte(semente ^ 0x9E37_79B9_7F4A_7C15)
    }
    fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn i(&mut self, n: usize) -> usize {
        ((self.f() * n as f64) as usize).min(n.saturating_sub(1))
    }
}

/// `Impacto.executar` com o método DIRETO: a cratera escrita de uma vez, sem atualizar vizinhos,
/// os blocos voando, o fogo na borda e o dano a quem estava perto.
fn explodir(host: &mut dyn ServerHost, level: LevelRef, centro: V3, raio: f64, dono: Option<PlayerRef>, corpo: Corpo) {
    let lua = corpo.lua();
    let raio = raio.min(RAIO_MAXIMO);
    let mut rnd = Sorte::nova(agora(host, level) as u64 ^ (centro[0].to_bits() >> 3));
    let derretida = if lua { LUA_CRATERA_GELADA } else { CRATERA_DERRETIDA };
    let r_i = (raio + 2.5).ceil() as i32;
    let (cx, cy, cz) = (centro[0].floor() as i32, centro[1].floor() as i32, centro[2].floor() as i32);
    let (y_min, y_max) = level
        .height(host)
        .map(|(min, h)| (min, min + h - 1))
        .unwrap_or((-64, 319));
    let fase = rnd.f() * 100.0;
    let ar = bloco(host, "minecraft:air");
    let Some(ar) = ar else { return };
    let paleta_nomes: &[&str] = if lua {
        &["minecraft:packed_ice", "minecraft:blue_ice", "minecraft:gravel", "minecraft:stone"]
    } else {
        &["minecraft:magma_block", "minecraft:obsidian", "minecraft:basalt"]
    };
    let paleta: Vec<Option<BlockState>> = paleta_nomes.iter().map(|n| bloco(host, n)).collect();
    let luz = bloco(host, "minecraft:light");
    // O plano: posição -> estado novo.
    let mut plano: HashMap<[i32; 3], BlockState> = HashMap::new();
    let mut removidos: Vec<([i32; 3], BlockState)> = Vec::new();
    // As colunas: acima da altura do chão é ar, não precisa ler.
    let colunas: Vec<(i32, i32)> = (cx - r_i..=cx + r_i)
        .flat_map(|x| (cz - r_i..=cz + r_i).map(move |z| (x, z)))
        .collect();
    let mut topo: HashMap<(i32, i32), i32> = HashMap::new();
    let _ = level.visit_surface_heights(host, &colunas, Heightmap::WorldSurface, &mut |c, h| {
        if let Some(h) = h {
            topo.insert(c, h);
        }
        ControlFlow::Continue(())
    });
    for &(x, z) in &colunas {
        let Some(&h) = topo.get(&(x, z)) else { continue };
        let y_ate = (cy + r_i).min(y_max).min(h);
        for y in (cy - r_i).max(y_min)..=y_ate {
            let dx = x as f64 + 0.5 - centro[0];
            let dy = y as f64 + 0.5 - centro[1];
            let dz = z as f64 + 0.5 - centro[2];
            let d = (dx * dx + dy * dy + dz * dz).sqrt();
            let acima = dy > 0.5;
            let r_ef = raio * (0.9 + 0.2 * ruido(x, y, z, fase)) * if acima { 1.25 } else { 1.0 };
            if d > r_ef + 1.8 {
                continue;
            }
            let Some(st) = estado_bloco(host, level, [x, y, z]) else { continue };
            if host.block_states().is_air(st).unwrap_or(true) || Some(st) == luz {
                continue;
            }
            if host.block_states().destroy_speed(st).unwrap_or(0.0) < 0.0 {
                continue;
            }
            if d <= r_ef {
                plano.insert([x, y, z], ar);
                let tem_entidade = host.block_states().has_block_entity(st).unwrap_or(true);
                let solido = host.block_states().is_solid_render(st).unwrap_or(false);
                if !tem_entidade && solido {
                    removidos.push(([x, y, z], st));
                }
                continue;
            }
            if !derretida || acima || host.block_states().has_block_entity(st).unwrap_or(true) {
                continue;
            }
            if !host.block_states().is_solid_render(st).unwrap_or(false) {
                continue;
            }
            let p = rnd.f();
            let novo = if lua {
                if p < 0.22 {
                    paleta[0]
                } else if p < 0.36 {
                    paleta[1]
                } else if p < 0.52 {
                    paleta[2]
                } else if p < 0.7 {
                    paleta[3]
                } else {
                    None
                }
            } else if p < 0.3 {
                paleta[0]
            } else if p < 0.48 {
                paleta[1]
            } else if p < 0.65 {
                paleta[2]
            } else {
                None
            };
            if let Some(novo) = novo {
                plano.insert([x, y, z], novo);
            }
        }
    }
    // Fogo na borda (só o sol).
    if derretida && !lua && let Some(fogo) = bloco(host, "minecraft:fire") {
        for x in cx - r_i - 3..=cx + r_i + 3 {
            for z in cz - r_i - 3..=cz + r_i + 3 {
                let dh = ((x as f64 + 0.5 - centro[0]).powi(2) + (z as f64 + 0.5 - centro[2]).powi(2)).sqrt();
                if dh < raio * 0.75 || dh > raio + 3.0 || rnd.f() > 0.35 {
                    continue;
                }
                let topo_y = topo.get(&(x, z)).copied().unwrap_or(cy + r_i).min(cy + r_i);
                for y in ((cy - r_i).max(y_min)..=topo_y.min(y_max - 1)).rev() {
                    let baixo = plano.get(&[x, y, z]).copied().or_else(|| estado_bloco(host, level, [x, y, z]));
                    let Some(baixo) = baixo else { break };
                    if host.block_states().is_air(baixo).unwrap_or(true) || Some(baixo) == luz {
                        continue;
                    }
                    let cima = plano.get(&[x, y + 1, z]).copied().or_else(|| estado_bloco(host, level, [x, y + 1, z]));
                    let cima_livre = cima.is_none_or(|c| host.block_states().is_air(c).unwrap_or(false));
                    if cima_livre && host.block_states().is_solid_render(baixo).unwrap_or(false) {
                        plano.insert([x, y + 1, z], fogo);
                    }
                    break;
                }
            }
        }
    }
    escrever(host, level, &plano);
    // Os blocos que saem voando.
    let quantos_max = (corpo.blocos_voando() as f64).min((120.0 * (raio / 12.0) * (raio / 12.0)).round()) as usize;
    if quantos_max > 0 && !removidos.is_empty() {
        let mut candidatos: Vec<usize> = (0..removidos.len())
            .filter(|&i| removidos[i].0[1] as f64 >= centro[1] - raio * 0.4)
            .collect();
        if candidatos.is_empty() {
            candidatos = (0..removidos.len()).collect();
        }
        let lua_voando: Vec<Option<BlockState>> = ["minecraft:stone", "minecraft:basalt", "minecraft:packed_ice", "minecraft:ice"]
            .iter()
            .map(|n| bloco(host, n))
            .collect();
        let mut s = servidor();
        for _ in 0..quantos_max {
            if candidatos.is_empty() {
                break;
            }
            let j = rnd.i(candidatos.len());
            let i = candidatos.swap_remove(j);
            let (p, mut orig) = removidos[i];
            if lua {
                let q = rnd.f();
                let k = if q < 0.35 { 0 } else if q < 0.55 { 1 } else if q < 0.8 { 2 } else { 3 };
                if let Some(b) = lua_voando[k] {
                    orig = b;
                }
            }
            let mut h = [p[0] as f64 + 0.5 - centro[0], 0.0, p[2] as f64 + 0.5 - centro[2]];
            h = if dot(h, h) < 1.0e-4 { norm([rnd.f() - 0.5, 0.0, rnd.f() - 0.5]) } else { norm(h) };
            let v = add(mul(h, 0.4 + rnd.f() * 0.9), [0.0, 0.6 + rnd.f() * 0.9, 0.0]);
            s.voando.push_back(Voando {
                level,
                pos: [p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5],
                estado: orig,
                velocidade: v,
            });
        }
    }
    atingir(host, level, centro, raio, dono, corpo.dano() as f32, lua, LUA_TICKS_CONGELAMENTO);
    if let Some(c) = rede::canais() {
        let _ = c.impacto.send_in_level(
            host,
            level,
            &rede::Impacto {
                pos: centro,
                raio: raio as f32,
                corpo: corpo.byte(),
            },
        );
    }
    registro!("[Hand of God] impacto em ({:.1}, {:.1}, {:.1}): {} blocos no plano", centro[0], centro[1], centro[2], plano.len());
}

/// Escreve o plano com uma edição em massa: colunas de blocos iguais viram uma corrida.
fn escrever(host: &mut dyn ServerHost, level: LevelRef, plano: &HashMap<[i32; 3], BlockState>) {
    let mut paleta: Vec<BlockState> = Vec::new();
    let mut indice: HashMap<BlockState, u32> = HashMap::new();
    let mut porcoluna: HashMap<(i32, i32), Vec<(i32, u32)>> = HashMap::new();
    for (p, st) in plano {
        let i = *indice.entry(*st).or_insert_with(|| {
            paleta.push(*st);
            (paleta.len() - 1) as u32
        });
        porcoluna.entry((p[0], p[2])).or_default().push((p[1], i));
    }
    let mut runs = Vec::new();
    for ((x, z), mut ys) in porcoluna {
        ys.sort_unstable();
        let mut k = 0;
        while k < ys.len() {
            let (y0, b) = ys[k];
            let mut n = 1;
            while k + n < ys.len() && ys[k + n].0 == y0 + n as i32 && ys[k + n].1 == b {
                n += 1;
            }
            runs.push(BlockRun {
                x,
                z,
                y: y0,
                height: n as u32,
                surface: None,
                block: b,
                only: None,
            });
            k += n;
        }
    }
    let edit = BlockEdit {
        palette: paleta,
        filters: Vec::new(),
        runs,
    };
    if let Err(e) = level.edit_blocks(host, &edit) {
        registro!("[Hand of God] a cratera não foi escrita: {e:?}");
    }
}

/// `Impacto.atingir`: dano, fogo ou gelo, e o empurrão de quem estava perto.
#[allow(clippy::too_many_arguments)]
fn atingir(host: &mut dyn ServerHost, level: LevelRef, centro: V3, raio: f64, dono: Option<PlayerRef>, dano: f32, lua: bool, congelar: i32) {
    let rd = raio * 1.6;
    let mut alvos: Vec<EntityRef> = Vec::new();
    let _ = level.visit_entities_in(host, sub(centro, [rd; 3]), add(centro, [rd; 3]), &mut |e| {
        alvos.push(e);
        ControlFlow::Continue(())
    });
    for e in alvos {
        if host.living(e).is_none() || !e.is_alive(host).unwrap_or(false) {
            continue;
        }
        if PROTEGER_ARREMESSADOR && dono.is_some_and(|d| d.entity() == e) {
            continue;
        }
        if let Some(p) = host.living(e).and_then(|l| l.player(host))
            && p.is_spectator(host).unwrap_or(false)
        {
            continue;
        }
        let Some(bb) = e.bounding_box(host) else { continue };
        let c = mul(add(bb[0], bb[1]), 0.5);
        let d = dist(c, centro);
        if d > rd {
            continue;
        }
        let f = 1.0 - d / rd;
        let tipo = if dono.is_some() { "minecraft:player_explosion" } else { "minecraft:explosion" };
        let _ = e.hurt(host, tipo, (dano as f64 * (0.3 + 0.7 * f)) as f32, None, dono.map(|d| d.entity()));
        if lua {
            let atual = e.ticks_frozen(host).unwrap_or(0);
            let _ = e.set_ticks_frozen(host, atual.max(140 + congelar));
        } else {
            let _ = e.set_remaining_fire_ticks(host, 200);
        }
        let mut dir = sub(c, centro);
        dir = if dot(dir, dir) < 1.0e-4 { [0.0, 1.0, 0.0] } else { norm(dir) };
        let emp = [dir[0] * (0.6 + 2.2 * f), 0.5 + 0.9 * f, dir[2] * (0.6 + 2.2 * f)];
        let v = e.velocity(host).unwrap_or([0.0; 3]);
        let _ = e.set_velocity(host, add(v, emp));
    }
}

/// `Impacto.aoTickServidor`: solta alguns blocos voando por tick.
fn voar_blocos(host: &mut dyn ServerHost) {
    let lote: Vec<Voando> = {
        let mut s = servidor();
        let n = (BLOCOS_VOANDO_POR_TICK as usize).min(s.voando.len());
        s.voando.drain(..n).collect()
    };
    for v in lote {
        let bp = [v.pos[0].floor() as i32, v.pos[1].floor() as i32, v.pos[2].floor() as i32];
        if !v.level.is_loaded(host, bp) {
            continue;
        }
        let _ = v
            .level
            .spawn_falling_block(host, v.estado, v.pos, v.velocidade, mod_api::Falling::default());
    }
}

// ---- Jogadores entrando e saindo -------------------------------------------------------------

/// `GerenteSol.soltarTudo`: quem sai, morre ou muda de mundo devolve o corpo ao céu.
pub fn soltar_tudo(host: &mut dyn ServerHost, p: PlayerRef) {
    let niveis: Vec<LevelRef> = {
        let mut s = servidor();
        s.bracos.remove(&p.uuid());
        let mut v = Vec::new();
        for (l, e) in s.niveis.iter_mut() {
            e.gestos.remove(&p.uuid());
            if e.sol_vivo().is_some_and(|sol| sol.estado.na_mao() && sol.dono.is_some_and(|d| d.uuid() == p.uuid())) {
                v.push(*l);
            }
        }
        v
    };
    for l in niveis {
        voltar(host, l);
    }
}

/// `GerenteSol.sincronizar`: quem entra num mundo com o céu sem sol fica sabendo.
pub fn ao_entrar(host: &mut dyn ServerHost, p: PlayerRef) {
    let Some(level) = p.entity().level(host) else { return };
    let msg = {
        let s = servidor();
        let Some(e) = s.niveis.get(&level) else { return };
        if !e.sol_fora() {
            return;
        }
        SolFora {
            fora: true,
            entidade: e.sol_vivo().map_or(-1, |s| s.id as i32),
            duracao_escuro: DURACAO_ESCURO as f32,
            escuridao: ESCURIDAO_FINAL as f32,
            fade_volta: FADE_SOL_VOLTA as f32,
            subida: 0.0,
            corpo: e.corpo.byte(),
        }
    };
    if let Some(c) = rede::canais() {
        let _ = c.sol_fora.send(host, p, &msg);
    }
}

/// `/hog reset` (`GerenteSol.resetar`).
pub fn resetar(host: &mut dyn ServerHost) -> usize {
    let n = {
        let mut s = servidor();
        let n = s.niveis.values().filter(|e| e.sol_vivo().is_some()).count();
        s.niveis.clear();
        s.voando.clear();
        s.bracos.clear();
        n
    };
    if let Some(c) = rede::canais() {
        let _ = c.resetar.send_to_all(host, &rede::Resetar { nada: false });
    }
    n
}

pub fn parar() {
    let mut s = servidor();
    s.niveis.clear();
    s.voando.clear();
    s.bracos.clear();
    s.escolhas.clear();
}

/// `/hog reset`: devolve tudo ao céu (`ComandoHog`).
pub fn comandos(event: &mut mod_api::RegisterCommandsEvent<'_>) {
    use mod_api::{Command, CommandArgumentValue, Text};
    for raiz in ["hog", "handofgod"] {
        event.commands.push(
            Command::op(&format!("{raiz} reset"), 2)
                .executes(|host, _source, _command| {
                    let n = resetar(host);
                    let _ = host.commands().feedback(
                        Text::translate("comando.hand_of_god.reset", vec![Text::literal(n.to_string())]),
                        true,
                    );
                    Ok(1)
                })
                .into(),
        );
        // `/hog op <liberar> [jogador]`: acesso total a todos os poderes (`Desbloqueios`).
        event.commands.push(
            Command::op(&format!("{raiz} op <liberar:boolean> [jogador:player]"), 2)
                .executes(|host, _source, command| {
                    let v = matches!(command.argument("liberar"), Some(CommandArgumentValue::Boolean(true)));
                    let alvo = match command.argument("jogador") {
                        Some(CommandArgumentValue::Player(p)) => Some(*p),
                        _ => command.player(),
                    };
                    let Some(p) = alvo else {
                        return Err(Box::new(Text::translate("permissions.requires.player", vec![])));
                    };
                    crate::progressao::definir_total(host, p, v);
                    let nome = Text::literal(p.entity().name(host).unwrap_or_default());
                    let chave = if v { "comando.hand_of_god.op_ligado" } else { "comando.hand_of_god.op_desligado" };
                    let _ = host.commands().feedback(Text::translate(chave, vec![nome]), true);
                    if command.player() != Some(p) {
                        let chave = if v { "comando.hand_of_god.op_ligado_voce" } else { "comando.hand_of_god.op_desligado_voce" };
                        let _ = p.tell(host, Text::translate(chave, vec![]));
                    }
                    Ok(1)
                })
                .into(),
        );
        // `/hog limpar_sombras`: tira todas as sombras do Void.
        event.commands.push(
            Command::op(&format!("{raiz} limpar_sombras"), 2)
                .executes(|host, _source, _command| {
                    let n = crate::sombra::limpar(host);
                    let _ = host.commands().feedback(
                        Text::translate("comando.hand_of_god.limpar_sombras_todas", vec![Text::literal(n.to_string())]),
                        true,
                    );
                    Ok(1)
                })
                .into(),
        );
        event.commands.push(
            Command::op(&format!("{raiz} teste_desbloqueios limpar"), 2)
                .executes(|host, _source, command| {
                    let Some(p) = command.player() else {
                        return Err(Box::new(Text::translate("permissions.requires.player", vec![])));
                    };
                    crate::progressao::limpar(host, p);
                    let _ = host.commands().feedback(Text::literal("[Hand of God] desbloqueios zerados"), false);
                    Ok(1)
                })
                .into(),
        );
    }
}

// ---- Congelar --------------------------------------------------------------------------------

/// `Congelar.sob`: a lua na mão congela a água e cobre o chão de neve embaixo dela.
fn congelar_sob(host: &mut dyn ServerHost, level: LevelRef, lua: &SolEnt) {
    if !LUA_CONGELAR {
        return;
    }
    let (cx, cz) = (lua.pos[0].floor() as i32, lua.pos[2].floor() as i32);
    let Some(chao) = altura_chao(host, level, cx, cz) else { return };
    if lua.pos[1] - chao as f64 > 24.0 {
        return;
    }
    let (Some(agua), Some(gelo), Some(neve)) = (
        bloco(host, "minecraft:water"),
        bloco(host, "minecraft:ice"),
        bloco(host, "minecraft:snow"),
    ) else {
        return;
    };
    let luz = bloco(host, "minecraft:light");
    let mut rnd = Sorte::nova(agora(host, level) as u64 ^ lua.id as u64);
    let mut orcamento = 24;
    let raio = LUA_RAIO_CONGELAR as f64;
    let mut trocas: Vec<([i32; 3], BlockState, BlockState)> = Vec::new();
    for _ in 0..orcamento * 3 {
        if orcamento == 0 {
            break;
        }
        let a = rnd.f() * std::f64::consts::TAU;
        let r = rnd.f().sqrt() * raio;
        let x = cx + (a.cos() * r).floor() as i32;
        let z = cz + (a.sin() * r).floor() as i32;
        let Some(topo) = altura_chao(host, level, x, z) else { continue };
        let p = [x, topo - 1, z];
        let cima = [x, topo, z];
        {
            let s = servidor();
            if let Some(c) = s.congelados.get(&level)
                && c.feitos.iter().any(|(q, _)| *q == p || *q == cima)
            {
                continue;
            }
        }
        if trocas.iter().any(|(q, _, _)| *q == p || *q == cima) {
            continue;
        }
        let Some(st) = estado_bloco(host, level, p) else { continue };
        if st == agua {
            trocas.push((p, st, gelo));
            orcamento -= 1;
            continue;
        }
        let Some(ar) = estado_bloco(host, level, cima) else { continue };
        if !host.block_states().is_air(ar).unwrap_or(false) || Some(ar) == luz {
            continue;
        }
        // A neve só fica sobre um bloco cheio (`SnowLayerBlock.canSurvive`).
        if !host.block_states().collision_is_full_block(st).unwrap_or(false) || st == gelo {
            continue;
        }
        trocas.push((cima, ar, neve));
        orcamento -= 1;
    }
    for (p, antes, depois) in trocas {
        if level.set_block(host, p, depois, mod_api::BlockUpdateFlags::NEIGHBORS | mod_api::BlockUpdateFlags::CLIENTS).is_ok() {
            let mut s = servidor();
            let c = s.congelados.entry(level).or_default();
            c.desfazendo = false;
            c.feitos.push((p, antes));
        }
    }
}

/// `Congelar.desfazer`: o gelo e a neve voltam a ser o que eram.
fn descongelar(host: &mut dyn ServerHost) {
    let niveis: Vec<LevelRef> = servidor()
        .congelados
        .iter()
        .filter(|(_, c)| c.desfazendo && !c.feitos.is_empty())
        .map(|(l, _)| *l)
        .collect();
    let (gelo, neve) = (bloco(host, "minecraft:ice"), bloco(host, "minecraft:snow"));
    for level in niveis {
        let lote: Vec<([i32; 3], BlockState)> = {
            let mut s = servidor();
            let Some(c) = s.congelados.get_mut(&level) else { continue };
            let n = c.feitos.len().min(48);
            let at = c.feitos.len() - n;
            c.feitos.drain(at..).rev().collect()
        };
        for (p, antes) in lote {
            if !level.is_loaded(host, p) {
                continue;
            }
            let agora = estado_bloco(host, level, p);
            if agora.is_some() && (agora == gelo || agora == neve) {
                let _ = level.set_block(host, p, antes, mod_api::BlockUpdateFlags::NEIGHBORS | mod_api::BlockUpdateFlags::CLIENTS);
            }
        }
    }
}
