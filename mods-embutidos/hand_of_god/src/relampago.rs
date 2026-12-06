//! `Relampago` do jar: o raio como o jar o desenha. O caminho fractal (`deslocar`, nove níveis de
//! ponto médio deslocado de lado), os ramos (`ramificar`, `ramo`), o líder que desce aos saltos
//! antes do clarão (`frente`), os pulsos de retorno (3 ou 4, cada um apagando em 45 ms) com um jogo
//! de ramos novo por pulso, e as três fitas somadas por segmento (halo roxo, meio azul, núcleo
//! branco) mais grossas de longe (`perto`). Os números são os do jar; o `Random` é o do Java.
use crate::comum::V3;

/// `java.util.Random`, para as mesmas formas que o jar tira da mesma semente.
pub struct JavaRandom {
    semente: i64,
    proximo_gauss: Option<f64>,
}

impl JavaRandom {
    pub fn new(semente: i64) -> Self {
        JavaRandom { semente: (semente ^ 0x5DEE_CE66D) & ((1 << 48) - 1), proximo_gauss: None }
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.semente = (self.semente.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.semente >> (48 - bits)) as i32
    }
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
    fn next_double(&mut self) -> f64 {
        (((self.next(26) as i64) << 27) + self.next(27) as i64) as f64 * (1.0 / (1i64 << 53) as f64)
    }
    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }
    pub fn next_int(&mut self, limite: i32) -> i32 {
        if limite & -limite == limite {
            return ((limite as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let v = bits % limite;
            if bits - v + (limite - 1) >= 0 {
                return v;
            }
        }
    }
    pub fn next_gaussian(&mut self) -> f64 {
        if let Some(g) = self.proximo_gauss.take() {
            return g;
        }
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                let m = (-2.0 * s.ln() / s).sqrt();
                self.proximo_gauss = Some(v2 * m);
                return v1 * m;
            }
        }
    }
}

/// `Relampago.Linha`: os pontos (relativos à origem) e o comprimento acumulado até cada um.
pub struct Linha {
    x: Vec<f32>,
    y: Vec<f32>,
    z: Vec<f32>,
    s: Vec<f32>,
    pub forca: f32,
    pub nivel: u8,
}

impl Linha {
    fn nova(pts: &[[f32; 3]], s0: f32, forca: f32, nivel: u8) -> Self {
        let mut l = Linha { x: Vec::new(), y: Vec::new(), z: Vec::new(), s: Vec::new(), forca, nivel };
        let mut acc = s0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                let q = pts[i - 1];
                acc += ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            }
            l.x.push(p[0]);
            l.y.push(p[1]);
            l.z.push(p[2]);
            l.s.push(acc);
        }
        l
    }
    fn n(&self) -> usize {
        self.x.len()
    }
}

pub struct Relampago {
    o: V3,
    principal: Linha,
    ramos: Vec<Vec<Linha>>,
    comprimento: f32,
    pub lider: f32,
    pulsos: Vec<f32>,
    fim: f32,
    atraso: f32,
    pub escala: f32,
}

fn deslocar(p0: [f32; 3], p1: [f32; 3], r: &mut JavaRandom, aspereza: f32, min_seg: f32) -> Vec<[f32; 3]> {
    let mut pts = vec![p0, p1];
    let (mut ax, mut ay, mut az) = (p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]);
    let al = (ax * ax + ay * ay + az * az).sqrt().max(1e-4);
    ax /= al;
    ay /= al;
    az /= al;
    let mut seg = al;
    let mut nivel = 0;
    while nivel < 9 && seg > min_seg {
        let mut novo = Vec::with_capacity(pts.len() * 2);
        for i in 0..pts.len() - 1 {
            let (a, b) = (pts[i], pts[i + 1]);
            let (sx, sy, sz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
            let sl = (sx * sx + sy * sy + sz * sz).sqrt();
            let mut qx = r.next_gaussian() as f32;
            let mut qy = r.next_gaussian() as f32;
            let mut qz = r.next_gaussian() as f32;
            let dp = qx * ax + qy * ay + qz * az;
            qx -= dp * ax;
            qy -= dp * ay;
            qz -= dp * az;
            let ql = (qx * qx + qy * qy + qz * qz).sqrt().max(1e-4);
            let mag = (r.next_gaussian() * 0.8 + 0.6).abs() as f32;
            let sinal = if r.next_boolean() { 1.0 } else { -1.0 };
            let desl = sl * aspereza * mag * sinal;
            novo.push(a);
            novo.push([
                (a[0] + b[0]) * 0.5 + qx / ql * desl,
                (a[1] + b[1]) * 0.5 + qy / ql * desl,
                (a[2] + b[2]) * 0.5 + qz / ql * desl,
            ]);
        }
        novo.push(*pts.last().expect("ponto"));
        pts = novo;
        seg *= 0.5;
        nivel += 1;
    }
    pts
}

fn dir(l: &Linha, i: usize) -> [f32; 3] {
    let a = i.saturating_sub(1);
    let b = (i + 1).min(l.n() - 1);
    let (dx, dy, dz) = (l.x[b] - l.x[a], l.y[b] - l.y[a], l.z[b] - l.z[a]);
    let d = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-4);
    [dx / d, dy / d, dz / d]
}

#[allow(clippy::too_many_arguments)]
fn ramo(x: f32, y: f32, z: f32, s0: f32, d: [f32; 3], comp: f32, r: &mut JavaRandom, forca: f32, nivel: u8) -> Linha {
    let mut qx = r.next_gaussian() as f32;
    let mut qy = r.next_gaussian() as f32;
    let mut qz = r.next_gaussian() as f32;
    let dp = qx * d[0] + qy * d[1] + qz * d[2];
    qx -= dp * d[0];
    qy -= dp * d[1];
    qz -= dp * d[2];
    let ql = (qx * qx + qy * qy + qz * qz).sqrt().max(1e-4);
    let ang = (20.0 + r.next_float() * 40.0).to_radians();
    let (c, sn) = (ang.cos(), ang.sin());
    let e = [d[0] * c + qx / ql * sn, d[1] * c + qy / ql * sn, d[2] * c + qz / ql * sn];
    let pts = deslocar([x, y, z], [x + e[0] * comp, y + e[1] * comp, z + e[2] * comp], r, 0.24, 0.2);
    Linha::nova(&pts, s0, forca, nivel)
}

fn ramificar(pr: &Linha, r: &mut JavaRandom, escala: f64, len: f32, vazio: bool) -> Vec<Linha> {
    let mut out = Vec::new();
    let n = ((2.0 + len as f64 * 0.22) * escala).round() as i32;
    let n = n.clamp(if escala > 0.01 { 1 } else { 0 }, 28);
    for _ in 0..n {
        let i = ((pr.n() as f64 * (0.04 + r.next_float() as f64 * 0.82)) as i32).clamp(1, (pr.n() as i32 - 2).max(1)) as usize;
        let comp = ((0.06 + r.next_float() * 0.22) * len).clamp(0.8, 14.0) * (1.0 - 0.45 * i as f32 / pr.n() as f32);
        let l = ramo(pr.x[i], pr.y[i], pr.z[i], pr.s[i], dir(pr, i), comp, r, 0.55, 1);
        let mais = r.next_float() < 0.55 && l.n() > 4;
        if mais {
            let j = 1 + r.next_int(l.n() as i32 - 3) as usize;
            let c2 = comp * (0.3 + r.next_float() * 0.25);
            let l2 = ramo(l.x[j], l.y[j], l.z[j], l.s[j], dir(&l, j), c2, r, 0.32, 2);
            out.push(l);
            out.push(l2);
        } else {
            out.push(l);
        }
    }
    if vazio {
        let f = pr.n() - 1;
        for _ in 0..5 {
            let c = 1.2 + r.next_float() * 2.5;
            out.push(ramo(pr.x[f], pr.y[f], pr.z[f], pr.s[f], dir(pr, f - 1), c, r, 0.4, 2));
        }
    }
    out
}

impl Relampago {
    /// `Relampago.criar`: de `a` até `b`.
    pub fn criar(a: V3, b: V3, semente: i64, ramos: f64, lider: f32, vazio: bool, atraso: f32) -> Self {
        let mut r = JavaRandom::new(semente);
        let d = [(b[0] - a[0]) as f32, (b[1] - a[1]) as f32, (b[2] - a[2]) as f32];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.2);
        let pts = deslocar([0.0; 3], d, &mut r, 0.17, (len / 256.0).max(0.22));
        let pr = Linha::nova(&pts, 0.0, 1.0, 0);
        let np = 3 + usize::from(r.next_float() < 0.5);
        let mut pulsos = Vec::with_capacity(np);
        let mut t = lider;
        for _ in 0..np {
            pulsos.push(t);
            t += 0.1 + r.next_float() * 0.05;
        }
        let mut rl = Self::novo(a, pr, lider, pulsos, atraso);
        for k in 0..=np {
            let mut rk = JavaRandom::new(semente.wrapping_mul(31).wrapping_add(k as i64 * 977));
            let ramos_k = ramificar(&rl.principal, &mut rk, ramos * if k == 0 { 1.6 } else { 1.0 }, len, vazio);
            rl.ramos.push(ramos_k);
        }
        rl
    }

    /// `Relampago.arco`: o arco curto (do corpo a um mob), mais fino.
    pub fn arco(a: V3, b: V3, semente: i64, ramos: f64, atraso: f32) -> Self {
        let mut r = JavaRandom::new(semente);
        let d = [(b[0] - a[0]) as f32, (b[1] - a[1]) as f32, (b[2] - a[2]) as f32];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(0.2);
        let pts = deslocar([0.0; 3], d, &mut r, 0.21, (len / 48.0).max(0.14));
        let pr = Linha::nova(&pts, 0.0, 1.0, 0);
        let lider = 0.035;
        let pulsos = if r.next_float() < 0.4 { vec![lider, lider + 0.06 + r.next_float() * 0.03] } else { vec![lider] };
        let n = pulsos.len();
        let mut rl = Self::novo(a, pr, lider, pulsos, atraso);
        for k in 0..=n {
            let mut rk = JavaRandom::new(semente.wrapping_mul(31).wrapping_add(k as i64 * 977));
            let ramos_k = ramificar(&rl.principal, &mut rk, ramos * 0.45, len, false);
            rl.ramos.push(ramos_k);
        }
        rl.escala = 0.42;
        rl
    }

    fn novo(o: V3, principal: Linha, lider: f32, pulsos: Vec<f32>, atraso: f32) -> Self {
        let comprimento = principal.s[principal.n() - 1];
        let fim = pulsos[pulsos.len() - 1] + 0.16;
        Relampago { o, principal, ramos: Vec::new(), comprimento, lider, pulsos, fim, atraso, escala: 1.0 }
    }

    fn t(&self, tempo: f32) -> f32 {
        tempo - self.atraso
    }

    pub fn acabou(&self, tempo: f32) -> bool {
        self.t(tempo) > self.fim
    }

    /// `brilho`: o pulso mais recente apagando em 45 ms, e um resto de 0,1 até o fim.
    pub fn brilho(&self, tempo: f32) -> f32 {
        let t = self.t(tempo);
        if t < self.lider {
            return 0.0;
        }
        let mut b = 0.0f32;
        for &p in &self.pulsos {
            if t < p {
                break;
            }
            b = b.max((-(t - p) / 0.045).exp());
        }
        let resto = if t < self.fim - 0.16 { 0.1 } else { 0.1 * ((self.fim - t) / 0.16).max(0.0) };
        b.max(resto)
    }

    fn jogo(&self, t: f32) -> usize {
        let k = self.pulsos.iter().filter(|p| t >= **p).count();
        k.min(self.ramos.len() - 1)
    }

    fn frente(&self, t: f32) -> f32 {
        if t >= self.lider {
            return self.comprimento * 1.05;
        }
        let passos = 12.0 + (self.comprimento / 3.0).min(30.0).floor();
        let k = (t / self.lider).max(0.0) * passos;
        let f = k - k.floor();
        let mut salto = ((f - 0.55) / 0.45).clamp(0.0, 1.0);
        salto = salto * salto * (3.0 - 2.0 * salto);
        (k.floor() + salto) / passos * self.comprimento
    }

    fn ponto(&self, l: &Linha, i: usize) -> V3 {
        [self.o[0] + l.x[i] as f64, self.o[1] + l.y[i] as f64, self.o[2] + l.z[i] as f64]
    }

    /// `desenhar`: os quads (posição relativa à câmera, uv, cor) no formato de `tkv::vertice`,
    /// para o pipeline somado com a textura `eletro_raio` (u atravessa a fita).
    pub fn desenhar(&self, tempo: f32, cam: V3, out: &mut Vec<u8>) {
        let t = self.t(tempo);
        if t < 0.0 || self.acabou(tempo) {
            return;
        }
        if t < self.lider {
            let fr = self.frente(t);
            self.linha(cam, &self.principal, fr, 0.0, 0.55, 0.35, 0.85 * self.escala, out);
            for l in &self.ramos[0] {
                let ate = fr * if l.nivel == 1 { 0.97 } else { 0.93 };
                self.linha(cam, l, ate, 0.0, 0.4 * l.forca, 0.25, 0.7 * self.escala, out);
            }
            return;
        }
        let b = self.brilho(tempo);
        let aceso_de = if t < self.lider + 0.012 { self.comprimento * (1.0 - (t - self.lider) / 0.012) } else { 0.0 };
        self.linha(cam, &self.principal, self.comprimento * 1.05, aceso_de, b, 1.0, self.escala, out);
        let j = self.jogo(t);
        let br = if j > 0 { (-(t - self.pulsos[j - 1]) / 0.028).exp() } else { 0.0 };
        if br > 0.02 {
            for l in &self.ramos[j] {
                self.linha(cam, l, f32::MAX, aceso_de, br * l.forca, 0.85, self.escala, out);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn linha(&self, cam: V3, l: &Linha, ate: f32, de: f32, b: f32, branco: f32, largura: f32, out: &mut Vec<u8>) {
        if b <= 0.01 || l.n() < 2 {
            return;
        }
        let mut ant: Option<(V3, V3, f32)> = None;
        for i in 0..l.n() {
            if l.s[i] > ate {
                break;
            }
            let p = self.ponto(l, i);
            let tg = sub(self.ponto(l, (i + 1).min(l.n() - 1)), self.ponto(l, i.saturating_sub(1)));
            let mut lado = cross(tg, sub(p, cam));
            if dot(lado, lado) < 1e-10 {
                lado = cross([0.0, 1.0, 0.0], tg);
            }
            let ll = dot(lado, lado).sqrt().max(1e-12);
            let lado = [lado[0] / ll, lado[1] / ll, lado[2] / ll];
            let dist = dot(sub(p, cam), sub(p, cam)).sqrt() as f32;
            if let Some((pa, la, da)) = ant
                && l.s[i] >= de
            {
                let nv = match l.nivel {
                    0 => 1.0,
                    1 => 0.6,
                    _ => 0.4,
                };
                let esc = largura * perto(dist) * nv;
                let esc_a = largura * perto(da) * nv;
                quad(cam, pa, la, p, lado, 1.1 * esc_a, 1.1 * esc, [0.3 * b, 0.22 * b, 0.55 * b], out);
                quad(cam, pa, la, p, lado, 0.3 * esc_a, 0.3 * esc, [0.5 * b, 0.58 * b, b], out);
                let k = b * branco;
                quad(cam, pa, la, p, lado, 0.07 * esc_a, 0.07 * esc, [k, k, k], out);
            }
            ant = Some((p, lado, dist));
        }
    }
}

/// `perto`: de perto a fita afina (até 12%), de longe engrossa (a 10 blocos, 1).
fn perto(dist: f32) -> f32 {
    if dist >= 10.0 { (dist / 10.0).powf(0.55) } else { (dist / 4.0).clamp(0.12, 1.0) }
}

#[allow(clippy::too_many_arguments)]
fn quad(cam: V3, a: V3, la: V3, b: V3, lb: V3, wa: f32, wb: f32, cor: [f32; 3], out: &mut Vec<u8>) {
    let g = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let c = [g(cor[0]), g(cor[1]), g(cor[2]), 255];
    for (p, lado, off, u) in [(a, la, -wa * 0.5, 0.0), (a, la, wa * 0.5, 1.0), (b, lb, wb * 0.5, 1.0), (b, lb, -wb * 0.5, 0.0)] {
        let q = [
            (p[0] - cam[0] + lado[0] * off as f64) as f32,
            (p[1] - cam[1] + lado[1] * off as f64) as f32,
            (p[2] - cam[2] + lado[2] * off as f64) as f32,
        ];
        crate::tkv::vertice(out, q, [u, 0.5], c);
    }
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
