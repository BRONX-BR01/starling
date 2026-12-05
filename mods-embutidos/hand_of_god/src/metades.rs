//! `Metades`: o mob cortado ao meio pela Visão Térmica. O corpo capturado é recortado pelo plano
//! do feixe (cada quad que o plano atravessa vira dois polígonos), cada pedaço solto do modelo
//! ganha uma tampa no corte (a casca convexa dos pontos do corte), e as duas metades se separam,
//! caem, giram e esfriam: a tampa incandescente vai do branco-amarelo ao vermelho, as metades
//! escurecem depois de alguns segundos e se desfazem em fumaça e cinza.
use crate::comum::*;
use crate::pedacos::{bate, mover, q_eixo, q_entre, q_mat, q_mul, q_norm, q_rot, Q};
use mod_api::{ClientHost, Identifier};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.VT_VIDA_METADES`.
const VIDA: f32 = 10.0;
const MAX_METADES: usize = 64;
const TEX_BRASA: &str = "hand_of_god:textures/entity/laser_brasa.png";

struct Metade {
    /// Os quads (4 cantos cada), relativos ao centro da metade.
    p: Vec<[[f32; 3]; 4]>,
    u: Vec<[[f32; 2]; 4]>,
    nor: Vec<[f32; 3]>,
    tampas: Vec<Vec<[f32; 3]>>,
    n: [f32; 3],
    c: [f32; 3],
    h: [f32; 3],
    pos: [f64; 3],
    ant: [f64; 3],
    vel: [f64; 3],
    rot: Q,
    rot_ant: Q,
    giro: [f32; 3],
    escala: f32,
    escala_ant: f32,
}

struct Metades {
    partes: Vec<Metade>,
    textura: Option<Identifier>,
    rnd: u64,
    idade: i32,
    ticks_escuro: i32,
    ticks_desfazer: i32,
    fim: bool,
}

impl Metades {
    fn f(&mut self) -> f32 {
        self.rnd ^= self.rnd << 13;
        self.rnd ^= self.rnd >> 7;
        self.rnd ^= self.rnd << 17;
        ((self.rnd >> 40) as f32) / (1u64 << 24) as f32
    }

    /// `Metades.temperatura`: esfria em 1,7 s.
    fn temperatura(&self, parcial: f32) -> f32 {
        (-(self.idade as f32 + parcial) / 20.0 / 1.7).exp()
    }
}

static METADES: LazyLock<Mutex<Vec<Metades>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn metades() -> std::sync::MutexGuard<'static, Vec<Metades>> {
    METADES.lock().unwrap_or_else(|e| e.into_inner())
}

/// `Metades.incandescente`: a cor do metal quente, do vermelho escuro ao branco-amarelo.
pub fn incandescente(tau: f32) -> [f32; 3] {
    let t = tau.clamp(0.0, 1.0);
    let i = 1.7 * t.powf(1.25);
    [(i).min(1.0), ((0.2 + 0.68 * t) * i).min(1.0), ((0.02 + 0.6 * t * t * t) * i).min(1.0)]
}

fn d3(p: [f32; 3], o: [f32; 3], n: [f32; 3]) -> f32 {
    (p[0] - o[0]) * n[0] + (p[1] - o[1]) * n[1] + (p[2] - o[2]) * n[2]
}

#[derive(Clone, Copy)]
struct Vert {
    p: [f32; 3],
    u: [f32; 2],
}

/// `Metades.recortar`: a parte do quad do lado `sinal` do plano, em quads (leque).
fn recortar(q: &crate::po::QuadMundo, d: [f32; 4], sinal: f32, h: &mut Metade) {
    let mut sai: Vec<Vert> = Vec::with_capacity(6);
    for k in 0..4 {
        let j = (k + 1) % 4;
        let (di, dj) = (d[k] * sinal, d[j] * sinal);
        if di >= 0.0 {
            sai.push(Vert { p: q.p[k], u: q.u[k] });
        }
        if (di >= 0.0) != (dj >= 0.0) && di != 0.0 && dj != 0.0 {
            let t = di / (di - dj);
            let lerp = |a: f32, b: f32| a + (b - a) * t;
            sai.push(Vert {
                p: [lerp(q.p[k][0], q.p[j][0]), lerp(q.p[k][1], q.p[j][1]), lerp(q.p[k][2], q.p[j][2])],
                u: [lerp(q.u[k][0], q.u[j][0]), lerp(q.u[k][1], q.u[j][1])],
            });
        }
    }
    sai.dedup_by(|a, b| (a.p[0] - b.p[0]).abs() + (a.p[1] - b.p[1]).abs() + (a.p[2] - b.p[2]).abs() < 1e-6);
    if sai.len() < 3 {
        return;
    }
    let mut k = 1;
    while k + 1 < sai.len() {
        let quad = if k + 2 < sai.len() { [sai[0], sai[k], sai[k + 1], sai[k + 2]] } else { [sai[0], sai[k], sai[k + 1], sai[k + 1]] };
        h.p.push(quad.map(|v| v.p));
        h.u.push(quad.map(|v| v.u));
        h.nor.push(q.n);
        k += 2;
    }
}

fn achar(pai: &mut [usize], mut i: usize) -> usize {
    while pai[i] != i {
        pai[i] = pai[pai[i]];
        i = pai[i];
    }
    i
}

/// A casca convexa (cadeia monótona) dos pontos no plano.
fn casca(mut pts: Vec<[f32; 2]>) -> Vec<[f32; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    if pts.len() < 3 {
        return pts;
    }
    let cruz = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut h: Vec<[f32; 2]> = Vec::new();
    for &p in &pts {
        while h.len() >= 2 && cruz(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
            h.pop();
        }
        h.push(p);
    }
    let base = h.len() + 1;
    for &p in pts.iter().rev().skip(1) {
        while h.len() >= base && cruz(h[h.len() - 2], h[h.len() - 1], p) <= 0.0 {
            h.pop();
        }
        h.push(p);
    }
    h.pop();
    h
}

fn area(c: &[[f32; 2]]) -> f32 {
    let mut s = 0.0;
    for i in 0..c.len() {
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    (s * 0.5).abs()
}

/// `Metades.tampas`: uma tampa para cada pedaço solto do modelo que o plano atravessa.
fn tampas(quads: &[crate::po::QuadMundo], o: [f32; 3], n: [f32; 3]) -> Vec<Vec<[f32; 3]>> {
    let nq = quads.len();
    let mut pai: Vec<usize> = (0..nq).collect();
    let mut visto: HashMap<(i32, i32, i32), usize> = HashMap::new();
    let chave = |p: [f32; 3]| ((p[0] * 64.0).round() as i32, (p[1] * 64.0).round() as i32, (p[2] * 64.0).round() as i32);
    for (q, quad) in quads.iter().enumerate() {
        for p in quad.p {
            if let Some(&a) = visto.get(&chave(p)) {
                let (ra, rb) = (achar(&mut pai, a), achar(&mut pai, q));
                if ra != rb {
                    pai[rb] = ra;
                }
            } else {
                visto.insert(chave(p), q);
            }
        }
    }
    let mut pontos: HashMap<usize, Vec<[f32; 3]>> = HashMap::new();
    for (q, quad) in quads.iter().enumerate() {
        for k in 0..4 {
            let j = (k + 1) % 4;
            let (di, dj) = (d3(quad.p[k], o, n), d3(quad.p[j], o, n));
            if (di > 0.0) == (dj > 0.0) {
                continue;
            }
            let t = di / (di - dj);
            let r = achar(&mut pai, q);
            pontos.entry(r).or_default().push(std::array::from_fn(|e| quad.p[k][e] + (quad.p[j][e] - quad.p[k][e]) * t));
        }
    }
    // Uma base (u, v) no plano.
    let mut u = if n[1].abs() < 0.9 { [n[2], 0.0, -n[0]] } else { [1.0 - n[0] * n[0], -n[0] * n[1], -n[0] * n[2]] };
    let ul = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt().max(1e-6);
    u = [u[0] / ul, u[1] / ul, u[2] / ul];
    let v = [n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]];
    let mut out = Vec::new();
    for l in pontos.values() {
        if l.len() < 3 {
            continue;
        }
        let pts: Vec<[f32; 2]> = l
            .iter()
            .map(|p| {
                let d = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
                [d[0] * u[0] + d[1] * u[1] + d[2] * u[2], d[0] * v[0] + d[1] * v[1] + d[2] * v[2]]
            })
            .collect();
        let c = casca(pts);
        if c.len() < 3 || area(&c) < 1e-4 {
            continue;
        }
        out.push(c.iter().map(|s| [o[0] + u[0] * s[0] + v[0] * s[1], o[1] + u[1] * s[0] + v[1] * s[1], o[2] + u[2] * s[0] + v[2] * s[1]]).collect());
    }
    out
}

/// `Metades.criar` + `montar`: o mob `alvo` cortado pelo plano (`ponto`, `normal`).
pub fn criar(host: &dyn ClientHost, alvo: i32, ponto: [f64; 3], normal: [f64; 3], varredura: [f64; 3]) -> bool {
    let Some((origem, quads)) = crate::po::corpo(host, alvo as u32) else { return false };
    if quads.is_empty() {
        return false;
    }
    let mut o = [(ponto[0] - origem[0]) as f32, (ponto[1] - origem[1]) as f32, (ponto[2] - origem[2]) as f32];
    let n = [normal[0] as f32, normal[1] as f32, normal[2] as f32];
    let (mut dmin, mut dmax) = (f32::MAX, f32::MIN);
    for q in &quads {
        for p in q.p {
            let d = d3(p, o, n);
            dmin = dmin.min(d);
            dmax = dmax.max(d);
        }
    }
    let folga = 0.15 * (dmax - dmin);
    if dmin > -folga || dmax < folga {
        let meio = (dmin + dmax) * 0.5;
        o = [o[0] + n[0] * meio, o[1] + n[1] * meio, o[2] + n[2] * meio];
    }
    let nova = |n: [f32; 3]| Metade {
        p: Vec::new(),
        u: Vec::new(),
        nor: Vec::new(),
        tampas: Vec::new(),
        n,
        c: [0.0; 3],
        h: [0.0; 3],
        pos: [0.0; 3],
        ant: [0.0; 3],
        vel: [0.0; 3],
        rot: [0.0, 0.0, 0.0, 1.0],
        rot_ant: [0.0, 0.0, 0.0, 1.0],
        giro: [0.0; 3],
        escala: 1.0,
        escala_ant: 1.0,
    };
    let mut a = nova([-n[0], -n[1], -n[2]]);
    let mut b = nova(n);
    for q in &quads {
        let d: [f32; 4] = std::array::from_fn(|k| d3(q.p[k], o, n));
        let mais = d.iter().all(|&x| x >= -1e-4);
        let menos = d.iter().all(|&x| x <= 1e-4);
        if mais {
            a.p.push(q.p);
            a.u.push(q.u);
            a.nor.push(q.n);
        } else if menos {
            b.p.push(q.p);
            b.u.push(q.u);
            b.nor.push(q.n);
        } else {
            recortar(q, d, 1.0, &mut a);
            recortar(q, d, -1.0, &mut b);
        }
    }
    let ts = tampas(&quads, o, n);
    a.tampas = ts.clone();
    b.tampas = ts;
    let mut ms = Metades {
        partes: Vec::new(),
        textura: crate::po::textura(alvo as u32),
        rnd: (alvo as u64).wrapping_mul(31) | 1,
        idade: 0,
        ticks_escuro: -1,
        ticks_desfazer: -1,
        fim: false,
    };
    for h in [a, b] {
        if !h.p.is_empty() {
            ms.partes.push(h);
        }
    }
    if ms.partes.is_empty() {
        return false;
    }
    // `montar`: cada metade no próprio centro, as duas se afastando.
    for h in ms.partes.iter_mut() {
        let mut bx = [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN];
        for q in &h.p {
            for p in q {
                for e in 0..3 {
                    bx[e] = bx[e].min(p[e]);
                    bx[e + 3] = bx[e + 3].max(p[e]);
                }
            }
        }
        h.c = [(bx[0] + bx[3]) * 0.5, (bx[1] + bx[4]) * 0.5, (bx[2] + bx[5]) * 0.5];
        h.h = [((bx[3] - bx[0]) * 0.5).max(0.04), ((bx[4] - bx[1]) * 0.5).max(0.04), ((bx[5] - bx[2]) * 0.5).max(0.04)];
        let c = h.c;
        for q in h.p.iter_mut() {
            for p in q.iter_mut() {
                *p = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
            }
        }
        for t in h.tampas.iter_mut() {
            for p in t.iter_mut() {
                *p = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
            }
        }
        h.pos = [origem[0] + c[0] as f64, origem[1] + c[1] as f64, origem[2] + c[2] as f64];
        h.ant = h.pos;
    }
    let cima = (0..ms.partes.len()).max_by(|x, y| ms.partes[*x].c[1].total_cmp(&ms.partes[*y].c[1])).unwrap_or(0);
    let sep = 0.045f32;
    let horizontal = n[1].abs() > 0.6;
    let mut desliza = [varredura[0] as f32, 0.0, varredura[2] as f32];
    if desliza[0] * desliza[0] + desliza[2] * desliza[2] < 1e-6 {
        desliza = [ms.f() - 0.5, 0.0, ms.f() - 0.5];
    }
    let dl = (desliza[0] * desliza[0] + desliza[2] * desliza[2]).sqrt().max(1e-6);
    desliza = [desliza[0] / dl, 0.0, desliza[2] / dl];
    let total = ms.partes.len();
    for i in 0..total {
        let (r1, r2, r3) = (ms.f(), ms.f(), ms.f());
        let h = &mut ms.partes[i];
        h.vel = [(h.n[0] * -sep) as f64, (h.n[1] * -sep).max(0.0) as f64, (h.n[2] * -sep) as f64];
        if horizontal {
            if i == cima && total > 1 {
                h.vel[0] += desliza[0] as f64 * 0.06;
                h.vel[2] += desliza[2] as f64 * 0.06;
                h.vel[1] += 0.03;
                let k = 0.07 + 0.03 * r1;
                h.giro = [desliza[2] * k, 0.0, -desliza[0] * k];
            } else {
                let g = [r2 - 0.5, 0.0, r3 - 0.5];
                let l = (g[0] * g[0] + g[2] * g[2]).sqrt().max(1e-6);
                h.giro = [g[0] / l * 0.012, 0.0, g[2] / l * 0.012];
            }
        } else {
            let (mut lx, mut lz) = (-h.n[0], -h.n[2]);
            let mut l = (lx * lx + lz * lz).sqrt();
            if l < 0.001 {
                (lx, lz, l) = (1.0, 0.0, 1.0);
            }
            let k = 0.035 + 0.02 * r1;
            h.giro = [lz / l * k, 0.0, -lx / l * k];
        }
    }
    let mut ms_lista = metades();
    while ms_lista.len() >= MAX_METADES {
        ms_lista.remove(0);
    }
    ms_lista.push(ms);
    true
}

fn caixa_girada(h: &Metade, p: [f64; 3]) -> [f64; 6] {
    let m = q_mat(h.rot);
    let e: [f32; 3] = std::array::from_fn(|k| (m[0][k].abs() * h.h[0] + m[1][k].abs() * h.h[1] + m[2][k].abs() * h.h[2]) * 0.9 * h.escala);
    [p[0] - e[0] as f64, p[1] - e[1] as f64, p[2] - e[2] as f64, p[0] + e[0] as f64, p[1] + e[1] as f64, p[2] + e[2] as f64]
}

fn fisica(host: &dyn ClientHost, level: Option<mod_api::LevelRef>, h: &mut Metade) {
    h.vel[1] -= 0.045;
    h.vel = mul(h.vel, 0.985);
    let mut caixa = caixa_girada(h, h.pos);
    for _ in 0..6 {
        if !bate(host, level, caixa) {
            break;
        }
        h.pos[1] += 0.05;
        caixa = caixa_girada(h, h.pos);
    }
    let quer = h.vel;
    let anda = mover(host, level, caixa, quer);
    let bateu = [(anda[0] - quer[0]).abs() > 1e-5, (anda[1] - quer[1]).abs() > 1e-5, (anda[2] - quer[2]).abs() > 1e-5];
    h.pos = add(h.pos, anda);
    let no_chao = bateu[1] && quer[1] < 0.0;
    if bateu[1] {
        h.vel[1] = if quer[1] < -0.12 { -quer[1] * 0.32 } else { 0.0 };
        if no_chao {
            h.vel[0] *= 0.72;
            h.vel[2] *= 0.72;
            h.giro = [h.giro[0] * 0.7, h.giro[1] * 0.7, h.giro[2] * 0.7];
        }
    }
    if bateu[0] {
        h.vel[0] = -quer[0] * 0.3;
    }
    if bateu[2] {
        h.vel[2] = -quer[2] * 0.3;
    }
    if no_chao && h.vel[0].abs() + h.vel[2].abs() < 0.01 {
        h.giro = [h.giro[0] * 0.6, h.giro[1] * 0.6, h.giro[2] * 0.6];
    }
}

fn no_mundo(h: &Metade, p: [f32; 3]) -> [f64; 3] {
    let v = q_rot(h.rot, [p[0] * h.escala, p[1] * h.escala, p[2] * h.escala]);
    [h.pos[0] + v[0] as f64, h.pos[1] + v[1] as f64, h.pos[2] + v[2] as f64]
}

fn centro_tampa(t: &[[f32; 3]]) -> [f32; 3] {
    let n = t.len().max(1) as f32;
    let s = t.iter().fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]);
    [s[0] / n, s[1] / n, s[2] / n]
}

/// `Metades.tick` de todas. Devolve as partículas (fumaça das tampas e da cinza no fim).
pub fn tick(host: &mut dyn ClientHost) {
    let level = host.camera().and_then(|c| host.level(&c.dimension));
    let mut fumacas: Vec<(&'static str, [f64; 3], [f64; 3])> = Vec::new();
    {
        let mut ms = metades();
        for m in ms.iter_mut() {
            for h in m.partes.iter_mut() {
                h.ant = h.pos;
                h.rot_ant = h.rot;
                h.escala_ant = h.escala;
                fisica(&*host, level, h);
                let ang = (h.giro[0] * h.giro[0] + h.giro[1] * h.giro[1] + h.giro[2] * h.giro[2]).sqrt();
                if ang > 1e-6 {
                    h.rot = q_norm(q_mul(q_eixo(ang, [h.giro[0] / ang, h.giro[1] / ang, h.giro[2] / ang]), h.rot));
                }
            }
            m.idade += 1;
            let tau = m.temperatura(0.0);
            if tau > 0.1 && m.idade % 3 == 0 && m.ticks_desfazer < 0 {
                for i in 0..m.partes.len() {
                    for t in 0..m.partes[i].tampas.len().min(3) {
                        let (r0, r1, r2) = (m.f(), m.f(), m.f());
                        if r0 > 0.5 + tau {
                            continue;
                        }
                        let c = no_mundo(&m.partes[i], centro_tampa(&m.partes[i].tampas[t]));
                        fumacas.push(("minecraft:smoke", c, [(r1 as f64 - 0.5) * 0.01, 0.015 + 0.02 * tau as f64, (r2 as f64 - 0.5) * 0.01]));
                    }
                }
            }
            if m.idade >= (VIDA * 20.0).round() as i32 && m.ticks_escuro < 0 {
                m.ticks_escuro = 0;
            }
            if m.ticks_escuro >= 0 {
                m.ticks_escuro += 1;
            }
            if m.ticks_escuro >= 30 && m.ticks_desfazer < 0 {
                m.ticks_desfazer = 0;
            }
            if m.ticks_desfazer >= 0 {
                m.ticks_desfazer += 1;
                let u = (m.ticks_desfazer as f32 / 26.0).clamp(0.0, 1.0);
                for i in 0..m.partes.len() {
                    m.partes[i].escala = 1.0 - u * u;
                    let hh = m.partes[i].h;
                    let n = 2 + (hh[0] * hh[1] * hh[2] * 60.0).min(5.0) as usize;
                    for _ in 0..n {
                        let (a, b, c1, c2, c3, c4) = (m.f(), m.f(), m.f(), m.f(), m.f(), m.f());
                        let h = &m.partes[i];
                        let q = &h.p[((a * h.p.len() as f32) as usize).min(h.p.len() - 1)];
                        let s = no_mundo(h, q[((b * 4.0) as usize).min(3)]);
                        let tipo = if c1 < 0.5 { "minecraft:smoke" } else { "minecraft:white_ash" };
                        fumacas.push((tipo, s, [(c2 as f64 - 0.5) * 0.02, 0.01 + c3 as f64 * 0.03, (c4 as f64 - 0.5) * 0.02]));
                    }
                    if m.f() < 0.25 {
                        let h = &m.partes[i];
                        let s = no_mundo(h, h.p[0][0]);
                        fumacas.push(("minecraft:large_smoke", s, [0.0, 0.02, 0.0]));
                    }
                }
                if m.ticks_desfazer >= 26 {
                    m.fim = true;
                }
            }
        }
        ms.retain(|m| !m.fim);
    }
    for (tipo, p, v) in fumacas {
        crate::laser_cli::particula_vanilla(host, tipo, p, v);
    }
}

pub fn limpar() {
    metades().clear();
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn vertice28(out: &mut Vec<u8>, p: [f32; 3], uv: [f32; 2], luz: f32, escuro: f32) {
    for c in p {
        out.extend_from_slice(&c.to_le_bytes());
    }
    out.extend_from_slice(&uv[0].to_le_bytes());
    out.extend_from_slice(&uv[1].to_le_bytes());
    // O escuro do fim: a cor vai para um carvão (mistura.x com a cor do vértice).
    out.extend_from_slice(&[10, 9, 8, 255]);
    out.extend_from_slice(&[byte(escuro * 0.85), 0, byte(luz), 255]);
}

pub fn desenhar(view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let ms = metades();
    if ms.is_empty() {
        return;
    }
    let cam = view.camera_position();
    let parcial = view.partial_tick;
    let (pipe_pele, _) = crate::po::pipes();
    let tex_brasa = Identifier::parse(TEX_BRASA).expect("id");
    let mut tampas_escuras: Vec<mod_api::PipelineQuad> = Vec::new();
    let mut brasa = Vec::new();
    for m in ms.iter() {
        let escuro = if m.ticks_escuro < 0 { 0.0 } else { ((m.ticks_escuro as f32 + parcial) / 30.0).clamp(0.0, 1.0) };
        let tau = m.temperatura(parcial) * (1.0 - escuro);
        let cor_quente = incandescente(tau);
        let mut corpo = Vec::new();
        for h in &m.partes {
            let q = q_entre(h.rot_ant, h.rot, parcial);
            let esc = h.escala_ant + (h.escala - h.escala_ant) * parcial;
            if esc <= 0.01 {
                continue;
            }
            let pos = [
                (h.ant[0] + (h.pos[0] - h.ant[0]) * parcial as f64 - cam[0]) as f32,
                (h.ant[1] + (h.pos[1] - h.ant[1]) * parcial as f64 - cam[1]) as f32,
                (h.ant[2] + (h.pos[2] - h.ant[2]) * parcial as f64 - cam[2]) as f32,
            ];
            let mundo = |p: [f32; 3]| {
                let v = q_rot(q, [p[0] * esc, p[1] * esc, p[2] * esc]);
                [v[0] + pos[0], v[1] + pos[1], v[2] + pos[2]]
            };
            for (k, quad) in h.p.iter().enumerate() {
                let n = q_rot(q, h.nor[k]);
                let luz = 0.62 + 0.38 * (0.5 + 0.5 * n[1]);
                for j in 0..4 {
                    vertice28(&mut corpo, mundo(quad[j]), h.u[k][j], luz, escuro);
                }
            }
            // As tampas: o miolo escuro e, por cima, o brilho do corte quente.
            let afasta = [h.n[0] * 0.003, h.n[1] * 0.003, h.n[2] * 0.003];
            for t in &h.tampas {
                let c = centro_tampa(t);
                let cw = mundo(c);
                for i in 0..t.len() {
                    let a = t[i];
                    let b = t[(i + 1) % t.len()];
                    let (aw, bw) = (mundo(a), mundo(b));
                    let rel = |p: [f32; 3]| [cam[0] + p[0] as f64, cam[1] + p[1] as f64, cam[2] + p[2] as f64];
                    tampas_escuras.push(crate::efeitos::quad([rel(cw), rel(aw), rel(bw), rel(bw)], [1.0; 4], [0.11, 0.095, 0.085]));
                    if tau > 0.02 {
                        let fora = |p: [f32; 3]| mundo([p[0] + afasta[0], p[1] + afasta[1], p[2] + afasta[2]]);
                        let uvp = |p: [f32; 3]| [(p[0] + p[1] * 0.7) * 1.3, (p[2] - p[1] * 0.5) * 1.3];
                        let k = 0.8;
                        let c1 = [byte(cor_quente[0]), byte(cor_quente[1]), byte(cor_quente[2]), 255];
                        let c2 = [byte(cor_quente[0] * k), byte(cor_quente[1] * k), byte(cor_quente[2] * k), 255];
                        crate::tkv::vertice(&mut brasa, fora(c), uvp(c), c1);
                        crate::tkv::vertice(&mut brasa, fora(a), uvp(a), c2);
                        crate::tkv::vertice(&mut brasa, fora(b), uvp(b), c2);
                        crate::tkv::vertice(&mut brasa, fora(b), uvp(b), c2);
                    }
                }
            }
        }
        if let (Some(pipe), Some(tex)) = (pipe_pele, &m.textura)
            && !corpo.is_empty()
        {
            let b = mod_api::DrawBindings::new().texture("Pele", mod_api::TextureSource::StandaloneTexture(tex));
            let _ = draw.draw_vertices(pipe, &[&corpo], None, mod_api::MeshDraw::vertices(0..(corpo.len() / 28) as u32), &b);
        }
    }
    drop(ms);
    crate::efeitos::desenhar_fita(draw, &tampas_escuras);
    crate::tkv::aditivo(draw, &tex_brasa, &brasa);
}
