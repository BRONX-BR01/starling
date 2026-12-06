//! Os pacotes entre cliente e servidor (`Rede.java`), como payloads tipados do Sunrise.
use mod_api::{IPayloadContext, PayloadId, Registrar, ToClient, ToServer, Wire};
use std::sync::OnceLock;

/// O cliente pede para puxar o sol ou a lua (`Rede.GestoInicio`).
#[derive(Wire, Clone, Debug)]
pub struct GestoInicio {
    pub camera: [f64; 3],
    pub direcao: [f64; 3],
    pub tamanho_por_distancia: f32,
    pub distancia_cliente: f32,
    pub corpo: u8,
    pub fase: u8,
}

/// O cliente soltou a tecla (`Rede.GestoFim`): arremessa, ou devolve ao céu com `cancelar`.
#[derive(Wire, Clone, Debug)]
pub struct GestoFim {
    pub cancelar: bool,
}

/// O poder (ou a combinação de dois) escolhido no painel (`Rede.Escolha`).
#[derive(Wire, Clone, Debug)]
pub struct Escolha {
    pub a: u8,
    pub b: u8,
}

/// Comprar um poder com níveis de XP (`Rede.Comprar`).
#[derive(Wire, Clone, Debug)]
pub struct Comprar {
    pub poder: u8,
}

/// O que o jogador já desbloqueou (`Rede.Desbloqueios`).
#[derive(Wire, Clone, Debug)]
pub struct Desbloqueios {
    pub comprados: u32,
    pub total: bool,
    pub criativo_libera: bool,
    pub custo: i32,
}

/// `Rede.TelecinesePedido`: 0 agarrar, 1 soltar, 2 fechar (implodir), 3 abrir (desmembrar).
#[derive(Wire, Clone, Debug)]
pub struct TelecinesePedido {
    pub acao: u8,
    pub alvo: i32,
}

/// `Rede.TelecineseEstado`: 0 agarrou, 1 soltou/arremessou, 2 implodindo, 3 estourou,
/// 4 desmembrou, 5 pedaços soltos, 6 terminou, 7 recusado.
#[derive(Wire, Clone, Debug)]
pub struct TelecineseEstado {
    pub tipo: u8,
    pub jogador: i32,
    pub alvo: i32,
    pub pos: [f64; 3],
    pub valor: f32,
    pub semente: u64,
}

/// O servidor aceita ou recusa o gesto (`Rede.GestoResposta`).
#[derive(Wire, Clone, Debug)]
pub struct GestoResposta {
    pub aceito: bool,
    pub motivo: String,
    pub tempo_carga: f32,
}

/// Um corpo fora do céu, como o cliente o desenha (os dados sincronizados de `SolEntity`).
#[derive(Wire, Clone, Debug, PartialEq)]
pub struct CorpoVisto {
    pub id: u32,
    pub estado: u8,
    pub corpo: u8,
    pub fase: u8,
    pub pos: [f64; 3],
    pub velocidade: [f64; 3],
    pub raio: f32,
    /// O id de entidade do dono, ou -1.
    pub dono: i32,
    pub angulo_ceu: f32,
    pub subida: f32,
    pub brilho: f32,
    pub raio_cratera: f32,
    pub idade: u32,
    /// De onde a subida parte e para onde vai (a direção do céu), para o cliente animar.
    pub direcao_ceu: [f64; 3],
}

/// Os corpos fora do céu da dimensão, todo tick.
#[derive(Wire, Clone, Debug)]
pub struct Corpos {
    pub lista: Vec<CorpoVisto>,
}

/// O céu perdeu (ou recuperou) o sol ou a lua (`Rede.SolFora`).
#[derive(Wire, Clone, Debug)]
pub struct SolFora {
    pub fora: bool,
    pub entidade: i32,
    pub duracao_escuro: f32,
    pub escuridao: f32,
    pub fade_volta: f32,
    pub subida: f32,
    pub corpo: u8,
}

/// O corpo bateu (`Rede.Impacto`).
#[derive(Wire, Clone, Debug)]
pub struct Impacto {
    pub pos: [f64; 3],
    pub raio: f32,
    pub corpo: u8,
}

/// O braço do jogador estendido para o céu (`Rede.Braco`).
#[derive(Wire, Clone, Debug)]
pub struct Braco {
    pub jogador: i32,
    pub estendido: bool,
}

/// `/hog reset` (`Rede.Resetar`).
#[derive(Wire, Clone, Debug)]
pub struct Resetar {
    pub nada: bool,
}

/// `Rede.DesintegrarPedido`: 0 o mob na mira, 1 em área (com Shift).
#[derive(Wire, Clone, Debug)]
pub struct MateriaPedido {
    pub acao: u8,
    pub alvo: i32,
}

/// `Rede.Estalo`: alguém estalou os dedos; `pausa` até a desintegração começar.
#[derive(Wire, Clone, Debug)]
pub struct Estalo {
    pub jogador: i32,
    pub pausa: f32,
}

/// `Rede.Desintegrar`: o mob `entidade` começa a se desfazer em pó.
#[derive(Wire, Clone, Debug)]
pub struct Desintegrar {
    pub entidade: i32,
    pub semente: u64,
    pub vento_x: f32,
    pub vento_z: f32,
    pub vento_forca: f32,
    pub duracao_frente: f32,
    pub grupo: i32,
}

/// `Rede.LaserPedido`: 0 ligar, 1 desligar.
#[derive(Wire, Clone, Debug)]
pub struct LaserPedido {
    pub acao: u8,
}

/// `Rede.LaserEstado`: 0 carregando (valor = segundos de carga), 1 ligado, 2 desligado, 3 recusado.
#[derive(Wire, Clone, Debug)]
pub struct LaserEstado {
    pub jogador: i32,
    pub estado: u8,
    pub valor: f32,
}

/// `Rede.LaserCorte`: o mob `entidade` cortado pelo plano (`ponto`, `normal`) do feixe.
#[derive(Wire, Clone, Debug)]
pub struct LaserCorte {
    pub entidade: i32,
    pub ponto: [f64; 3],
    pub normal: [f64; 3],
    pub varredura: [f64; 3],
    pub jogador: i32,
}

/// `Rede.LentaTecla`: liga ou desliga a Supervelocidade.
#[derive(Wire, Clone, Debug)]
pub struct LentaPedido {
    pub acao: u8,
}

/// `Rede.LentaEstado`: a velocidade do mundo, os jogadores no centro das bolhas e o tempo de quem recebe.
#[derive(Wire, Clone, Debug)]
pub struct LentaEstado {
    pub velocidade: f32,
    pub tick: bool,
    pub centros: Vec<i32>,
    pub raio: f32,
    pub meu: u8,
    pub fracao: f32,
}

/// `Rede.SombraPedido`: 0 o mob na mira, 1 o cone; `sol` é o sol que o cliente desenhou.
#[derive(Wire, Clone, Debug)]
pub struct SombraPedido {
    pub acao: u8,
    pub alvo: i32,
    pub sol: [f32; 3],
}

/// `Rede.SombraGesto`: o braço do jogador aponta os alvos, um a cada `passo` ticks.
#[derive(Wire, Clone, Debug)]
pub struct SombraGesto {
    pub jogador: i32,
    pub alvos: Vec<i32>,
    pub passo: i32,
    pub atraso: i32,
}

/// `Rede.SombraClarao`: o mob some num clarão e a sombra vai para `dir`.
#[derive(Wire, Clone, Debug)]
pub struct SombraClarao {
    pub entidade: i32,
    pub sombra: i64,
    pub modo: u8,
    pub centro: [f64; 3],
    pub dir: [f64; 3],
    pub jogador: i32,
    pub indice: i32,
    pub total: i32,
}

/// `Rede.SombraEnvio`: a sombra montada pelo cliente.
#[derive(Wire, Clone, Debug)]
pub struct SombraEnvio {
    pub dados: Vec<u8>,
}

/// `Rede.SombraDadosPk`: uma sombra guardada (`fim` < 0: permanente).
#[derive(Wire, Clone, Debug)]
pub struct SombraDadosPk {
    pub dados: Vec<u8>,
    pub fim: i64,
}

/// `Rede.SombraRemover`.
#[derive(Wire, Clone, Debug)]
pub struct SombraRemover {
    pub ids: Vec<i64>,
}

/// `Rede.TempoTecla`: 0 segurou H, 1 soltou, 2 a tecla G.
#[derive(Wire, Clone, Debug)]
pub struct TempoTecla {
    pub acao: u8,
}

/// `Rede.TempoCeu`: o horário do servidor, quanto anda por tick e a curva.
#[derive(Wire, Clone, Debug)]
pub struct TempoCeu {
    pub dia: f64,
    pub por_tick: f32,
    pub variacao: f32,
    pub fracao: f32,
    pub pico: f32,
    pub jogador: i32,
}

/// `Rede.VoltaEstado`: 0 nada, 1 gravando, 2 voltando, 3 terminou; `dia` é o horário mostrado.
#[derive(Wire, Clone, Debug)]
pub struct VoltaEstado {
    pub estado: u8,
    pub gravados: i32,
    pub limite: i32,
    pub dia: f64,
}

/// `Rede.RealidadePedido`: o gesto carregado.
#[derive(Wire, Clone, Debug)]
pub struct RealidadePedido {
    pub acao: u8,
}

/// `Rede.RealidadeEstado`: onde está a onda (fase 0 acabou, 1 indo, 2 ativa, 3 voltando).
#[derive(Wire, Clone, Debug)]
pub struct RealidadeEstado {
    pub centro: [f64; 3],
    pub raio: f32,
    pub frente: f32,
    pub fase: u8,
    pub cor: [f32; 3],
}

/// `Rede.EletroPedido`: 0 invocar, 1 lançar (`cadeia` com Shift), 2 cancelar.
#[derive(Wire, Clone, Debug)]
pub struct EletroPedido {
    pub acao: u8,
    pub cadeia: bool,
    pub alvo: i32,
    pub dir: [f32; 3],
}

/// `Rede.EletroEstado`: 0 invocando, 1 carregado, 2 acabou, 3 recusado.
#[derive(Wire, Clone, Debug)]
pub struct EletroEstado {
    pub jogador: i32,
    pub estado: u8,
    pub ceu: [f64; 3],
    pub carga: f32,
    pub raios: i32,
    pub total: i32,
}

/// `Rede.EletroRaio`: o relâmpago de `de` pelos pontos (flags: 1 cadeia, 2 no nada, 8 do céu).
#[derive(Wire, Clone, Debug)]
pub struct EletroRaio {
    pub jogador: i32,
    pub semente: i64,
    pub de: [f64; 3],
    pub pontos: Vec<[f64; 3]>,
    pub ids: Vec<i32>,
    pub flags: u8,
}

/// `Rede.EletroRajada`: os raios que caem em volta enquanto a tempestade se forma.
#[derive(Wire, Clone, Debug)]
pub struct EletroRajada {
    pub jogador: i32,
    pub semente: i64,
    pub ceu: [f64; 3],
    pub pontos: Vec<[f64; 3]>,
    pub tempos: Vec<f32>,
}

/// `Rede.EletroArco`: um arco da mão do jogador até um mob perto.
#[derive(Wire, Clone, Debug)]
pub struct EletroArco {
    pub jogador: i32,
    pub alvo: i32,
}

pub struct Canais {
    pub gesto_inicio: ToServer<GestoInicio>,
    pub gesto_fim: ToServer<GestoFim>,
    pub escolha: ToServer<Escolha>,
    pub comprar: ToServer<Comprar>,
    pub tk_pedido: ToServer<TelecinesePedido>,
    pub desbloqueios: ToClient<Desbloqueios>,
    pub tk_estado: ToClient<TelecineseEstado>,
    pub gesto_resposta: ToClient<GestoResposta>,
    pub corpos: ToClient<Corpos>,
    pub sol_fora: ToClient<SolFora>,
    pub impacto: ToClient<Impacto>,
    pub braco: ToClient<Braco>,
    pub resetar: ToClient<Resetar>,
    pub materia_pedido: ToServer<MateriaPedido>,
    pub estalo: ToClient<Estalo>,
    pub desintegrar: ToClient<Desintegrar>,
    pub laser_pedido: ToServer<LaserPedido>,
    pub laser_estado: ToClient<LaserEstado>,
    pub laser_corte: ToClient<LaserCorte>,
    pub lenta_pedido: ToServer<LentaPedido>,
    pub lenta_estado: ToClient<LentaEstado>,
    pub sombra_pedido: ToServer<SombraPedido>,
    pub sombra_gesto: ToClient<SombraGesto>,
    pub sombra_clarao: ToClient<SombraClarao>,
    pub sombra_envio: ToServer<SombraEnvio>,
    pub sombra_dados: ToClient<SombraDadosPk>,
    pub sombra_remover: ToClient<SombraRemover>,
    pub tempo_tecla: ToServer<TempoTecla>,
    pub tempo_ceu: ToClient<TempoCeu>,
    pub volta_estado: ToClient<VoltaEstado>,
    pub realidade_pedido: ToServer<RealidadePedido>,
    pub realidade_estado: ToClient<RealidadeEstado>,
    pub eletro_pedido: ToServer<EletroPedido>,
    pub eletro_estado: ToClient<EletroEstado>,
    pub eletro_raio: ToClient<EletroRaio>,
    pub eletro_rajada: ToClient<EletroRajada>,
    pub eletro_arco: ToClient<EletroArco>,
}

static CANAIS: OnceLock<Canais> = OnceLock::new();

pub fn canais() -> Option<&'static Canais> {
    CANAIS.get()
}

fn id(nome: &str) -> PayloadId {
    PayloadId(format!("hand_of_god:{nome}"))
}

fn erro<E: std::fmt::Debug>(e: E) -> String {
    format!("{e:?}")
}

pub fn registrar(r: &mut dyn Registrar) {
    let mut payloads = r.payload_handlers();
    let mut v = payloads.registrar("1");
    let gesto_inicio = v.play_to_server_typed::<GestoInicio>(id("gesto_inicio"), |g, cx| {
        servidor(cx, |host, p| crate::servidor::iniciar_gesto(host, p, g))
    });
    let gesto_fim = v.play_to_server_typed::<GestoFim>(id("gesto_fim"), |g, cx| {
        servidor(cx, |host, p| crate::servidor::terminar_gesto(host, p, g.cancelar))
    });
    let escolha = v.play_to_server_typed::<Escolha>(id("escolha"), |e, cx| {
        servidor(cx, |_, p| crate::servidor::escolher(p, e.a, e.b))
    });
    let comprar = v.play_to_server_typed::<Comprar>(id("comprar"), |c, cx| {
        servidor(cx, |host, p| crate::progressao::comprar(host, p, crate::comum::Poder::de(c.poder)))
    });
    let tk_pedido = v.play_to_server_typed::<TelecinesePedido>(id("telecinese_pedido"), |m, cx| {
        servidor(cx, |host, p| crate::telecinese::pedido(host, p, m.acao, m.alvo))
    });
    let desbloqueios = v.play_to_client_typed::<Desbloqueios>(id("desbloqueios"), |m, cx| {
        cliente(cx, |_| crate::painel::receber(m))
    });
    let tk_estado = v.play_to_client_typed::<TelecineseEstado>(id("telecinese_estado"), |m, cx| {
        cliente(cx, |host| crate::tk::estado_pacote(host, m))
    });
    let gesto_resposta = v.play_to_client_typed::<GestoResposta>(id("gesto_resposta"), |r, cx| {
        cliente(cx, |host| crate::cliente::resposta_gesto(host, r))
    });
    let corpos = v
        .droppable()
        .play_to_client_typed::<Corpos>(id("corpos"), |c, cx| {
            cliente(cx, |_| crate::visual::corpos(c))
        });
    let sol_fora = v.play_to_client_typed::<SolFora>(id("sol_fora"), |m, cx| {
        cliente(cx, |host| crate::visual::sol_fora(host, m))
    });
    let impacto = v.play_to_client_typed::<Impacto>(id("impacto"), |m, cx| {
        cliente(cx, |host| crate::visual::impacto(host, m))
    });
    let braco = v.play_to_client_typed::<Braco>(id("braco"), |m, cx| {
        cliente(cx, |_| crate::visual::braco(m))
    });
    let resetar = v.play_to_client_typed::<Resetar>(id("resetar"), |_, cx| {
        cliente(cx, |_| crate::visual::resetar())
    });
    let materia_pedido = v.play_to_server_typed::<MateriaPedido>(id("materia_pedido"), |m, cx| {
        servidor(cx, |host, p| crate::materia::pedido(host, p, m.acao, m.alvo))
    });
    let estalo = v.play_to_client_typed::<Estalo>(id("estalo"), |m, cx| {
        cliente(cx, |host| crate::po::estalo(host, m))
    });
    let desintegrar = v.play_to_client_typed::<Desintegrar>(id("desintegrar"), |m, cx| {
        cliente(cx, |host| crate::po::desintegrar(host, m))
    });
    let laser_pedido = v.play_to_server_typed::<LaserPedido>(id("laser_pedido"), |m, cx| {
        servidor(cx, |host, p| crate::laser::pedido(host, p, m.acao))
    });
    let laser_estado = v.play_to_client_typed::<LaserEstado>(id("laser_estado"), |m, cx| {
        cliente(cx, |host| crate::laser_cli::estado_pacote(host, m))
    });
    let laser_corte = v.play_to_client_typed::<LaserCorte>(id("laser_corte"), |m, cx| {
        cliente(cx, |host| crate::laser_cli::corte(host, m))
    });
    let lenta_pedido = v.play_to_server_typed::<LentaPedido>(id("lenta_pedido"), |_, cx| {
        servidor(cx, |host, p| crate::lenta::pedido(host, p))
    });
    let lenta_estado = v.droppable().play_to_client_typed::<LentaEstado>(id("lenta_estado"), |m, cx| {
        cliente(cx, |_| crate::lenta::estado_pacote(m))
    });
    let sombra_pedido = v.play_to_server_typed::<SombraPedido>(id("sombra_pedido"), |m, cx| {
        servidor(cx, |host, p| crate::sombra::pedido(host, p, m.acao, m.alvo, m.sol))
    });
    let sombra_gesto = v.play_to_client_typed::<SombraGesto>(id("sombra_gesto"), |m, cx| {
        cliente(cx, |_| crate::sombra_cli::gesto(m))
    });
    let sombra_clarao = v.play_to_client_typed::<SombraClarao>(id("sombra_clarao"), |m, cx| {
        cliente(cx, |host| crate::sombra_cli::clarao(host, m))
    });
    let sombra_envio = v.play_to_server_typed::<SombraEnvio>(id("sombra_envio"), |m, cx| {
        servidor(cx, |host, p| crate::sombra::recebida(host, p, m.dados))
    });
    let sombra_dados = v.play_to_client_typed::<SombraDadosPk>(id("sombra_dados"), |m, cx| {
        cliente(cx, |host| crate::sombra_cli::dados(host, m))
    });
    let sombra_remover = v.play_to_client_typed::<SombraRemover>(id("sombra_remover"), |m, cx| {
        cliente(cx, |host| crate::sombra_cli::remover(host, m))
    });
    let tempo_tecla = v.play_to_server_typed::<TempoTecla>(id("tempo_tecla"), |m, cx| {
        servidor(cx, |host, p| crate::tempo::tecla(host, p, m.acao))
    });
    let tempo_ceu = v.droppable().play_to_client_typed::<TempoCeu>(id("tempo_ceu"), |m, cx| {
        cliente(cx, |_| crate::tempo::ceu(m))
    });
    let volta_estado = v.play_to_client_typed::<VoltaEstado>(id("volta_estado"), |m, cx| {
        cliente(cx, |host| crate::volta::estado(host, m))
    });
    let realidade_pedido = v.play_to_server_typed::<RealidadePedido>(id("realidade_pedido"), |_, cx| {
        servidor(cx, |host, p| crate::realidade::pedido(host, p))
    });
    let realidade_estado = v.droppable().play_to_client_typed::<RealidadeEstado>(id("realidade_estado"), |m, cx| {
        cliente(cx, |_| crate::realidade::estado(m))
    });
    let eletro_pedido = v.play_to_server_typed::<EletroPedido>(id("eletro_pedido"), |m, cx| {
        servidor(cx, |host, p| crate::eletro::pedido(host, p, m.acao, m.cadeia, m.alvo, m.dir))
    });
    let eletro_estado = v.play_to_client_typed::<EletroEstado>(id("eletro_estado"), |m, cx| {
        cliente(cx, |host| crate::eletro_cli::estado(host, m))
    });
    let eletro_raio = v.play_to_client_typed::<EletroRaio>(id("eletro_raio"), |m, cx| {
        cliente(cx, |host| crate::eletro_cli::raio(host, m))
    });
    let eletro_rajada = v.play_to_client_typed::<EletroRajada>(id("eletro_rajada"), |m, cx| {
        cliente(cx, |_| crate::eletro_cli::rajada(m))
    });
    let eletro_arco = v.droppable().play_to_client_typed::<EletroArco>(id("eletro_arco"), |m, cx| {
        cliente(cx, |host| crate::eletro_cli::arco_mob(host, m))
    });
    let _ = CANAIS.set(Canais {
        gesto_inicio,
        gesto_fim,
        escolha,
        comprar,
        tk_pedido,
        desbloqueios,
        tk_estado,
        gesto_resposta,
        corpos,
        sol_fora,
        impacto,
        braco,
        resetar,
        materia_pedido,
        estalo,
        desintegrar,
        laser_pedido,
        laser_estado,
        laser_corte,
        lenta_pedido,
        lenta_estado,
        sombra_pedido,
        sombra_gesto,
        sombra_clarao,
        sombra_envio,
        sombra_dados,
        sombra_remover,
        tempo_tecla,
        tempo_ceu,
        volta_estado,
        realidade_pedido,
        realidade_estado,
        eletro_pedido,
        eletro_estado,
        eletro_raio,
        eletro_rajada,
        eletro_arco,
    });
}

fn servidor(
    cx: &mut dyn IPayloadContext,
    f: impl FnOnce(&mut dyn mod_api::ServerHost, mod_api::PlayerRef),
) -> Result<(), String> {
    let jogador = cx.player().map_err(erro)?;
    let host = cx.server_host().map_err(erro)?;
    f(host, jogador);
    Ok(())
}

fn cliente(
    cx: &mut dyn IPayloadContext,
    f: impl FnOnce(&mut dyn mod_api::ClientHost),
) -> Result<(), String> {
    let host = cx.client_host().map_err(erro)?;
    f(host);
    Ok(())
}
