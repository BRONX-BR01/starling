//! O que o servidor e o cliente dividem: o corpo celeste (`Corpo.java`), os poderes
//! (`Poder.java`) e a matemática de vetores (`Vec3` do jogo).
use crate::config::*;

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn dist(a: V3, b: V3) -> f64 {
    len(sub(a, b))
}
pub fn norm(a: V3) -> V3 {
    let l = len(a);
    if l < 1.0e-9 { [0.0, 0.0, 0.0] } else { mul(a, 1.0 / l) }
}
pub fn lerp3(t: f64, a: V3, b: V3) -> V3 {
    add(a, mul(sub(b, a), t))
}
pub fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.max(a).min(b)
}
pub fn lerp(t: f64, a: f64, b: f64) -> f64 {
    a + (b - a) * t
}
/// O ângulo em graus entre duas direções (`GerenteSol.angulo`).
pub fn angulo(a: V3, b: V3) -> f64 {
    clamp(dot(norm(a), norm(b)), -1.0, 1.0).acos().to_degrees()
}
/// `p * p * (3 - 2p)`, com `p` preso em 0..1.
pub fn suave(p: f64) -> f64 {
    let p = clamp(p, 0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}
pub fn ease_in_out_cubic(t: f64) -> f64 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// `DimensionType.timeOfDay`: a fração do dia em que o céu está (0 é meio-dia).
pub fn fracao_dia(day_time: f64) -> f64 {
    let d = (day_time / 24000.0 - 0.25).rem_euclid(1.0);
    let e = 0.5 - (d * std::f64::consts::PI).cos() / 2.0;
    (d * 2.0 + e) / 3.0
}
/// `GerenteSol.direcaoSolVanilla`: para onde o sol do jogo está, visto do chão.
pub fn direcao_sol(day_time: f64) -> V3 {
    let t = fracao_dia(day_time) * std::f64::consts::TAU;
    [-t.sin(), t.cos(), 0.0]
}
/// `Level.getMoonPhase`: 0 cheia, 4 nova.
pub fn fase_lua(day_time: i64) -> i32 {
    (day_time.div_euclid(24000)).rem_euclid(8) as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corpo {
    Sol,
    Lua,
}

impl Corpo {
    pub fn de(i: u8) -> Corpo {
        if i % 2 == 1 { Corpo::Lua } else { Corpo::Sol }
    }
    pub fn byte(self) -> u8 {
        match self {
            Corpo::Sol => 0,
            Corpo::Lua => 1,
        }
    }
    pub fn lua(self) -> bool {
        self == Corpo::Lua
    }
    pub fn fator_tamanho(self) -> f64 {
        if self.lua() { LUA_FATOR_TAMANHO } else { FATOR_TAMANHO }
    }
    pub fn raio_cratera(self) -> f64 {
        let base = if self.lua() { LUA_RAIO_CRATERA } else { RAIO_CRATERA };
        base * self.fator_tamanho() / 4.0
    }
    pub fn dano(self) -> f64 {
        if self.lua() { LUA_DANO } else { DANO_IMPACTO }
    }
    pub fn blocos_voando(self) -> i32 {
        if self.lua() { LUA_BLOCOS_VOANDO } else { BLOCOS_VOANDO }
    }
    pub fn tempo_noite(self) -> f64 {
        if self.lua() { LUA_TEMPO_NOITE } else { TEMPO_NOITE_IMPACTO }
    }
    pub fn tempo_subida(self) -> f64 {
        if self.lua() { LUA_TEMPO_SUBIDA } else { TEMPO_SUBIDA }
    }
    pub fn tempo_brilho_cratera(self) -> f64 {
        if self.lua() { LUA_TEMPO_BRILHO_CRATERA } else { TEMPO_BRILHO_CRATERA }
    }
    pub fn forca_luz(self) -> f32 {
        if self.lua() { LUA_FORCA_LUZ } else { 1.0 }
    }
    pub fn nome(self) -> &'static str {
        if self.lua() { "a lua" } else { "o sol" }
    }
}

/// Os estados do corpo fora do céu (`SolEntity.Estado`, sem o TESTE).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    Puxando,
    Segurando,
    Arremessado,
    Voltando,
    Renascendo,
}

impl Estado {
    pub fn byte(self) -> u8 {
        match self {
            Estado::Puxando => 0,
            Estado::Segurando => 1,
            Estado::Arremessado => 2,
            Estado::Voltando => 3,
            Estado::Renascendo => 4,
        }
    }
    pub fn de(b: u8) -> Estado {
        match b {
            0 => Estado::Puxando,
            1 => Estado::Segurando,
            2 => Estado::Arremessado,
            3 => Estado::Voltando,
            _ => Estado::Renascendo,
        }
    }
    pub fn na_mao(self) -> bool {
        matches!(self, Estado::Puxando | Estado::Segurando)
    }
}

/// Os poderes da roda (`Poder.java`), com a cor do ícone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poder {
    Nenhum,
    Celeste,
    Temporal,
    Realidade,
    Materia,
    Telecinese,
    Supervelocidade,
    VisaoTermica,
    Void,
    Eletrocinese,
}

impl Poder {
    pub const TODOS: [Poder; 10] = [
        Poder::Nenhum,
        Poder::Celeste,
        Poder::Temporal,
        Poder::Realidade,
        Poder::Materia,
        Poder::Telecinese,
        Poder::Supervelocidade,
        Poder::VisaoTermica,
        Poder::Void,
        Poder::Eletrocinese,
    ];
    pub fn chave(self) -> &'static str {
        match self {
            Poder::Nenhum => "nenhum",
            Poder::Celeste => "celeste",
            Poder::Temporal => "temporal",
            Poder::Realidade => "realidade",
            Poder::Materia => "materia",
            Poder::Telecinese => "telecinese",
            Poder::Supervelocidade => "supervelocidade",
            Poder::VisaoTermica => "visao_termica",
            Poder::Void => "void",
            Poder::Eletrocinese => "eletrocinese",
        }
    }
    /// A cor ARGB do poder no painel.
    pub fn cor(self) -> u32 {
        (match self {
            Poder::Nenhum => -6645094i32,
            Poder::Celeste => -15289,
            Poder::Temporal => -1517648,
            Poder::Realidade => -9512049,
            Poder::Materia => -2514842,
            Poder::Telecinese => -46518,
            Poder::Supervelocidade => -8402689,
            Poder::VisaoTermica => -34258,
            Poder::Void => -5206785,
            Poder::Eletrocinese => -7359233,
        }) as u32
    }
    pub fn por_chave(chave: &str) -> Option<Poder> {
        Poder::TODOS.iter().copied().find(|p| p.chave() == chave.trim())
    }
    pub fn indice(self) -> u8 {
        Poder::TODOS.iter().position(|p| *p == self).unwrap_or(0) as u8
    }
    pub fn de(i: u8) -> Poder {
        Poder::TODOS.get(i as usize).copied().unwrap_or(Poder::Nenhum)
    }
    /// Os poderes que já funcionam neste port (os outros aparecem na roda como "em breve").
    pub fn portado(self) -> bool {
        matches!(self, Poder::Nenhum | Poder::Celeste | Poder::Telecinese | Poder::Materia | Poder::VisaoTermica | Poder::Supervelocidade | Poder::Void | Poder::Temporal | Poder::Realidade | Poder::Eletrocinese)
    }
}

/// No cliente só o próprio jogador é `living`: um mob se reconhece pelo tipo (tudo que não é
/// item, projétil, veículo, enfeite ou marcador). O servidor confere de novo.
pub fn parece_mob(host: &dyn mod_api::ClientHost, e: mod_api::EntityRef) -> bool {
    let Some(nome) = e.kind(host).and_then(|k| k.id(host)).map(|n| n.to_string()) else { return true };
    let nome = nome.strip_prefix("minecraft:").unwrap_or(&nome);
    const FORA: &[&str] = &[
        "item", "experience_orb", "arrow", "spectral_arrow", "trident", "snowball", "egg", "ender_pearl",
        "eye_of_ender", "fireball", "small_fireball", "dragon_fireball", "wither_skull", "shulker_bullet",
        "llama_spit", "potion", "splash_potion", "lingering_potion", "experience_bottle", "firework_rocket",
        "fishing_bobber", "wind_charge", "breeze_wind_charge", "armor_stand", "item_frame", "glow_item_frame",
        "painting", "leash_knot", "falling_block", "tnt", "area_effect_cloud", "marker", "interaction",
        "lightning_bolt", "end_crystal", "evoker_fangs", "ominous_item_spawner",
    ];
    !(FORA.contains(&nome) || nome.contains("boat") || nome.contains("raft") || nome.contains("minecart") || nome.contains("display"))
}

/// Um xorshift atômico, sem trava: pode ser sorteado com o estado de um módulo travado (sortear
/// dentro de um `servidor()` aberto travava o servidor para sempre).
pub struct Sorte(std::sync::atomic::AtomicU64);

impl Sorte {
    pub const fn nova(semente: u64) -> Self {
        Sorte(std::sync::atomic::AtomicU64::new(semente))
    }
    pub fn proximo(&self) -> u64 {
        use std::sync::atomic::Ordering::Relaxed;
        let mut x = self.0.load(Relaxed);
        loop {
            let mut y = x;
            y ^= y << 13;
            y ^= y >> 7;
            y ^= y << 17;
            match self.0.compare_exchange_weak(x, y, Relaxed, Relaxed) {
                Ok(_) => return y,
                Err(v) => x = v,
            }
        }
    }
    /// 0..1.
    pub fn f(&self) -> f64 {
        (self.proximo() >> 11) as f64 / (1u64 << 53) as f64
    }
}
