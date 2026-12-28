//! Sky Painter (`sky_painter` v0.2.0) — Dual-Brush 3D Calligraphy & Light-Painting Mod!
//!
//! 1. **Starlight Brush (`sky_painter:light_brush`)** — pure 3D aerial light painting, 4 GLSL
//!    brushes, symmetry, animated replay, and JSON 3D blueprints.
//! 2. **Spirit Word Brush (`sky_painter:word_brush`)** — Scheme A mid-air calligraphy spellcasting:
//!    choose a Spirit Word (`杀/治/雷/火/镇/起`), hold Use & swipe in mid-air to write the glowing
//!    3D Chinese character stroke-by-stroke, then release to launch it along your crosshair with
//!    real server-authoritative damage, vegetation withering ("寸草不生"), healing, lightning,
//!    fire, suppression seal, and skyward gale!

pub mod canvas;
pub mod config;
pub mod renderer;
pub mod ui;
pub mod words;

use canvas::{SkyCanvas, Stroke, build_anchor};
use config::PainterSettings;
use mod_api::{
    BuildCreativeModeTabContentsEvent, ClientHost, ClientItemUseBehavior,
    ClientPlayerLoggingOutEvent, ClientReloadHost, ClientResourcesReloadedEvent,
    ClientSetupContext, ClientSetupEvent, Command, CommandArgumentValue, CreativeTabPlacement,
    CreativeTabVisibility, Hand, Hooks, Host, HostSide, IPayloadContext, Identifier, ItemKey,
    ItemPart, ItemStack, LevelTickPostEvent, PayloadId, RegisterClientCommandsEvent,
    RegisterRenderPipelinesEvent, Registrar, RegistrationContext, RenderFramePreEvent,
    ScreenInitPostEvent, ScreenRenderBackgroundEvent, SoundAttenuation, SoundPlay, SoundSource,
    SubmitCustomGeometryEvent, Text, ToClient, ToServer, TooltipEvent,
};
use renderer::HeldBrushKind;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use ui::UiScreenMode;
use words::{
    ClientWordProjectile, DestroyMode, PowerTier, ServerWordSpell, SpiritWord, WordScale,
    WordWritingState, sample_glyph_progress,
};

pub const MOD_ID: &str = "sky_painter";
pub const BRUSH_ITEM_ID: &str = "sky_painter:light_brush";
pub const WORD_BRUSH_ITEM_ID: &str = "sky_painter:word_brush";
pub const MANIFEST_TOML: &str = include_str!("../sunrise-mod.toml");

static BRUSH_ITEM_KEY: OnceLock<ItemKey> = OnceLock::new();
static WORD_BRUSH_ITEM_KEY: OnceLock<ItemKey> = OnceLock::new();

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

#[derive(Clone, Debug, mod_api::Wire)]
pub struct WordCastPacket {
    pub word: u8,
    pub destroy_mode: u8,
    pub power: u8,
    pub scale: u8,
    pub dimension: String,
    pub origin_x: f64,
    pub origin_y: f64,
    pub origin_z: f64,
    pub dir_x: f32,
    pub dir_y: f32,
    pub dir_z: f32,
    pub right_x: f32,
    pub right_y: f32,
    pub right_z: f32,
    pub up_x: f32,
    pub up_y: f32,
    pub up_z: f32,
}

static NET_TO_SERVER: OnceLock<ToServer<PaintSyncPacket>> = OnceLock::new();
static NET_TO_CLIENT: OnceLock<ToClient<PaintSyncPacket>> = OnceLock::new();
static WORD_TO_SERVER: OnceLock<ToServer<WordCastPacket>> = OnceLock::new();
static WORD_TO_CLIENT: OnceLock<ToClient<WordCastPacket>> = OnceLock::new();

static SERVER_SPELLS: LazyLock<Mutex<Vec<ServerWordSpell>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

pub(crate) struct SharedState {
    pub loaded: bool,
    pub settings: PainterSettings,
    pub canvas: SkyCanvas,
    pub ui: ui::PaletteUiState,
    pub render: renderer::RenderState,
    pub word_writing: Option<WordWritingState>,
    pub word_projectiles: Vec<ClientWordProjectile>,
    pub last_camera_pos: [f64; 3],
    pub last_camera_yaw: f32,
    pub last_camera_pitch: f32,
    pub last_dimension: String,
    pub pending_reopen: bool,
    pending_net: VecDeque<PaintSyncPacket>,
    pending_word_fx: VecDeque<WordCastPacket>,
    pending_sounds: VecDeque<(&'static str, f32, f32)>,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            loaded: false,
            settings: PainterSettings::default(),
            canvas: SkyCanvas::default(),
            ui: ui::PaletteUiState::default(),
            render: renderer::RenderState::default(),
            word_writing: None,
            word_projectiles: Vec::new(),
            last_camera_pos: [0.0, 64.0, 0.0],
            last_camera_yaw: 0.0,
            last_camera_pitch: 0.0,
            last_dimension: "minecraft:overworld".to_owned(),
            pending_reopen: false,
            pending_net: VecDeque::new(),
            pending_word_fx: VecDeque::new(),
            pending_sounds: VecDeque::new(),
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

pub(crate) fn cast_selected_word_now(host: &mut dyn ClientHost) {
    let pkt = SHARED.lock().ok().map(|mut guard| {
        let sh = &mut *guard;
        let anchor = build_anchor(
            sh.last_camera_pos,
            sh.last_camera_yaw,
            sh.last_camera_pitch,
            3.6,
        );
        WordCastPacket {
            word: sh.settings.word.as_u8(),
            destroy_mode: sh.settings.destroy_mode.as_u8(),
            power: sh.settings.power.as_u8(),
            scale: sh.settings.word_scale.as_u8(),
            dimension: sh.last_dimension.clone(),
            origin_x: anchor.origin[0],
            origin_y: anchor.origin[1],
            origin_z: anchor.origin[2],
            dir_x: anchor.forward[0],
            dir_y: anchor.forward[1],
            dir_z: anchor.forward[2],
            right_x: anchor.right[0],
            right_y: anchor.right[1],
            right_z: anchor.right[2],
            up_x: anchor.up[0],
            up_y: anchor.up[1],
            up_z: anchor.up[2],
        }
    });
    if let Some(p) = pkt {
        send_word_cast_unlocked(host, p);
    }
}

fn send_word_cast_unlocked(host: &mut dyn ClientHost, pkt: WordCastPacket) {
    let word = SpiritWord::from_u8(pkt.word);
    if let Some(to_server) = WORD_TO_SERVER.get() {
        let _ = to_server.send(host, &pkt);
    }
    let (sound, pitch) = match word {
        SpiritWord::Kill => ("minecraft:entity.wither.shoot", 1.15),
        SpiritWord::Heal => ("minecraft:block.beacon.activate", 1.45),
        SpiritWord::Thunder => ("minecraft:entity.lightning_bolt.thunder", 1.25),
        SpiritWord::Fire => ("minecraft:item.firecharge.use", 0.95),
        SpiritWord::Seal => ("minecraft:block.bell.use", 0.80),
        SpiritWord::Rise => ("minecraft:entity.breeze.wind_burst", 1.15),
    };
    play_brush_sound(host, sound, pitch, 0.85);
    let _ = host.set_overlay_message(
        Text::literal(format!(
            "§6[言灵符笔] §e「{}」§f破空而出！",
            word.glyph_char()
        )),
        false,
    );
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
    let placed_info = SHARED.lock().ok().map(|mut guard| {
        let sh = &mut *guard;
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

// ============================================================================
// Item 1: Light Brush (`sky_painter:light_brush`) — Pure 3D Art
// ============================================================================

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
                sh.ui.mode = UiScreenMode::LightPalette;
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
                    "§b当前画笔：§f{} · {} · {}",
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

// ============================================================================
// Item 2: Spirit Word Brush (`sky_painter:word_brush`) — Scheme A Spellcasting
// ============================================================================

struct WordBrushUseBehavior;

impl ClientItemUseBehavior for WordBrushUseBehavior {
    fn use_item(&self, host: &mut dyn ClientHost, _stack: &ItemStack, _slot: u32) {
        let dir = host.config_dir().to_path_buf();
        let sneaking = host
            .vanilla_key_mapping("key.sneak")
            .and_then(|k| k.is_down(host))
            .unwrap_or(false);

        if sneaking {
            if let Ok(mut sh) = SHARED.lock() {
                sh.ensure_loaded(&dir);
                sh.ui.mode = UiScreenMode::WordGrimoire;
                sh.ui.status_line.clear();
            }
            play_brush_sound(host, "minecraft:block.amethyst_block.chime", 1.25, 0.65);
            host.mod_screen_open(MOD_ID);
            return;
        }

        let word = if let Ok(mut sh) = SHARED.lock() {
            sh.ensure_loaded(&dir);
            let anchor = build_anchor(
                sh.last_camera_pos,
                sh.last_camera_yaw,
                sh.last_camera_pitch,
                3.6,
            );
            let w = sh.settings.word;
            let scale = sh.settings.word_scale.half_extent() * 0.72;
            sh.word_writing = Some(WordWritingState {
                word: w,
                dimension: sh.last_dimension.clone(),
                origin: anchor.origin,
                right: anchor.right,
                up: anchor.up,
                forward: anchor.forward,
                scale,
                progress: 0.08,
                last_yaw: sh.last_camera_yaw,
                last_pitch: sh.last_camera_pitch,
                ready_chimed: false,
                stroke_chime_step: 0,
            });
            Some(w)
        } else {
            None
        };
        if let Some(w) = word {
            play_brush_sound(host, "minecraft:block.amethyst_block.chime", 1.4, 0.55);
            let _ = host.set_overlay_message(
                Text::literal(format!(
                    "§6[言灵符笔] §f正在挥毫书写 §e「{}」§7（松手即沿准星释出）",
                    w.glyph_char()
                )),
                false,
            );
        }
    }

    fn release_using(
        &self,
        host: &mut dyn ClientHost,
        _stack: &ItemStack,
        _slot: u32,
        _ticks_held: u32,
    ) {
        release_word_writing_unlocked(host, true);
    }

    fn on_stop_using(
        &self,
        host: &mut dyn ClientHost,
        _stack: &ItemStack,
        _slot: u32,
        _ticks_held: u32,
    ) {
        release_word_writing_unlocked(host, false);
    }
}

fn release_word_writing_unlocked(host: &mut dyn ClientHost, allow_cast: bool) {
    let cast_pkt = SHARED.lock().ok().and_then(|mut guard| {
        let sh = &mut *guard;
        let w = sh.word_writing.take()?;
        if !allow_cast || w.progress < 0.20 {
            return None;
        }
        // Aim along player's exact live crosshair direction at the moment of release!
        let aim = build_anchor(
            sh.last_camera_pos,
            sh.last_camera_yaw,
            sh.last_camera_pitch,
            3.6,
        );
        Some(WordCastPacket {
            word: w.word.as_u8(),
            destroy_mode: sh.settings.destroy_mode.as_u8(),
            power: sh.settings.power.as_u8(),
            scale: sh.settings.word_scale.as_u8(),
            dimension: w.dimension,
            origin_x: aim.origin[0],
            origin_y: aim.origin[1],
            origin_z: aim.origin[2],
            dir_x: aim.forward[0],
            dir_y: aim.forward[1],
            dir_z: aim.forward[2],
            right_x: aim.right[0],
            right_y: aim.right[1],
            right_z: aim.right[2],
            up_x: aim.up[0],
            up_y: aim.up[1],
            up_z: aim.up[2],
        })
    });
    if let Some(pkt) = cast_pkt {
        send_word_cast_unlocked(host, pkt);
    }
}

struct WordBrushItemPart;

#[mod_api::sunrise_part]
impl ItemPart for WordBrushItemPart {
    fn tooltip(&self, _host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let info = SHARED
            .lock()
            .ok()
            .map(|sh| {
                format!(
                    "§6当前真言：§e{} §7· {} · {}",
                    sh.settings.word.title(),
                    sh.settings.destroy_mode.label(),
                    sh.settings.power.label()
                )
            })
            .unwrap_or_else(|| "§6言灵符笔 · 虚空写字施法".to_owned());
        event.lines.push((Text::literal(info), u32::MAX));
        event.lines.push((
            Text::literal("§7按住右键挥毫：空中逐笔写字，松手即沿准星释出"),
            u32::MAX,
        ));
        event.lines.push((
            Text::literal("§7潜行 + 右键：切换真言（杀/治/雷/火/镇/起）与破坏档位"),
            u32::MAX,
        ));
    }
}

// ============================================================================
// Mod Hooks
// ============================================================================

#[derive(Default)]
pub struct SkyPainterMod;

pub fn mod_hooks() -> Box<dyn Hooks> {
    Box::new(SkyPainterMod)
}

#[mod_api::sunrise_mod]
impl Hooks for SkyPainterMod {
    fn register(&self, registrar: &mut dyn Registrar, _context: &RegistrationContext) {
        let light_brush = registrar.item_key(BRUSH_ITEM_ID);
        let _ = BRUSH_ITEM_KEY.set(light_brush);
        registrar.item_part(light_brush, LightBrushItemPart);
        registrar.register_client_item_use(light_brush, Arc::new(LightBrushUseBehavior));

        let word_brush = registrar.item_key(WORD_BRUSH_ITEM_ID);
        let _ = WORD_BRUSH_ITEM_KEY.set(word_brush);
        registrar.item_part(word_brush, WordBrushItemPart);
        registrar.register_client_item_use(word_brush, Arc::new(WordBrushUseBehavior));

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

        let (w_to_server, w_to_client) = registrar
            .payload_handlers()
            .registrar("1")
            .play_bidirectional_typed(
                PayloadId("sky_painter:word_cast".into()),
                |pkt: WordCastPacket, ctx: &mut dyn IPayloadContext| {
                    let player = ctx.player().ok();
                    if let Ok(server) = ctx.server_host() {
                        let caster = player.and_then(|p| p.body(server)).map(|b| b.entity());
                        let level = caster.and_then(|e| e.level(server));
                        if let Some(level) = level {
                            let word = SpiritWord::from_u8(pkt.word);
                            let dlen = (f64::from(pkt.dir_x) * f64::from(pkt.dir_x)
                                + f64::from(pkt.dir_y) * f64::from(pkt.dir_y)
                                + f64::from(pkt.dir_z) * f64::from(pkt.dir_z))
                            .sqrt()
                            .max(1e-5);
                            let spell = ServerWordSpell {
                                word,
                                destroy_mode: DestroyMode::from_u8(pkt.destroy_mode),
                                power: PowerTier::from_u8(pkt.power),
                                scale: WordScale::from_u8(pkt.scale),
                                level,
                                caster,
                                pos: [pkt.origin_x, pkt.origin_y, pkt.origin_z],
                                dir: [
                                    f64::from(pkt.dir_x) / dlen,
                                    f64::from(pkt.dir_y) / dlen,
                                    f64::from(pkt.dir_z) / dlen,
                                ],
                                ticks: 0,
                                max_ticks: word.max_ticks(),
                                hit_entities: Default::default(),
                            };
                            if let Ok(mut list) = SERVER_SPELLS.lock() {
                                if list.len() < 48 {
                                    list.push(spell);
                                }
                            }
                        }
                        if let Some(down) = WORD_TO_CLIENT.get() {
                            let _ = down.send_to_all(server, &pkt);
                        }
                    }
                    Ok(())
                },
                |pkt: WordCastPacket, _ctx: &mut dyn IPayloadContext| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.pending_word_fx.push_back(pkt);
                    }
                    Ok(())
                },
            );
        let _ = WORD_TO_SERVER.set(w_to_server);
        let _ = WORD_TO_CLIENT.set(w_to_client);
    }

    fn level_tick_post(&self, host: HostSide<'_>, event: &mut LevelTickPostEvent) {
        let HostSide::Server(server) = host else {
            return;
        };
        let mut active: Vec<ServerWordSpell> = {
            let Ok(mut list) = SERVER_SPELLS.lock() else {
                return;
            };
            if list.is_empty() {
                return;
            }
            let mut due = Vec::new();
            let mut keep = Vec::with_capacity(list.len());
            for spell in list.drain(..) {
                if spell.level == event.level {
                    due.push(spell);
                } else {
                    keep.push(spell);
                }
            }
            *list = keep;
            due
        };

        let mut survivors = Vec::with_capacity(active.len());
        for mut spell in active.drain(..) {
            if spell.tick(server) {
                survivors.push(spell);
            }
        }
        if !survivors.is_empty()
            && let Ok(mut list) = SERVER_SPELLS.lock()
        {
            list.extend(survivors);
        }
    }

    fn build_creative_mode_tab_contents(
        &self,
        host: HostSide<'_>,
        event: &mut BuildCreativeModeTabContentsEvent<'_>,
    ) {
        let add_light = event.tab == "minecraft:tools_and_utilities"
            || event.tab == "minecraft:functional_blocks";
        let add_word =
            event.tab == "minecraft:combat" || event.tab == "minecraft:tools_and_utilities";
        if !add_light && !add_word {
            return;
        }
        let base_host: &dyn Host = match host {
            HostSide::Client(c) => c,
            HostSide::Server(s) => s,
        };
        if add_light
            && let Ok(id) = Identifier::parse(BRUSH_ITEM_ID)
            && let Some(key) = base_host.item_key(&id)
            && let Some(stack) = ItemStack::new(key, 1)
        {
            let _ = event.output.insert(
                CreativeTabPlacement::Last,
                stack,
                CreativeTabVisibility::Both,
            );
        }
        if add_word
            && let Ok(id) = Identifier::parse(WORD_BRUSH_ITEM_ID)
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
            sh.word_writing = None;
            sh.word_projectiles.clear();
            sh.pending_word_fx.clear();
            sh.pending_sounds.clear();
        }
        if let Ok(mut list) = SERVER_SPELLS.lock() {
            list.clear();
        }
    }

    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        let paint_help = "§b[星光画师]§r 用法：/paint open | /paint undo | /paint replay | /paint save [名称] | /paint load <名称> | /paint list | /paint clear";
        event
            .commands
            .push(Command::new("paint").executes_client(move |host, _| {
                let _ = host.chat_line(Text::literal(paint_help));
                Some(1)
            }));
        event.commands.push(
            Command::new("paint <args:text>").executes_client(move |host, inv| {
                let raw = match inv.argument("args") {
                    Some(CommandArgumentValue::String(s)) => s.as_str(),
                    _ => "",
                };
                let words: Vec<&str> = raw.split_whitespace().collect();
                let reply = run_paint_command(host, &words);
                if !reply.is_empty() {
                    let _ = host.chat_line(Text::literal(reply));
                }
                Some(1)
            }),
        );

        let word_help = "§6[言灵符笔]§r 用法：/word open | /word <杀|治|雷|火|镇|起> | /word cast";
        event
            .commands
            .push(Command::new("word").executes_client(move |host, _| {
                let _ = host.chat_line(Text::literal(word_help));
                Some(1)
            }));
        event.commands.push(
            Command::new("word <args:text>").executes_client(move |host, inv| {
                let raw = match inv.argument("args") {
                    Some(CommandArgumentValue::String(s)) => s.as_str(),
                    _ => "",
                };
                let args: Vec<&str> = raw.split_whitespace().collect();
                let reply = run_word_command(host, &args);
                if !reply.is_empty() {
                    let _ = host.chat_line(Text::literal(reply));
                }
                Some(1)
            }),
        );
    }

    fn render_frame_pre(&self, host: &mut dyn ClientHost, event: &mut RenderFramePreEvent) {
        let dt = event.elapsed.as_secs_f32().clamp(0.0, 0.1);

        // 1. Clean UI refresh
        let reopen = SHARED
            .lock()
            .map(|mut sh| std::mem::take(&mut sh.pending_reopen))
            .unwrap_or(false);
        if reopen && host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
            host.mod_screen_open(MOD_ID);
        }

        // 2. Drain multiplayer art sync packets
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

        // 3. Drain incoming Word Cast visuals from server
        let word_batch: Vec<WordCastPacket> = if let Ok(mut sh) = SHARED.lock() {
            sh.pending_word_fx.drain(..).collect()
        } else {
            Vec::new()
        };
        if !word_batch.is_empty()
            && let Ok(mut sh) = SHARED.lock()
        {
            for pkt in word_batch {
                let word = SpiritWord::from_u8(pkt.word);
                let scale = WordScale::from_u8(pkt.scale).half_extent();
                let max_age = (word.max_ticks() as f32) / 20.0;
                sh.word_projectiles.push(ClientWordProjectile {
                    word,
                    dimension: pkt.dimension,
                    origin: [pkt.origin_x, pkt.origin_y, pkt.origin_z],
                    dir: [pkt.dir_x, pkt.dir_y, pkt.dir_z],
                    right: [pkt.right_x, pkt.right_y, pkt.right_z],
                    up: [pkt.up_x, pkt.up_y, pkt.up_z],
                    scale,
                    age: 0.0,
                    max_age,
                    speed_per_sec: word.speed_per_tick() * 20.0,
                    spark_accum: 0.0,
                });
            }
        }

        // 4. Advance canvas sparks, replay, active mid-air calligraphy writing, & flying 3D words
        let (need_pipe, sounds) = if let Ok(mut guard) = SHARED.lock() {
            let sh = &mut *guard;
            let dim = sh.last_dimension.clone();
            sh.canvas.tick(dt, &dim, 0.0);

            // Advance active mid-air word writing!
            if let Some(w) = &mut sh.word_writing {
                let dyaw = angle_diff_deg(sh.last_camera_yaw, w.last_yaw).abs();
                let dpitch = (sh.last_camera_pitch - w.last_pitch).abs();
                w.last_yaw = sh.last_camera_yaw;
                w.last_pitch = sh.last_camera_pitch;
                // Swiping faster writes faster; steady hold still writes cleanly in ~0.85s!
                let swipe_boost = ((dyaw + dpitch) * 0.018).min(0.14);
                let base_rate = 1.05 * dt;
                w.progress = (w.progress + base_rate + swipe_boost).min(1.0);

                // Keep the writing canvas smoothly drifting in front of the player's view
                let target = build_anchor(
                    sh.last_camera_pos,
                    sh.last_camera_yaw,
                    sh.last_camera_pitch,
                    3.6,
                );
                let lerp_k = (dt * 6.5).clamp(0.0, 1.0);
                for k in 0..3 {
                    w.origin[k] += (target.origin[k] - w.origin[k]) * f64::from(lerp_k);
                    w.right[k] += (target.right[k] - w.right[k]) * lerp_k;
                    w.up[k] += (target.up[k] - w.up[k]) * lerp_k;
                    w.forward[k] += (target.forward[k] - w.forward[k]) * lerp_k;
                }

                // Emit luminous ink sparks from the moving stroke nib!
                let (_, tip2d) = sample_glyph_progress(w.word, w.progress);
                let tip_world = [
                    w.origin[0] + f64::from((w.right[0] * tip2d[0] + w.up[0] * tip2d[1]) * w.scale),
                    w.origin[1] + f64::from((w.right[1] * tip2d[0] + w.up[1] * tip2d[1]) * w.scale),
                    w.origin[2] + f64::from((w.right[2] * tip2d[0] + w.up[2] * tip2d[1]) * w.scale),
                ];
                let (c1, c2) = w.word.colors();
                sh.canvas.spawn_word_spark(tip_world, c1, true);
                sh.canvas.spawn_word_spark(tip_world, c2, false);

                let step = (w.progress * 5.0) as usize;
                if step > w.stroke_chime_step && w.progress < 0.99 {
                    w.stroke_chime_step = step;
                    sh.pending_sounds.push_back((
                        "minecraft:block.amethyst_block.chime",
                        1.1 + step as f32 * 0.12,
                        0.38,
                    ));
                }
                if w.progress >= 0.99 && !w.ready_chimed {
                    w.ready_chimed = true;
                    sh.pending_sounds.push_back((
                        "minecraft:entity.experience_orb.pickup",
                        1.45,
                        0.70,
                    ));
                }
            }

            // Advance flying 3D Spirit Word projectiles & emit comet trails!
            let mut spawn_trail: Vec<([f64; 3], u32, bool)> = Vec::new();
            let mut i = 0;
            while i < sh.word_projectiles.len() {
                let p = &mut sh.word_projectiles[i];
                p.age += dt;
                if p.age >= p.max_age {
                    sh.word_projectiles.swap_remove(i);
                    continue;
                }
                p.spark_accum += dt;
                if p.spark_accum >= 0.032 {
                    p.spark_accum = 0.0;
                    let pos = p.current_pos();
                    let (c1, c2) = p.word.colors();
                    spawn_trail.push((pos, c1, true));
                    spawn_trail.push((
                        [
                            pos[0] + f64::from(p.right[0] * p.scale * 0.65),
                            pos[1] + f64::from(p.up[1] * p.scale * 0.45),
                            pos[2] + f64::from(p.right[2] * p.scale * 0.65),
                        ],
                        c2,
                        false,
                    ));
                    spawn_trail.push((
                        [
                            pos[0] - f64::from(p.right[0] * p.scale * 0.65),
                            pos[1] - f64::from(p.up[1] * p.scale * 0.45),
                            pos[2] - f64::from(p.right[2] * p.scale * 0.65),
                        ],
                        c1,
                        false,
                    ));
                }
                i += 1;
            }
            for (pos, rgb, star) in spawn_trail {
                sh.canvas.spawn_word_spark(pos, rgb, star);
            }

            let sounds: Vec<_> = sh.pending_sounds.drain(..).collect();
            (sh.render.pipeline.is_none(), sounds)
        } else {
            (false, Vec::new())
        };

        for (snd, pitch, vol) in sounds {
            play_brush_sound(host, snd, pitch, vol);
        }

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
        let light_key = BRUSH_ITEM_KEY.get().copied();
        let word_key = WORD_BRUSH_ITEM_KEY.get().copied();
        let held = host
            .camera_entity()
            .and_then(|ent| host.living(ent))
            .and_then(|living| {
                living.with_hand_item(host, Hand::Main, |stack| {
                    let k = stack.item();
                    if word_key == Some(k) {
                        HeldBrushKind::WordBrush
                    } else if light_key == Some(k) {
                        HeldBrushKind::LightBrush
                    } else {
                        HeldBrushKind::None
                    }
                })
            })
            .unwrap_or(HeldBrushKind::None);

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
            sh.word_writing.as_ref(),
            &sh.word_projectiles,
            held,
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

fn angle_diff_deg(a: f32, b: f32) -> f32 {
    let mut d = (a - b) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    d
}

fn run_word_command(host: &mut dyn ClientHost, args: &[&str]) -> String {
    let dir = host.config_dir().to_path_buf();
    let first = args.first().copied().unwrap_or("");
    if first == "open" {
        if let Ok(mut sh) = SHARED.lock() {
            sh.ensure_loaded(&dir);
            sh.ui.mode = UiScreenMode::WordGrimoire;
            sh.ui.status_line.clear();
        }
        host.mod_screen_open(MOD_ID);
        return String::new();
    }
    if first == "cast" {
        cast_selected_word_now(host);
        return String::new();
    }
    if let Some(word) = SpiritWord::from_name(first) {
        if let Ok(mut sh) = SHARED.lock() {
            sh.ensure_loaded(&dir);
            sh.settings.word = word;
            sh.settings.save(&dir);
        }
        play_brush_sound(host, "minecraft:block.amethyst_block.chime", 1.35, 0.65);
        let _ = host.set_overlay_message(
            Text::literal(format!("§6[言灵符笔] §f已切换真言：§e{}", word.title())),
            false,
        );
        return String::new();
    }
    "§6[言灵符笔]§r 用法：/word open | /word <杀|治|雷|火|镇|起> | /word cast".to_owned()
}

fn run_paint_command(host: &mut dyn ClientHost, words: &[&str]) -> String {
    let dir = host.config_dir().to_path_buf();
    match words.first().copied().unwrap_or("") {
        "open" => {
            if let Ok(mut sh) = SHARED.lock() {
                sh.ensure_loaded(&dir);
                sh.ui.mode = UiScreenMode::LightPalette;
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
