//! Os valores padrão da config do Hand of God (Config.java), os da Manipulação Celeste.
//! No jar original eles ficam em `config/hand_of_god-common.toml`; aqui são constantes.

// ---- Céu: o gesto e a troca --------------------------------------------------------------
pub const DISTANCIA_TROCA: f64 = 96.0;
pub const ANGULO_MAXIMO: f64 = 10.0;
pub const TEMPO_CARGA: f64 = 1.5;
pub const TEMPO_VIAGEM: f64 = 2.5;
pub const FATOR_TAMANHO: f64 = 4.0;
pub const DISTANCIA_SEGURAR: f64 = 4.0;
pub const FORCA_MOLA: f64 = 0.15;
pub const AMORTECIMENTO_MOLA: f64 = 0.45;
pub const IMPULSO: f64 = 30.0;
pub const VELOCIDADE_MINIMA: f64 = 20.0;
pub const GRAVIDADE: f64 = 4.0;
pub const TEMPO_MAXIMO_VOO: f64 = 8.0;
pub const DISTANCIA_MAXIMA_VOO: f64 = 300.0;
pub const VELOCIDADE_MAXIMA: f64 = 8.0;

// ---- Impacto -----------------------------------------------------------------------------
pub const RAIO_CRATERA: f64 = 32.0;
pub const CRATERA_DERRETIDA: bool = true;
pub const BLOCOS_VOANDO: i32 = 400;
pub const BLOCOS_VOANDO_POR_TICK: i32 = 30;
pub const DANO_IMPACTO: f64 = 60.0;
pub const PROTEGER_ARREMESSADOR: bool = true;
pub const TEMPO_NOITE_IMPACTO: f64 = 8.0;
pub const TEMPO_SUBIDA: f64 = 5.0;
pub const TEMPO_BRILHO_CRATERA: f64 = 2.5;
pub const RAIO_MAXIMO: f64 = 64.0;

// ---- Lua ---------------------------------------------------------------------------------
pub const LUA_LIGADA: bool = true;
pub const LUA_FATOR_TAMANHO: f64 = 2.5;
pub const LUA_RAIO_CRATERA: f64 = 38.0;
pub const LUA_DANO: f64 = 40.0;
pub const LUA_BLOCOS_VOANDO: i32 = 400;
pub const LUA_TEMPO_NOITE: f64 = 8.0;
pub const LUA_TEMPO_SUBIDA: f64 = 5.0;
pub const LUA_TEMPO_BRILHO_CRATERA: f64 = 2.5;
pub const LUA_FORCA_LUZ: f32 = 0.6;
pub const LUA_TICKS_CONGELAMENTO: i32 = 300;
pub const LUA_CRATERA_GELADA: bool = true;
pub const LUA_CONGELAR: bool = true;
pub const LUA_RAIO_CONGELAR: i32 = 5;

// ---- Escuro e volta ---------------------------------------------------------------------
pub const DURACAO_ESCURO: f64 = 6.0;
pub const ESCURIDAO_FINAL: f64 = 1.0;
pub const FADE_SOL_VOLTA: f64 = 2.0;
pub const RAIO_LUZ: f32 = 24.0;

// ---- Efeitos do cliente -----------------------------------------------------------------
pub const TREMOR_TELA: bool = true;
pub const INTENSIDADE_TREMOR: f32 = 1.0;
pub const FLASH_IMPACTO: bool = true;
pub const VELOCIDADE_SOM: f64 = 150.0;
pub const RAIO_ANGULAR_VANILLA: f64 = 4.29;

/// O tamanho do disco no céu dividido pela distância (`CeuCliente.tamanhoPorDistancia`):
/// a tangente do raio angular do sol do jogo.
pub fn tamanho_por_distancia_sol() -> f64 {
    RAIO_ANGULAR_VANILLA.to_radians().tan()
}

/// `CorpoCliente.LUA_DISCO_VANILLA`: o disco da lua do jogo, sem o quad.
pub const LUA_DISCO_VANILLA: f64 = 0.1375;
