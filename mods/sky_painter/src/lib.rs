//! Sky Painter (`sky_painter` v0.1.0) — 3D aerial light-painting mod for Starling/Sunrise!
//!
//! Features:
//! - Handheld **Starlight Brush** (`sky_painter:light_brush`): hold Use (right-click / touch Use)
//!   to paint silky 3D glowing strokes right in mid-air at 60+ FPS!
//! - Sneak + Use to open the single-page Chinese palette UI: 4 procedural GLSL brushes (Ribbon,
//!   Stardust, StarChain, Aurora), 8 colors + flowing Rainbow, Free / MirrorLR / 6-Petal Mandala
//!   symmetry, 3 widths, 3 drawing distances, Undo, Animated Replay, JSON Blueprint Save/Load.
//! - Auto shader-pack exposure scaling + bidirectional multiplayer sync (`sky_painter:sync`).

pub mod canvas;
pub mod config;
pub mod renderer;
pub mod ui;

use canvas::{SkyCanvas, Stroke, build_anchor};
use config::PainterSettings;
use mod_api::{
    BuildCreativeModeTabContentsEvent, ClientHost, ClientItemUseBehavior,
    ClientPlayerLoggingOutEvent, ClientReloadHost, ClientResourcesReloadedEvent,
    ClientSetupContext, ClientSetupEvent, Command, CommandArgumentValue, CreativeTabPlacement,
    CreativeTabVisibility, Hand, Hooks, Host, HostSide, IPayloadContext, Identifier, ItemKey,
    ItemPart, ItemStack, PayloadId, RegisterClientCommandsEvent, RegisterRenderPipelinesEvent,
    Registrar, RegistrationContext, RenderFramePreEvent, ScreenInitPostEvent,
    ScreenRenderBackgroundEvent, SoundAttenuation, SoundPlay, SoundSource,
    SubmitCustomGeometryEvent, Text, ToClient, ToServer, TooltipEvent,
};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

pub const MOD_ID: &str = "sky_painter";
pub const BRUSH_ITEM_ID: &str = "sky_painter:light_brush";
pub const MANIFEST_TOML: &str = include_str!("../sunrise-mod.toml");

static BRUSH_ITEM_KEY: OnceLock<ItemKey> = OnceLock::new();

const SYNC_ADD_STROKES: u8 = 1;
const SYNC_UNDO: u8 = 2;
const SYNC_CLEAR: u8 = 3;
const SYNC_REPLAY: u8 = 4;

#[derive(Clone, Debug, mod_api::Wire)]
pub struct PaintSyncPacket {
    pub action: u8,
    pub dimension: String,
    pub strokes_json: String,
}

static NET_TO_SERVER: OnceLock<ToServer<PaintSyncPacket>> = OnceLock::new();
static NET_TO_CLIENT: OnceLock<ToClient<PaintSyncPacket>> = OnceLock::new();

pub(crate) struct SharedState {
    pub loaded: bool,
    pub settings: PainterSettings,
    pub canvas: SkyCanvas,
    pub ui: ui::PaletteUiState,
    pub render: renderer::RenderState,
    pub last_camera_pos: [f64; 3],
    pub last_camera_yaw: f32,
    pub last_camera_pitch: f32,
    pub last_dimension: String,
    pub pending_reopen: bool,
    pending_net: VecDeque<PaintSyncPacket>,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            loaded: false,
            settings: PainterSettings::default(),
            canvas: SkyCanvas::default(),
            ui: ui::PaletteUiState::default(),
            render: renderer::RenderState::default(),
            last_camera_pos: [0.0, 64.0, 0.0],
            last_camera_yaw: 0.0,
            last_camera_pitch: 0.0,
            last_dimension: "minecraft:overworld".to_owned(),
            pending_reopen: false,
            pending_net: VecDeque::new(),
        }
    }
}

impl SharedState {
    fn ensure_loaded(&mut self, config_dir: &Path) {
        if !self.loaded {
            self.settings = PainterSettings::load(config_dir);
            self.ui.blueprints = config::scan_blueprints(config_dir);
            self.loaded = true;
        }
    }
}

pub(crate) static SHARED: LazyLock<Mutex<SharedState>> =
    LazyLock::new(|| Mutex::new(SharedState::default()));

fn play_brush_sound(host: &dyn ClientHost, sound_id: &str, pitch: f32, volume: f32) {
    let mut s = SoundPlay::ui(sound_id);
    s.source = SoundSource::Players;
    s.volume = volume;
    s.pitch = pitch;
    s.attenuation = SoundAttenuation::None;
    s.relative = true;
    let _ = host.play_local_sound(&s, 0);
}

fn broadcast_strokes(host: &mut dyn ClientHost, dimension: &str, strokes: &[Stroke]) {
    if strokes.is_empty() {
        return;
    }
    if let Some(to_server) = NET_TO_SERVER.get()
        && let Ok(strokes_json) = serde_json::to_string(strokes)
    {
        let pkt = PaintSyncPacket {
            action: SYNC_ADD_STROKES,
            dimension: dimension.to_owned(),
            strokes_json,
        };
        let _ = to_server.send(host, &pkt);
    }
}

pub(crate) fn request_undo(host: &mut dyn ClientHost) {
    let dim = SHARED
        .lock()
        .map(|s| s.last_dimension.clone())
        .unwrap_or_else(|_| "minecraft:overworld".to_owned());
    let undone = SHARED
        .lock()
        .map(|mut s| s.canvas.undo_last_group(&dim))
        .unwrap_or(false);
    if undone {
        if let Some(to_server) = NET_TO_SERVER.get() {
            let _ = to_server.send(
                host,
                &PaintSyncPacket {
                    action: SYNC_UNDO,
                    dimension: dim,
                    strokes_json: String::new(),
                },
            );
        }
        play_brush_sound(host, "minecraft:block.amethyst_block.break", 1.25, 0.55);
        let _ = host.set_overlay_message(Text::literal("§b[星光画师] §f已撤销上一笔"), false);
    } else {
        let _ =
            host.set_overlay_message(Text::literal("§b[星光画师] §7当前没有可撤销的笔画"), false);
    }
}

pub(crate) fn request_clear(host: &mut dyn ClientHost) {
    let dim = SHARED
        .lock()
        .map(|s| s.last_dimension.clone())
        .unwrap_or_else(|_| "minecraft:overworld".to_owned());
    let removed = SHARED
        .lock()
        .map(|mut s| s.canvas.clear_dimension(&dim))
        .unwrap_or(0);
    if removed > 0 {
        if let Some(to_server) = NET_TO_SERVER.get() {
            let _ = to_server.send(
                host,
                &PaintSyncPacket {
                    action: SYNC_CLEAR,
                    dimension: dim,
                    strokes_json: String::new(),
                },
            );
        }
        play_brush_sound(host, "minecraft:block.amethyst_cluster.break", 0.95, 0.70);
        let _ = host.set_overlay_message(
            Text::literal("§b[星光画师] §f画布已化作星尘消散清空"),
            false,
        );
    } else {
        let _ = host.set_overlay_message(Text::literal("§b[星光画师] §7画布已经为空"), false);
    }
}

pub(crate) fn request_replay(host: &mut dyn ClientHost) {
    let dim = SHARED
        .lock()
        .map(|s| s.last_dimension.clone())
        .unwrap_or_else(|_| "minecraft:overworld".to_owned());
    let started = SHARED
        .lock()
        .map(|mut s| s.canvas.start_replay(&dim))
        .unwrap_or(false);
    if started {
        if let Some(to_server) = NET_TO_SERVER.get() {
            let _ = to_server.send(
                host,
                &PaintSyncPacket {
                    action: SYNC_REPLAY,
                    dimension: dim,
                    strokes_json: String::new(),
                },
            );
        }
        play_brush_sound(host, "minecraft:block.beacon.activate", 1.35, 0.65);
        let _ = host.set_overlay_message(
            Text::literal("§b[星光画师] §a正在按落笔顺序重播 3D 绘制过程…"),
            false,
        );
    } else {
        let _ = host.set_overlay_message(
            Text::literal("§b[星光画师] §7先在空中画几笔再重播吧"),
            false,
        );
    }
}

pub(crate) fn save_current_artwork_unlocked(host: &mut dyn ClientHost, custom_name: Option<&str>) {
    let dir = host.config_dir().to_path_buf();
    let res = SHARED.lock().map(|mut sh| {
        sh.ensure_loaded(&dir);
        let dim = sh.last_dimension.clone();
        let strokes: Vec<Stroke> = sh
            .canvas
            .strokes
            .iter()
            .filter(|s| s.dimension == dim)
            .cloned()
            .collect();
        let anchor = build_anchor(
            sh.last_camera_pos,
            sh.last_camera_yaw,
            sh.last_camera_pitch,
            sh.settings.distance.blocks(),
        );
        let name = custom_name.map(str::to_owned).unwrap_or_else(|| {
            let n = sh.ui.blueprints.len() + 1;
            format!("sky_art_{n:02}")
        });
        let saved = config::save_artwork(
            &dir,
            &name,
            &strokes,
            anchor.right,
            anchor.up,
            anchor.forward,
        );
        if saved.is_ok() {
            sh.ui.blueprints = config::scan_blueprints(&dir);
            if let Some(idx) = sh.ui.blueprints.iter().position(|b| b == &name) {
                sh.ui.selected_idx = idx;
            }
            sh.ui.status_line = format!("已保存 3D 作品：{name}.json");
        }
        (saved, name)
    });
    match res {
        Ok((Ok(_), name)) => {
            play_brush_sound(host, "minecraft:entity.experience_orb.pickup", 1.2, 0.75);
            let _ = host.set_overlay_message(
                Text::literal(format!("§b[星光画师] §a已保存 3D 作品：{name}")),
                false,
            );
        }
        Ok((Err(err), _)) => {
            let _ = host.set_overlay_message(Text::literal(format!("§c[星光画师] {err}")), false);
        }
        Err(_) => {}
    }
}

pub(crate) fn load_blueprint_unlocked(host: &mut dyn ClientHost, name: &str) {
    let dir = host.config_dir().to_path_buf();
    let art = match config::load_artwork(&dir, name) {
        Ok(a) => a,
        Err(err) => {
            let _ = host.set_overlay_message(Text::literal(format!("§c[星光画师] {err}")), false);
            return;
        }
    };
    let placed_info = SHARED.lock().ok().map(|mut sh| {
        let dim = sh.last_dimension.clone();
        let placed = sh.canvas.place_saved_artwork(
            &dim,
            &art,
            sh.last_camera_pos,
            sh.last_camera_yaw,
            sh.last_camera_pitch,
            sh.settings.distance.blocks(),
        );
        (dim, placed)
    });
    if let Some((dim, placed)) = placed_info {
        broadcast_strokes(host, &dim, &placed);
        play_brush_sound(host, "minecraft:block.amethyst_block.chime", 1.2, 0.85);
        let _ = host.set_overlay_message(
            Text::literal(format!("§b[星光画师] §a已载入并重播作品：{}", art.name)),
            false,
        );
    }
}

struct LightBrushUseBehavior;

impl ClientItemUseBehavior for LightBrushUseBehavior {
    fn use_item(&self, host: &mut dyn ClientHost, _stack: &ItemStack, _slot: u32) {
        let dir = host.config_dir().to_path_buf();
        let sneaking = host
            .vanilla_key_mapping("key.sneak")
            .and_then(|k| k.is_down(host))
            .unwrap_or(false);

        if sneaking {
            if let Ok(mut sh) = SHARED.lock() {
                sh.ensure_loaded(&dir);
                sh.ui.blueprints = config::scan_blueprints(&dir);
                sh.ui.status_line.clear();
            }
            play_brush_sound(host, "minecraft:block.amethyst_block.chime", 1.4, 0.65);
            host.mod_screen_open(MOD_ID);
            return;
        }

        let started = if let Ok(mut sh) = SHARED.lock() {
            sh.ensure_loaded(&dir);
            let dim = sh.last_dimension.clone();
            let cfg = sh.settings.clone();
            let cam = sh.last_camera_pos;
            let yaw = sh.last_camera_yaw;
            let pitch = sh.last_camera_pitch;
            sh.canvas.begin_stroke(&dim, &cfg, cam, yaw, pitch);
            true
        } else {
            false
        };
        if started {
            play_brush_sound(host, "minecraft:block.amethyst_block.chime", 1.55, 0.45);
        }
    }

    fn release_using(
        &self,
        host: &mut dyn ClientHost,
        _stack: &ItemStack,
        _slot: u32,
        _ticks_held: u32,
    ) {
        finish_stroke_unlocked(host);
    }

    fn on_stop_using(
        &self,
        host: &mut dyn ClientHost,
        _stack: &ItemStack,
        _slot: u32,
        _ticks_held: u32,
    ) {
        finish_stroke_unlocked(host);
    }
}

fn finish_stroke_unlocked(host: &mut dyn ClientHost) {
    let finished = SHARED.lock().ok().and_then(|mut sh| {
        let strokes = sh.canvas.finish_active_stroke();
        if strokes.is_empty() {
            None
        } else {
            Some((sh.last_dimension.clone(), strokes))
        }
    });
    if let Some((dim, strokes)) = finished {
        broadcast_strokes(host, &dim, &strokes);
        play_brush_sound(host, "minecraft:entity.experience_orb.pickup", 1.35, 0.35);
    }
}

struct LightBrushItemPart;

#[mod_api::sunrise_part]
impl ItemPart for LightBrushItemPart {
    fn tooltip(&self, _host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let info = SHARED
            .lock()
            .ok()
            .map(|sh| {
                format!(
                    "§b当前配置：§f{} · {} · {}",
                    sh.settings.style.label(),
                    sh.settings.color.label(),
                    sh.settings.symmetry.label()
                )
            })
            .unwrap_or_else(|| "§b3D 空中绘光笔".to_owned());
        event.lines.push((Text::literal(info), u32::MAX));
        event.lines.push((
            Text::literal("§7按住右键挥动：在 3D 夜空自由绘光"),
            u32::MAX,
        ));
        event.lines.push((
            Text::literal("§7潜行 + 右键：打开画师调色板（笔刷/对称/重播/保存）"),
            u32::MAX,
        ));
    }
}

#[derive(Default)]
pub struct SkyPainterMod;

pub fn mod_hooks() -> Box<dyn Hooks> {
    Box::new(SkyPainterMod)
}

#[mod_api::sunrise_mod]
impl Hooks for SkyPainterMod {
    fn register(&self, registrar: &mut dyn Registrar, _context: &RegistrationContext) {
        let brush = registrar.item_key(BRUSH_ITEM_ID);
        let _ = BRUSH_ITEM_KEY.set(brush);
        registrar.item_part(brush, LightBrushItemPart);
        registrar.register_client_item_use(brush, Arc::new(LightBrushUseBehavior));

        let (to_server, to_client) = registrar
            .payload_handlers()
            .registrar("1")
            .play_bidirectional_typed(
                PayloadId("sky_painter:sync".into()),
                |pkt: PaintSyncPacket, ctx: &mut dyn IPayloadContext| {
                    if let Ok(server) = ctx.server_host()
                        && let Some(down) = NET_TO_CLIENT.get()
                    {
                        let _ = down.send_to_all(server, &pkt);
                    }
                    Ok(())
                },
                |pkt: PaintSyncPacket, _ctx: &mut dyn IPayloadContext| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.pending_net.push_back(pkt);
                    }
                    Ok(())
                },
            );
        let _ = NET_TO_SERVER.set(to_server);
        let _ = NET_TO_CLIENT.set(to_client);
    }

    fn build_creative_mode_tab_contents(
        &self,
        host: HostSide<'_>,
        event: &mut BuildCreativeModeTabContentsEvent<'_>,
    ) {
        if event.tab != "minecraft:tools_and_utilities"
            && event.tab != "minecraft:functional_blocks"
        {
            return;
        }
        let base_host: &dyn Host = match host {
            HostSide::Client(c) => c,
            HostSide::Server(s) => s,
        };
        if let Ok(id) = Identifier::parse(BRUSH_ITEM_ID)
            && let Some(key) = base_host.item_key(&id)
            && let Some(stack) = ItemStack::new(key, 1)
        {
            let _ = event.output.insert(
                CreativeTabPlacement::Last,
                stack,
                CreativeTabVisibility::Both,
            );
        }
    }

    fn register_render_pipelines(
        &self,
        _context: &RegistrationContext,
        event: &mut RegisterRenderPipelinesEvent<'_>,
    ) {
        renderer::register_pipelines(event);
    }

    fn client_setup(&self, host: &mut dyn ClientSetupContext, _event: &mut ClientSetupEvent) {
        if let Ok(mut sh) = SHARED.lock() {
            let dir = host.config_dir().to_path_buf();
            sh.ensure_loaded(&dir);
            sh.render.refresh_pipeline(host.render_assets());
        }
    }

    fn client_resources_reloaded(
        &self,
        host: &dyn ClientReloadHost,
        _event: &mut ClientResourcesReloadedEvent,
    ) {
        if let Ok(mut sh) = SHARED.lock() {
            sh.render.refresh_pipeline(host.render_assets());
        }
    }

    fn client_player_logging_out(
        &self,
        _host: &mut dyn ClientHost,
        _event: &mut ClientPlayerLoggingOutEvent,
    ) {
        if let Ok(mut sh) = SHARED.lock() {
            sh.canvas.active = None;
            sh.canvas.replay = None;
            sh.canvas.strokes.clear();
            sh.canvas.sparks.clear();
            sh.canvas.anchor = None;
        }
    }

    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        let help = "§b[星光画师]§r 用法：/paint open | /paint undo | /paint replay | /paint save [名称] | /paint load <名称> | /paint list | /paint clear";
        event
            .commands
            .push(Command::new("paint").executes_client(move |host, _| {
                let _ = host.chat_line(Text::literal(help));
                Some(1)
            }));
        event.commands.push(
            Command::new("paint <args:text>").executes_client(move |host, inv| {
                let raw = match inv.argument("args") {
                    Some(CommandArgumentValue::String(s)) => s.as_str(),
                    _ => "",
                };
                let words: Vec<&str> = raw.split_whitespace().collect();
                let reply = run_command(host, &words);
                if !reply.is_empty() {
                    let _ = host.chat_line(Text::literal(reply));
                }
                Some(1)
            }),
        );
    }

    fn render_frame_pre(&self, host: &mut dyn ClientHost, event: &mut RenderFramePreEvent) {
        // 1. Clean UI refresh
        let reopen = SHARED
            .lock()
            .map(|mut sh| std::mem::take(&mut sh.pending_reopen))
            .unwrap_or(false);
        if reopen && host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
            host.mod_screen_open(MOD_ID);
        }

        // 2. Drain multiplayer sync packets (avoid duplicating our own locally committed strokes by group_id)
        let net_batch: Vec<PaintSyncPacket> = if let Ok(mut sh) = SHARED.lock() {
            sh.pending_net.drain(..).collect()
        } else {
            Vec::new()
        };
        for pkt in net_batch {
            if let Ok(mut sh) = SHARED.lock() {
                match pkt.action {
                    SYNC_ADD_STROKES => {
                        if let Ok(incoming) = serde_json::from_str::<Vec<Stroke>>(&pkt.strokes_json)
                        {
                            let mut fresh = Vec::new();
                            for s in incoming {
                                let dup = sh.canvas.strokes.iter().any(|ex| {
                                    ex.group_id == s.group_id
                                        && ex.dimension == s.dimension
                                        && ex.points.len() == s.points.len()
                                        && ex.points.first() == s.points.first()
                                });
                                if !dup {
                                    fresh.push(s);
                                }
                            }
                            sh.canvas.push_strokes(fresh);
                        }
                    }
                    SYNC_UNDO => {
                        sh.canvas.undo_last_group(&pkt.dimension);
                    }
                    SYNC_CLEAR => {
                        sh.canvas.clear_dimension(&pkt.dimension);
                    }
                    SYNC_REPLAY => {
                        sh.canvas.start_replay(&pkt.dimension);
                    }
                    _ => {}
                }
            }
        }

        // 3. Tick replay & floating stardust motes + ensure pipeline resolved
        let need_pipe = if let Ok(mut guard) = SHARED.lock() {
            let sh = &mut *guard;
            let dim = sh.last_dimension.clone();
            sh.canvas.tick(event.elapsed.as_secs_f32(), &dim, 0.0);
            sh.render.pipeline.is_none()
        } else {
            false
        };
        if need_pipe {
            let pipe = Identifier::parse(renderer::PIPELINE_STROKE_ID)
                .ok()
                .and_then(|id| host.render_assets().render_pipeline(&id).ok());
            if let Ok(mut sh) = SHARED.lock() {
                sh.render.pipeline = pipe;
            }
        }
    }

    fn submit_custom_geometry(
        &self,
        host: &dyn ClientHost,
        event: &mut SubmitCustomGeometryEvent<'_>,
    ) {
        let pack_active = host.shader_pack_state().is_some();
        let holding = BRUSH_ITEM_KEY.get().copied().is_some_and(|brush_key| {
            host.camera_entity()
                .and_then(|ent| host.living(ent))
                .is_some_and(|living| {
                    let mut is_brush = false;
                    let _ = host.living_hand_item(living, Hand::Main, &mut |stack| {
                        is_brush = stack.item() == brush_key;
                    });
                    is_brush
                })
        });
        let Ok(mut guard) = SHARED.lock() else {
            return;
        };
        let sh = &mut *guard;
        let cam = event.view.camera.position;
        let yaw = event.view.camera.yaw;
        let pitch = event.view.camera.pitch;
        let anim_time = (event.view.animation_time as f32) * 0.05;

        sh.last_camera_pos = cam;
        sh.last_camera_yaw = yaw;
        sh.last_camera_pitch = pitch;
        if sh.last_dimension != event.view.camera.dimension {
            sh.last_dimension = event.view.camera.dimension.clone();
        }

        if sh.canvas.active.is_some() {
            let dist = sh.settings.distance.blocks();
            sh.canvas
                .sample_active_tip(cam, yaw, pitch, dist, anim_time);
        }

        sh.render.submit(
            event.view,
            event.draw,
            &sh.canvas,
            &sh.settings,
            holding,
            pack_active,
        );
    }

    fn screen_init_post(&self, host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
        ui::init_screen(host, event);
    }

    fn screen_render_background(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenRenderBackgroundEvent<'_>,
    ) {
        ui::render_background(host, event);
    }
}

fn run_command(host: &mut dyn ClientHost, words: &[&str]) -> String {
    let dir = host.config_dir().to_path_buf();
    match words.first().copied().unwrap_or("") {
        "open" => {
            if let Ok(mut sh) = SHARED.lock() {
                sh.ensure_loaded(&dir);
                sh.ui.blueprints = config::scan_blueprints(&dir);
                sh.ui.status_line.clear();
            }
            host.mod_screen_open(MOD_ID);
            String::new()
        }
        "undo" => {
            request_undo(host);
            String::new()
        }
        "replay" => {
            request_replay(host);
            String::new()
        }
        "clear" => {
            request_clear(host);
            String::new()
        }
        "save" => {
            let name = words.get(1).copied();
            save_current_artwork_unlocked(host, name);
            String::new()
        }
        "load" => {
            if let Some(name) = words.get(1).copied() {
                load_blueprint_unlocked(host, name);
                String::new()
            } else {
                "§b[星光画师]§r 请指定作品名称：/paint load <名称>".to_owned()
            }
        }
        "list" => {
            let list = config::scan_blueprints(&dir);
            if list.is_empty() {
                "§b[星光画师]§r 暂无已保存的 3D 作品，画完后用「保存作品」或 /paint save <名称> 即可保存。".to_owned()
            } else {
                format!(
                    "§b[星光画师]§r 已保存的 3D 作品（{}件）：{}",
                    list.len(),
                    list.join("、")
                )
            }
        }
        _ => "§b[星光画师]§r 用法：/paint open | /paint undo | /paint replay | /paint save [名称] | /paint load <名称> | /paint list | /paint clear".to_owned(),
    }
}
