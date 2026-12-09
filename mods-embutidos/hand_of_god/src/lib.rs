//! Hand of God (Mão de Deus) 0.1.0 de @onikoox, portado do Forge 1.20.1 para o Starling.
//!
//! Lote 1: a base (teclas, pacotes) e a Manipulação Celeste inteira: puxar o Sol ou a Lua do
//! céu, segurar, arremessar, a cratera e a volta ao céu.
//! Lote 2: o painel de habilidades (`PainelTela`), a progressão por níveis (`Desbloqueios`) e a
//! Telecinese.
use mod_api::{
    ClientHost, ClientResourcesReloadedEvent, ClientSetupContext, ClientSetupEvent,
    ClientTickPostEvent, ComputeCameraAnglesEvent, Hooks, Identifier, PipelineBlend,
    PlayerChangedDimensionEvent, PlayerLoggedInEvent, PlayerLoggedOutEvent,
    PrepareRenderBuffersEvent, Registrar, RegisterRenderPipelinesEvent, RegistrationContext,
    RenderGuiPostEvent, RenderPipeline, ServerHost, ServerStoppedEvent, ServerTickEvent,
    ServerTickPhase, SubmitCustomGeometryEvent, VisualsEvent, WorldDepth, Flow,
    PlayerRespawnedEvent, ScreenRenderPostEvent, ScreenMouseButtonPressedPreEvent,
    ScreenKeyPressedPreEvent, ScreenClosingEvent, InteractionKeyMappingTriggeredEvent,
    InteractionKey, RenderLivingPreEvent, LivingModelPosedEvent,
};

/// O registro do mod no log do jogo (o jar usa o `LOGGER` do Forge).
macro_rules! registro {
    ($($t:tt)*) => {
        eprintln!($($t)*)
    };
}

pub mod ceu;
mod cliente;
mod comum;
mod config;
mod efeitos;
mod eletro;
mod eletro_cli;
mod relampago;
mod laser;
mod laser_cli;
mod lenta;
mod materia;
mod metades;
mod po;
mod texturas;
mod painel;
mod pedacos;
mod progressao;
mod realidade;
mod rede;
mod servidor;
mod sombra;
mod sombra_cli;
mod sombra_dados;
mod telecinese;
mod tempo;
mod tk;
mod tkv;
mod visual;
mod volta;

#[derive(Default)]
struct Mod;

fn id(s: &str) -> Identifier {
    Identifier::parse(s).expect("identificador do mod")
}

fn pipeline(nome: &str, shader: &str, blend: PipelineBlend, define: &str) -> RenderPipeline {
    RenderPipeline::new(id(nome), id(shader), blend, WorldDepth::Tested)
        .vertex_shader(id("minecraft:core/position_tex_color"))
        .define(define)
        .optional()
}

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        rede::registrar(r);
        cliente::registrar_teclas(r);
        efeitos::registrar_particulas(r);
        tk::registrar_particulas(r);
        laser_cli::registrar_particulas(r);
    }

    fn register_render_pipelines(
        &self,
        _context: &RegistrationContext,
        event: &mut RegisterRenderPipelinesEvent<'_>,
    ) {
        event.register(pipeline(visual::PIPE_SOL_DISCO, "hand_of_god:core/sol", PipelineBlend::Translucent, "DISCO"));
        event.register(pipeline(visual::PIPE_SOL_HALO, "hand_of_god:core/sol", PipelineBlend::Additive, "HALO"));
        event.register(
            pipeline(visual::PIPE_LUA_DISCO, "hand_of_god:core/lua", PipelineBlend::Translucent, "DISCO")
                .textured(mod_api::PipelineTexture::Sprite(id("hand_of_god:block/lua_mapa"))),
        );
        event.register(pipeline(visual::PIPE_LUA_HALO, "hand_of_god:core/lua_halo", PipelineBlend::Additive, "HALO"));
        efeitos::registrar_pipelines(event);
        po::registrar_pipelines(event);
        tkv::registrar_pipelines(event);
        sombra_cli::registrar_pipelines(event);
    }

    fn client_setup(&self, context: &mut dyn ClientSetupContext, _event: &mut ClientSetupEvent) {
        cliente::resolver_teclas(context);
        let assets = context.render_assets();
        visual::definir_pipelines(|i| assets.render_pipeline(i).ok());
        efeitos::definir_pipelines(|i| assets.render_pipeline(i).ok());
        po::definir_pipelines(|i| assets.render_pipeline(i).ok());
        tkv::definir_pipelines(|i| assets.render_pipeline(i).ok());
        sombra_cli::definir_pipelines(|i| assets.render_pipeline(i).ok());
    }

    fn client_resources_reloaded(
        &self,
        context: &dyn mod_api::ClientReloadHost,
        _event: &mut ClientResourcesReloadedEvent,
    ) {
        let assets = context.render_assets();
        visual::definir_pipelines(|i| assets.render_pipeline(i).ok());
        efeitos::definir_pipelines(|i| assets.render_pipeline(i).ok());
        po::definir_pipelines(|i| assets.render_pipeline(i).ok());
        tkv::definir_pipelines(|i| assets.render_pipeline(i).ok());
        sombra_cli::definir_pipelines(|i| assets.render_pipeline(i).ok());
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _event: &mut ClientTickPostEvent) {
        if host.camera_entity().is_none() {
            visual::resetar();
            tk::limpar();
            laser_cli::limpar(host);
            lenta::limpar();
            sombra_cli::limpar(host);
            tempo::limpar(host);
            volta::limpar(host);
            realidade::limpar();
            eletro_cli::limpar(host);
            po::limpar();
            painel::sair_do_mundo();
            return;
        }
        cliente::tick(host);
        visual::tick(host);
    }

    fn prepare_render_buffers(&self, host: &dyn ClientHost, _event: &mut PrepareRenderBuffersEvent<'_>) {
        visual::quadro(cliente::pulso());
        tempo::quadro(host);
    }

    fn block_changed(&self, _level: &dyn mod_api::LevelHost, event: &mut mod_api::BlockChangedEvent) {
        if matches!(event.dimension, mod_api::LevelDimension::Overworld) {
            volta::bloco([event.pos.x, event.pos.y, event.pos.z], event.old);
            realidade::bloco([event.pos.x, event.pos.y, event.pos.z], event.old);
        }
    }

    fn server_stopping(&self, host: &mut dyn ServerHost, _event: &mut mod_api::ServerStoppingEvent) {
        let n = realidade::desfazer_tudo(host);
        if n > 0 {
            registro!("[Hand of God] {n} realidade(s) desfeita(s) ao fechar o mundo");
        }
    }

    fn living_death(&self, host: &mut dyn ServerHost, event: &mut mod_api::LivingDeathEvent<'_>) -> Flow {
        if volta::ao_morrer(host, event.entity, event.kind) {
            event.cancelled = true;
        }
        Flow::Continue
    }

    fn entity_join_level(&self, host: &mut dyn ServerHost, event: &mut mod_api::EntityJoinLevelEvent<'_>) -> Flow {
        volta::nasceu(host, event.subject, event.pos, event.loaded_from_disk);
        Flow::Continue
    }

    fn compute_fov(&self, _host: &dyn ClientHost, event: &mut mod_api::ComputeFovEvent) {
        tempo::fov(&mut event.degrees);
    }

    fn frame_graph_setup(&self, _host: &dyn ClientHost, event: &mut mod_api::FrameGraphSetupEvent<'_>) {
        let lentes = visual::lentes(event.view.camera.partial_tick);
        let mut diretas: Vec<_> = tk::lentes().into_iter().map(|(p, r, f)| (p, r, f, [1.0, 0.13, 0.42, 0.85])).collect();
        diretas.extend(sombra_cli::lentes());
        efeitos::passada_tela(event, &lentes, &diretas);
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        visual::desenhar(host, event);
        po::quadro(host);
        po::desenhar(event.view, &mut *event.draw);
        lenta::fantasmas(host);
        lenta::desenhar_fantasmas(host, event.view, &mut *event.draw);
        tkv::desenhar(host, event.view, &mut *event.draw);
        pedacos::desenhar(event.view, &mut *event.draw);
        laser_cli::desenhar(host, event.view, &mut *event.draw);
        sombra_cli::desenhar(event.view, &mut *event.draw);
        eletro_cli::desenhar(event.view, &mut *event.draw);
    }

    fn visuals(&self, _host: &dyn ClientHost, event: &mut VisualsEvent<'_>) {
        visual::luzes(event);
    }

    fn compute_camera_angles(&self, host: &dyn ClientHost, event: &mut ComputeCameraAnglesEvent) {
        let Some(cam) = host.camera() else { return };
        if let Some([yaw, pitch, roll]) = visual::tremor(cam.position) {
            event.yaw += yaw;
            event.pitch += pitch;
            event.roll += roll;
        }
    }

    fn render_hand(&self, host: &dyn ClientHost, event: &mut mod_api::RenderHandEvent<'_, '_>) -> mod_api::Flow {
        // Só a mão da primeira pessoa (`GameRenderer.renderItemInHand` não roda com a câmera
        // de fora): o brilho somado da mão apareceria solto na tela.
        if host.camera_type() != mod_api::CameraType::FirstPerson {
            return mod_api::Flow::Continue;
        }
        if let Some(f) = tkv::mao_1p(host, event) {
            return f;
        }
        cliente::mao_primeira_pessoa(host, event)
    }

    fn entity_tick_pre(&self, host: mod_api::HostSide, event: &mut mod_api::EntityTickPreEvent<'_>) -> mod_api::Flow {
        let pular = match host {
            mod_api::HostSide::Server(h) => lenta::pular_servidor(&*h, event.entity),
            mod_api::HostSide::Client(h) => lenta::pular_cliente(&*h, event.entity),
        };
        if pular { mod_api::Flow::Cancel } else { mod_api::Flow::Continue }
    }

    fn render_player_post(&self, host: &dyn ClientHost, event: &mut mod_api::RenderPlayerPostEvent<'_>) {
        tkv::mao_3p(host, event);
        tkv::eletro_3p(host, event);
    }

    fn compute_fog_color(&self, host: &dyn ClientHost, event: &mut mod_api::ComputeFogColorEvent<'_>) {
        visual::cor_neblina(host, event);
    }

    fn humanoid_setup_anim(&self, host: &dyn ClientHost, event: &mut mod_api::HumanoidSetupAnimEvent<'_>) {
        cliente::braco(host, event);
    }

    fn register_client_commands(&self, _host: &mut dyn ClientHost, event: &mut mod_api::RegisterClientCommandsEvent<'_>) {
        // O teste automático escolhe cada poder por comando (`/hogpoder_<poder>`).
        for p in comum::Poder::TODOS {
            let nome = format!("hogpoder_{}", p.chave());
            event.commands.push(mod_api::Command::new(&nome).executes_client(move |host, _| {
                painel::forcar(host, p);
                Some(1)
            }));
        }
    }

    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut mod_api::RegisterCommandsEvent<'_>) {
        servidor::comandos(event);
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        cliente::hud(host, event.draw);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            servidor::tick(host);
            telecinese::tick(host);
            materia::tick(host);
            laser::tick(host);
            lenta::tick(host);
            sombra::tick(host);
            tempo::tick(host);
            volta::tick(host);
            realidade::tick(host);
            eletro::tick(host);
        }
    }

    fn player_logged_in(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedInEvent<'_>) {
        if let Some(p) = host.player(event.player) {
            servidor::ao_entrar(host, p);
            progressao::sincronizar(host, p);
            sombra::ao_entrar(host, p);
        }
    }

    fn player_logged_out(&self, host: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        if let Some(p) = host.player(event.player) {
            servidor::soltar_tudo(host, p);
            telecinese::soltar_tudo(host, p);
            volta::soltar(host, p);
            eletro::soltar(host, p);
        }
    }

    fn player_respawned(&self, host: &mut dyn ServerHost, event: &mut PlayerRespawnedEvent<'_>) {
        if let Some(p) = host.player(event.player) {
            telecinese::soltar_tudo(host, p);
            progressao::sincronizar(host, p);
        }
    }

    fn player_changed_dimension(&self, host: &mut dyn ServerHost, event: &mut PlayerChangedDimensionEvent<'_>) {
        if let Some(p) = host.player(event.player) {
            servidor::soltar_tudo(host, p);
            telecinese::soltar_tudo(host, p);
        }
        if let Some(p) = host.player(event.player) {
            servidor::ao_entrar(host, p);
            progressao::sincronizar(host, p);
            sombra::ao_entrar(host, p);
        }
    }

    fn server_stopped(&self, host: &mut dyn ServerHost, _event: &mut ServerStoppedEvent) {
        tempo::parar(host);
        servidor::parar();
        telecinese::parar();
        materia::parar();
        laser::parar();
        lenta::parar();
        sombra::parar();
        volta::parar();
        eletro::parar();
    }

    // O painel de habilidades é uma tela do próprio mod.
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if event.screen.mod_screen == Some(cliente::MOD_ID) {
            painel::render(host, event.draw, event.screen.mouse);
        }
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if event.screen.mod_screen != Some(cliente::MOD_ID) {
            return Flow::Continue;
        }
        let r = event.screen.rect;
        if painel::clique(host, event.screen.mouse, event.button, [r[2], r[3]]) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if event.screen.mod_screen == Some(cliente::MOD_ID) && event.key == "key.keyboard.escape" && painel::esc(host) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_closing(&self, _host: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        if event.screen.mod_screen == Some(cliente::MOD_ID) {
            painel::ao_fechar();
        }
    }

    // A Telecinese: com um mob preso, ataque implode e usar desmembra.
    fn interaction_key_mapping_triggered(
        &self,
        host: &mut dyn ClientHost,
        event: &mut InteractionKeyMappingTriggeredEvent,
    ) -> Flow {
        let ataque = match event.key {
            InteractionKey::Attack => true,
            InteractionKey::Use => false,
            _ => return Flow::Continue,
        };
        if tk::clique(host, ataque) {
            event.swing_hand = false;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn render_living_pre(&self, _host: &dyn ClientHost, event: &mut RenderLivingPreEvent<'_>) -> Flow {
        let id = event.entity.id as i32;
        if tk::escondida(id) || po::escondida(id) || laser_cli::escondida(id) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn living_model_posed(&self, _context: &dyn mod_api::LoopContext, event: &mut LivingModelPosedEvent<'_>) {
        po::gravar(event);
        tkv::posar_presa(event);
    }
}
