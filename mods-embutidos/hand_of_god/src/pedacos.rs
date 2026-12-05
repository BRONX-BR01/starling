//! `Pedacos`: o mob desmembrado pela Telecinese. O corpo capturado se parte pelas partes do
//! modelo (ou em blocos, quando o modelo não tem partes), os pedaços se afastam e ficam presos na
//! mão; soltos, caem com física, quicam, giram e, depois de alguns segundos, se dissolvem em energia.
use crate::comum::*;
use crate::po::QuadMundo;
use mod_api::{ClientHost, Identifier};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// `Config.TK_VIDA_PEDACOS`: segundos no chão depois de soltos.
const VIDA_PEDACOS: f32 = 8.0;
/// `PeleEnergia.COR_VANILLA`.
const COR_PELE: [f32; 3] = [1.0, 0.36, 0.56];

pub(crate) type Q = [f32; 4];

pub(crate) fn q_mul(a: Q, b: Q) -> Q {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

pub(crate) fn q_norm(q: Q) -> Q {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt().max(1e-9);
    [q[0] / l, q[1] / l, q[2] / l, q[3] / l]
}

pub(crate) fn q_eixo(ang: f32, e: [f32; 3]) -> Q {
    let (s, c) = (ang * 0.5).sin_cos();
    [e[0] * s, e[1] * s, e[2] * s, c]
}

pub(crate) fn q_rot(q: Q, v: [f32; 3]) -> [f32; 3] {
    let u = [q[0], q[1], q[2]];
    let s = q[3];
    let cruz = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let t = cruz(u, v);
    let t = [t[0] * 2.0, t[1] * 2.0, t[2] * 2.0];
    let c = cruz(u, t);
    [v[0] + s * t[0] + c[0], v[1] + s * t[1] + c[1], v[2] + s * t[2] + c[2]]
}

/// A interpolação entre duas rotações (o `slerp` do jar, por nlerp no caminho curto).
pub(crate) fn q_entre(a: Q, b: Q, t: f32) -> Q {
    let d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let b = if d < 0.0 { [-b[0], -b[1], -b[2], -b[3]] } else { b };
    q_norm(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
}

/// As colunas da matriz de rotação (para a caixa girada).
pub(crate) fn q_mat(q: Q) -> [[f32; 3]; 3] {
    [q_rot(q, [1.0, 0.0, 0.0]), q_rot(q, [0.0, 1.0, 0.0]), q_rot(q, [0.0, 0.0, 1.0])]
}

struct Pedaco {
    quads: Vec<usize>,
    c: [f32; 3],
    h: [f32; 3],
    a: [f32; 3],
    des: Vec<[f32; 3]>,
    pos: [f64; 3],
    ant: [f64; 3],
    vel: [f64; 3],
    p0: [f64; 3],
    rot: Q,
    rot_ant: Q,
    giro: [f32; 3],
    d: [f32; 3],
    alcance: f32,
    escala: f32,
    escala_ant: f32,
    no_chao: bool,
}

struct Grupo {
    dono: i32,
    #[allow(dead_code)]
    alvo: i32,
    quads: Vec<QuadMundo>,
    textura: Option<Identifier>,
    lista: Vec<Pedaco>,
    rnd: u64,
    presos: bool,
    ticks: i32,
    ticks_soltos: i32,
    ticks_dissolvendo: i32,
    fim: bool,
}

impl Grupo {
    fn f(&mut self) -> f32 {
        self.rnd ^= self.rnd << 13;
        self.rnd ^= self.rnd >> 7;
        self.rnd ^= self.rnd << 17;
        ((self.rnd >> 40) as f32) / (1u64 << 24) as f32
    }
}

static GRUPOS: LazyLock<Mutex<Vec<Grupo>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn grupos() -> std::sync::MutexGuard<'static, Vec<Grupo>> {
    GRUPOS.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- O agrupamento (`Pedacos.agrupar`) -----------------------------------------------------

type Caixa = [f32; 6];

fn caixa_de(quads: &[QuadMundo], lista: &[usize]) -> Caixa {
    let mut b = [f32::MAX, f32::MAX, f32::MAX, f32::MIN, f32::MIN, f32::MIN];
    for &q in lista {
        for p in quads[q].p {
            for a in 0..3 {
                b[a] = b[a].min(p[a]);
                b[a + 3] = b[a + 3].max(p[a]);
            }
        }
    }
    b
}

fn centro(b: &Caixa) -> [f32; 3] {
    [(b[0] + b[3]) * 0.5, (b[1] + b[4]) * 0.5, (b[2] + b[5]) * 0.5]
}

fn dentro(b: &Caixa, p: [f32; 3], folga: f32) -> bool {
    (0..3).all(|a| p[a] >= b[a] - folga && p[a] <= b[a + 3] + folga)
}

fn dist_caixa(b: &Caixa, p: [f32; 3]) -> f32 {
    (0..3).map(|a| (b[a] - p[a]).max(p[a] - b[a + 3]).max(0.0).powi(2)).sum()
}

fn centro_quad(q: &QuadMundo) -> [f32; 3] {
    let mut c = [0.0; 3];
    for p in q.p {
        for a in 0..3 {
            c[a] += p[a] * 0.25;
        }
    }
    c
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

fn juntar_ate(quads: &[QuadMundo], g: &mut Vec<Vec<usize>>, max: usize) {
    while g.len() > max {
        let cx: Vec<Caixa> = g.iter().map(|l| caixa_de(quads, l)).collect();
        let (mut ba, mut bb, mut bd) = (0, 1, f32::MAX);
        for a in 0..g.len() {
            let ca = centro(&cx[a]);
            for b in a + 1..g.len() {
                let cb = centro(&cx[b]);
                let vao: f32 = (0..3).map(|k| (cx[a][k] - cx[b][k + 3]).max(cx[b][k] - cx[a][k + 3]).max(0.0).powi(2)).sum::<f32>().sqrt();
                let d = vao + 0.25 * dist2(ca, cb).sqrt();
                if d < bd {
                    (ba, bb, bd) = (a, b, d);
                }
            }
        }
        let tirado = g.remove(bb);
        g[ba].extend(tirado);
    }
}

fn por_partes(quads: &[QuadMundo], grupo: &mut [usize]) -> usize {
    let mut quads_raiz: HashMap<i32, u32> = HashMap::new();
    let mut proprios: HashMap<i32, u32> = HashMap::new();
    let mut filhos: std::collections::HashSet<(i32, i32)> = std::collections::HashSet::new();
    let mut n_filhos: HashMap<i32, u32> = HashMap::new();
    for q in quads {
        let r = q.parte[0];
        if r < 0 {
            continue;
        }
        *quads_raiz.entry(r).or_default() += 1;
        let f = q.parte[1];
        if f < 0 {
            *proprios.entry(r).or_default() += 1;
            continue;
        }
        if filhos.insert((r, f)) {
            *n_filhos.entry(r).or_default() += 1;
        }
    }
    let mut chave_grupo: HashMap<i32, usize> = HashMap::new();
    let mut g: Vec<Vec<usize>> = Vec::new();
    let mut sem_parte = Vec::new();
    for (i, q) in quads.iter().enumerate() {
        let r = q.parte[0];
        if r < 0 {
            sem_parte.push(i);
            continue;
        }
        let desce = n_filhos.get(&r).copied().unwrap_or(0) >= 2
            && proprios.get(&r).copied().unwrap_or(0) as f32 <= quads_raiz.get(&r).copied().unwrap_or(0) as f32 * 0.15;
        let f = q.parte[1];
        let chave = if desce && f >= 0 { 1_000_000 + f } else { r };
        let k = *chave_grupo.entry(chave).or_insert_with(|| {
            g.push(Vec::new());
            g.len() - 1
        });
        g[k].push(i);
    }
    'junta: loop {
        if g.len() <= 1 {
            break;
        }
        let cx: Vec<Caixa> = g.iter().map(|l| caixa_de(quads, l)).collect();
        for a in 0..g.len() {
            for b in a + 1..g.len() {
                if dentro(&cx[a], centro(&cx[b]), 0.02) && dentro(&cx[b], centro(&cx[a]), 0.02) {
                    let tirado = g.remove(b);
                    g[a].extend(tirado);
                    continue 'junta;
                }
            }
        }
        break;
    }
    if g.len() < 2 {
        return g.len();
    }
    juntar_ate(quads, &mut g, 12);
    let cx: Vec<Caixa> = g.iter().map(|l| caixa_de(quads, l)).collect();
    for q in sem_parte {
        let m = centro_quad(&quads[q]);
        let melhor = (0..g.len()).min_by(|a, b| dist_caixa(&cx[*a], m).total_cmp(&dist_caixa(&cx[*b], m))).unwrap_or(0);
        g[melhor].push(q);
    }
    for (k, l) in g.iter().enumerate() {
        for &q in l {
            grupo[q] = k;
        }
    }
    g.len()
}

fn chave(p: [f32; 3], grade: f32) -> (i32, i32, i32) {
    ((p[0] * grade).round() as i32, (p[1] * grade).round() as i32, (p[2] * grade).round() as i32)
}

fn achar(pai: &mut [usize], mut i: usize) -> usize {
    while pai[i] != i {
        pai[i] = pai[pai[i]];
        i = pai[i];
    }
    i
}

fn k_medias(quads: &[QuadMundo], lista: &[usize], k: usize) -> Vec<Vec<usize>> {
    let n = lista.len();
    let m: Vec<[f32; 3]> = lista.iter().map(|&q| centro_quad(&quads[q])).collect();
    let mut cs = vec![m[0]];
    for _ in 1..k {
        let (mut melhor, mut md) = (0, -1.0f32);
        for (i, mi) in m.iter().enumerate() {
            let d = cs.iter().map(|c| dist2(*mi, *c)).fold(f32::MAX, f32::min);
            if d > md {
                (melhor, md) = (i, d);
            }
        }
        cs.push(m[melhor]);
    }
    let mut dono = vec![0usize; n];
    for _ in 0..8 {
        for i in 0..n {
            dono[i] = (0..k).min_by(|a, b| dist2(m[i], cs[*a]).total_cmp(&dist2(m[i], cs[*b]))).unwrap_or(0);
        }
        let mut soma = vec![[0.0f32; 4]; k];
        for i in 0..n {
            for a in 0..3 {
                soma[dono[i]][a] += m[i][a];
            }
            soma[dono[i]][3] += 1.0;
        }
        for j in 0..k {
            if soma[j][3] > 0.0 {
                cs[j] = [soma[j][0] / soma[j][3], soma[j][1] / soma[j][3], soma[j][2] / soma[j][3]];
            }
        }
    }
    let mut r = vec![Vec::new(); k];
    for i in 0..n {
        r[dono[i]].push(lista[i]);
    }
    r.retain(|l| !l.is_empty());
    r
}

fn por_blocos(quads: &[QuadMundo], grupo: &mut [usize]) -> usize {
    let nq = quads.len();
    let mut pai: Vec<usize> = (0..nq).collect();
    let mut visto: HashMap<(i32, i32, i32), usize> = HashMap::new();
    for (q, quad) in quads.iter().enumerate() {
        for p in quad.p {
            match visto.get(&chave(p, 64.0)) {
                Some(&o) => {
                    let (ra, rb) = (achar(&mut pai, o), achar(&mut pai, q));
                    if ra != rb {
                        pai[rb] = ra;
                    }
                }
                None => {
                    visto.insert(chave(p, 64.0), q);
                }
            }
        }
    }
    let mut raiz_grupo: HashMap<usize, usize> = HashMap::new();
    let mut g: Vec<Vec<usize>> = Vec::new();
    for q in 0..nq {
        let r = achar(&mut pai, q);
        let k = *raiz_grupo.entry(r).or_insert_with(|| {
            g.push(Vec::new());
            g.len() - 1
        });
        g[k].push(q);
    }
    if g.len() == 1 && nq >= 24 {
        g = k_medias(quads, &g[0].clone(), (nq / 30).clamp(3, 6));
    }
    juntar_ate(quads, &mut g, 8);
    for (k, l) in g.iter().enumerate() {
        for &q in l {
            grupo[q] = k;
        }
    }
    g.len()
}

/// `Pedacos.pele`: as normais soldadas de cada canto, para inflar a energia.
fn pele(quads: &[QuadMundo], lista: &[usize]) -> Vec<[f32; 3]> {
    let mut solda: HashMap<(i32, i32, i32), Vec<[f32; 3]>> = HashMap::new();
    for &q in lista {
        let n = quads[q].n;
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l < 1e-5 {
            continue;
        }
        let n = [n[0] / l, n[1] / l, n[2] / l];
        for p in quads[q].p {
            let ls = solda.entry(chave(p, 512.0)).or_default();
            if ls.len() < 4 && !ls.iter().any(|a| a[0] * n[0] + a[1] * n[1] + a[2] * n[2] > 0.95) {
                ls.push(n);
            }
        }
    }
    let mut des = Vec::with_capacity(lista.len() * 4);
    for &q in lista {
        for p in quads[q].p {
            let s = solda.get(&chave(p, 512.0)).map_or([0.0; 3], |ls| ls.iter().fold([0.0; 3], |a, n| [a[0] + n[0], a[1] + n[1], a[2] + n[2]]));
            let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
            des.push(if l > 1.8 { [s[0] * 1.8 / l, s[1] * 1.8 / l, s[2] * 1.8 / l] } else { s });
        }
    }
    des
}

// ---- A criação (`Pedacos.criar` e `montar`) -------------------------------------------------

/// O mob `alvo` desmembrado para o `dono`. Devolve os lugares dos pedaços (para as partículas).
pub fn criar(host: &dyn ClientHost, alvo: i32, semente: u64, dono: i32, v: Option<crate::tk::Visual>) -> Vec<[f64; 3]> {
    let Some((origem, mut quads)) = crate::po::corpo(host, alvo as u32) else { return Vec::new() };
    if quads.is_empty() {
        return Vec::new();
    }
    if let Some(v) = v {
        let meio = v.meia_altura;
        for q in quads.iter_mut() {
            for p in q.p.iter_mut() {
                let r = r3(&v.rot, [p[0], p[1] - meio, p[2]]);
                *p = [r[0], r[1] + meio, r[2]];
            }
            q.n = r3(&v.rot, q.n);
        }
    }
    let textura = crate::po::textura(alvo as u32);
    let mut grupo = vec![0usize; quads.len()];
    let tem_parte = quads.iter().any(|q| q.parte[0] >= 0);
    let mut ng = if tem_parte { por_partes(&quads, &mut grupo) } else { 0 };
    if ng < 2 {
        grupo.iter_mut().for_each(|g| *g = 0);
        ng = por_blocos(&quads, &mut grupo);
    }
    let mut listas = vec![Vec::new(); ng.max(1)];
    for (q, g) in grupo.iter().enumerate() {
        listas[*g].push(q);
    }
    listas.retain(|l| !l.is_empty());
    let todos: Vec<usize> = (0..quads.len()).collect();
    let tudo = caixa_de(&quads, &todos);
    let cc = centro(&tudo);
    let mut g = Grupo {
        dono,
        alvo,
        quads: Vec::new(),
        textura,
        lista: Vec::new(),
        rnd: semente | 1,
        presos: true,
        ticks: 0,
        ticks_soltos: -1,
        ticks_dissolvendo: -1,
        fim: false,
    };
    for lista in listas {
        let b = caixa_de(&quads, &lista);
        let c = centro(&b);
        let h = [((b[3] - b[0]) * 0.5).max(0.03), ((b[4] - b[1]) * 0.5).max(0.03), ((b[5] - b[2]) * 0.5).max(0.03)];
        let a = [cc[0].clamp(b[0], b[3]) - c[0], cc[1].clamp(b[1], b[4]) - c[1], cc[2].clamp(b[2], b[5]) - c[2]];
        let (mut dx, mut dy, mut dz) = (c[0] - cc[0], c[1] - cc[1], c[2] - cc[2]);
        let mut l = (dx * dx + dy * dy + dz * dz).sqrt();
        let alcance;
        if l < 0.08 {
            dx = g.f() - 0.5;
            dy = 0.2;
            dz = g.f() - 0.5;
            l = (dx * dx + dy * dy + dz * dz).sqrt();
            alcance = 0.25;
        } else {
            alcance = 0.55 + 0.5 * g.f();
        }
        let mut d = [dx / l + (g.f() - 0.5) * 0.5, dy / l + 0.25 + (g.f() - 0.5) * 0.4, dz / l + (g.f() - 0.5) * 0.5];
        let l2 = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
        d = [d[0] / l2, d[1] / l2, d[2] / l2];
        let p0 = [origem[0] + c[0] as f64, origem[1] + c[1] as f64, origem[2] + c[2] as f64];
        let mut giro = [g.f() - 0.5, g.f() - 0.5, g.f() - 0.5];
        let lg = (giro[0] * giro[0] + giro[1] * giro[1] + giro[2] * giro[2]).sqrt().max(1e-6);
        let vel_giro = (0.35 + 0.5 * g.f()) / 20.0;
        giro = [giro[0] / lg * vel_giro, giro[1] / lg * vel_giro, giro[2] / lg * vel_giro];
        let des = pele(&quads, &lista);
        g.lista.push(Pedaco {
            quads: lista,
            c,
            h,
            a,
            des,
            pos: p0,
            ant: p0,
            vel: [0.0; 3],
            p0,
            rot: [0.0, 0.0, 0.0, 1.0],
            rot_ant: [0.0, 0.0, 0.0, 1.0],
            giro,
            d,
            alcance,
            escala: 1.0,
            escala_ant: 1.0,
            no_chao: false,
        });
    }
    g.quads = quads;
    let lugares = g.lista.iter().map(|p| p.pos).collect();
    grupos().push(g);
    lugares
}

fn r3(m: &[f32; 9], v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r] * v[0] + m[3 + r] * v[1] + m[6 + r] * v[2])
}

// ---- O tempo (`Pedacos.tick`, `soltar`, `fisica`) ------------------------------------------

/// `Pedacos.soltar` dos pedaços presos do `dono`: devolve o centro deles (para o som).
pub fn soltar(dono: i32) -> Vec<[f64; 3]> {
    let mut gs = grupos();
    let mut centros = Vec::new();
    for g in gs.iter_mut().filter(|g| g.dono == dono && g.presos) {
        soltar_grupo(g);
        centros.push(centro_grupo(g));
    }
    centros
}

fn soltar_grupo(g: &mut Grupo) {
    if !g.presos {
        return;
    }
    g.presos = false;
    g.ticks_soltos = 0;
    for i in 0..g.lista.len() {
        let (a, b, c) = (g.f(), g.f(), g.f());
        let pd = &mut g.lista[i];
        pd.vel = [
            pd.pos[0] - pd.ant[0] + (a as f64 - 0.5) * 0.04,
            pd.pos[1] - pd.ant[1] + b as f64 * 0.03,
            pd.pos[2] - pd.ant[2] + (c as f64 - 0.5) * 0.04,
        ];
        pd.giro = [pd.giro[0] * 2.2, pd.giro[1] * 2.2, pd.giro[2] * 2.2];
    }
}

fn centro_grupo(g: &Grupo) -> [f64; 3] {
    let n = g.lista.len().max(1) as f64;
    let s = g.lista.iter().fold([0.0; 3], |a, p| add(a, p.pos));
    mul(s, 1.0 / n)
}

/// O centro dos pedaços presos na mão do `dono` (`TelecineseCliente.alvoMao`).
pub fn centro_presos(dono: i32) -> Option<[f64; 3]> {
    grupos().iter().find(|g| g.dono == dono && g.presos).map(centro_grupo)
}

pub fn limpar() {
    grupos().clear();
}

fn caixa_girada(pd: &Pedaco, p: [f64; 3]) -> [f64; 6] {
    let m = q_mat(pd.rot);
    let e: [f32; 3] = std::array::from_fn(|k| {
        (m[0][k].abs() * pd.h[0] + m[1][k].abs() * pd.h[1] + m[2][k].abs() * pd.h[2]) * 0.9 * pd.escala
    });
    [p[0] - e[0] as f64, p[1] - e[1] as f64, p[2] - e[2] as f64, p[0] + e[0] as f64, p[1] + e[1] as f64, p[2] + e[2] as f64]
}

pub(crate) fn bate(host: &dyn ClientHost, level: Option<mod_api::LevelRef>, c: [f64; 6]) -> bool {
    level.and_then(|l| l.has_collisions(host, c)).unwrap_or(false)
}

/// `Entity.collide`: o quanto anda em cada eixo (y, depois x e z) sem entrar nos blocos.
pub(crate) fn mover(host: &dyn ClientHost, level: Option<mod_api::LevelRef>, mut c: [f64; 6], quer: [f64; 3]) -> [f64; 3] {
    let mut anda = [0.0; 3];
    for eixo in [1usize, 0, 2] {
        let d = quer[eixo];
        if d == 0.0 {
            continue;
        }
        let movida = |c: &[f64; 6], f: f64| {
            let mut n = *c;
            n[eixo] += d * f;
            n[eixo + 3] += d * f;
            n
        };
        let mut f = 1.0;
        if bate(host, level, movida(&c, 1.0)) {
            let (mut lo, mut hi) = (0.0f64, 1.0f64);
            for _ in 0..6 {
                let mid = (lo + hi) * 0.5;
                if bate(host, level, movida(&c, mid)) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            f = lo;
        }
        anda[eixo] = d * f;
        c = movida(&c, f);
    }
    anda
}

fn fisica(host: &dyn ClientHost, level: Option<mod_api::LevelRef>, pd: &mut Pedaco) {
    pd.vel[1] -= 0.045;
    pd.vel = mul(pd.vel, 0.985);
    let mut caixa = caixa_girada(pd, pd.pos);
    for _ in 0..6 {
        if !bate(host, level, caixa) {
            break;
        }
        pd.pos[1] += 0.05;
        caixa = caixa_girada(pd, pd.pos);
    }
    let quer = pd.vel;
    let anda = mover(host, level, caixa, quer);
    let bateu = [(anda[0] - quer[0]).abs() > 1e-5, (anda[1] - quer[1]).abs() > 1e-5, (anda[2] - quer[2]).abs() > 1e-5];
    pd.pos = add(pd.pos, anda);
    pd.no_chao = bateu[1] && quer[1] < 0.0;
    if bateu[1] {
        pd.vel[1] = if quer[1] < -0.12 { -quer[1] * 0.32 } else { 0.0 };
        if pd.no_chao {
            pd.vel[0] *= 0.72;
            pd.vel[2] *= 0.72;
            pd.giro = [pd.giro[0] * 0.7, pd.giro[1] * 0.7, pd.giro[2] * 0.7];
        }
    }
    if bateu[0] {
        pd.vel[0] = -quer[0] * 0.3;
    }
    if bateu[2] {
        pd.vel[2] = -quer[2] * 0.3;
    }
    if pd.no_chao && pd.vel[0].abs() + pd.vel[2].abs() < 0.01 {
        pd.giro = [pd.giro[0] * 0.6, pd.giro[1] * 0.6, pd.giro[2] * 0.6];
    }
}

/// Um ponto da superfície do pedaço (`pontoNaSuperficie`).
fn ponto_na_superficie(g: &mut Grupo, i: usize) -> [f64; 3] {
    let (a, b) = (g.f(), g.f());
    let pd = &g.lista[i];
    let q = pd.quads[((a * pd.quads.len() as f32) as usize).min(pd.quads.len() - 1)];
    let p = g.quads[q].p[((b * 4.0) as usize).min(3)];
    let v = q_rot(pd.rot, [(p[0] - pd.c[0]) * pd.escala, (p[1] - pd.c[1]) * pd.escala, (p[2] - pd.c[2]) * pd.escala]);
    [pd.pos[0] + v[0] as f64, pd.pos[1] + v[1] as f64, pd.pos[2] + v[2] as f64]
}

/// `Pedacos.tick` de todos os grupos (as partículas vão para `tk`).
pub fn tick(host: &dyn ClientHost) {
    let level = host.camera().and_then(|c| host.level(&c.dimension));
    let mut pontos: Vec<([f64; 3], [f64; 3], i32, f32)> = Vec::new();
    let mut sons: Vec<[f64; 3]> = Vec::new();
    {
        let mut gs = grupos();
        for g in gs.iter_mut() {
            g.ticks += 1;
            if g.presos && g.ticks > 2500 {
                soltar_grupo(g);
            }
            let t = g.ticks as f32 / 20.0;
            if !g.presos {
                g.ticks_soltos += 1;
            }
            if g.ticks_soltos >= (VIDA_PEDACOS * 20.0).round() as i32 && g.ticks_dissolvendo < 0 {
                g.ticks_dissolvendo = 0;
                sons.push(centro_grupo(g));
            }
            if g.ticks_dissolvendo >= 0 {
                g.ticks_dissolvendo += 1;
            }
            for i in 0..g.lista.len() {
                {
                    let presos = g.presos;
                    let pd = &mut g.lista[i];
                    pd.ant = pd.pos;
                    pd.rot_ant = pd.rot;
                    pd.escala_ant = pd.escala;
                    if presos {
                        let d = 0.16 * (1.0 - (-t / 0.07).exp()) + pd.alcance * (1.0 - (-t / 1.9).exp());
                        let bob = 0.05 * (t * 1.7 + pd.c[0] * 9.0 + pd.c[2] * 5.0).sin();
                        pd.pos = [
                            pd.p0[0] + (pd.d[0] * d) as f64,
                            pd.p0[1] + (pd.d[1] * d + bob) as f64,
                            pd.p0[2] + (pd.d[2] * d) as f64,
                        ];
                    } else {
                        fisica(host, level, pd);
                    }
                    let ang = (pd.giro[0] * pd.giro[0] + pd.giro[1] * pd.giro[1] + pd.giro[2] * pd.giro[2]).sqrt();
                    if ang > 1e-6 {
                        let e = [pd.giro[0] / ang, pd.giro[1] / ang, pd.giro[2] / ang];
                        pd.rot = q_norm(q_mul(q_eixo(ang, e), pd.rot));
                    }
                }
                if g.ticks_dissolvendo >= 0 {
                    let u = (g.ticks_dissolvendo as f32 / 24.0).clamp(0.0, 1.0);
                    g.lista[i].escala = 1.0 - u * u;
                    let h = g.lista[i].h;
                    let n = (3 + (h[0] * h[1] * h[2] * 400.0) as usize).min(9);
                    for _ in 0..n {
                        let s = ponto_na_superficie(g, i);
                        let v = [(g.f() as f64 - 0.5) * 0.03, 0.01 + g.f() as f64 * 0.03, (g.f() as f64 - 0.5) * 0.03];
                        let (ticks, tam) = (22 + (g.f() * 16.0) as i32, 0.04 + g.f() * 0.04);
                        pontos.push((s, v, ticks, tam));
                    }
                    continue;
                }
                if !g.presos || g.f() >= 0.5 {
                    continue;
                }
                let pd = &g.lista[i];
                let a = q_rot(pd.rot, pd.a);
                let p = [pd.pos[0] + a[0] as f64, pd.pos[1] + a[1] as f64, pd.pos[2] + a[2] as f64];
                let v = [(g.f() as f64 - 0.5) * 0.02, 0.005 + g.f() as f64 * 0.015, (g.f() as f64 - 0.5) * 0.02];
                let (ticks, tam) = (14 + (g.f() * 10.0) as i32, 0.035 + g.f() * 0.03);
                pontos.push((p, v, ticks, tam));
            }
            if g.ticks_dissolvendo >= 24 {
                g.fim = true;
            }
        }
        gs.retain(|g| !g.fim);
    }
    for (p, v, ticks, tam) in pontos {
        crate::tk::particula(p, v, ticks, tam);
    }
    for c in sons {
        crate::tk::som_cauda(host, c, 0.8);
    }
}

// ---- O desenho (`Pedacos.desenhar`) --------------------------------------------------------

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn vertice28(out: &mut Vec<u8>, p: [f32; 3], uv: [f32; 2], alfa: f32, luz: f32) {
    for c in p {
        out.extend_from_slice(&c.to_le_bytes());
    }
    out.extend_from_slice(&uv[0].to_le_bytes());
    out.extend_from_slice(&uv[1].to_le_bytes());
    out.extend_from_slice(&[255, 255, 255, byte(alfa)]);
    out.extend_from_slice(&[0, 0, byte(luz), 255]);
}

pub fn desenhar(view: &mod_api::WorldRenderView<'_>, draw: &mut dyn mod_api::WorldDrawContext) {
    let gs = grupos();
    if gs.is_empty() {
        return;
    }
    let cam = view.camera_position();
    let parcial = view.partial_tick;
    let le = view.camera_left();
    let dir = [-le[0], -le[1], -le[2]];
    let cima = view.camera_up();
    let tempo = crate::efeitos::tempo() as f32;
    let (pipe_pele, pipe_po) = crate::po::pipes();
    let energia = crate::tkv::pipe_energia();
    let mut energia_v = Vec::new();
    let mut brilho_v = Vec::new();
    for g in gs.iter() {
        let np = g.lista.len();
        let mut q = Vec::with_capacity(np);
        let mut pos = Vec::with_capacity(np);
        let mut esc = Vec::with_capacity(np);
        for pd in &g.lista {
            q.push(q_entre(pd.rot_ant, pd.rot, parcial));
            pos.push([
                (pd.ant[0] + (pd.pos[0] - pd.ant[0]) * parcial as f64 - cam[0]) as f32,
                (pd.ant[1] + (pd.pos[1] - pd.ant[1]) * parcial as f64 - cam[1]) as f32,
                (pd.ant[2] + (pd.pos[2] - pd.ant[2]) * parcial as f64 - cam[2]) as f32,
            ]);
            esc.push(pd.escala_ant + (pd.escala - pd.escala_ant) * parcial);
        }
        let alfa = if g.ticks_dissolvendo < 0 { 1.0 } else { (1.0 - g.ticks_dissolvendo as f32 / 24.0).clamp(0.0, 1.0) };
        // O corpo, com a textura do mob.
        if let Some(tex) = &g.textura {
            let mut corpo = Vec::new();
            for (k, pd) in g.lista.iter().enumerate() {
                if esc[k] <= 0.01 {
                    continue;
                }
                for &qd in &pd.quads {
                    let quad = &g.quads[qd];
                    let n = q_rot(q[k], quad.n);
                    let luz = 0.62 + 0.38 * (0.5 + 0.5 * n[1]);
                    for j in 0..4 {
                        let p = quad.p[j];
                        let v = q_rot(q[k], [(p[0] - pd.c[0]) * esc[k], (p[1] - pd.c[1]) * esc[k], (p[2] - pd.c[2]) * esc[k]]);
                        vertice28(&mut corpo, [v[0] + pos[k][0], v[1] + pos[k][1], v[2] + pos[k][2]], quad.u[j], alfa, luz);
                    }
                }
            }
            let pipe = if alfa < 1.0 { pipe_po } else { pipe_pele };
            if let Some(pipe) = pipe
                && !corpo.is_empty()
            {
                let b = mod_api::DrawBindings::new().texture("Pele", mod_api::TextureSource::StandaloneTexture(tex));
                let _ = draw.draw_vertices(pipe, &[&corpo], None, mod_api::MeshDraw::vertices(0..(corpo.len() / 28) as u32), &b);
            }
        }
        // As duas camadas de energia em volta de cada pedaço.
        let brilho = if g.ticks_dissolvendo >= 0 {
            0.4 + 0.9 * (g.ticks_dissolvendo as f32 / 12.0).clamp(0.0, 1.0) * alfa
        } else if g.presos {
            0.5 + 0.12 * (tempo * 6.1).sin()
        } else {
            0.12 + 0.38 * (-(g.ticks_soltos as f32 + parcial) / 30.0).exp()
        };
        for camada in 0..2 {
            let inf = if camada == 0 { 0.03 } else { 0.07 };
            let esc_uv = if camada == 0 { 3.0 } else { 2.0 };
            let du = if camada == 0 { 0.13 * tempo } else { -0.05 * tempo };
            let dv = if camada == 0 { 0.07 * tempo } else { -0.11 * tempo };
            let b = brilho * if camada == 0 { 0.8 } else { 0.4 };
            let cor = [byte(COR_PELE[0] * b), byte(COR_PELE[1] * b), byte(COR_PELE[2] * b), 255];
            for (k, pd) in g.lista.iter().enumerate() {
                if esc[k] <= 0.01 {
                    continue;
                }
                let mut o = 0;
                for &qd in &pd.quads {
                    let quad = &g.quads[qd];
                    for j in 0..4 {
                        let p = quad.p[j];
                        let d = pd.des[o];
                        o += 1;
                        let v = q_rot(
                            q[k],
                            [
                                (p[0] - pd.c[0] + d[0] * inf) * esc[k],
                                (p[1] - pd.c[1] + d[1] * inf) * esc[k],
                                (p[2] - pd.c[2] + d[2] * inf) * esc[k],
                            ],
                        );
                        crate::tkv::vertice(
                            &mut energia_v,
                            [v[0] + pos[k][0], v[1] + pos[k][1], v[2] + pos[k][2]],
                            [quad.u[j][0] * esc_uv + du, quad.u[j][1] * esc_uv + dv],
                            cor,
                        );
                    }
                }
            }
        }
        // O brilho no corte de cada pedaço.
        let bb = if g.ticks_dissolvendo >= 0 {
            alfa
        } else if g.presos {
            1.0
        } else {
            0.25 + 0.75 * (-(g.ticks_soltos as f32 + parcial) / 24.0).exp()
        };
        for (k, pd) in g.lista.iter().enumerate() {
            if esc[k] <= 0.01 {
                continue;
            }
            let a = q_rot(q[k], [pd.a[0] * esc[k], pd.a[1] * esc[k], pd.a[2] * esc[k]]);
            let tam = (0.16 + 0.5 * pd.h[0].max(pd.h[2]).min(0.45)) * esc[k] * (0.9 + 0.1 * (tempo * 9.0 + k as f32).sin());
            crate::tkv::brilho_tela(
                &mut brilho_v,
                [a[0] + pos[k][0], a[1] + pos[k][1], a[2] + pos[k][2]],
                tam,
                [0.95 * bb, 0.75 * bb, 0.85 * bb],
                dir,
                cima,
            );
        }
    }
    drop(gs);
    if let Some(pipe) = energia {
        let (tex_e, tex_b) = (crate::tkv::tex_energia(), crate::tkv::tex_brilho());
        if !energia_v.is_empty() {
            let b = mod_api::DrawBindings::new().texture("Energia", mod_api::TextureSource::StandaloneTexture(&tex_e));
            let _ = draw.draw_vertices(pipe, &[&energia_v], None, mod_api::MeshDraw::vertices(0..(energia_v.len() / 24) as u32), &b);
        }
        if !brilho_v.is_empty() {
            let b = mod_api::DrawBindings::new().texture("Energia", mod_api::TextureSource::StandaloneTexture(&tex_b));
            let _ = draw.draw_vertices(pipe, &[&brilho_v], None, mod_api::MeshDraw::vertices(0..(brilho_v.len() / 24) as u32), &b);
        }
    }
}
