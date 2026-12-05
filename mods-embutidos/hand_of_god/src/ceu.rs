//! O que os mixins do céu leem e escrevem enquanto o jogo desenha o quadro.
//!
//! O cliente escreve a cada quadro quanto o sol e a lua do céu aparecem
//! (`CeuCliente.visibilidadeSolDoCeu`), o pulso da carga (`CeuCliente.escalaPulso`) e quanto o
//! horário desenhado anda para a noite (`Escurecimento`, canal HORÁRIO). O mixin de
//! `celestial_bodies` devolve a direção exata em que desenhou cada corpo, como o
//! `LevelRendererMixin` do jar original captura a matriz do sol.
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};

struct Flutuante(AtomicU32);
impl Flutuante {
    const fn novo(v: f32) -> Self {
        Flutuante(AtomicU32::new(v.to_bits()))
    }
    fn ler(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    fn gravar(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }
}

static VIS: [Flutuante; 2] = [Flutuante::novo(1.0), Flutuante::novo(1.0)];
static ESCALA: [Flutuante; 2] = [Flutuante::novo(1.0), Flutuante::novo(1.0)];
static DIRECAO: [[Flutuante; 3]; 2] = [
    [Flutuante::novo(0.0), Flutuante::novo(1.0), Flutuante::novo(0.0)],
    [Flutuante::novo(0.0), Flutuante::novo(-1.0), Flutuante::novo(0.0)],
];
static DIRECAO_VISTA: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static DESLOCAMENTO: AtomicI64 = AtomicI64::new(0);
/// O horário mostrado pela Manipulação Temporal (`HorarioRender.substitutoTempo`), somado.
static DESLOCAMENTO_TEMPO: AtomicI64 = AtomicI64::new(0);
static CORES: Flutuante = Flutuante::novo(0.0);

fn i(corpo: u8) -> usize {
    usize::from(corpo != 0)
}

/// O quanto o corpo do céu aparece, 0 a 1: `0` o sol, `1` a lua.
pub fn visibilidade(corpo: u8) -> f32 {
    VIS[i(corpo)].ler().clamp(0.0, 1.0)
}

pub fn definir_visibilidade(corpo: u8, v: f32) {
    VIS[i(corpo)].gravar(v.clamp(0.0, 1.0));
}

/// O tamanho do corpo do céu (1 parado; pulsa durante a carga do gesto).
pub fn escala(corpo: u8) -> f32 {
    let e = ESCALA[i(corpo)].ler();
    if e.is_finite() { e.clamp(0.5, 2.0) } else { 1.0 }
}

pub fn definir_escala(corpo: u8, e: f32) {
    ESCALA[i(corpo)].gravar(e);
}

/// Quantos ticks somar ao horário que o céu desenha.
pub fn deslocamento_horario() -> i64 {
    DESLOCAMENTO.load(Ordering::Relaxed).saturating_add(DESLOCAMENTO_TEMPO.load(Ordering::Relaxed))
}

pub fn definir_deslocamento_tempo(ticks: i64) {
    DESLOCAMENTO_TEMPO.store(ticks, Ordering::Relaxed);
}

pub fn definir_deslocamento(ticks: i64) {
    DESLOCAMENTO.store(ticks, Ordering::Relaxed);
}

/// Quanto o céu está escurecido, 0 a 1 (`Escurecimento.fatorA`, o canal CORES: o modo sem shader).
pub fn cores() -> f32 {
    let v = CORES.ler();
    if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 }
}

pub fn definir_cores(v: f32) {
    CORES.gravar(v);
}

/// A direção em que o céu desenhou o corpo no último quadro, se o mixin já rodou.
pub fn direcao(corpo: u8) -> Option<[f64; 3]> {
    let k = i(corpo);
    if !DIRECAO_VISTA[k].load(Ordering::Relaxed) {
        return None;
    }
    let d = &DIRECAO[k];
    Some([d[0].ler() as f64, d[1].ler() as f64, d[2].ler() as f64])
}

/// O mixin de `celestial_bodies`, para cada corpo: os quatro cantos do quad que o céu vai
/// desenhar (posições relativas à câmera) e a cor de cada um. Grava a direção do corpo e
/// aplica o pulso e a visibilidade.
pub fn ajustar_corpo(corpo: u8, cantos: &mut [[f32; 3]; 4], cores: &mut [u32; 4]) {
    let mut c = [0.0f32; 3];
    for p in cantos.iter() {
        for k in 0..3 {
            c[k] += p[k] * 0.25;
        }
    }
    let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
    if l > 1.0e-3 {
        let k = i(corpo);
        for j in 0..3 {
            DIRECAO[k][j].gravar(c[j] / l);
        }
        DIRECAO_VISTA[k].store(true, Ordering::Relaxed);
    }
    let s = escala(corpo);
    if (s - 1.0).abs() > 1.0e-4 {
        for p in cantos.iter_mut() {
            for k in 0..3 {
                p[k] = c[k] + (p[k] - c[k]) * s;
            }
        }
    }
    let vis = visibilidade(corpo);
    if vis < 1.0 {
        for cor in cores.iter_mut() {
            let a = ((*cor >> 24) as f32 * vis).round() as u32;
            *cor = (*cor & 0x00FF_FFFF) | (a.min(255) << 24);
        }
    }
}
