//! O lado do cliente que lê as teclas: o gesto de puxar o corpo do céu (`ClienteGesto`), o som
//! da carga (`SomCarga`), a escolha do poder (`Selecao`/`PainelTela`) e o HUD do poder.
use crate::comum::*;
use crate::config::*;
use crate::rede::{self, GestoFim, GestoInicio};
use crate::visual;
use mod_api::{
    ClientHost, ClientSetupContext, KeyRegistration, ModKeyMappingRef, Registrar,
    SoundPlay, SoundRef, SoundSource, Text, VanillaKeyMappingRef,
};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

pub const MOD_ID: &str = "hand_of_god";

#[derive(Default)]
struct Teclas {
    celeste: Option<ModKeyMappingRef>,
    painel: Option<ModKeyMappingRef>,
    telecinese: Option<ModKeyMappingRef>,
    materia: Option<ModKeyMappingRef>,
    laser: Option<ModKeyMappingRef>,
    lenta: Option<ModKeyMappingRef>,
    sombra: Option<ModKeyMappingRef>,
    acelerar: Option<ModKeyMappingRef>,
    voltar: Option<ModKeyMappingRef>,
    voltar_antes: bool,
    realidade: Option<ModKeyMappingRef>,
    eletro: Option<ModKeyMappingRef>,
    agachar: Option<VanillaKeyMappingRef>,
}

struct Cliente {
    teclas: Teclas,
    ativo: bool,
    esperar_soltar: bool,
    falha_tocada: bool,
    inicio: Option<Instant>,
    tempo_carga: f32,
    corpo_carga: Corpo,
    som: Option<SoundRef>,
}

static CLIENTE: LazyLock<Mutex<Cliente>> = LazyLock::new(|| {
    Mutex::new(Cliente {
        teclas: Teclas::default(),
        ativo: false,
        esperar_soltar: false,
        falha_tocada: false,
        inicio: None,
        tempo_carga: TEMPO_CARGA as f32,
        corpo_carga: Corpo::Sol,
        som: None,
    })
});

fn cliente() -> std::sync::MutexGuard<'static, Cliente> {
    CLIENTE.lock().unwrap_or_else(|e| e.into_inner())
}

/// As teclas do jar (`Entrada`): a Celeste no U, a Telecinese no Z e o painel no botão do meio.
pub fn registrar_teclas(r: &mut dyn Registrar) {
    r.register_key_mapping(
        KeyRegistration::new("celeste", "key.keyboard.u")
            .label("key.hand_of_god.celeste")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("painel", "key.mouse.middle")
            .label("key.hand_of_god.painel")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("materia", "key.keyboard.v")
            .label("key.hand_of_god.desintegrar")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("visao_termica", "key.keyboard.b")
            .label("key.hand_of_god.visao_termica")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("eletrocinese", "key.keyboard.j")
            .label("key.hand_of_god.eletrocinese")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("realidade", "key.keyboard.y")
            .label("key.hand_of_god.realidade")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("acelerar", "key.keyboard.h")
            .label("key.hand_of_god.acelerar")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("voltar", "key.keyboard.g")
            .label("key.hand_of_god.voltar")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("sombra", "key.keyboard.n")
            .label("key.hand_of_god.sombra")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("camera_lenta", "key.keyboard.x")
            .label("key.hand_of_god.camera_lenta")
            .category("key.categories.hand_of_god"),
    );
    r.register_key_mapping(
        KeyRegistration::new("telecinese", "key.keyboard.z")
            .label("key.hand_of_god.telecinese")
            .category("key.categories.hand_of_god"),
    );
}

pub fn resolver_teclas(host: &mut dyn ClientSetupContext) {
    let mut c = cliente();
    c.teclas.celeste = host.mod_key_mapping(MOD_ID, "celeste").ok();
    c.teclas.painel = host.mod_key_mapping(MOD_ID, "painel").ok();
    c.teclas.telecinese = host.mod_key_mapping(MOD_ID, "telecinese").ok();
    c.teclas.materia = host.mod_key_mapping(MOD_ID, "materia").ok();
    c.teclas.laser = host.mod_key_mapping(MOD_ID, "visao_termica").ok();
    c.teclas.lenta = host.mod_key_mapping(MOD_ID, "camera_lenta").ok();
    c.teclas.sombra = host.mod_key_mapping(MOD_ID, "sombra").ok();
    c.teclas.acelerar = host.mod_key_mapping(MOD_ID, "acelerar").ok();
    c.teclas.voltar = host.mod_key_mapping(MOD_ID, "voltar").ok();
    c.teclas.realidade = host.mod_key_mapping(MOD_ID, "realidade").ok();
    c.teclas.eletro = host.mod_key_mapping(MOD_ID, "eletrocinese").ok();
    c.teclas.agachar = host.vanilla_key_mapping("key.sneak").ok();
}

fn avisar(host: &mut dyn ClientHost, texto: Text) {
    let _ = host.set_overlay_message(texto, false);
}

fn motivo(chave: &str) -> Text {
    Text::translate(format!("hand_of_god.motivo.{chave}"), vec![])
}

/// O gesto foi recusado ou aceito pelo servidor (`ClienteGesto.resposta`).
pub fn resposta_gesto(host: &mut dyn ClientHost, r: rede::GestoResposta) {
    let parar;
    {
        let mut c = cliente();
        if r.aceito {
            c.tempo_carga = r.tempo_carga;
            return;
        }
        c.ativo = false;
        c.esperar_soltar = true;
        parar = c.som.take();
    }
    if let Some(s) = parar {
        s.stop(host);
    }
    avisar(
        host,
        Text::translate("hand_of_god.aviso.celeste_recusado", vec![motivo(&r.motivo)]),
    );
}

/// `ClienteGesto.progressoCarga`.
fn progresso(c: &Cliente) -> f32 {
    if !c.ativo {
        return 0.0;
    }
    let Some(i) = c.inicio else { return 0.0 };
    (i.elapsed().as_secs_f32() / c.tempo_carga.max(0.05)).clamp(0.0, 1.0)
}

/// `CeuCliente.pulso`: o corpo do céu pulsa enquanto a carga sobe.
pub fn pulso() -> Option<(u8, f32)> {
    let c = cliente();
    if !c.ativo || visual::ceu_ocupado() {
        return None;
    }
    let p = progresso(&c);
    if p <= 0.0 || p >= 1.0 {
        return None;
    }
    let env = if p < 0.85 { p / 0.85 } else { (1.0 - p) / 0.15 };
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| (d.as_nanos() % 100_000_000_000) as f64 / 1.0e9);
    let freq = 2.0 + 6.0 * p as f64;
    let v = env as f64 * (0.5 + 0.5 * (t * freq * std::f64::consts::TAU).sin());
    Some((c.corpo_carga.byte(), v as f32))
}

fn eu(host: &dyn ClientHost) -> Option<mod_api::EntityRef> {
    host.camera_entity()
}

fn mao_vazia(host: &dyn ClientHost) -> bool {
    let Some(e) = eu(host) else { return false };
    let Some(l) = host.living(e) else { return false };
    l.with_hand_item(host, mod_api::Hand::Main, |v| v.count())
        .unwrap_or(0)
        == 0
}

/// `ClienteGesto.motivoNaoInicia`; `Ok(corpo)` quando pode começar.
fn motivo_nao_inicia(host: &dyn ClientHost) -> Result<Corpo, &'static str> {
    let Some(e) = eu(host) else { return Err("indisponivel") };
    if !mao_vazia(host) {
        return Err("mao_vazia");
    }
    if host
        .living(e)
        .and_then(|l| l.player(host))
        .is_some_and(|p| p.is_spectator(host).unwrap_or(false))
    {
        return Err("espectador");
    }
    if visual::ceu_ocupado() {
        return Err("corpo_fora");
    }
    if host.crosshair_target().is_some() {
        return Err("mira");
    }
    let olhar = e.view_vector(host).unwrap_or([0.0, 0.0, 1.0]);
    let s = visual::direcao_corpo(host, Corpo::Sol);
    if s[1] >= 0.02 && angulo(olhar, s) <= ANGULO_MAXIMO {
        return Ok(Corpo::Sol);
    }
    let l = visual::direcao_corpo(host, Corpo::Lua);
    if l[1] >= 0.02 && angulo(olhar, l) <= ANGULO_MAXIMO {
        if !LUA_LIGADA {
            return Err("lua_desligada");
        }
        if s[1] > 0.1 {
            return Err("dia");
        }
        let dia = host.clock().map_or(0, |c| c.day_time);
        if fase_lua(dia) == 4 {
            return Err("lua_nova");
        }
        return Ok(Corpo::Lua);
    }
    Err("mira")
}

fn iniciar(host: &mut dyn ClientHost, corpo: Corpo) {
    let Some(cam) = host.camera() else { return };
    let d = visual::direcao_corpo(host, corpo);
    let tam = if corpo.lua() { LUA_DISCO_VANILLA } else { tamanho_por_distancia_sol() };
    let fase = fase_lua(host.clock().map_or(0, |c| c.day_time)) as u8;
    let msg = GestoInicio {
        camera: cam.position,
        direcao: d,
        tamanho_por_distancia: tam as f32,
        distancia_cliente: DISTANCIA_TROCA as f32,
        corpo: corpo.byte(),
        fase,
    };
    if let Some(c) = rede::canais() {
        let _ = c.gesto_inicio.send(host, &msg);
    }
    let antigo = {
        let mut c = cliente();
        c.ativo = true;
        c.inicio = Some(Instant::now());
        c.tempo_carga = TEMPO_CARGA as f32;
        c.corpo_carga = corpo;
        c.som.take()
    };
    if let Some(s) = antigo {
        s.stop(host);
    }
    // `SomCarga`: no ouvido, com o tom acompanhando o tempo de carga.
    let tom = (1.5 / TEMPO_CARGA as f32).clamp(0.5, 2.0);
    let mut s = SoundPlay::ui(&format!("hand_of_god:{}", visual::som_carga(corpo))).with_pitch(tom);
    s.source = SoundSource::Players;
    let r = host.play_local_sound(&s, 0);
    cliente().som = r;
}

fn parar_som(host: &mut dyn ClientHost) {
    let s = cliente().som.take();
    if let Some(s) = s {
        s.stop(host);
    }
}

/// A tecla está apertada neste tick: segurada, ou um toque mais curto que um tick (botão de toque
/// do celular, `sunrise-ctl key … tap`), que `is_down` não chega a ver.
fn tecla(host: &mut dyn ClientHost, k: Option<ModKeyMappingRef>) -> bool {
    let Some(k) = k else { return false };
    let segurada = k.is_down(host).unwrap_or(false);
    let tocou = k.consume_click(host).unwrap_or(false);
    segurada || tocou
}

/// `ClienteGesto.aoTick` e a tecla do painel.
pub fn tick(host: &mut dyn ClientHost) {
    if host.camera_entity().is_none() {
        cliente().ativo = false;
        parar_som(host);
        return;
    }
    let (t_celeste, t_painel, t_agachar) = {
        let c = cliente();
        (c.teclas.celeste, c.teclas.painel, c.teclas.agachar)
    };
    let painel = t_painel.is_some_and(|k| k.is_down(host).unwrap_or(false));
    crate::painel::tick(host, painel);
    // Cada poder na sua tecla, como no jar (U Celeste, Z, V, B, X, N, H/G, Y, J).
    let u = tecla(host, t_celeste);
    let livre_tela = host.mod_screen().is_none();
    // Lidas todas, sempre: um toque guardado numa tecla de poder não escolhido dispararia depois.
    let teclas = {
        let c = &cliente().teclas;
        [c.telecinese, c.lenta, c.materia, c.sombra, c.acelerar, c.voltar, c.realidade, c.eletro]
    };
    let [k_tk, k_lenta, k_v, k_n, k_h, k_g, k_y, k_j] = teclas.map(|k| tecla(host, k));
    let z = crate::painel::escolhido(host, Poder::Telecinese)
        && livre_tela
        && k_tk;
    crate::tk::tick(host, z);
    // `LaserCliente.aoTick`: a tecla B da Visão Térmica.
    let b = crate::painel::escolhido(host, Poder::VisaoTermica) && livre_tela && tecla_laser(host);
    crate::laser_cli::tick(host, b);
    // `CameraLentaCliente`: a tecla X da Supervelocidade (liga e desliga).
    let x = crate::painel::escolhido(host, Poder::Supervelocidade)
        && livre_tela
        && k_lenta;
    crate::lenta::tick_cliente(host, x);
    // `DesintegracaoCliente.aoTick`: a tecla V da Matéria (com Shift, em área).
    let materia = crate::painel::escolhido(host, Poder::Materia);
    let void = crate::painel::escolhido(host, Poder::Void);
    crate::po::definir_gravando(materia || void || crate::tk::tem_presas() || crate::laser_cli::ativo() || crate::lenta::tem_centros());
    let t_shift = cliente().teclas.agachar;
    let v = materia && livre_tela && k_v;
    let shift = t_shift.is_some_and(|k| k.is_down(host).unwrap_or(false));
    let livre = mao_vazia(host) && !visual::ceu_ocupado() && !cliente().ativo && !crate::tk::ocupado();
    // Diagnóstico (como `tecla sem estalo` do jar): por que um toque num poder foi recusado.
    {
        static ANTES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let tocou = u || k_v || k_n || k_j;
        let antes = ANTES.swap(tocou, std::sync::atomic::Ordering::Relaxed);
        if tocou && !antes {
            let escolhidos: Vec<&str> = Poder::TODOS.iter().filter(|p| crate::painel::escolhido(host, **p)).map(|p| p.chave()).collect();
            registro!(
                "[Hand of God] toque: U {u}, tela livre {livre_tela}, livre {livre} (mão vazia {}, céu ocupado {}, gesto {}, telecinese {}), escolhidos {:?}, {}",
                mao_vazia(host),
                visual::ceu_ocupado(),
                cliente().ativo,
                crate::tk::ocupado(),
                escolhidos,
                crate::painel::diagnostico(host)
            );
        }
    }
    crate::po::tick(host, v, shift, livre);
    // `SombraCliente.aoTick`: a tecla N do Void (com Shift, o cone).
    let n = void && livre_tela && k_n;
    crate::sombra_cli::tick(host, n, shift, livre);
    // `TempoCliente.aoTick`: H (segurar, ou U) acelera; G marca / rebobina.
    let temporal = crate::painel::escolhido(host, Poder::Temporal) && livre_tela;
    let h = temporal && k_h;
    let g = temporal && k_g;
    let g_apertou = {
        let mut c = cliente();
        let a = g && !c.teclas.voltar_antes;
        c.teclas.voltar_antes = g;
        a
    };
    crate::tempo::tick_cliente(host, h, g_apertou);
    // `RealidadeCliente.aoTick`: Y (ou U) segurado olhando para o chão.
    let y = crate::painel::escolhido(host, Poder::Realidade)
        && livre_tela
        && k_y;
    crate::realidade::tick_cliente(host, y);
    // `EletroCliente.aoTick`: J (ou U) — segurar olhando o céu invoca; carregado, cada toque lança.
    let j = crate::painel::escolhido(host, Poder::Eletrocinese)
        && livre_tela
        && k_j;
    crate::eletro_cli::tick(host, j, shift, livre);
    let botao = crate::painel::escolhido(host, Poder::Celeste)
        && host.mod_screen().is_none()
        && !crate::tk::ocupado()
        && u;
    let eu_id = host.camera_entity().map_or(-1, |e| e.id() as i32);
    let (ativo, esperar, falha) = {
        let mut c = cliente();
        if !botao {
            c.esperar_soltar = false;
            c.falha_tocada = false;
        }
        (c.ativo, c.esperar_soltar, c.falha_tocada)
    };
    if !ativo && botao && !esperar && !falha && motivo_nao_inicia(host) == Err("lua_nova") {
        cliente().falha_tocada = true;
        let mut s = SoundPlay::ui("hand_of_god:lua_falha").with_pitch(0.8);
        s.source = SoundSource::Players;
        let _ = host.play_local_sound(&s, 0);
    }
    let (_, segurando) = visual::dono_de_um_sol(eu_id);
    if !ativo && botao && !esperar && segurando {
        cliente().ativo = true;
    } else if !ativo && botao && !esperar {
        if let Ok(corpo) = motivo_nao_inicia(host) {
            iniciar(host, corpo);
        }
    } else if ativo && !botao {
        cliente().ativo = false;
        let cancelar = t_agachar.is_some_and(|k| k.is_down(host).unwrap_or(false));
        if let Some(c) = rede::canais() {
            let _ = c.gesto_fim.send(host, &GestoFim { cancelar });
        }
        parar_som(host);
    }
    let (dono, _) = visual::dono_de_um_sol(eu_id);
    let progresso_zero = progresso(&cliente()) <= 0.0;
    if progresso_zero && (visual::ceu_ocupado() || dono) && cliente().som.is_some() {
        parar_som(host);
    }
}

// `DrawContext::fill` recebe `[x, y, largura, altura]` em pixels da GUI.

/// O HUD do poder (`hud_habilidade`): o nome do poder escolhido por alguns segundos depois da
/// troca, e a barra da carga do gesto.
pub fn hud(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext) {
    crate::painel::hud(host, draw);
    let c = cliente();
    let [w, h] = draw.size();
    let p = progresso(&c);
    if c.ativo && p > 0.0 && p < 1.0 {
        let (bw, bh) = (60.0, 3.0);
        let x = (w - bw) / 2.0;
        let y = h / 2.0 + 12.0;
        let cor = if c.corpo_carga.lua() { 0xFFC8B4FF } else { 0xFFFFC040 };
        draw.fill([x, y, bw, bh], 0x80000000);
        draw.fill([x, y, bw * p, bh], cor);
    }
    drop(c);
    let (na_mao, noite) = visual::na_mao_e_noite();
    crate::efeitos::hud(draw, na_mao, noite);
    crate::lenta::hud(host, draw);
    hud_topo(host, draw);
}

/// `TempoCliente.num`: uma casa, com vírgula em português.
fn num(host: &dyn ClientHost, v: f32) -> String {
    let s = format!("{v:.1}");
    let pt = host.translate("hud.hand_of_god.voltando").is_some_and(|t| t.contains("voltando"));
    if pt { s.replace('.', ",") } else { s }
}

/// `TempoCliente.hud`: as linhas no topo da tela (marcador / volta, Supervelocidade,
/// Eletrocinese), centradas, com a faixa escura atrás.
fn hud_topo(host: &dyn ClientHost, draw: &mut dyn mod_api::DrawContext) {
    let mut linhas: Vec<String> = Vec::new();
    let traduz = |chave: &str, args: &[String]| -> String {
        let mut t = host.translate(chave).unwrap_or_else(|| chave.to_string());
        for a in args {
            t = t.replacen("%s", a, 1);
        }
        t
    };
    if let Some((chave, v)) = crate::volta::texto_hud() {
        let args: Vec<String> = if chave.ends_with("janela") { vec![format!("{:.0}", v[0])] } else { v.iter().map(|x| num(host, *x)).collect() };
        linhas.push(traduz(chave, &args));
    }
    if let Some((chave, s)) = crate::lenta::texto_hud() {
        linhas.push(traduz(chave, &[num(host, s)]));
    }
    if let Some((s, raios, total)) = crate::eletro_cli::texto_hud() {
        linhas.push(traduz("hud.hand_of_god.eletrocinese", &[num(host, s), raios.to_string(), total.to_string()]));
    }
    let [w, _] = draw.size();
    let mut y = 6.0;
    for l in linhas {
        let tw = draw.text_width(&l);
        let x = ((w - tw) / 2.0).floor();
        draw.fill([x - 5.0, y - 3.0, tw + 10.0, 14.0], 0x55000000);
        draw.text(&l, [x, y], 0xFFE8D7B0, false);
        y += 17.0;
    }
}

/// A tecla da Telecinese está apertada (para o fim local quando o servidor solta).
pub fn tecla_telecinese(host: &dyn ClientHost) -> bool {
    cliente().teclas.telecinese.is_some_and(|k| k.is_down(host).unwrap_or(false))
}

/// A tecla da Visão Térmica está apertada.
pub fn tecla_laser(host: &dyn ClientHost) -> bool {
    cliente().teclas.laser.is_some_and(|k| k.is_down(host).unwrap_or(false))
}

/// O gesto da Celeste está carregando.
pub fn gesto_ativo() -> bool {
    cliente().ativo
}

/// `HumanoidModelMixin.bracoNoSol`: o braço direito aponta para o céu enquanto puxa e segura.
pub fn braco(host: &dyn ClientHost, event: &mut mod_api::HumanoidSetupAnimEvent<'_>) {
    let eu = host.camera_entity().map_or(-1, |e| e.id() as i32);
    let ativo = cliente().ativo;
    use mod_api::HumanoidPart;
    let cabeca = event.parts.get(HumanoidPart::Head).map_or([0.0; 3], |p| p[1]);
    // `HumanoidModelMixin`: o braço estendido para o mob preso (ou os pedaços), com o tranco do gesto.
    if let Some([k, _, _, tranco]) = crate::tk::mao_pose(event.entity_id as i32)
        && let Some([_, braco]) = event.parts.get(HumanoidPart::RightArm)
    {
        let ang = crate::tk::alvo_mao(host, event.entity_id as i32).and_then(|a| angulo_para(host, event.entity_id, a));
        let x = ang.map_or(-std::f32::consts::FRAC_PI_2 + cabeca[0], |a| a[0]);
        let y = ang.map_or(cabeca[1] - 0.1, |a| a[1]);
        let novo = [
            braco[0] + (x - 0.18 * tranco - braco[0]) * k,
            braco[1] + (y - braco[1]) * k,
            braco[2] + (0.0 - braco[2]) * k,
        ];
        event.parts.set_rotation(HumanoidPart::RightArm, novo);
        return;
    }
    // `HumanoidModelMixin`: a Eletrocinese (para as nuvens invocando; o tranco do raio).
    if let Some(k) = crate::eletro_cli::mao_pose(event.entity_id as i32)
        && let Some([_, braco]) = event.parts.get(HumanoidPart::RightArm)
    {
        let ang = crate::eletro_cli::alvo_braco(event.entity_id as i32).and_then(|a| angulo_para(host, event.entity_id, a));
        let x = ang.map_or(-std::f32::consts::FRAC_PI_2 + cabeca[0], |a| a[0]);
        let y = ang.map_or(cabeca[1] - 0.1, |a| a[1]);
        let novo = [braco[0] + (x - braco[0]) * k, braco[1] + (y - braco[1]) * k, braco[2] * (1.0 - k)];
        event.parts.set_rotation(HumanoidPart::RightArm, novo);
        return;
    }
    let k_sombra = crate::sombra_cli::extensao(event.entity_id as i32);
    let k_real = if event.entity_id as i32 == eu { crate::realidade::extensao() } else { 0.0 };
    let k = visual::extensao_braco(event.entity_id as i32, eu, ativo).max(k_sombra).max(k_real);
    if k <= 0.0 {
        // `DesintegracaoCliente.pose`: o braço sobe na frente do rosto e estala.
        if let Some((l, tr)) = crate::po::pose(event.entity_id as i32)
            && let Some([_, braco]) = event.parts.get(HumanoidPart::RightArm)
        {
            let novo = [
                braco[0] + (-1.95 + cabeca[0] * 0.35 - braco[0]) * l + 0.22 * tr,
                braco[1] + (-0.45 + cabeca[1] * 0.5 - braco[1]) * l,
                braco[2] + (0.15 - braco[2]) * l + 0.3 * tr,
            ];
            event.parts.set_rotation(HumanoidPart::RightArm, novo);
        }
        return;
    }
    let Some([_, braco]) = event.parts.get(HumanoidPart::RightArm) else { return };
    // `BracoCliente.anguloParaSol`: o braço aponta para o sol na mão; sem ele, para onde olha.
    // `SombraCliente.alvoBraco`: no Void, o braço aponta o mob da vez.
    let alvo_sombra = if k_sombra > 0.0 { crate::sombra_cli::alvo_braco(host, event.entity_id as i32) } else { None };
    let alvo = alvo_sombra
        .or_else(|| visual::sol_na_mao(event.entity_id as i32, event.partial_tick))
        .and_then(|sol| angulo_para(host, event.entity_id, sol))
        .map_or([-std::f32::consts::FRAC_PI_2 + cabeca[0], cabeca[1] - 0.1, 0.0], |[x, y]| [x, y, 0.0]);
    let novo = [
        braco[0] + (alvo[0] - braco[0]) * k,
        braco[1] + (alvo[1] - braco[1]) * k,
        braco[2] + (alvo[2] - braco[2]) * k,
    ];
    event.parts.set_rotation(HumanoidPart::RightArm, novo);
}

/// `BracoCliente.anguloPara`: a rotação do braço direito (x, y) para apontar do ombro ao `alvo`.
fn angulo_para(host: &dyn ClientHost, entidade: u32, alvo: [f64; 3]) -> Option<[f32; 2]> {
    let e = host.entity(entidade)?;
    let pos = e.position(host)?;
    let corpo = e.body_yaw(host).unwrap_or(0.0);
    let yaw_corpo = corpo.to_radians() as f64;
    let escala = 1.0f64;
    let agachado = e.is_crouching(host).unwrap_or(false);
    let lado = 0.31 * escala;
    let ombro = [
        pos[0] - yaw_corpo.cos() * lado,
        pos[1] + 1.38 * escala * if agachado { 0.85 } else { 1.0 },
        pos[2] - yaw_corpo.sin() * lado,
    ];
    let d = [alvo[0] - ombro[0], alvo[1] - ombro[1], alvo[2] - ombro[2]];
    let h = (d[0] * d[0] + d[2] * d[2]).sqrt();
    let yaw = (-d[0]).atan2(d[2]).to_degrees() as f32;
    let pitch = -(d[1].atan2(h).to_degrees()) as f32;
    let mut dif = (yaw - corpo) % 360.0;
    if dif >= 180.0 {
        dif -= 360.0;
    }
    if dif < -180.0 {
        dif += 360.0;
    }
    Some([-std::f32::consts::FRAC_PI_2 + pitch.to_radians(), dif.to_radians()])
}

/// `ClienteSol.POSE_BRACO_1P`.
const POSE_BRACO_1P: [f32; 4] = [-0.22, 0.3, 15.0, 0.0];

/// `ClienteSol.aoDesenharMao`: em primeira pessoa, com a mão vazia, o braço sobe para o céu
/// enquanto puxa e segura o corpo (as contas de `ItemInHandRenderer.renderPlayerArm` com a pose
/// do jar no lugar do balanço e do equipar).
pub fn mao_primeira_pessoa(host: &dyn ClientHost, event: &mut mod_api::RenderHandEvent<'_, '_>) -> mod_api::Flow {
    use mod_api::Flow;
    if event.render.hand != mod_api::Hand::Main || event.render.stack.is_some() {
        return Flow::Continue;
    }
    let eu = event.render.player_entity_id;
    // `MaoEletrica.primeiraPessoa`.
    if let Some(k) = crate::eletro_cli::mao_pose_1p(eu) {
        return crate::tkv::mao_eletrica_1p(host, event, k, crate::eletro_cli::arcos(eu));
    }
    let k = visual::extensao_braco(eu, eu, cliente().ativo)
        .max(crate::sombra_cli::extensao(eu))
        .max(crate::realidade::extensao());
    let estalo = if k <= 0.0 { crate::po::pose(eu) } else { None };
    if k <= 0.0 && estalo.is_none() {
        return Flow::Continue;
    }
    let direito = host
        .entity(eu.max(0) as u32)
        .and_then(|e| e.main_arm(host))
        .is_none_or(|m| m == mod_api::MainHand::Right);
    let f = if direito { 1.0 } else { -1.0 };
    let (x, y, z) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
    let d = &mut *event.draw;
    d.push();
    if let Some((k, tr)) = estalo {
        // `ClienteSol.desenharEstalo`.
        let pe = POSE_ESTALO_1P;
        d.translate([f * pe[0] * k, pe[1] * k - 0.035 * tr, pe[2] * k]);
        d.rotate_about(x, pe[3] * k + 7.0 * tr, [0.0; 3]);
        d.rotate_about(z, f * (pe[4] * k - 22.0 * tr), [0.0; 3]);
    } else {
        let pb = POSE_BRACO_1P;
        d.translate([f * pb[0] * k, pb[1] * k, 0.0]);
        d.rotate_about(x, pb[2] * k, [0.0; 3]);
        d.rotate_about(y, f * pb[3] * k, [0.0; 3]);
    }
    d.translate([f * 0.64000005, -0.6, -0.71999997]);
    d.rotate_about(y, f * 45.0, [0.0; 3]);
    d.translate([f * -1.0, 3.6, 3.5]);
    d.rotate_about(z, f * 120.0, [0.0; 3]);
    d.rotate_about(x, 200.0, [0.0; 3]);
    d.rotate_about(y, f * -135.0, [0.0; 3]);
    d.translate([f * 5.6, 0.0, 0.0]);
    d.render_arm(if direito { mod_api::MainHand::Right } else { mod_api::MainHand::Left });
    d.pop();
    Flow::Cancel
}

/// `ClienteSol.POSE_ESTALO_1P`.
const POSE_ESTALO_1P: [f32; 5] = [-0.28, 0.36, -0.1, 38.0, -6.0];
