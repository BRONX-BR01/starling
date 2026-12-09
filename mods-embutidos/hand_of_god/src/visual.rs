//! O lado do cliente da Manipulação Celeste que se vê e se ouve: os corpos fora do céu
//! (`SolRenderer`, `SubidaSol`, `SolCliente`), o céu escurecendo (`Escurecimento`), os sons
//! (`SonsSol`), o impacto (`EfeitosImpacto`, `TremorTela`, `QuadrosTela`) e a luz do corpo
//! (`LuzSolar`, aqui uma luz colorida do Sunrise em vez de blocos de luz).
use crate::ceu;
use crate::efeitos;
use crate::comum::*;
use crate::config::*;
use crate::rede::{self, CorpoVisto};
use mod_api::{
    ClientHost, ColoredLight, Identifier, PipelineQuad, RenderPipelineRef, SoundPlay, SoundRef,
    SoundSource, WorldDepth,
};
use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

pub const PIPE_SOL_DISCO: &str = "hand_of_god:sol_disco";
pub const PIPE_SOL_HALO: &str = "hand_of_god:sol_halo";
pub const PIPE_LUA_DISCO: &str = "hand_of_god:lua_disco";
pub const PIPE_LUA_HALO: &str = "hand_of_god:lua_halo";

/// A paleta padrão da lua (`LUA_PALETA = ROXO`): a energia roxa.
const LUA_ROXA: bool = true;

/// Um corpo como o cliente o vê (`SolEntity` no cliente).
struct CorpoC {
    v: CorpoVisto,
    anterior: [f64; 3],
    raio_anterior: f32,
    visto_em: Instant,
    ticks: u32,
    estado_visto: Option<Estado>,
    idade_estado: u32,
    subida_inicio: Option<Instant>,
    subida_p0: [f64; 3],
    subida_r0: f32,
    subida_alfa0: f32,
    subida_da_cratera: bool,
    subida_chegou: bool,
    rastro: VecDeque<([f64; 3], f32, Instant)>,
    rachaduras: Option<Vec<Vec<[f64; 3]>>>,
    cobertura_vista: f32,
    zumbido: Option<SoundRef>,
    voo: Option<SoundRef>,
    descida: Option<SoundRef>,
    vivo: bool,
}

impl CorpoC {
    fn estado(&self) -> Estado {
        Estado::de(self.v.estado)
    }
    fn corpo(&self) -> Corpo {
        Corpo::de(self.v.corpo)
    }
    fn pos(&self, parcial: f32) -> [f64; 3] {
        lerp3(parcial as f64, self.anterior, self.v.pos)
    }
    fn raio(&self, parcial: f32) -> f32 {
        self.raio_anterior + (self.v.raio - self.raio_anterior) * parcial
    }
    /// `SolRenderer.crossfade` e `crossfadeLua`: o disco do céu vira o corpo de perto.
    fn crossfade(&self) -> f32 {
        let s = self.visto_em.elapsed().as_secs_f32();
        if self.corpo().lua() {
            let dur = (TEMPO_VIAGEM as f32).max(0.5);
            suave((s / dur) as f64) as f32
        } else {
            (s / 0.5).clamp(0.0, 1.0)
        }
    }
    /// `EnergiaLua.cobertura`: a energia roxa cobrindo a lua.
    fn cobertura(&mut self) -> f32 {
        if !self.corpo().lua() || !LUA_ROXA {
            return 0.0;
        }
        let c = match self.estado() {
            Estado::Puxando => {
                let dur = (TEMPO_VIAGEM as f32).max(0.5);
                let t = self.visto_em.elapsed().as_secs_f32();
                let p = ((t - 0.2) / (dur - 0.2).max(0.1)).clamp(0.0, 1.0);
                let v = p * p * (3.0 - 2.0 * p);
                self.cobertura_vista = self.cobertura_vista.max(v);
                v
            }
            Estado::Segurando | Estado::Arremessado => {
                self.cobertura_vista = 1.0;
                1.0
            }
            Estado::Voltando => {
                if self.v.subida > 0.0 && self.subida_da_cratera {
                    0.0
                } else if let Some(i) = self.subida_inicio
                    && self.v.subida > 0.0
                {
                    let u = i.elapsed().as_secs_f32() / self.v.subida;
                    let k = (u / 0.5).clamp(0.0, 1.0);
                    self.cobertura_vista * (1.0 - k * k * (3.0 - 2.0 * k))
                } else {
                    self.cobertura_vista
                }
            }
            Estado::Renascendo => 0.0,
        };
        c.clamp(0.0, 1.0)
    }
}

/// `Escurecimento`, só o canal HORÁRIO (o céu anda até a meia-noite e volta).
#[derive(Default)]
struct Escuro {
    ativo: bool,
    de: f64,
    para: f64,
    inicio: Option<Instant>,
    duracao: f64,
    zerar: bool,
    desloc: Vec<f64>,
    brilho: Vec<f64>,
}

impl Escuro {
    fn valor(&self) -> f64 {
        let Some(i) = self.inicio else { return self.para };
        let p = (i.elapsed().as_secs_f64() / self.duracao.max(1.0e-3)).clamp(0.0, 1.0);
        let s = p * p * (3.0 - 2.0 * p);
        self.de + (self.para - self.de) * s
    }
    fn animando(&self) -> bool {
        self.ativo && self.inicio.is_some_and(|i| i.elapsed().as_secs_f64() < self.duracao)
    }
    fn brilho_vanilla(fracao: f64) -> f64 {
        let c = (fracao * std::f64::consts::TAU).cos();
        let v = clamp(c * 2.0 + 0.5, 0.0, 1.0);
        0.85 * v + 0.15 * (c + 1.0) * 0.5
    }
    /// `Escurecimento.montarTabela`: quanto andar o relógio para escurecer cada fração.
    fn montar(&mut self, x0: f64) {
        let x = x0.rem_euclid(24000.0);
        let subindo = !(6000.0..=18000.0).contains(&x);
        let delta = if subindo {
            -(x - 18000.0).rem_euclid(24000.0)
        } else {
            (18000.0 - x).rem_euclid(24000.0)
        };
        self.desloc = (0..=256).map(|i| delta * i as f64 / 256.0).collect();
        self.brilho = self
            .desloc
            .iter()
            .map(|d| Self::brilho_vanilla(fracao_dia(x0 + d)))
            .collect();
        for i in 1..=256 {
            self.brilho[i] = self.brilho[i].min(self.brilho[i - 1]);
        }
    }
    /// `Escurecimento.deslocamento`.
    fn deslocamento(&self) -> f64 {
        if !self.ativo || self.desloc.len() < 257 {
            return 0.0;
        }
        let a = self.valor();
        let (b0, bn) = (self.brilho[0], self.brilho[256]);
        if b0 - bn < 1.0e-6 {
            return self.desloc[256] * a;
        }
        let alvo = b0 + (bn - b0) * clamp(a, 0.0, 1.0);
        for i in 1..=256 {
            if self.brilho[i] <= alvo {
                let db = self.brilho[i - 1] - self.brilho[i];
                let t = if db < 1.0e-9 { 1.0 } else { (self.brilho[i - 1] - alvo) / db };
                return lerp(t, self.desloc[i - 1], self.desloc[i]);
            }
        }
        self.desloc[256]
    }
    fn escurecer(&mut self, dia: f64, segundos: f64, escuridao: f64) {
        let atual = if self.ativo { self.valor() } else { 0.0 };
        if !self.ativo {
            self.montar(dia);
        }
        self.ativo = true;
        self.de = atual;
        self.para = escuridao;
        self.inicio = Some(Instant::now());
        self.duracao = segundos.max(1.0e-3);
        self.zerar = false;
    }
    fn clarear(&mut self, segundos: f64) {
        if !self.ativo {
            return;
        }
        self.de = self.valor();
        self.para = 0.0;
        self.inicio = Some(Instant::now());
        self.duracao = segundos.max(1.0e-3);
        self.zerar = true;
    }
    fn atualizar(&mut self) {
        if self.ativo && self.zerar && !self.animando() {
            *self = Escuro::default();
        }
    }
}

/// Um tremor de tela (`TremorTela.Abalo`).
struct Abalo {
    c: [f64; 3],
    raio: f32,
    quando: Instant,
    ganho: f32,
}

struct Agendado {
    quando: Instant,
    som: SoundPlay,
}

#[derive(Default)]
struct Pipelines {
    sol_disco: Option<RenderPipelineRef>,
    sol_halo: Option<RenderPipelineRef>,
    lua_disco: Option<RenderPipelineRef>,
    lua_halo: Option<RenderPipelineRef>,
}

#[derive(Default)]
struct Visual {
    corpos: HashMap<u32, CorpoC>,
    // `SolCliente`
    fora: bool,
    efetivo: bool,
    entidade_esperada: i32,
    pedido: Option<Instant>,
    volta: Option<Instant>,
    duracao: f32,
    escuridao: f32,
    fade_volta: f32,
    troca: Option<Instant>,
    subindo_id: i32,
    subindo_limite: Option<Instant>,
    corpo_fora: u8,
    escuro: Escuro,
    /// O escurecimento é o da Eletrocinese (`Escurecimento.de("eletro")`).
    escuro_eletro: bool,
    abalos: Vec<Abalo>,
    agendados: Vec<Agendado>,
    bracos: HashMap<i32, Instant>,
    braco_local: Option<Instant>,
    pipelines: Pipelines,
    ultimo_tick: Option<Instant>,
}

static VISUAL: LazyLock<Mutex<Visual>> = LazyLock::new(|| {
    Mutex::new(Visual {
        entidade_esperada: -1,
        subindo_id: -1,
        duracao: 6.0,
        escuridao: 1.0,
        fade_volta: 2.0,
        ..Default::default()
    })
});

fn visual() -> std::sync::MutexGuard<'static, Visual> {
    VISUAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn som(nome: &str) -> String {
    format!("hand_of_god:{nome}")
}

/// `Pontual` num ponto do mundo.
fn som_em(nome: &str, pos: [f64; 3], volume: f32, tom: f32) -> SoundPlay {
    SoundPlay::at(&som(nome), SoundSource::Players, pos)
        .with_volume(volume)
        .with_pitch(tom)
}

/// `Pontual.global`: no ouvido, sem cair com a distância.
fn som_global(nome: &str, volume: f32, tom: f32) -> SoundPlay {
    let mut s = SoundPlay::ui(&som(nome)).with_volume(volume).with_pitch(tom);
    s.source = SoundSource::Players;
    s
}

fn tocar(host: &dyn ClientHost, s: &SoundPlay) -> Option<SoundRef> {
    host.play_local_sound(s, 0)
}

// ---- Nomes dos sons de cada corpo (`CorpoCliente`) --------------------------------------------

pub fn som_carga(c: Corpo) -> &'static str {
    if c.lua() { "lua_carga" } else { "carga" }
}
fn som_soltar(c: Corpo) -> &'static str {
    if c.lua() { "lua_soltar" } else { "soltar" }
}
fn som_chegada(c: Corpo) -> &'static str {
    if c.lua() { "lua_chegada" } else { "chegada" }
}
fn som_zumbido(c: Corpo) -> &'static str {
    if c.lua() { "lua_zumbido" } else { "zumbido" }
}
fn som_arremesso(c: Corpo) -> &'static str {
    if c.lua() { "lua_arremesso" } else { "arremesso" }
}
fn som_voo(c: Corpo) -> &'static str {
    if c.lua() { "lua_voo" } else { "voo" }
}
fn som_volta(c: Corpo) -> &'static str {
    if c.lua() { "lua_volta" } else { "volta_dia" }
}
fn camadas_impacto(c: Corpo) -> [&'static str; 5] {
    if c.lua() {
        ["lua_impacto_sugar", "lua_impacto_estalo", "lua_impacto_queda", "lua_impacto_corpo", "lua_impacto_ronco"]
    } else {
        ["impacto_sugar", "impacto_estalo", "impacto_queda", "impacto_corpo", "impacto_ronco"]
    }
}

// ---- Pacotes ---------------------------------------------------------------------------------

/// Os corpos da dimensão chegaram (o tick da entidade no cliente).
pub fn corpos(msg: rede::Corpos) {
    let mut v = visual();
    let agora = Instant::now();
    for c in v.corpos.values_mut() {
        c.vivo = false;
    }
    for novo in msg.lista {
        match v.corpos.get_mut(&novo.id) {
            Some(c) => {
                c.anterior = c.v.pos;
                c.raio_anterior = c.v.raio;
                if c.v.estado != novo.estado {
                    c.idade_estado = 0;
                } else {
                    c.idade_estado += 1;
                }
                c.v = novo;
                c.ticks += 1;
                c.vivo = true;
            }
            None => {
                let id = novo.id;
                v.corpos.insert(
                    id,
                    CorpoC {
                        anterior: novo.pos,
                        raio_anterior: novo.raio,
                        idade_estado: novo.idade,
                        v: novo,
                        visto_em: agora,
                        ticks: 0,
                        estado_visto: None,
                        subida_inicio: None,
                        subida_p0: [0.0; 3],
                        subida_r0: 0.0,
                        subida_alfa0: 0.0,
                        subida_da_cratera: false,
                        subida_chegou: false,
                        rastro: VecDeque::new(),
                        rachaduras: None,
                        cobertura_vista: 0.0,
                        zumbido: None,
                        voo: None,
                        descida: None,
                        vivo: true,
                    },
                );
            }
        }
    }
}

/// `SolCliente.solFora`.
pub fn sol_fora(host: &mut dyn ClientHost, msg: rede::SolFora) {
    let dia = host.clock().map_or(6000.0, |c| c.day_time as f64);
    let mut v = visual();
    v.duracao = msg.duracao_escuro;
    v.escuridao = msg.escuridao;
    v.fade_volta = msg.fade_volta;
    if msg.fora {
        v.corpo_fora = msg.corpo;
        v.fora = true;
        v.efetivo = false;
        v.entidade_esperada = msg.entidade;
        v.pedido = Some(Instant::now());
        v.volta = None;
        atualizar_troca(host, &mut v, dia);
    } else {
        let estava = v.fora;
        v.fora = false;
        v.efetivo = false;
        v.entidade_esperada = -1;
        if estava {
            let subindo = msg.subida > 0.0 && v.corpos.contains_key(&(msg.entidade.max(0) as u32));
            if subindo {
                v.subindo_id = msg.entidade;
                v.subindo_limite = Some(Instant::now() + Duration::from_secs_f32(msg.subida + 3.0));
                v.volta = None;
            } else {
                v.volta = Some(Instant::now());
            }
            let corpo = Corpo::de(v.corpo_fora);
            let dur = v.duracao as f64;
            if !corpo.lua() {
                v.escuro.clarear(dur);
            }
            // `SonsSol.voltaDia`.
            let total = if corpo.lua() { 5.5 } else { 6.0 };
            let tom = if subindo { (total / msg.subida).clamp(0.5, 2.0) } else { 1.0 };
            drop(v);
            tocar(host, &som_global(som_volta(corpo), 1.0, tom));
        }
    }
}

/// `SolCliente.atualizar`: a troca vale quando o corpo aparece (ou meio segundo depois).
fn atualizar_troca(host: &dyn ClientHost, v: &mut Visual, dia: f64) {
    if !v.fora || v.efetivo {
        return;
    }
    let chegou = v.entidade_esperada >= 0 && v.corpos.contains_key(&(v.entidade_esperada as u32));
    if chegou || v.pedido.is_none_or(|p| p.elapsed() > Duration::from_millis(500)) {
        v.efetivo = true;
        v.troca = Some(Instant::now());
        let corpo = Corpo::de(v.corpo_fora);
        let (dur, esc) = (v.duracao as f64, v.escuridao as f64);
        if !corpo.lua() {
            v.escuro.escurecer(dia, dur, esc);
        }
        // `SonsSol.troca`.
        tocar(host, &som_global(som_soltar(corpo), 1.0, 1.0));
    }
}

fn ceu_escondido(v: &Visual) -> bool {
    (v.fora && v.efetivo) || subindo(v)
}

fn subindo(v: &Visual) -> bool {
    if v.subindo_id < 0 {
        return false;
    }
    let Some(c) = v.corpos.get(&(v.subindo_id as u32)) else { return false };
    !c.subida_chegou && v.subindo_limite.is_some_and(|l| Instant::now() < l)
}

/// `SolCliente.fadeVolta`.
fn fade_volta(v: &Visual, corpo: u8) -> f32 {
    if corpo != v.corpo_fora || v.fora || v.fade_volta <= 0.0 {
        return 1.0;
    }
    let Some(t) = v.volta else { return 1.0 };
    let p = (t.elapsed().as_secs_f32() / v.fade_volta).clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

/// `CeuCliente.visibilidade`.
fn visibilidade_ceu(v: &Visual, corpo: u8) -> f32 {
    for c in v.corpos.values() {
        if c.v.corpo == corpo && c.vivo && c.estado() != Estado::Voltando {
            return 0.0;
        }
    }
    if v.corpo_fora == corpo && ceu_escondido(v) {
        return 0.0;
    }
    fade_volta(v, corpo)
}

/// Para o gesto: o céu está sem o corpo, ou ainda há um corpo no cliente.
/// `EletroCliente.clima`: o céu escurece (`escurecerCeu` 0,55 em 1,5 s) enquanto a tempestade
/// durar, se outro poder já não o escureceu, e clareia em 3 s no fim.
pub fn escurecer_eletro(host: &dyn ClientHost, ligado: bool) {
    let dia = host.clock().map_or(6000.0, |c| c.day_time as f64);
    let mut v = visual();
    if ligado {
        if v.escuro.ativo && !v.escuro_eletro {
            return;
        }
        v.escuro.escurecer(dia, 1.5, 0.55);
        v.escuro_eletro = true;
    } else if v.escuro_eletro {
        v.escuro.clarear(3.0);
        v.escuro_eletro = false;
    }
}

pub fn ceu_ocupado() -> bool {
    let v = visual();
    ceu_escondido(&v) || v.corpos.values().any(|c| c.vivo)
}

/// `ClienteGesto.donoDeUmSol` e `solNaMaoSemGesto`.
pub fn dono_de_um_sol(eu: i32) -> (bool, bool) {
    let v = visual();
    let mut dono = false;
    let mut segurando = false;
    for c in v.corpos.values() {
        if c.v.dono == eu && c.vivo && c.estado() != Estado::Voltando {
            dono = true;
            if c.estado() == Estado::Segurando {
                segurando = true;
            }
        }
    }
    (dono, segurando)
}

/// `Rede.Impacto` → `EfeitosImpacto.iniciar`.
pub fn impacto(host: &mut dyn ClientHost, msg: rede::Impacto) {
    let Some(cam) = host.camera().map(|c| c.position) else { return };
    let d = dist(cam, msg.pos);
    if d > 640.0 {
        return;
    }
    let corpo = Corpo::de(msg.corpo);
    let raio = msg.raio.max(2.0);
    let agora = Instant::now();
    let mut v = visual();
    // Tremor: chega com a onda de choque.
    let dh = ((cam[0] - msg.pos[0]).powi(2) + (cam[2] - msg.pos[2]).powi(2)).sqrt();
    let atraso = crate::efeitos::chegada(dh, raio);
    v.abalos.push(Abalo {
        c: msg.pos,
        raio,
        quando: agora + Duration::from_secs_f32(atraso),
        ganho: 1.0,
    });
    // Sons (`SonsSol.impactoProprio`).
    let sil = 0.4f32;
    let camadas = camadas_impacto(corpo);
    if d < 128.0 {
        let t0 = agora + Duration::from_secs_f32(sil);
        v.agendados.push(Agendado {
            quando: agora,
            som: som_em(camadas[0], msg.pos, 1.0, (0.42 / sil).clamp(0.5, 2.0)),
        });
        for (k, atraso) in [(1usize, 0u64), (2, 0), (3, 20), (4, 100)] {
            v.agendados.push(Agendado {
                quando: t0 + Duration::from_millis(atraso),
                som: som_em(camadas[k], msg.pos, 1.0, 1.0),
            });
        }
        if !corpo.lua() {
            v.agendados.push(Agendado {
                quando: t0 + Duration::from_millis(1500),
                som: som_em("brasas", msg.pos, 1.0, 1.0),
            });
        } else if LUA_ROXA {
            v.agendados.push(Agendado {
                quando: t0,
                som: som_em("energia_impacto", msg.pos, 1.0, 1.0),
            });
        }
        if d < 40.0 {
            v.agendados.push(Agendado {
                quando: t0 + Duration::from_millis(50),
                som: som_global("zumbido_ouvido", 0.7, 1.0),
            });
            let _ = host.muffle_sounds(0.85, 900.0, 60, &["hand_of_god:"]);
        }
    } else {
        let atraso = Duration::from_secs_f64(d / VELOCIDADE_SOM);
        let vol = clamp(1.0 - (d - 128.0) / 1100.0, 0.15, 1.0) as f32;
        let longe = if corpo.lua() { "lua_impacto_longe" } else { "impacto_longe" };
        v.agendados.push(Agendado {
            quando: agora + atraso,
            som: som_global(longe, vol, 1.0),
        });
    }
    if !corpo.lua() {
        let vol = queda(d, raio);
        if vol > 0.05 {
            let chega = agora + Duration::from_secs_f32(crate::efeitos::chegada(dh, raio));
            let quando = chega.checked_sub(Duration::from_millis(700)).unwrap_or(agora).max(agora);
            v.agendados.push(Agendado {
                quando,
                som: som_global("onda_choque", (vol * 1.2).min(1.0), 1.0),
            });
        }
    }
    drop(v);
    // Os quadros invertidos, o clarão, a onda de choque e a explosão.
    crate::efeitos::impacto(host, msg.pos, raio, corpo.lua(), corpo.lua() && LUA_ROXA, d);
}

/// `TremorTela.queda`.
fn queda(d: f64, raio: f32) -> f32 {
    let x = d / (3.0 * raio.max(4.0) as f64);
    (1.0 / (1.0 + x * x)) as f32
}

/// `BracoCliente.solNaMao`: o corpo que `entidade` puxa ou segura, onde ele está no quadro.
pub fn sol_na_mao(entidade: i32, parcial: f32) -> Option<[f64; 3]> {
    let v = visual();
    v.corpos
        .values()
        .find(|c| c.vivo && c.v.dono == entidade && matches!(c.estado(), Estado::Puxando | Estado::Segurando))
        .map(|c| c.pos(parcial))
}

/// `ClienteSol.corNeblina`: com a noite descendo, a névoa do mundo vai para a cor da noite.
pub fn cor_neblina(host: &dyn ClientHost, event: &mut mod_api::ComputeFogColorEvent<'_>) {
    if event.fog_type != mod_api::client::fog::FogType::Atmospheric {
        return;
    }
    if let Some(cam) = host.camera().map(|c| c.position) {
        crate::eletro_cli::cor_neblina(cam, &mut event.rgb);
    }
    let a = ceu::cores();
    if a <= 0.0 {
        return;
    }
    if host.camera().is_none_or(|c| c.dimension != "minecraft:overworld") {
        return;
    }
    let dia = host.clock().map_or(6000.0, |c| c.day_time as f64);
    let t = fracao_dia(dia) as f32;
    let b = ((t * std::f32::consts::TAU).cos() * 2.0 + 0.5).clamp(0.0, 1.0);
    let rg = 0.06 / (b * 0.94 + 0.06);
    let bl = 0.09 / (b * 0.91 + 0.09);
    let m = |x: f32| 1.0 + (x - 1.0) * a;
    event.rgb[0] *= m(rg);
    event.rgb[1] *= m(rg);
    event.rgb[2] *= m(bl);
}

/// `Rede.Braco`: quem está com o braço estendido.
pub fn braco(msg: rede::Braco) {
    let mut v = visual();
    if msg.estendido {
        v.bracos.entry(msg.jogador).or_insert_with(Instant::now);
    } else {
        v.bracos.remove(&msg.jogador);
    }
}

/// `BracoCliente.extensao`: 0 a 1, o braço subindo em um quarto de segundo.
pub fn extensao_braco(entidade: i32, eu: i32, local_ativo: bool) -> f32 {
    let mut v = visual();
    let inicio = if entidade == eu {
        let dono = v.corpos.values().any(|c| c.vivo && c.v.dono == eu && c.estado().na_mao());
        let local = local_ativo || dono;
        if !local {
            v.braco_local = None;
            return 0.0;
        }
        *v.braco_local.get_or_insert_with(Instant::now)
    } else {
        match v.bracos.get(&entidade) {
            Some(i) => *i,
            None => return 0.0,
        }
    };
    let p = (inicio.elapsed().as_secs_f32() / 0.25).clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

/// `Rede.Resetar` e a saída do mundo.
pub fn resetar() {
    let mut v = visual();
    let p = std::mem::take(&mut v.pipelines);
    *v = Visual {
        entidade_esperada: -1,
        subindo_id: -1,
        duracao: 6.0,
        escuridao: 1.0,
        fade_volta: 2.0,
        pipelines: p,
        ..Default::default()
    };
    ceu::definir_visibilidade(0, 1.0);
    ceu::definir_visibilidade(1, 1.0);
    ceu::definir_deslocamento(0);
    ceu::definir_cores(0.0);
    drop(v);
    crate::efeitos::limpar();
}

pub fn definir_pipelines(pega: impl Fn(&Identifier) -> Option<RenderPipelineRef>) {
    let pega = |id: &str| Identifier::parse(id).ok().and_then(|i| pega(&i));
    let mut v = visual();
    v.pipelines = Pipelines {
        sol_disco: pega(PIPE_SOL_DISCO),
        sol_halo: pega(PIPE_SOL_HALO),
        lua_disco: pega(PIPE_LUA_DISCO),
        lua_halo: pega(PIPE_LUA_HALO),
    };
}

// ---- O tick do cliente -----------------------------------------------------------------------

pub fn tick(host: &mut dyn ClientHost) {
    crate::efeitos::tick(host);
    let dia = host.clock().map_or(6000.0, |c| c.day_time as f64);
    let mut tocar_agora: Vec<SoundPlay> = Vec::new();
    let mut parar: Vec<SoundRef> = Vec::new();
    {
        let mut v = visual();
        v.ultimo_tick = Some(Instant::now());
        atualizar_troca(host, &mut v, dia);
        v.escuro.atualizar();
        // Os corpos que sumiram do servidor.
        let mortos: Vec<u32> = v.corpos.iter().filter(|(_, c)| !c.vivo).map(|(k, _)| *k).collect();
        for k in mortos {
            if let Some(c) = v.corpos.remove(&k) {
                parar.extend([c.zumbido, c.voo, c.descida].into_iter().flatten());
            }
        }
        // `SonsSol.aoTick`: o som de cada mudança de estado.
        for c in v.corpos.values_mut() {
            let e = c.estado();
            let corpo = c.corpo();
            let p = c.v.pos;
            if c.estado_visto != Some(e) {
                c.estado_visto = Some(e);
                match e {
                    Estado::Puxando => {
                        let tom = (2.5 / TEMPO_VIAGEM as f32).clamp(0.5, 2.0);
                        if !corpo.lua() {
                            tocar_agora.push(som_em("descida", p, 1.0, tom));
                        } else if LUA_ROXA {
                            tocar_agora.push(som_em("energia_descida", p, 1.0, tom));
                        }
                    }
                    Estado::Segurando => {
                        tocar_agora.push(som_em(som_chegada(corpo), p, 1.0, 1.0));
                        tocar_agora.push(som_em(som_zumbido(corpo), p, 1.0, 1.0).looping(0));
                        if corpo.lua() && LUA_ROXA {
                            tocar_agora.push(som_em("energia_pulso", p, 1.0, 1.0).looping(0));
                        }
                    }
                    Estado::Arremessado => {
                        if let Some(z) = c.zumbido.take() {
                            parar.push(z);
                        }
                        tocar_agora.push(som_em(som_arremesso(corpo), p, 1.0, 1.0));
                        if corpo.lua() && LUA_ROXA {
                            tocar_agora.push(som_em("energia_chiado", p, 1.0, 1.0));
                        }
                        tocar_agora.push(som_em(som_voo(corpo), p, 1.0, 1.0).looping(0));
                    }
                    Estado::Voltando => {
                        parar.extend([c.zumbido.take(), c.voo.take()].into_iter().flatten());
                    }
                    Estado::Renascendo => {
                        let tom = (1.5 / c.v.brilho.max(0.1)).clamp(0.5, 2.0);
                        tocar_agora.push(som_em(som_carga(corpo), p, 4.0, tom));
                    }
                }
            }
        }
        // Os sons que chegaram na hora.
        let agora = Instant::now();
        let mut i = 0;
        while i < v.agendados.len() {
            if v.agendados[i].quando <= agora {
                tocar_agora.push(v.agendados.swap_remove(i).som);
            } else {
                i += 1;
            }
        }
        v.abalos.retain(|a| a.quando.elapsed().as_secs_f32() <= 0.9 || a.quando > agora);
    }
    for s in parar {
        s.stop(host);
    }
    for s in tocar_agora {
        let laco = s.looping;
        let nome = s.identifier.clone();
        let r = tocar(host, &s);
        if laco && let Some(r) = r {
            // Guarda o som contínuo no corpo dele, para parar e seguir.
            let mut v = visual();
            for c in v.corpos.values_mut() {
                if dist(c.v.pos, s.position) < 1.0e-3 {
                    if nome.contains("voo") {
                        c.voo = Some(r);
                    } else {
                        c.zumbido = Some(r);
                    }
                }
            }
        }
    }
    // Os sons contínuos seguem o corpo.
    let seguir: Vec<(SoundRef, [f64; 3])> = {
        let v = visual();
        v.corpos
            .values()
            .flat_map(|c| [c.zumbido, c.voo].into_iter().flatten().map(move |s| (s, c.v.pos)))
            .collect()
    };
    for (s, p) in seguir {
        s.move_to(host, p);
    }
}

// ---- O quadro --------------------------------------------------------------------------------

/// A cada quadro, antes do céu: o que o mixin do céu vai ler.
pub fn quadro(pulso: Option<(u8, f32)>) {
    let mut v = visual();
    // `SubidaSol.atualizar`.
    let agora = Instant::now();
    for c in v.corpos.values_mut() {
        if c.estado() != Estado::Voltando || c.v.subida <= 0.0 {
            continue;
        }
        if c.subida_inicio.is_none() {
            c.subida_inicio = Some(agora);
            c.subida_p0 = c.v.pos;
            c.subida_r0 = c.v.raio;
            c.subida_da_cratera = c.v.raio_cratera > 0.0;
        }
        if !c.subida_chegou && c.subida_inicio.is_some_and(|i| i.elapsed().as_secs_f32() >= c.v.subida) {
            c.subida_chegou = true;
        }
    }
    let vs = visibilidade_ceu(&v, 0);
    let vl = visibilidade_ceu(&v, 1);
    ceu::definir_visibilidade(0, vs);
    ceu::definir_visibilidade(1, vl);
    // Sem shader o jar escurece pelo canal CORES (céu, luz, estrelas, nuvens); o horário só anda
    // com shader pack.
    ceu::definir_cores(if v.escuro.ativo { v.escuro.valor() as f32 } else { 0.0 });
    ceu::definir_deslocamento(0);
    let (corpo, p) = pulso.unwrap_or((0, 0.0));
    ceu::definir_escala(0, if corpo == 0 { 1.0 + 0.18 * p } else { 1.0 });
    ceu::definir_escala(1, if corpo == 1 { 1.0 + 0.18 * p } else { 1.0 });
}

/// A direção de um corpo no céu: a que o céu desenhou, ou a conta do relógio.
pub fn direcao_corpo(host: &dyn ClientHost, corpo: Corpo) -> [f64; 3] {
    if let Some(d) = ceu::direcao(corpo.byte()) {
        return d;
    }
    let dia = host.clock().map_or(6000.0, |c| c.day_time as f64);
    let s = direcao_sol(dia);
    if corpo.lua() { mul(s, -1.0) } else { s }
}

struct Base {
    dir: [f64; 3],
    cima: [f64; 3],
}

fn base_camera(view: &mod_api::WorldRenderView<'_>) -> Base {
    let l = view.camera_left();
    let u = view.camera_up();
    Base {
        dir: [-l[0] as f64, -l[1] as f64, -l[2] as f64],
        cima: [u[0] as f64, u[1] as f64, u[2] as f64],
    }
}

/// Um quad de frente para a câmera com `uv` de -s a s.
fn billboard(b: &Base, c: [f64; 3], h: f64, s: f32, cor: u32) -> PipelineQuad {
    let (r, u) = (mul(b.dir, h), mul(b.cima, h));
    PipelineQuad::new(
        [
            sub(sub(c, r), u),
            add(sub(c, u), r),
            add(add(c, r), u),
            add(sub(c, r), u),
        ],
        [[-s, -s], [s, -s], [s, s], [-s, s]],
        cor,
    )
}

fn byte(v: f32) -> u32 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u32
}

/// As cores dos vértices levam os parâmetros do shader (a mesma cor nos quatro cantos).
fn argb(a: f32, r: f32, g: f32, b: f32) -> u32 {
    byte(a) << 24 | byte(r) << 16 | byte(g) << 8 | byte(b)
}

/// `SolRenderer.renderJogo` e `renderCratera`, pelo `submit_custom_geometry`.
pub fn desenhar(host: &dyn ClientHost, event: &mut mod_api::SubmitCustomGeometryEvent<'_>) {
    let view = event.view;
    let parcial = view.partial_tick;
    let cam = view.camera_position();
    let base = base_camera(view);
    let mut v = visual();
    let pipes = (v.pipelines.sol_disco, v.pipelines.sol_halo, v.pipelines.lua_disco, v.pipelines.lua_halo);
    let mut sol_disco = Vec::new();
    let mut sol_halo = Vec::new();
    let mut lua_disco = Vec::new();
    let mut lua_halo = Vec::new();
    let mut fx = Fx::default();
    let mut lentes: Vec<efeitos::Lente> = Vec::new();
    let t_jogo = (view.game_time as f64 + parcial as f64) / 20.0;
    let dist_troca = DISTANCIA_TROCA.max(16.0);
    let mut sem_pipeline = Vec::new();
    for c in v.corpos.values_mut() {
        if !c.vivo {
            continue;
        }
        let corpo = c.corpo();
        let lua = corpo.lua();
        if let Some(l) = lente_do(c, parcial) {
            lentes.push(l);
        }
        if c.estado() == Estado::Renascendo {
            cratera(host, c, parcial, &base, cam, &mut fx, t_jogo);
            continue;
        }
        let mut pos = c.pos(parcial);
        let mut r = c.raio(parcial) as f64;
        let mut k = c.crossfade();
        let mut some = if c.estado() == Estado::Voltando {
            1.0 - ((c.idade_estado as f32 + parcial) / 10.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        if c.estado() == Estado::Voltando && c.v.subida > 0.0 {
            if c.subida_chegou {
                continue;
            }
            some = 1.0;
            // `SubidaSol.quadro`.
            if let Some(ini) = c.subida_inicio {
                let total = c.v.subida;
                let tau = ini.elapsed().as_secs_f32();
                let andar = (total - 0.15).max(0.1);
                let u = (tau / andar).clamp(0.0, 1.0);
                let e = 0.5 - 0.5 * (std::f32::consts::PI * u).cos();
                let d = direcao_corpo(host, corpo);
                let fim = add(cam, mul(d, dist_troca));
                let p0 = c.subida_p0;
                let ctrl = add(p0, [0.0, 0.45 * dist(fim, p0), 0.0]);
                pos = bezier(p0, ctrl, fim, e as f64);
                let tan_ceu = if lua { LUA_DISCO_VANILLA } else { tamanho_por_distancia_sol() };
                let alfa_ceu = tan_ceu.atan();
                let dist_cam = dist(pos, cam).max(0.5);
                if c.subida_alfa0 == 0.0 {
                    c.subida_alfa0 = (c.subida_r0 as f64 / dist(c.subida_p0, cam).max(0.5)).atan() as f32;
                }
                r = if u >= 1.0 {
                    dist_troca * tan_ceu
                } else if c.subida_da_cratera {
                    let grande = (c.v.raio_cratera * 0.22).max(1.5) as f64;
                    let e_pico = 0.5 - 0.5 * (0.5654867f64).cos();
                    let e = e as f64;
                    if e < e_pico {
                        let g = e / e_pico;
                        lerp(g * g * (3.0 - 2.0 * g), 0.25, grande)
                    } else {
                        let p_pico = bezier(p0, ctrl, fim, e_pico);
                        let alfa_pico = (grande / dist(p_pico, cam).max(0.5)).atan();
                        let w = (e - e_pico) / (1.0 - e_pico);
                        dist_cam * lerp(w, alfa_pico, alfa_ceu).tan()
                    }
                } else {
                    dist_cam * lerp(e as f64, c.subida_alfa0 as f64, alfa_ceu).tan()
                };
                k = k.min(((andar - tau) / 0.5).clamp(0.0, 1.0));
                let forca = ((andar - tau) / 0.6).clamp(0.0, 1.0);
                rastro(c, pos, r as f32, forca, cam, &mut fx, lua);
            }
        }
        if dist(cam, pos) < r * 1.05 || some <= 0.0 || r <= 0.0 {
            continue;
        }
        if lua {
            let cob = c.cobertura();
            let fase = c.v.fase as f32 / 7.0;
            // O disco: R = mistura com a lua do céu, G = fase, B = energia, A = visível.
            let rs = r * some as f64;
            lua_disco.push(billboard(&base, pos, rs * 1.08, 1.08, argb(1.0, k, fase, cob)));
            lua_halo.push(billboard(&base, pos, rs * 5.0, 5.0, argb(1.0, k * some, cob * some, 0.0)));
        } else {
            // O disco: R = mistura com o sol do céu (`k`), A = visível; o halo: R coroa, G céu.
            let rs = r * some as f64;
            sol_disco.push(billboard(&base, pos, rs * 4.0, 4.0, argb(1.0, k, 0.0, 0.0)));
            sol_halo.push(billboard(&base, pos, rs * 0.9609375 * 9.0, 9.0, argb(1.0, k, 0.0, 0.0)));
        }
        if pipes.0.is_none() {
            sem_pipeline.push((pos, r, lua));
        }
    }
    drop(v);
    let d = &mut *event.draw;
    if let Some(p) = pipes.1
        && !sol_halo.is_empty()
    {
        let _ = d.pipeline_quads(p, &sol_halo);
    }
    if let Some(p) = pipes.3
        && !lua_halo.is_empty()
    {
        let _ = d.pipeline_quads(p, &lua_halo);
    }
    if let Some(p) = pipes.0
        && !sol_disco.is_empty()
    {
        let _ = d.pipeline_quads(p, &sol_disco);
    }
    if let Some(p) = pipes.2
        && !lua_disco.is_empty()
    {
        let _ = d.pipeline_quads(p, &lua_disco);
    }
    // As fitas e os brilhos (rachaduras, rastro), a lente, a onda de choque e a inversão.
    efeitos::desenhar_brilho(d, &fx.brilho);
    efeitos::desenhar_fita(d, &fx.fita);
    efeitos::desenhar_lente(view, &lentes, d);
    efeitos::desenhar_onda(host, cam, d);
    efeitos::desenhar_inversao(view, d);
    // Sem os shaders (pacote recusado): um disco liso, para o corpo nunca sumir.
    if !sem_pipeline.is_empty() {
        let mut quads = Vec::new();
        for (pos, r, lua) in sem_pipeline {
            let cor = if lua { 0xFFD8_E0F0 } else { 0xFFFF_E9A0 };
            let n = 24;
            for i in 0..n {
                let a0 = std::f64::consts::TAU * i as f64 / n as f64;
                let a1 = std::f64::consts::TAU * (i + 1) as f64 / n as f64;
                let p0 = add(pos, add(mul(base.dir, r * a0.cos()), mul(base.cima, r * a0.sin())));
                let p1 = add(pos, add(mul(base.dir, r * a1.cos()), mul(base.cima, r * a1.sin())));
                quads.push(mod_api::WorldQuad::new([pos, p0, p1, pos], cor, WorldDepth::Tested));
            }
        }
        let _ = d.quads(&quads);
    }
}

fn bezier(a: [f64; 3], b: [f64; 3], c: [f64; 3], t: f64) -> [f64; 3] {
    let m = 1.0 - t;
    add(add(mul(a, m * m), mul(b, 2.0 * m * t)), mul(c, t * t))
}

/// O rastro do voo e da subida (`SolRenderer.rastroSubida`): a fita de frente para a câmera,
/// afinando com a idade, e o brilho dela 2,6 vezes mais largo.
fn rastro(c: &mut CorpoC, pos: [f64; 3], r: f32, forca: f32, cam: [f64; 3], fx: &mut Fx, lua: bool) {
    let agora = Instant::now();
    c.rastro.push_back((pos, r, agora));
    while c.rastro.front().is_some_and(|f| f.2.elapsed().as_secs_f32() > 0.6) {
        c.rastro.pop_front();
    }
    while c.rastro.len() > 200 {
        c.rastro.pop_front();
    }
    let ganho = 1.0f32;
    if c.rastro.len() < 3 || forca <= 0.0 {
        return;
    }
    let cr: [[f32; 3]; 2] = if lua {
        [[0.9, 0.95, 1.0], [0.55, 0.7, 1.0]]
    } else {
        [[1.0, 0.92, 0.75], [1.0, 0.5, 0.15]]
    };
    let tira: Vec<efeitos::Ponto> = c
        .rastro
        .iter()
        .map(|(p, rr, t)| {
            let f = 1.0 - (t.elapsed().as_secs_f32() / 0.6).clamp(0.0, 1.0);
            efeitos::Ponto { p: *p, w: rr * 1.1 * f, cor: cr[0], a: f * forca * ganho.min(1.0) }
        })
        .collect();
    let brilho = efeitos::escalada(&tira, 2.6, 0.55, cr[1], 0.7);
    efeitos::fita(&brilho, cam, false, &mut fx.brilho);
    efeitos::fita(&tira, cam, false, &mut fx.fita);
}

/// As fitas e os brilhos do quadro.
#[derive(Default)]
struct Fx {
    brilho: Vec<PipelineQuad>,
    fita: Vec<PipelineQuad>,
}

/// `SolRenderer.renderCratera`: as rachaduras incandescentes (fitas deitadas no chão, com o
/// brilho 4,5 vezes mais largo) e os dois brilhos subindo do fundo.
fn cratera(host: &dyn ClientHost, c: &mut CorpoC, parcial: f32, base: &Base, cam: [f64; 3], fx: &mut Fx, t: f64) {
    let lua = c.corpo().lua();
    let ganho = 1.0f32;
    let cc: [[f32; 3]; 3] = if lua {
        [[0.45, 0.65, 1.0], [0.85, 0.93, 1.0], [0.35, 0.55, 1.0]]
    } else {
        [[1.0, 0.5, 0.12], [1.0, 0.95, 0.75], [1.0, 0.45, 0.1]]
    };
    let b = c.v.brilho.max(0.05);
    let g = ((c.idade_estado as f32 + parcial) / (b * 20.0)).clamp(0.0, 1.0);
    let rc = c.v.raio_cratera.max(4.0);
    let pos = c.v.pos;
    if c.rachaduras.is_none() {
        c.rachaduras = Some(rachaduras(host, c.v.id, pos, rc as f64));
    }
    let vis = (g * 1.3).clamp(0.0, 1.0);
    let quente = g;
    let mix = |k: usize| cc[0][k] + (cc[1][k] - cc[0][k]) * quente;
    if let Some(rs) = &c.rachaduras {
        for (n, pts) in rs.iter().enumerate() {
            let np = pts.len();
            let vis_c = if n >= 9 { ((vis - 0.35) / 0.65).clamp(0.0, 1.0) } else { vis };
            let ate = ((np as f32) * vis_c).round() as usize;
            if ate < 2 {
                continue;
            }
            let tira: Vec<efeitos::Ponto> = (0..ate.min(np))
                .map(|j| {
                    let s = j as f32 / (np - 1).max(1) as f32;
                    let pisca = 0.82 + 0.18 * ((t * 13.0) as f32 + n as f32 * 2.1 + j as f32 * 0.7).sin();
                    let largura = (0.32 + 0.3 * g) * (1.0 - 0.6 * s) * if n >= 9 { 0.7 } else { 1.0 };
                    let a = ((0.35 + 0.65 * g) * pisca * ganho).min(1.0) * if j + 3 > ate { 0.5 } else { 1.0 };
                    efeitos::Ponto { p: pts[j], w: largura, cor: [mix(0), mix(1), mix(2)], a }
                })
                .collect();
            let brilho = efeitos::escalada(&tira, 4.5, 0.5, cc[2], 0.6);
            efeitos::fita(&brilho, cam, true, &mut fx.brilho);
            efeitos::fita(&tira, cam, true, &mut fx.fita);
        }
    }
    let centro = add(pos, [0.0, 1.2, 0.0]);
    efeitos::brilho(
        centro,
        (rc * (0.12 + 0.38 * g)) as f64,
        [cc[2][0], (cc[2][1] + 0.1).min(1.0), cc[2][2]],
        (0.85 * g * g * ganho).min(1.0),
        base.dir,
        base.cima,
        &mut fx.brilho,
    );
    efeitos::brilho(centro, (0.8 + 3.2 * g) as f64, cc[1], ((0.3 + 0.7 * g) * g * ganho).min(1.0), base.dir, base.cima, &mut fx.brilho);
}

/// `SolRenderer.rachaduras`: nove rachaduras e seus galhos, seguindo o chão.
fn rachaduras(host: &dyn ClientHost, id: u32, c: [f64; 3], rc: f64) -> Vec<Vec<[f64; 3]>> {
    let mut s: u64 = (id as u64).wrapping_mul(7919).wrapping_add(17) | 1;
    let mut f = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    let nivel = host.camera().map(|cam| cam.dimension).and_then(|d| host.level(&d));
    let chao = |x: f64, z: f64| -> f64 {
        let (bx, bz) = (x.floor() as i32, z.floor() as i32);
        let mut h = None;
        if let Some(l) = nivel {
            let _ = l.visit_surface_heights(host, &[(bx, bz)], mod_api::Heightmap::MotionBlocking, &mut |_, y| {
                h = y;
                std::ops::ControlFlow::Break(())
            });
        }
        h.map_or(c[1] + 0.06, |y| y as f64 + 0.06)
    };
    let linha = |ang: f64, x0: f64, z0: f64, comp: f64, f: &mut dyn FnMut() -> f64| -> Vec<[f64; 3]> {
        let n = ((comp / 0.8).ceil() as usize).max(3);
        let (ca, sa) = (ang.cos(), ang.sin());
        let mut lado = 0.0;
        (0..n)
            .map(|j| {
                let rho = comp * j as f64 / (n - 1) as f64;
                lado += (f() - 0.5) * 0.9;
                lado *= 0.85;
                let x = x0 + ca * rho - sa * lado;
                let z = z0 + sa * rho + ca * lado;
                [c[0] + x, chao(c[0] + x, c[2] + z), c[2] + z]
            })
            .collect()
    };
    let mut lista = Vec::new();
    let mut ramos = Vec::new();
    for k in 0..9 {
        let ang = std::f64::consts::TAU * k as f64 / 9.0 + (f() - 0.5) * 0.5;
        let comp = rc * (0.6 + 0.35 * f());
        lista.push(linha(ang, 0.0, 0.0, comp, &mut f));
        let rho = comp * (0.35 + 0.25 * f());
        let lado = if f() < 0.5 { 1.0 } else { -1.0 };
        let ang2 = ang + lado * (0.5 + 0.3 * f());
        ramos.push(linha(ang2, ang.cos() * rho, ang.sin() * rho, comp * 0.4, &mut f));
    }
    lista.extend(ramos);
    lista
}

/// `LuzSolar`: o corpo na mão ilumina em volta. No Sunrise é uma luz colorida.
pub fn luzes(event: &mut mod_api::VisualsEvent<'_>) {
    let v = visual();
    for c in v.corpos.values() {
        if !c.vivo {
            continue;
        }
        let corpo = c.corpo();
        let (forca, pos) = match c.estado() {
            Estado::Puxando | Estado::Segurando => (1.0, c.v.pos),
            Estado::Arremessado => (0.6, c.v.pos),
            Estado::Renascendo => {
                let b = c.v.brilho.max(0.05);
                let f = (c.idade_estado as f32 / (b * 20.0)).clamp(0.0, 1.0);
                (f, add(c.v.pos, [0.0, 1.5, 0.0]))
            }
            Estado::Voltando => continue,
        };
        let forca = forca * corpo.forca_luz();
        if forca <= 0.05 {
            continue;
        }
        let rgb = if corpo.lua() { 0xB4C8FF } else { 0xFFC070 };
        event.lights.push(ColoredLight::new(pos, rgb, RAIO_LUZ, forca * 1.5));
    }
}

/// `TremorTela.aplicar`: o tremor da puxada (leve) e do impacto (forte), em graus.
pub fn tremor(cam: [f64; 3]) -> Option<[f32; 3]> {
    if !TREMOR_TELA || INTENSIDADE_TREMOR <= 0.0 {
        return None;
    }
    let v = visual();
    let t = v
        .ultimo_tick
        .map_or(0.0, |_| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() % 10000.0));
    let mut leve = 0.0f32;
    for c in v.corpos.values() {
        if c.vivo && c.estado() == Estado::Puxando {
            let p = clamp(1.0 - dist(cam, c.v.pos) / 100.0, 0.0, 1.0) as f32;
            leve = leve.max(0.35 * (0.25 + 0.75 * p));
        }
    }
    let mut forte = 0.0f32;
    let agora = Instant::now();
    for a in &v.abalos {
        if a.quando > agora {
            continue;
        }
        let idade = a.quando.elapsed().as_secs_f32();
        if idade > 0.9 {
            continue;
        }
        let env = (idade / 0.04).min(1.0) * (-idade / 0.22).exp() * (1.0 - idade / 0.9);
        forte = forte.max(3.0 * a.ganho * queda(dist(cam, a.c), a.raio) * env);
    }
    if leve <= 0.001 && forte <= 0.001 {
        return None;
    }
    let ruido = |f1: f64, f2: f64, fase: f64| -> f32 {
        (0.6 * (t * std::f64::consts::TAU * f1 + fase).sin() + 0.4 * (t * std::f64::consts::TAU * f2 + fase * 2.3).sin()) as f32
    };
    let roll = leve * ruido(5.1, 8.3, 0.0) + forte * ruido(17.0, 23.0, 0.0);
    let pitch = 0.8 * (leve * ruido(4.3, 7.1, 1.7) + forte * ruido(19.0, 29.0, 1.7));
    let yaw = 0.6 * (leve * ruido(3.7, 6.2, 3.1) + forte * ruido(13.0, 31.0, 3.1));
    let g = INTENSIDADE_TREMOR;
    Some([yaw * g, pitch * g, roll * g])
}

/// `LenteSol.capturar` para um corpo: `fatorFase` vezes `CorpoCliente.ganhoLente`.
fn lente_do(c: &mut CorpoC, parcial: f32) -> Option<efeitos::Lente> {
    if !c.vivo {
        return None;
    }
    let lua = c.corpo().lua();
    let idade = (c.idade_estado as f32 + parcial) / 20.0;
    let fase = match c.estado() {
        Estado::Puxando => {
            if lua { (idade / 0.6).clamp(0.0, 1.0) } else { 1.0 }
        }
        Estado::Segurando => 1.0 + 1.5 * (-idade / 0.3).exp(),
        Estado::Arremessado => (1.0 - idade / 0.3).max(0.0),
        _ => 0.0,
    };
    if fase <= 0.0 {
        return None;
    }
    let cob = c.cobertura();
    Some(efeitos::Lente {
        pos: c.pos(parcial),
        r: c.raio(parcial),
        fase: fase * if lua { 0.35 } else { 1.0 },
        cor: if lua && LUA_ROXA { [0.7, 0.3, 1.0, cob] } else { [0.0; 4] },
    })
}

/// As lentes dos corpos no quadro (para a passada de tela).
pub fn lentes(parcial: f32) -> Vec<efeitos::Lente> {
    let mut v = visual();
    v.corpos.values_mut().filter_map(|c| lente_do(c, parcial)).collect()
}

/// `QuadrosTela.vinheta`: um corpo puxando ou na mão, e o quanto a noite já desceu.
pub fn na_mao_e_noite() -> (bool, f32) {
    let v = visual();
    let na_mao = v
        .corpos
        .values()
        .any(|c| c.vivo && matches!(c.estado(), Estado::Puxando | Estado::Segurando));
    let nivel = if v.escuro.ativo { v.escuro.valor() as f32 } else { 0.0 };
    (na_mao, nivel)
}
