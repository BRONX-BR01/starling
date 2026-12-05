//! `SombraDados` e `Raios`: a silhueta projetada de um mob apagado pelo Void e as faces de bloco
//! onde ela caiu. O jar comprime com Deflate; aqui a máscara e a grade vão em RLE (as duas são
//! feitas de longas corridas), o que cabe no limite do pacote do cliente para o servidor.

/// `SombraDados.MAX_LADO` e `MAX_FACES`.
pub const MAX_LADO: usize = 256;
pub const MAX_FACES: usize = 4096;
const VERSAO: u8 = 1;

#[derive(Clone, Debug)]
pub struct Face {
    pub pos: [i32; 3],
    /// `Direction.get3DDataValue`: 0 baixo, 1 cima, 2 norte, 3 sul, 4 oeste, 5 leste.
    pub lado: u8,
    /// A caixa da forma do bloco que recebeu a sombra, em dezesseis avos.
    pub caixa: [u8; 6],
    /// O bloco que estava lá (hash do nome), para a sombra sumir quando ele muda.
    pub estado: u32,
}

#[derive(Clone, Debug, Default)]
pub struct SombraDados {
    pub id: i64,
    pub tick: i64,
    pub modo: u8,
    pub o: [f64; 3],
    pub d: [f32; 3],
    pub u: [f32; 3],
    pub v: [f32; 3],
    pub a0: f32,
    pub b0: f32,
    pub celula: f32,
    pub w: usize,
    pub h: usize,
    pub mascara: Vec<u8>,
    pub grade: Vec<i16>,
    pub faces: Vec<Face>,
}

/// O id estável de um bloco nos dois lados (o nome dele em FNV-1a).
pub fn id_bloco(nome: &str) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for b in nome.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

pub fn vetor_lado(lado: u8) -> [i32; 3] {
    match lado {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

/// O eixo do lado: 0 x, 1 y, 2 z.
pub fn eixo_lado(lado: u8) -> usize {
    match lado {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 0,
    }
}

impl SombraDados {
    #[allow(dead_code)]
    pub fn chunk(&self) -> (i32, i32) {
        ((self.o[0].floor() as i32) >> 4, (self.o[2].floor() as i32) >> 4)
    }

    pub fn para_bytes(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(4096);
        o.push(VERSAO);
        o.extend_from_slice(&self.id.to_le_bytes());
        o.extend_from_slice(&self.tick.to_le_bytes());
        o.push(self.modo);
        for x in self.o {
            o.extend_from_slice(&x.to_le_bytes());
        }
        for f in [self.d, self.u, self.v].iter().flatten().chain([self.a0, self.b0, self.celula].iter()) {
            o.extend_from_slice(&f.to_le_bytes());
        }
        o.extend_from_slice(&(self.w as u16).to_le_bytes());
        o.extend_from_slice(&(self.h as u16).to_le_bytes());
        rle(&self.mascara, &mut o);
        let baixo: Vec<u8> = self.grade.iter().map(|g| (*g as u16 & 0xFF) as u8).collect();
        let alto: Vec<u8> = self.grade.iter().map(|g| (*g as u16 >> 8) as u8).collect();
        rle(&baixo, &mut o);
        rle(&alto, &mut o);
        o.extend_from_slice(&(self.faces.len() as u16).to_le_bytes());
        for f in &self.faces {
            for c in f.pos {
                o.extend_from_slice(&c.to_le_bytes());
            }
            o.push(f.lado);
            o.extend_from_slice(&f.caixa);
            o.extend_from_slice(&f.estado.to_le_bytes());
        }
        o
    }

    pub fn de_bytes(b: &[u8]) -> Option<SombraDados> {
        let mut r = Leitor { b, i: 0 };
        if r.u8()? != VERSAO {
            return None;
        }
        let mut s = SombraDados { id: r.i64()?, tick: r.i64()?, modo: r.u8()?, ..Default::default() };
        for k in 0..3 {
            s.o[k] = r.f64()?;
        }
        let mut f = [0.0f32; 12];
        for x in f.iter_mut() {
            *x = r.f32()?;
            if !x.is_finite() {
                return None;
            }
        }
        s.d = [f[0], f[1], f[2]];
        s.u = [f[3], f[4], f[5]];
        s.v = [f[6], f[7], f[8]];
        (s.a0, s.b0, s.celula) = (f[9], f[10], f[11]);
        s.w = r.u16()? as usize;
        s.h = r.u16()? as usize;
        if s.w < 1 || s.h < 1 || s.w > MAX_LADO || s.h > MAX_LADO || !(s.celula > 1.0e-4 && s.celula < 4.0) {
            return None;
        }
        if !s.o.iter().all(|x| x.is_finite()) {
            return None;
        }
        let n = s.w * s.h;
        s.mascara = de_rle(&mut r, n)?;
        let baixo = de_rle(&mut r, n)?;
        let alto = de_rle(&mut r, n)?;
        s.grade = (0..n).map(|i| (baixo[i] as u16 | (alto[i] as u16) << 8) as i16).collect();
        let nf = r.u16()? as usize;
        if nf > MAX_FACES {
            return None;
        }
        for _ in 0..nf {
            let pos = [r.i32()?, r.i32()?, r.i32()?];
            let lado = r.u8()?;
            if lado > 5 {
                return None;
            }
            let mut caixa = [0u8; 6];
            for c in caixa.iter_mut() {
                *c = r.u8()?.min(16);
            }
            s.faces.push(Face { pos, lado, caixa, estado: r.u32()? });
        }
        if s.grade.iter().any(|g| *g < -1 || *g as i32 >= nf as i32) {
            return None;
        }
        Some(s)
    }
}

struct Leitor<'a> {
    b: &'a [u8],
    i: usize,
}

impl Leitor<'_> {
    fn pega<const N: usize>(&mut self) -> Option<[u8; N]> {
        let s = self.b.get(self.i..self.i + N)?;
        self.i += N;
        s.try_into().ok()
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.pega::<1>()?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.pega()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.pega()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.pega()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.pega()?))
    }
    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.pega()?))
    }
    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_le_bytes(self.pega()?))
    }
}

/// PackBits: um byte de controle `c`; `c < 128` copia `c + 1` bytes, senão repete o próximo
/// `c - 125` vezes (de 3 a 130).
fn rle(dados: &[u8], o: &mut Vec<u8>) {
    let mut i = 0;
    let mut literal: Vec<u8> = Vec::new();
    let solta = |lit: &mut Vec<u8>, o: &mut Vec<u8>| {
        for c in lit.chunks(128) {
            o.push((c.len() - 1) as u8);
            o.extend_from_slice(c);
        }
        lit.clear();
    };
    while i < dados.len() {
        let b = dados[i];
        let mut n = 1;
        while i + n < dados.len() && dados[i + n] == b && n < 130 {
            n += 1;
        }
        if n >= 3 {
            solta(&mut literal, o);
            o.push((n + 125) as u8);
            o.push(b);
        } else {
            literal.extend(std::iter::repeat_n(b, n));
        }
        i += n;
    }
    solta(&mut literal, o);
}

fn de_rle(r: &mut Leitor<'_>, n: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let c = r.u8()? as usize;
        if c < 128 {
            for _ in 0..=c {
                out.push(r.u8()?);
            }
        } else {
            let b = r.u8()?;
            out.extend(std::iter::repeat_n(b, c - 125));
        }
    }
    (out.len() == n).then_some(out)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ida_e_volta() {
        let mut s = SombraDados { id: 7, tick: 99, modo: 1, w: 5, h: 4, celula: 0.1, ..Default::default() };
        s.mascara = (0..20).map(|i| if i % 7 < 3 { 255 } else { 0 }).collect();
        s.grade = (0..20).map(|i| if i < 6 { -1 } else { (i % 2) as i16 }).collect();
        s.faces = vec![Face { pos: [1, 2, 3], lado: 1, caixa: [0, 0, 0, 16, 16, 16], estado: 5 }; 2];
        let b = s.para_bytes();
        let t = SombraDados::de_bytes(&b).expect("lê");
        assert_eq!(t.mascara, s.mascara);
        assert_eq!(t.grade, s.grade);
        assert_eq!(t.faces.len(), 2);
    }
}
