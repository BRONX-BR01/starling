//! A Telecinese no cliente (`TelecineseCliente`, `TelecineseParticula`, `MaoTelecinese`): a
//! tecla Z segura o mob na mira, os botões do mouse implodem ou desmembram, a energia vermelha
//! em volta do mob, o mob encolhendo na implosão, os sons e a mão apontando para ele.
use crate::comum::*;
use crate::rede::{self, TelecinesePedido};
use mod_api::{ClientHost, EntityRef, SoundPlay, SoundRef, SoundSource};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const TK_ALCANCE: f64 = 32.0;
const VERMELHO: [f32; 3] = [1.0, 0.13, 0.42];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Meu {
    Nada,
    Pedindo,
    Segurando,
    Implodindo,
    Pedacos,
}

struct Presa {
    dono: i32,
    inicio: Instant,
    solta: Option<Instant>,
    vel_saida: f32,
    implode: Option<Instant>,
    duracao: f32,
    tamanho: f32,
    /// A altura do mob, para o centro do `PeleEnergia.Visual` (y + altura / 2).
    altura: f32,
    ultima_pos: V3,
    som: Option<SoundRef>,
}

struct Mao {
    inicio: Instant,
    alvo: i32,
    gesto: u8,
    gesto_em: Instant,
    fim: Option<Instant>,
    ultimo_alvo: V3,
}

struct Estado {
    meu: Meu,
    pedido_em: Instant,
    esperar_soltar: bool,
    soltar_enviado: bool,
    presas: HashMap<i32, Presa>,
    maos: HashMap<i32, Mao>,
    escondidas: HashMap<i32, Instant>,
    /// `TelecineseCliente.ESTOUROS`: (posição, quando, tamanho).
    estouros: Vec<(V3, Instant, f32)>,
    /// `TelecineseParticula`: as partículas de energia, desenhadas pelo mod.
    particulas: Vec<Particula>,
    sorte: u64,
    /// O diagnóstico (versão de teste): a tecla no tick anterior e o pedido sem resposta já avisado.
    diag_antes: bool,
    diag_sem_resposta: bool,
    diag_registro: bool,
}

static ESTADO: LazyLock<Mutex<Estado>> = LazyLock::new(|| {
    Mutex::new(Estado {
        meu: Meu::Nada,
        pedido_em: Instant::now(),
        esperar_soltar: false,
        soltar_enviado: false,
        presas: HashMap::new(),
        maos: HashMap::new(),
        escondidas: HashMap::new(),
        estouros: Vec::new(),
        particulas: Vec::new(),
        sorte: 0x2545_F491_4F6C_DD1D,
        diag_antes: false,
        diag_sem_resposta: false,
        diag_registro: false,
    })
});

fn estado() -> std::sync::MutexGuard<'static, Estado> {
    ESTADO.lock().unwrap_or_else(|e| e.into_inner())
}

impl Estado {
    fn f(&mut self) -> f64 {
        self.sorte ^= self.sorte << 13;
        self.sorte ^= self.sorte >> 7;
        self.sorte ^= self.sorte << 17;
        (self.sorte >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub fn registrar_particulas(_r: &mut dyn mod_api::Registrar) {}

/// `TelecineseParticula`: um ponto de energia (o sprite `glow`, translúcido e aceso).
#[derive(Clone, Copy)]
pub struct Particula {
    pub pos: V3,
    pub antes: V3,
    pub vel: V3,
    pub idade: i32,
    pub vida: i32,
    pub tam: f32,
    pub tam0: f32,
    pub cor: [f32; 3],
    pub alfa: f32,
    pub atrito: f64,
    pub alvo: Option<V3>,
}

/// O máximo de partículas vivas (o jar usa o limite do motor de partículas).
const MAX_PARTICULAS: usize = 4000;

/// `TelecineseParticula(...)`: nasce com vida de 16 a 37 ticks e tamanho de 0,05 a 0,14.
fn ponto(e: &mut Estado, p: V3, v: V3) -> Option<&mut Particula> {
    if e.particulas.len() >= MAX_PARTICULAS {
        return None;
    }
    let vida = 16 + (e.f() * 22.0) as i32;
    let tam = 0.05 + e.f() as f32 * 0.09;
    let claro = if e.f() < 0.28 { 0.45 + e.f() as f32 * 0.3 } else { e.f() as f32 * 0.18 };
    let cor = [
        VERMELHO[0] + (1.0 - VERMELHO[0]) * claro,
        VERMELHO[1] + (0.85 - VERMELHO[1]) * claro,
        VERMELHO[2] + (0.92 - VERMELHO[2]) * claro,
    ];
    e.particulas.push(Particula { pos: p, antes: p, vel: v, idade: 0, vida, tam, tam0: tam, cor, alfa: 1.0, atrito: 0.92, alvo: None });
    e.particulas.last_mut()
}

impl Particula {
    /// `TelecineseParticula.vida`.
    fn viver(&mut self, ticks: i32, tamanho: f32) {
        self.vida = ticks;
        self.tam = tamanho;
    }

    /// `TelecineseParticula.sugar`: corre para `ponto` em `ticks`.
    fn sugar(&mut self, ponto: V3, ticks: i32) {
        self.alvo = Some(ponto);
        self.vida = ticks + 6;
        self.atrito = 1.0;
    }

    /// `TelecineseParticula.tick`. Falso quando acabou.
    fn passo(&mut self) -> bool {
        self.antes = self.pos;
        if let Some(a) = self.alvo {
            self.idade += 1;
            if self.idade >= self.vida {
                return false;
            }
            let d = sub(a, self.pos);
            let l = len(d);
            if l < 0.08 {
                return false;
            }
            let k = (0.1 + 0.5 * self.idade as f64 / self.vida as f64).min(1.0);
            self.vel = [d[0] * k - d[2] * 0.06, d[1] * k, d[2] * k + d[0] * 0.06];
            self.pos = add(self.pos, self.vel);
            self.tam = self.tam0 * (0.35 + l * 0.5).min(1.0) as f32;
            return true;
        }
        self.idade += 1;
        if self.idade >= self.vida {
            return false;
        }
        self.pos = add(self.pos, self.vel);
        self.vel = mul(self.vel, self.atrito);
        let p = self.idade as f32 / self.vida as f32;
        self.tam *= 0.985;
        self.alfa = 1.0 - p * p;
        true
    }
}

/// Uma partícula com vida e tamanho dados (`TelecineseParticula.criar(...).vida(...)`).
pub fn particula(p: V3, v: V3, ticks: i32, tamanho: f32) {
    let mut e = estado();
    if let Some(pt) = ponto(&mut e, p, v) {
        pt.viver(ticks, tamanho);
    }
}

/// `TelecineseCliente.somCauda`.
pub fn som_cauda(host: &dyn ClientHost, p: V3, vol: f32) {
    tocar(host, "telecinese_cauda", p, vol, 1.0);
}

pub fn particulas() -> Vec<Particula> {
    estado().particulas.clone()
}

fn tocar(host: &dyn ClientHost, nome: &str, pos: V3, vol: f32, tom: f32) -> Option<SoundRef> {
    let s = SoundPlay::at(&format!("hand_of_god:{nome}"), SoundSource::Neutral, pos)
        .with_volume(vol)
        .with_pitch(tom.clamp(0.5, 2.0));
    host.play_local_sound(&s, 0)
}

fn centro(host: &dyn ClientHost, e: EntityRef) -> Option<V3> {
    e.bounding_box(host).map(|b| mul(add(b[0], b[1]), 0.5))
}

/// Versão de teste: um aviso só uma vez.
pub fn diagnostico_texto(host: &mut dyn ClientHost, texto: &str) {
    let ja = std::mem::replace(&mut estado().diag_registro, true);
    if !ja {
        let _ = host.set_overlay_message(mod_api::Text::literal(texto), false);
    }
}

/// Versão de teste: ao apertar a tecla da Telecinese, diz na tela onde ela parou.
pub fn diagnostico(host: &mut dyn ClientHost, tecla: bool) {
    let (antes, meu, esperar) = {
        let mut e = estado();
        let a = std::mem::replace(&mut e.diag_antes, tecla);
        (a, e.meu, e.esperar_soltar)
    };
    if !tecla || antes {
        return;
    }
    let (escolhido, liberado, recebido) = crate::painel::diagnostico(host, crate::comum::Poder::Telecinese);
    let texto = if !recebido {
        "TK: o progresso ainda não chegou do servidor".to_string()
    } else if !escolhido {
        let (a, b) = crate::painel::escolha(host);
        format!("TK: a Telecinese não está escolhida no painel (agora: {a:?} / {b:?})")
    } else if !liberado {
        "TK: a Telecinese não está liberada (compre no painel ou use o criativo)".to_string()
    } else if host.mod_screen().is_some() {
        "TK: feche a tela aberta".to_string()
    } else if meu != Meu::Nada {
        format!("TK: já está em {meu:?}")
    } else if esperar {
        "TK: solte o Z e aperte de novo".to_string()
    } else if !mao_vazia(host) {
        "TK: a mão precisa estar vazia".to_string()
    } else if crate::visual::ceu_ocupado() {
        "TK: o sol ou a lua está na mão".to_string()
    } else if crate::cliente::gesto_ativo() {
        "TK: o gesto da Celeste está ativo".to_string()
    } else if let (None, vistas, vivas, caixas, perto) = mira_com_contas(host) {
        format!("TK: nenhum mob na mira (vistas {vistas}, vivas {vivas}, caixas {caixas}, raio a {perto:.1})")
    } else if rede::canais().is_none() {
        "TK: os canais de rede não existem".to_string()
    } else {
        estado().diag_sem_resposta = false;
        return;
    };
    let _ = host.set_overlay_message(mod_api::Text::literal(&texto), false);
}

pub fn ocupado() -> bool {
    estado().meu != Meu::Nada
}

/// `TelecineseCliente.mira`: o mob vivo mais perto no raio da mira, até 32 blocos.
fn mira(host: &dyn ClientHost) -> Option<EntityRef> {
    mira_com_contas(host).0
}

/// A direção do olhar: a do jogador, ou a da câmera (yaw e pitch) se aquela não vier.
fn olhar(host: &dyn ClientHost, eu: EntityRef) -> Option<V3> {
    if let Some(d) = eu.view_vector(host) {
        let l = len(d);
        if l > 0.5 && l < 1.5 {
            return Some(mul(d, 1.0 / l));
        }
    }
    let r = eu.rotation(host)?;
    let (yaw, pitch) = ((r[0] as f64).to_radians(), (r[1] as f64).to_radians());
    Some([-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()])
}

/// A mira e as contas para o diagnóstico: (alvo, entidades vistas, vivas, com caixa, a menor
/// distância do raio a uma caixa viva).
fn mira_com_contas(host: &dyn ClientHost) -> (Option<EntityRef>, u32, u32, u32, f64) {
    let Some(eu) = host.camera_entity() else { return (None, 0, 0, 0, -1.0) };
    let Some(olho) = eu.eye_position(host) else { return (None, 0, 0, 0, -2.0) };
    let Some(dir) = olhar(host, eu) else { return (None, 0, 0, 0, -3.0) };
    let fim_bloco = host.raycast(TK_ALCANCE as f32).map(|h| dist(olho, [h.x, h.y, h.z]));
    // O bloco na frente corta a mira (com uma folga, se o raio bateu no próprio mob).
    let alcance = fim_bloco.map_or(TK_ALCANCE, |d| d + 0.5).min(TK_ALCANCE);
    let fim = add(olho, mul(dir, alcance));
    let mn = [olho[0].min(fim[0]) - 3.0, olho[1].min(fim[1]) - 3.0, olho[2].min(fim[2]) - 3.0];
    let mx = [olho[0].max(fim[0]) + 3.0, olho[1].max(fim[1]) + 3.0, olho[2].max(fim[2]) + 3.0];
    let Some(level) = host.camera().and_then(|c| host.level(&c.dimension)).or_else(|| eu.level(host)) else {
        return (None, 0, 0, 0, -4.0);
    };
    let mut melhor: Option<(f64, EntityRef)> = None;
    let (escondidas, presas): (Vec<i32>, Vec<i32>) = {
        let e = estado();
        (e.escondidas.keys().copied().collect(), e.presas.keys().copied().collect())
    };
    let (mut vistas, mut vivas, mut caixas, mut perto) = (0u32, 0u32, 0u32, f64::MAX);
    let eu_id = eu.id();
    let _ = level.visit_entities_in(host, mn, mx, &mut |e| {
        vistas += 1;
        if e.id() == eu_id || !crate::comum::parece_mob(host, e) || !e.is_alive(host).unwrap_or(true) {
            return std::ops::ControlFlow::Continue(());
        }
        vivas += 1;
        let id = e.id() as i32;
        if escondidas.contains(&id) || presas.contains(&id) {
            return std::ops::ControlFlow::Continue(());
        }
        let caixa = e.bounding_box(host).or_else(|| {
            let p = e.position(host)?;
            let [w, h] = e.dimensions(host)?;
            let m = w as f64 * 0.5;
            Some([[p[0] - m, p[1], p[2] - m], [p[0] + m, p[1] + h as f64, p[2] + m]])
        });
        if let Some(bb) = caixa {
            caixas += 1;
            let bb = [sub(bb[0], [0.3; 3]), add(bb[1], [0.3; 3])];
            let c = mul(add(bb[0], bb[1]), 0.5);
            let rel = sub(c, olho);
            let ao_longo = rel[0] * dir[0] + rel[1] * dir[1] + rel[2] * dir[2];
            let lado = len(sub(rel, mul(dir, ao_longo)));
            perto = perto.min(lado);
            if let Some(t) = raio_caixa(olho, dir, bb)
                && t <= alcance
                && melhor.is_none_or(|m| t < m.0)
            {
                melhor = Some((t, e));
            }
        }
        std::ops::ControlFlow::Continue(())
    });
    (melhor.map(|m| m.1), vistas, vivas, caixas, if perto == f64::MAX { -5.0 } else { perto })
}

fn raio_caixa(o: V3, d: V3, b: [[f64; 3]; 2]) -> Option<f64> {
    let (mut t0, mut t1) = (0.0f64, f64::MAX);
    for i in 0..3 {
        if d[i].abs() < 1.0e-9 {
            if o[i] < b[0][i] || o[i] > b[1][i] {
                return None;
            }
            continue;
        }
        let (a, c) = ((b[0][i] - o[i]) / d[i], (b[1][i] - o[i]) / d[i]);
        t0 = t0.max(a.min(c));
        t1 = t1.min(a.max(c));
    }
    (t0 <= t1).then_some(t0)
}

fn mao_vazia(host: &dyn ClientHost) -> bool {
    let Some(e) = host.camera_entity() else { return false };
    host.living(e)
        .and_then(|l| l.with_hand_item(host, mod_api::Hand::Main, |v| v.count()))
        .unwrap_or(0)
        == 0
}

fn enviar(host: &mut dyn ClientHost, acao: u8, alvo: i32) {
    if let Some(c) = rede::canais() {
        let _ = c.tk_pedido.send(host, &TelecinesePedido { acao, alvo });
    }
}

/// `TelecineseCliente.aoTick`.
pub fn tick(host: &mut dyn ClientHost, z: bool) {
    let agora = Instant::now();
    let meu = {
        let mut e = estado();
        if !z {
            e.esperar_soltar = false;
        }
        e.meu
    };
    match meu {
        Meu::Nada => {
            let pode = z
                && !estado().esperar_soltar
                && mao_vazia(host)
                && !crate::visual::ceu_ocupado()
                && !crate::cliente::gesto_ativo();
            if pode && let Some(alvo) = mira(host) {
                enviar(host, 0, alvo.id() as i32);
                let mut e = estado();
                e.meu = Meu::Pedindo;
                e.pedido_em = agora;
            }
        }
        Meu::Pedindo => {
            let sem_resposta = {
                let mut e = estado();
                let s = agora.duration_since(e.pedido_em) > Duration::from_millis(1500);
                if s {
                    e.meu = Meu::Nada;
                    e.esperar_soltar = true;
                }
                s && !std::mem::replace(&mut e.diag_sem_resposta, true)
            };
            if sem_resposta {
                let _ = host.set_overlay_message(mod_api::Text::literal("TK: o servidor não respondeu ao pedido"), false);
            }
        }
        _ => {
            let enviar_soltar = {
                let mut e = estado();
                let s = !z && !e.soltar_enviado;
                if s {
                    e.soltar_enviado = true;
                }
                s
            };
            if enviar_soltar {
                enviar(host, 1, -1);
            }
        }
    }
    tick_presas(host, agora);
}

fn tick_presas(host: &mut dyn ClientHost, agora: Instant) {
    let presas: Vec<(i32, Option<Instant>, f32, Option<Instant>, f32, f32)> = estado()
        .presas
        .iter()
        .map(|(k, p)| (*k, p.solta, p.vel_saida, p.implode, p.duracao, p.tamanho))
        .collect();
    for (id, solta, vel_saida, implode, duracao, tamanho) in presas {
        let ent = host.entity(id.max(0) as u32);
        if solta.is_some_and(|s| agora.duration_since(s) > Duration::from_millis(1600)) || (solta.is_some() && ent.is_none()) {
            estado().presas.remove(&id);
            continue;
        }
        let Some(ent) = ent else {
            let velha = estado().presas.get(&id).is_some_and(|p| agora.duration_since(p.inicio) > Duration::from_secs(2));
            if velha && let Some(p) = estado().presas.remove(&id) && let Some(s) = p.som {
                s.stop(host);
            }
            continue;
        };
        let Some(bb) = ent.bounding_box(host) else { continue };
        let c = mul(add(bb[0], bb[1]), 0.5);
        {
            let mut e = estado();
            if let Some(p) = e.presas.get_mut(&id) {
                p.ultima_pos = c;
            }
            let dono = e.presas.get(&id).map(|p| p.dono);
            if let Some(dono) = dono
                && let Some(m) = e.maos.get_mut(&dono)
                && m.alvo == id
            {
                m.ultimo_alvo = c;
            }
        }
        if let Some(som) = estado().presas.get(&id).and_then(|p| p.som) {
            som.move_to(host, c);
        }
        let tam = sub(bb[1], bb[0]);
        let mut e = estado();
        if let Some(s) = solta {
            if vel_saida > 0.0 && agora.duration_since(s).as_secs_f32() < 0.9 {
                for _ in 0..2 {
                    let p = [c[0] + (e.f() - 0.5) * tam[0], c[1] + (e.f() - 0.5) * tam[1], c[2] + (e.f() - 0.5) * tam[2]];
                    let (ticks, t) = (10 + (e.f() * 8.0) as i32, 0.04 + e.f() as f32 * 0.04);
                    if let Some(pt) = ponto(&mut e, p, [0.0, 0.005, 0.0]) {
                        pt.viver(ticks, t);
                    }
                }
            }
            continue;
        }
        if let Some(i) = implode {
            let u = (agora.duration_since(i).as_secs_f32() / duracao.max(0.05)).clamp(0.0, 1.0);
            let r = tamanho as f64 * 0.8 + 0.9;
            let n = 3 + (5.0 * u) as i32;
            for _ in 0..n {
                let th = e.f() * std::f64::consts::TAU;
                let cz = e.f() * 2.0 - 1.0;
                let s = (1.0 - cz * cz).sqrt();
                let rr = r * (0.75 + e.f() * 0.6);
                let p = [c[0] + th.cos() * s * rr, c[1] + cz * rr, c[2] + th.sin() * s * rr];
                let ticks = 7 + (e.f() * 7.0) as i32;
                if let Some(pt) = ponto(&mut e, p, [0.0; 3]) {
                    pt.sugar(c, ticks);
                }
            }
            continue;
        }
        for _ in 0..2 {
            let x = bb[0][0] - 0.1 + e.f() * (tam[0] + 0.2);
            let y = bb[0][1] + e.f() * tam[1];
            let z = bb[0][2] - 0.1 + e.f() * (tam[2] + 0.2);
            let v = [(x - c[0]) * 0.03, 0.008 + e.f() * 0.02, (z - c[2]) * 0.03];
            let (ticks, t) = (10 + (e.f() * 10.0) as i32, 0.035 + e.f() as f32 * 0.035);
            if let Some(pt) = ponto(&mut e, [x, y, z], v) {
                pt.viver(ticks, t);
            }
        }
    }
    let mut e = estado();
    e.maos.retain(|_, m| m.fim.is_none_or(|f| agora.duration_since(f) <= Duration::from_millis(400)));
    e.escondidas.retain(|_, t| agora.duration_since(*t) < Duration::from_secs(3));
    e.estouros.retain(|x| agora.duration_since(x.1) < Duration::from_millis(600));
    e.particulas.retain_mut(|pt| pt.passo());
    drop(e);
    crate::pedacos::tick(host);
}

/// `TelecineseCliente.explosaoDePontos`.
fn explosao_de_pontos(c: V3, raio: f32, n: i32, vel: f32, pequenos: bool) {
    let mut e = estado();
    for _ in 0..n {
        let th = e.f() * std::f64::consts::TAU;
        let cz = e.f() * 2.0 - 1.0;
        let s = (1.0 - cz * cz).sqrt();
        let d = [th.cos() * s, cz, th.sin() * s];
        let v = vel as f64 * (0.3 + e.f() * 0.7);
        let (ticks, t) = (22 + (e.f() * 28.0) as i32, 0.025 + e.f() as f32 * 0.04);
        if let Some(pt) = ponto(&mut e, add(c, mul(d, raio as f64)), mul(d, v))
            && pequenos
        {
            pt.viver(ticks, t);
        }
    }
}

/// `TelecineseCliente.aoClicar`: com um mob preso, os botões do mouse viram gestos.
pub fn clique(host: &mut dyn ClientHost, ataque: bool) -> bool {
    let meu = estado().meu;
    if meu == Meu::Nada {
        return false;
    }
    if meu != Meu::Segurando {
        return true;
    }
    let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
    if ataque {
        enviar(host, 2, -1);
        let mut e = estado();
        e.meu = Meu::Implodindo;
        if let Some(m) = e.maos.get_mut(&eu) {
            gesto(m, 1);
        }
    } else {
        enviar(host, 3, -1);
        let mut e = estado();
        e.meu = Meu::Pedacos;
        if let Some(m) = e.maos.get_mut(&eu) {
            gesto(m, 2);
        }
    }
    true
}

fn gesto(m: &mut Mao, g: u8) {
    if m.gesto != g {
        m.gesto = g;
        m.gesto_em = Instant::now();
    }
}

fn fim_local(e: &mut Estado, z: bool) {
    e.meu = Meu::Nada;
    e.esperar_soltar = z;
    e.soltar_enviado = false;
}

fn soltar_mao(e: &mut Estado, jogador: i32) {
    if let Some(m) = e.maos.get_mut(&jogador)
        && m.fim.is_none()
    {
        m.fim = Some(Instant::now());
    }
}

/// `TelecineseCliente.estado`.
pub fn estado_pacote(host: &mut dyn ClientHost, pk: rede::TelecineseEstado) {
    let agora = Instant::now();
    let eu = host.camera_entity().is_some_and(|e| e.id() as i32 == pk.jogador);
    let ent = if pk.alvo >= 0 { host.entity(pk.alvo as u32) } else { None };
    let z = crate::cliente::tecla_telecinese(host);
    match pk.tipo {
        0 => {
            let dims = ent.and_then(|e| e.dimensions(host));
            let tamanho = dims.map_or(1.0, |d| d[0].max(d[1]) as f32);
            let altura = dims.map_or(1.0, |d| d[1] as f32);
            let som = ent.and_then(|e| {
                let mut s = SoundPlay::at("hand_of_god:telecinese_segurar", SoundSource::Neutral, centro(host, e).unwrap_or(pk.pos));
                s.looping = true;
                host.play_local_sound(&s, 0)
            });
            tocar(host, "telecinese_agarrar", pk.pos, 1.0, 1.0);
            {
                let mut e = estado();
                e.presas.insert(
                    pk.alvo,
                    Presa {
                        dono: pk.jogador,
                        inicio: agora,
                        solta: None,
                        vel_saida: 0.0,
                        implode: None,
                        duracao: 1.2,
                        tamanho,
                        altura,
                        ultima_pos: pk.pos,
                        som,
                    },
                );
                e.maos.insert(
                    pk.jogador,
                    Mao {
                        inicio: agora,
                        alvo: pk.alvo,
                        gesto: 0,
                        gesto_em: agora,
                        fim: None,
                        ultimo_alvo: pk.pos,
                    },
                );
                if eu {
                    e.meu = Meu::Segurando;
                    e.soltar_enviado = false;
                }
            }
            if let Some(c) = ent.and_then(|e| centro(host, e)) {
                explosao_de_pontos(c, tamanho * 0.55, 26, 0.05, false);
            }
        }
        1 | 6 => {
            let som = {
                let mut e = estado();
                let s = e.presas.get_mut(&pk.alvo).and_then(|p| {
                    p.solta = Some(agora);
                    p.vel_saida = pk.valor;
                    p.som.take()
                });
                soltar_mao(&mut e, pk.jogador);
                if eu {
                    fim_local(&mut e, z);
                }
                s
            };
            if let Some(s) = som {
                s.stop(host);
            }
            if pk.tipo == 1 && pk.valor > 0.0 {
                tocar(host, "telecinese_arremesso", pk.pos, 1.0, 1.0);
            } else {
                tocar(host, "telecinese_cauda", pk.pos, 0.7, 1.0);
            }
        }
        2 => {
            {
                let mut e = estado();
                if let Some(p) = e.presas.get_mut(&pk.alvo) {
                    p.implode = Some(agora);
                    p.duracao = pk.valor;
                }
                if let Some(m) = e.maos.get_mut(&pk.jogador) {
                    gesto(m, 1);
                }
                if eu {
                    e.meu = Meu::Implodindo;
                }
            }
            tocar(host, "telecinese_tensao", pk.pos, 1.0, 1.2 / pk.valor.max(0.2));
        }
        3 => {
            let (som, tam) = {
                let mut e = estado();
                let p = e.presas.remove(&pk.alvo);
                e.escondidas.insert(pk.alvo, agora);
                soltar_mao(&mut e, pk.jogador);
                if eu {
                    fim_local(&mut e, z);
                }
                (p.as_ref().and_then(|p| p.som), p.map_or(1.0, |p| p.tamanho))
            };
            if let Some(s) = som {
                s.stop(host);
            }
            estado().estouros.push((pk.pos, agora, tam));
            explosao_de_pontos(pk.pos, 0.15, 70, 0.11, true);
            tocar(host, "telecinese_estouro", pk.pos, 1.0, 1.0);
        }
        4 => {
            let altura = ent.and_then(|e| e.dimensions(host)).map_or(1.6, |d| d[1]);
            let v = visual(pk.alvo);
            let som = {
                let mut e = estado();
                let p = e.presas.remove(&pk.alvo);
                if let Some(m) = e.maos.get_mut(&pk.jogador) {
                    gesto(m, 2);
                }
                if eu {
                    e.meu = Meu::Pedacos;
                }
                p.and_then(|p| p.som)
            };
            if let Some(s) = som {
                s.stop(host);
            }
            tocar(host, "telecinese_rasgo", add(pk.pos, [0.0, altura * 0.5, 0.0]), 1.0, 1.0);
            // `Pedacos.criar`: o corpo se parte e os pedaços ficam presos na mão até ela soltar.
            if ent.is_some() {
                let lugares = crate::pedacos::criar(host, pk.alvo, pk.semente, pk.jogador, v);
                for l in &lugares {
                    explosao_de_pontos(*l, 0.05, 10, 0.04, true);
                }
                estado().escondidas.insert(pk.alvo, agora);
            }
        }
        5 => {
            let centros = crate::pedacos::soltar(pk.jogador);
            {
                let mut e = estado();
                soltar_mao(&mut e, pk.jogador);
                if eu {
                    fim_local(&mut e, z);
                }
            }
            for c in centros {
                tocar(host, "telecinese_cauda", c, 0.8, 0.9);
            }
        }
        7 => {
            if eu {
                let mut e = estado();
                e.meu = Meu::Nada;
                e.esperar_soltar = true;
            }
        }
        _ => {}
    }
}

/// O mob sumiu (estourou ou foi desmembrado): o cliente não o desenha mais.
pub fn escondida(id: i32) -> bool {
    estado().escondidas.contains_key(&id)
}

/// `PeleEnergia.Visual`: como o mob preso se desenha neste quadro.
#[derive(Clone, Copy, Debug)]
pub struct Visual {
    /// A rotação (matriz 3x3 por colunas) em volta do centro do mob.
    pub rot: [f32; 9],
    pub escala: [f32; 3],
    pub desvio: [f32; 3],
    /// A força da pele de energia.
    pub pele: f32,
    pub inflar: f32,
    pub tempo: f32,
    /// Metade da altura, do pé ao centro.
    pub meia_altura: f32,
}

fn rot_x(a: f32) -> [f32; 9] {
    let (s, c) = a.sin_cos();
    [1.0, 0.0, 0.0, 0.0, c, s, 0.0, -s, c]
}

fn rot_y(a: f32) -> [f32; 9] {
    let (s, c) = a.sin_cos();
    [c, 0.0, -s, 0.0, 1.0, 0.0, s, 0.0, c]
}

fn rot_z(a: f32) -> [f32; 9] {
    let (s, c) = a.sin_cos();
    [c, s, 0.0, -s, c, 0.0, 0.0, 0.0, 1.0]
}

pub fn m3_mul(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    std::array::from_fn(|i| {
        let (c, r) = (i / 3, i % 3);
        (0..3).map(|k| a[k * 3 + r] * b[c * 3 + k]).sum()
    })
}

/// `TelecineseCliente.visual`.
pub fn visual(id: i32) -> Option<Visual> {
    let e = estado();
    let pr = e.presas.get(&id)?;
    let t = pr.inicio.elapsed().as_secs_f32();
    let entrada = (t / 0.12).min(1.0);
    let mut pele = entrada * (1.0 + 1.2 * (-t / 0.12).exp());
    let mut balanco = 1.0;
    if let Some(s) = pr.solta {
        let ts = s.elapsed().as_secs_f32();
        pele *= (-ts / 0.45).exp();
        balanco = (-ts / 0.25).exp();
    }
    let a = (7.0 * balanco as f32).to_radians();
    let fase = id as f32 * 0.37;
    let rx = a * ((t * 1.3 + fase).sin() + 0.35 * (t * 9.1 + fase * 3.0).sin());
    let rz = a * ((t * 1.7 + fase * 2.0).sin() + 0.35 * (t * 11.3 + fase).sin());
    // `rotationXYZ(rx, 0, rz)`.
    let mut rot = m3_mul(&rot_x(rx), &rot_z(rz));
    let mut v = Visual {
        rot,
        escala: [1.0; 3],
        desvio: [0.0; 3],
        pele,
        inflar: 0.045,
        tempo: t,
        meia_altura: pr.altura * 0.5,
    };
    if let Some(i) = pr.implode {
        let ti = i.elapsed().as_secs_f32();
        let u = (ti / pr.duracao.max(0.05)).clamp(0.0, 1.0);
        let sm = u * u * (3.0 - 2.0 * u);
        let s = 1.0 - 0.965 * sm.powf(1.15);
        let irr = 0.42 * (1.0 - s);
        v.escala = [
            (s * (1.0 + irr * (ti * 21.0 + 0.4).sin())).max(0.012),
            (s * (1.0 + irr * (ti * 17.0 + 2.1).sin())).max(0.012),
            (s * (1.0 + irr * (ti * 25.0 + 4.2).sin())).max(0.012),
        ];
        let amp = 0.055 * u * (1.0 + pr.altura * 0.3);
        v.desvio = [amp * (ti * 61.0).sin(), amp * (ti * 53.0 + 1.0).sin(), amp * (ti * 67.0 + 2.0).sin()];
        v.pele *= 1.0 + 1.7 * u;
        v.inflar = 0.045 * (0.35 + 0.65 * s);
        rot = m3_mul(&rot, &rot_y(ti * ti * 2.2));
        v.rot = rot;
    }
    if v.pele <= 0.003 && pr.implode.is_none() && pr.solta.is_some() {
        return None;
    }
    Some(v)
}

/// Os mobs presos agora (para gravar a pose deles a cada quadro).
pub fn tem_presas() -> bool {
    !estado().presas.is_empty()
}

pub fn presas_ids() -> Vec<i32> {
    estado().presas.keys().copied().collect()
}

fn suave(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

/// `TelecineseCliente.maoPose`: (k, dobra, abre, tranco) da mão de quem segura.
pub fn mao_pose(jogador: i32) -> Option<[f32; 4]> {
    let e = estado();
    let m = e.maos.get(&jogador)?;
    let ti = m.inicio.elapsed().as_secs_f32();
    let tg = m.gesto_em.elapsed().as_secs_f32();
    let mut k = suave((ti / 0.2).min(1.0));
    if let Some(f) = m.fim {
        k = k.min(1.0 - suave((f.elapsed().as_secs_f32() / 0.3).min(1.0)));
    }
    if k <= 0.0 {
        return None;
    }
    let lerp = |t: f32, a: f32, b: f32| a + (b - a) * t;
    let (dobra, abre, tranco) = match m.gesto {
        1 => {
            let c = suave((tg / 0.16).min(1.0));
            let tr = if tg < 0.3 { -(std::f32::consts::PI * tg / 0.3).sin() } else { 0.0 };
            (lerp(c, 0.75, 1.3) + 0.05 * (tg * 37.0).sin() * c, lerp(c, 0.45, 0.0), tr)
        }
        2 | 3 => {
            let c = suave((tg / 0.12).min(1.0));
            let tr = if tg < 0.25 { (std::f32::consts::PI * tg / 0.25).sin() } else { 0.0 };
            (lerp(c, 0.75, -0.12) + 0.04 * (tg * 5.0).sin() * c, lerp(c, 0.45, 1.0), tr)
        }
        _ => (0.75 + 0.05 * (ti * 23.0).sin(), 0.45, 0.0),
    };
    Some([k, dobra, abre, tranco])
}

/// `TelecineseCliente.alvoMao`: para onde a mão aponta (os pedaços, o mob ou o último lugar dele).
pub fn alvo_mao(host: &dyn ClientHost, jogador: i32) -> Option<V3> {
    let (alvo, gesto, ultimo) = {
        let e = estado();
        let m = e.maos.get(&jogador)?;
        (m.alvo, m.gesto, m.ultimo_alvo)
    };
    if (gesto == 2 || gesto == 3)
        && let Some(c) = crate::pedacos::centro_presos(jogador)
    {
        return Some(c);
    }
    if !escondida(alvo)
        && let Some(ent) = host.entity(alvo.max(0) as u32)
        && let Some(b) = ent.bounding_box(host)
    {
        return Some(mul(add(b[0], b[1]), 0.5));
    }
    Some(ultimo)
}

/// Para a lente: (centro, tamanho, força) de cada mob preso e de cada estouro
/// (`TelecineseCliente.lente`).
pub fn lentes() -> Vec<(V3, f32, f32)> {
    let e = estado();
    let mut out = Vec::new();
    for pr in e.presas.values() {
        if pr.solta.is_some() {
            continue;
        }
        let t = pr.inicio.elapsed().as_secs_f32();
        let (mut f, mut escala) = (0.0f32, 1.0f32);
        if t < 0.45 {
            f = 0.8 * (1.0 - t / 0.45) * (1.0 - t / 0.45) * (t / 0.03).min(1.0);
            escala = 0.9 + 0.8 * t / 0.45;
        }
        if let Some(i) = pr.implode {
            let u = (i.elapsed().as_secs_f32() / pr.duracao.max(0.05)).clamp(0.0, 1.0);
            let fi = 0.35 + 1.5 * u.powf(1.4);
            if fi > f {
                f = fi;
                escala = 1.05 - 0.7 * u;
            }
        }
        if f > 0.0 {
            out.push((pr.ultima_pos, pr.tamanho * 0.6 * escala, f));
        }
    }
    for (pos, quando, tam) in &e.estouros {
        let t = quando.elapsed().as_secs_f32();
        if t >= 0.35 {
            continue;
        }
        let f = 1.8 * (1.0 - t / 0.35) * (1.0 - t / 0.35);
        out.push((*pos, tam * 0.6 * (0.3 + 1.5 * t / 0.35), f));
    }
    out
}

/// Os estouros recentes: (posição, segundos desde, tamanho).
pub fn estouros() -> Vec<(V3, f32, f32)> {
    estado().estouros.iter().map(|(p, q, t)| (*p, q.elapsed().as_secs_f32(), *t)).collect()
}

pub fn limpar() {
    let mut e = estado();
    e.meu = Meu::Nada;
    e.presas.clear();
    e.maos.clear();
    e.escondidas.clear();
    e.estouros.clear();
    e.particulas.clear();
    drop(e);
    crate::pedacos::limpar();
}
