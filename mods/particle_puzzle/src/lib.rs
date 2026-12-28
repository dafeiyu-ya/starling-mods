//! Particle Puzzle Projector (`particle_puzzle` v0.3.0) — standalone native mod for Starling/Sunrise.
//!
//! Features:
//! - 3D astrolabe projector block (`particle_puzzle:puzzle_projector`) with idle crystal dust.
//! - Clean 3-tab Chinese UI with live photo thumbnail preview, shader HDR/Bloom adaptation,
//!   custom OGG/WAV music & volume + preview button, slideshow mode, and LRC/TXT sky subtitles.
//! - Two-tier cluster assembly: directed laser beams draw pieces -> adjacent pieces interlock into
//!   2–3 big floating jigsaw clusters -> clusters rotate and merge into one seamless glowing canvas!
//! - Bidirectional typed network payload (`particle_puzzle:show_sync`) broadcasts shows to all
//!   connected multiplayer teammates automatically.

pub mod animation;
pub mod audio;
pub mod config;
pub mod jigsaw;
pub mod renderer;
pub mod subtitles;
pub mod ui;

use animation::{ActiveShow, LiveParticle, ShowPhase};
use audio::ActiveMusic;
use config::{PlayMode, ProjectorConfig, ProjectorStore, projector_key};
use mod_api::{
    BlockPart, BlockState, BuildCreativeModeTabContentsEvent, ClientHost,
    ClientPlayerLoggingOutEvent, ClientReloadHost, ClientResourcesReloadedEvent,
    ClientSetupContext, ClientSetupEvent, Command, CommandArgumentValue, CreativeTabPlacement,
    CreativeTabVisibility, Hand, Hooks, Host, HostSide, IPayloadContext, Identifier,
    InteractionResult, ItemKey, ItemPart, ItemStack, LevelHost, LevelWriteHost,
    NeighborChangedEvent, PayloadId, PlayerDestroyedBlockEvent, RegisterClientCommandsEvent,
    RegisterRenderPipelinesEvent, Registrar, RegistrationContext, RemoveBlockEvent,
    RenderFramePreEvent, ScreenInitPostEvent, ScreenRenderBackgroundEvent,
    SubmitCustomGeometryEvent, Text, ToClient, ToServer, TooltipEvent, UseItemEvent,
    UseItemOnEvent, UseWithoutItemEvent,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};

pub const MOD_ID: &str = "particle_puzzle";
pub const PROJECTOR_BLOCK_ID: &str = "particle_puzzle:puzzle_projector";
pub const SHOW_WAND_ITEM_ID: &str = "particle_puzzle:show_wand";
pub const MANIFEST_TOML: &str = include_str!("../sunrise-mod.toml");

static WAND_ITEM_KEY: OnceLock<ItemKey> = OnceLock::new();

const ACTION_PLAY: u8 = 1;
const ACTION_DISSOLVE: u8 = 2;
const ACTION_STOP: u8 = 3;
const ACTION_NEXT_SLIDE: u8 = 4;

/// Bidirectional typed network payload so multiplayer teammates watch the EXACT same 3D show!
#[derive(Clone, Debug, mod_api::Wire)]
pub struct ShowSyncPacket {
    pub action: u8,
    pub dimension: String,
    pub pos: [i32; 3],
    pub yaw_deg: f32,
    pub seed: u64,
    pub config_json: String,
}

static NET_TO_SERVER: OnceLock<ToServer<ShowSyncPacket>> = OnceLock::new();
static NET_TO_CLIENT: OnceLock<ToClient<ShowSyncPacket>> = OnceLock::new();

#[derive(Clone, Debug)]
struct RedstoneTrigger {
    dimension: String,
    pos: [i32; 3],
}

#[derive(Clone, Debug)]
struct SlideshowState {
    dimension: String,
    pos: [i32; 3],
    base_cfg: ProjectorConfig,
    yaw_deg: f32,
    seed: u64,
    playlist: Vec<String>,
    index: usize,
}

struct BakedShowJob {
    generation: u64,
    dimension: String,
    pos: [i32; 3],
    cfg: ProjectorConfig,
    yaw_deg: f32,
    show_seed: u64,
    keep_music: bool,
    music_clock: f32,
    theme_rgb: u32,
    baked: jigsaw::BakedPuzzle,
    subtitle_track: subtitles::SubtitleTrack,
    tip_msg: Option<String>,
}

pub(crate) struct SharedState {
    pub config_dir: Option<PathBuf>,
    pub store: ProjectorStore,
    pub editing: ui::EditingSession,
    pub active_show: Option<ActiveShow>,
    pub active_music: Option<ActiveMusic>,
    pub previewing_music: bool,
    slideshow: Option<SlideshowState>,
    pub render: renderer::RenderState,
    pub last_camera_yaw: f32,
    pub last_camera_pos: [f64; 3],
    pub last_dimension: String,
    redstone_powered: HashMap<String, bool>,
    pending_triggers: VecDeque<RedstoneTrigger>,
    pending_removals: VecDeque<(String, [i32; 3])>,
    pending_net: VecDeque<ShowSyncPacket>,
    pending_baked: Option<Result<BakedShowJob, String>>,
    bake_generation: u64,
    pending_preview: Option<(u64, u32, u32, Vec<u8>, u32)>,
    preview_generation: u64,
    pub pending_reopen: bool,
    texture_revision: u64,
    show_seed_counter: u64,
}

impl Default for SharedState {
    fn default() -> Self {
        Self {
            config_dir: None,
            store: ProjectorStore::default(),
            editing: ui::EditingSession::default(),
            active_show: None,
            active_music: None,
            previewing_music: false,
            slideshow: None,
            render: renderer::RenderState::default(),
            last_camera_yaw: 0.0,
            last_camera_pos: [0.0, 64.0, 0.0],
            last_dimension: "minecraft:overworld".to_owned(),
            redstone_powered: HashMap::new(),
            pending_triggers: VecDeque::new(),
            pending_removals: VecDeque::new(),
            pending_net: VecDeque::new(),
            pending_baked: None,
            bake_generation: 0,
            pending_preview: None,
            preview_generation: 0,
            pending_reopen: false,
            texture_revision: 0,
            show_seed_counter: 0,
        }
    }
}

impl SharedState {
    fn next_show_seed(&mut self, pos: [i32; 3]) -> u64 {
        self.show_seed_counter = self.show_seed_counter.wrapping_add(1).max(1);
        let time_mix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        self.show_seed_counter.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ time_mix
            ^ ((pos[0] as u64) << 16)
            ^ (pos[2] as u64)
    }
    fn ensure_store_loaded(&mut self, config_dir: &Path) {
        if self.config_dir.is_none() {
            self.store = ProjectorStore::load(config_dir);
            self.config_dir = Some(config_dir.to_path_buf());
        }
    }

    pub fn save_editing(&mut self, config_dir: &Path) {
        self.ensure_store_loaded(config_dir);
        let dim = self.editing.dimension.clone();
        let pos = self.editing.pos;
        let cfg = self.editing.config.clone();
        self.store.set(&dim, pos, cfg, config_dir);
    }

    pub fn prepare_editor_for(&mut self, config_dir: &Path, dimension: &str, pos: [i32; 3]) {
        self.ensure_store_loaded(config_dir);
        let cfg = self.store.get(dimension, pos);
        let images = config::scan_images(config_dir);
        let musics = config::scan_music(config_dir);
        let folder_hint = config::primary_puzzle_dir_hint(config_dir);
        self.editing = ui::EditingSession {
            dimension: dimension.to_owned(),
            pos,
            config: cfg,
            images,
            musics,
            folder_hint,
            status_line: String::new(),
            preview_ready: false,
            preview_dirty: true,
        };
    }

    pub fn install_baked_show(
        &mut self,
        config_dir: &Path,
        job: BakedShowJob,
    ) -> Option<(Option<String>, u64, u32, u32, Vec<u8>, u32, u32, Vec<u8>)> {
        if job.generation != self.bake_generation {
            return None;
        }
        self.ensure_store_loaded(config_dir);
        let mut stored_cfg = self.store.get(&job.dimension, job.pos);
        if stored_cfg.theme_rgb != job.theme_rgb {
            stored_cfg.theme_rgb = job.theme_rgb;
            self.store
                .set(&job.dimension, job.pos, stored_cfg, config_dir);
        }

        self.texture_revision = self.texture_revision.wrapping_add(1).max(1);
        let rev = self.texture_revision;
        let atlas_w = job.baked.atlas_w;
        let atlas_h = job.baked.atlas_h;
        let atlas_rgba = job.baked.atlas_rgba.clone();
        let full_w = job.baked.full_w;
        let full_h = job.baked.full_h;
        let full_rgba = job.baked.full_rgba.clone();

        let mut show = ActiveShow::start(
            job.dimension,
            job.pos,
            &job.cfg,
            job.yaw_deg,
            job.baked,
            job.subtitle_track,
            job.music_clock,
            rev,
            job.show_seed,
        );
        if job.keep_music
            && let Some(prev) = self.active_show.take()
        {
            let carry: Vec<LiveParticle> = prev.particles;
            show.absorb_lingering_particles(carry);
        }
        self.active_show = Some(show);
        self.previewing_music = false;
        Some((
            job.tip_msg,
            rev,
            atlas_w,
            atlas_h,
            atlas_rgba,
            full_w,
            full_h,
            full_rgba,
        ))
    }
}

pub(crate) fn stop_show_and_music_unlocked(host: &dyn ClientHost) {
    let old_music = SHARED.lock().ok().and_then(|mut sh| {
        sh.bake_generation = sh.bake_generation.wrapping_add(1);
        sh.pending_baked = None;
        sh.active_show = None;
        sh.slideshow = None;
        sh.previewing_music = false;
        sh.active_music.take()
    });
    if let Some(music) = old_music {
        music.stop(host);
    }
}

/// Stop preview music cleanly when closing the UI (if no live show is currently running).
pub(crate) fn stop_preview_if_only_previewing_unlocked(host: &dyn ClientHost) {
    let old_music = SHARED.lock().ok().and_then(|mut sh| {
        if sh.previewing_music && sh.active_show.is_none() {
            sh.previewing_music = false;
            sh.active_music.take()
        } else {
            None
        }
    });
    if let Some(music) = old_music {
        music.stop(host);
    }
}

/// When user steps music (`◀`/`▶`) while previewing, seamlessly switch preview to the new track!
pub(crate) fn switch_preview_music_if_active_unlocked(host: &mut dyn ClientHost) {
    let dir = host.config_dir().to_path_buf();
    let (was_previewing, old_music, music_key, vol) = match SHARED.lock() {
        Ok(mut sh) => {
            if !sh.previewing_music {
                return;
            }
            sh.previewing_music = false;
            (
                true,
                sh.active_music.take(),
                sh.editing.config.music_key.clone(),
                sh.editing.config.music_volume,
            )
        }
        Err(_) => return,
    };
    if !was_previewing {
        return;
    }
    if let Some(music) = old_music {
        music.stop(host);
    }
    if vol == 0 {
        return;
    }
    if let Ok(Some(handle)) = audio::start_music(host, &dir, &music_key, vol)
        && let Ok(mut sh) = SHARED.lock()
    {
        sh.active_music = Some(handle);
        sh.previewing_music = true;
        sh.editing.status_line = format!(
            "正在试听：{}（音量 {vol}%）",
            sh.editing.current_music_label()
        );
    }
}

/// Toggle music preview cleanly: clicking while previewing STOPS the music immediately!
pub(crate) fn toggle_preview_music_unlocked(host: &mut dyn ClientHost) {
    let dir = host.config_dir().to_path_buf();
    let (was_previewing, old_music, music_key, vol) = match SHARED.lock() {
        Ok(mut sh) => {
            let prev = sh.previewing_music;
            sh.previewing_music = false;
            (
                prev,
                sh.active_music.take(),
                sh.editing.config.music_key.clone(),
                sh.editing.config.music_volume,
            )
        }
        Err(_) => return,
    };
    if let Some(music) = old_music {
        music.stop(host);
    }
    if was_previewing {
        if let Ok(mut sh) = SHARED.lock() {
            sh.editing.status_line = "已停止试听音乐".to_owned();
        }
        return;
    }
    if vol == 0 {
        if let Ok(mut sh) = SHARED.lock() {
            sh.editing.status_line = "当前音量为静音，请先调大音量再试听".to_owned();
        }
        return;
    }
    match audio::start_music(host, &dir, &music_key, vol) {
        Ok(Some(handle)) => {
            if let Ok(mut sh) = SHARED.lock() {
                sh.active_music = Some(handle);
                sh.previewing_music = true;
                sh.editing.status_line = format!(
                    "正在试听：{}（音量 {vol}%）",
                    sh.editing.current_music_label()
                );
            }
        }
        Ok(None) => {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.status_line = "当前已关闭背景音乐".to_owned();
            }
        }
        Err(err) => {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.status_line = format!("试听失败：{err}");
            }
        }
    }
}

/// Trigger show via multiplayer sync packet (server broadcasts to all players); falls back cleanly
/// to local playback if no server payload channel is active.
pub(crate) fn request_trigger_show(
    host: &mut dyn ClientHost,
    dimension: &str,
    pos: [i32; 3],
    cfg: &ProjectorConfig,
) -> Result<Option<String>, String> {
    let (yaw, seed) = SHARED
        .lock()
        .map(|mut s| (s.last_camera_yaw, s.next_show_seed(pos)))
        .unwrap_or((0.0, 1));
    if let Some(to_server) = NET_TO_SERVER.get()
        && let Ok(config_json) = serde_json::to_string(cfg)
    {
        let pkt = ShowSyncPacket {
            action: ACTION_PLAY,
            dimension: dimension.to_owned(),
            pos,
            yaw_deg: yaw,
            seed,
            config_json,
        };
        if to_server.send(host, &pkt).is_ok() {
            return Ok(cfg
                .show_chat_tips
                .then(|| "§e[粒子拼图]§r 已发送投影指令，正在同步夜空演出…".to_owned()));
        }
    }
    trigger_show_local(host, dimension, pos, cfg, yaw, seed, false, 0.0, true)
}

pub(crate) fn request_next_slide(host: &mut dyn ClientHost) {
    if let Some(to_server) = NET_TO_SERVER.get() {
        let pkt = ShowSyncPacket {
            action: ACTION_NEXT_SLIDE,
            dimension: String::new(),
            pos: [0; 3],
            yaw_deg: 0.0,
            seed: 0,
            config_json: String::new(),
        };
        if to_server.send(host, &pkt).is_ok() {
            return;
        }
    }
    if let Ok(mut sh) = SHARED.lock()
        && let Some(show) = &mut sh.active_show
    {
        show.trigger_slideshow_handoff();
    }
}

pub(crate) fn request_dissolve_show(host: &mut dyn ClientHost) {
    if let Some(to_server) = NET_TO_SERVER.get() {
        let pkt = ShowSyncPacket {
            action: ACTION_DISSOLVE,
            dimension: String::new(),
            pos: [0; 3],
            yaw_deg: 0.0,
            seed: 0,
            config_json: String::new(),
        };
        if to_server.send(host, &pkt).is_ok() {
            return;
        }
    }
    if let Ok(mut sh) = SHARED.lock() {
        sh.bake_generation = sh.bake_generation.wrapping_add(1);
        sh.pending_baked = None;
        sh.slideshow = None;
        if let Some(show) = &mut sh.active_show {
            show.begin_dissolve();
        }
    }
}

pub(crate) fn request_stop_show(host: &mut dyn ClientHost) {
    if let Some(to_server) = NET_TO_SERVER.get() {
        let pkt = ShowSyncPacket {
            action: ACTION_STOP,
            dimension: String::new(),
            pos: [0; 3],
            yaw_deg: 0.0,
            seed: 0,
            config_json: String::new(),
        };
        if to_server.send(host, &pkt).is_ok() {
            return;
        }
    }
    stop_show_and_music_unlocked(host);
}

#[allow(clippy::too_many_arguments)]
fn trigger_show_local(
    host: &mut dyn ClientHost,
    dimension: &str,
    pos: [i32; 3],
    cfg: &ProjectorConfig,
    yaw_deg: f32,
    show_seed: u64,
    keep_music: bool,
    music_clock: f32,
    init_slideshow: bool,
) -> Result<Option<String>, String> {
    let dir = host.config_dir().to_path_buf();

    // Build slideshow playlist if `PlayMode::Slideshow` is enabled on initial trigger.
    let effective_cfg = if init_slideshow && cfg.play_mode == PlayMode::Slideshow {
        let images = config::scan_images(&dir);
        let custom: Vec<String> = images
            .into_iter()
            .filter(|i| !i.key.is_empty())
            .map(|i| i.key)
            .collect();
        let playlist = if custom.is_empty() {
            vec![String::new()]
        } else {
            custom
        };
        let start_idx = playlist
            .iter()
            .position(|k| k == &cfg.image_name)
            .unwrap_or(0);
        let mut first_cfg = cfg.clone();
        first_cfg.image_name = playlist[start_idx].clone();
        if let Ok(mut sh) = SHARED.lock() {
            sh.slideshow = Some(SlideshowState {
                dimension: dimension.to_owned(),
                pos,
                base_cfg: cfg.clone(),
                yaw_deg,
                seed: show_seed,
                playlist,
                index: start_idx,
            });
        }
        first_cfg
    } else {
        if init_slideshow && let Ok(mut sh) = SHARED.lock() {
            sh.slideshow = None;
        }
        cfg.clone()
    };

    let (generation, old_music) = {
        let mut sh = SHARED.lock().map_err(|_| "内部状态锁定失败".to_owned())?;
        sh.ensure_store_loaded(&dir);
        sh.bake_generation = sh.bake_generation.wrapping_add(1).max(1);
        sh.pending_baked = None;
        sh.previewing_music = false;
        let old = if keep_music {
            None
        } else {
            sh.active_music.take()
        };
        (sh.bake_generation, old)
    };
    if let Some(music) = old_music {
        music.stop(host);
    }

    // Start music right away (streaming OGG opens in <2ms on audio thread!)
    if !keep_music {
        match audio::start_music(
            host,
            &dir,
            &effective_cfg.music_key,
            effective_cfg.music_volume,
        ) {
            Ok(Some(handle)) => {
                if let Ok(mut sh) = SHARED.lock() {
                    sh.active_music = Some(handle);
                }
            }
            Ok(None) => {}
            Err(err) => {
                let _ = host.chat_line(Text::literal(format!("§e[粒子拼图] 音乐提示：{err}")));
            }
        }
    }

    // Run CPU-heavy image decode + jigsaw atlas baking on a background worker thread so the
    // game's render thread NEVER hitches or drops frames on show start or slideshow switches!
    let bg_dir = dir;
    let bg_dim = dimension.to_owned();
    let bg_cfg = effective_cfg;
    std::thread::spawn(move || {
        let res = (|| -> Result<BakedShowJob, String> {
            let resolved = config::resolve_image_path(&bg_dir, &bg_cfg.image_name);
            if !bg_cfg.image_name.is_empty() && resolved.is_none() {
                log::warn!(
                    "particle_puzzle: image '{}' not found locally, using built-in art",
                    bg_cfg.image_name
                );
            }
            let (src_w, src_h, src_rgba) = jigsaw::load_source_rgba(resolved.as_deref())?;
            let theme_rgb = jigsaw::extract_theme_rgb(&src_rgba);
            let mut live_cfg = bg_cfg.clone();
            live_cfg.theme_rgb = theme_rgb;
            let aspect = (src_w as f32 / src_h.max(1) as f32).clamp(0.35, 3.0);
            let (cols, rows) = animation::pick_random_grid(aspect, show_seed);
            let baked =
                jigsaw::bake_puzzle(src_w, src_h, &src_rgba, cols, rows, live_cfg.glow_border);
            let subtitle_track = subtitles::SubtitleTrack::load(
                &bg_dir,
                &live_cfg.custom_text,
                &live_cfg.image_name,
                &live_cfg.music_key,
            );
            let title = if live_cfg.image_name.is_empty() || resolved.is_none() {
                "内置示例：星空皇冠狐"
            } else {
                live_cfg.image_name.as_str()
            };
            let tip_msg = live_cfg.show_chat_tips.then(|| {
                format!(
                    "§e[粒子拼图]§r 正在以「{}」呈现「{title}」（随机 {cols}×{rows} 块）！",
                    live_cfg.launch_style.label()
                )
            });
            Ok(BakedShowJob {
                generation,
                dimension: bg_dim,
                pos,
                cfg: live_cfg,
                yaw_deg,
                show_seed,
                keep_music,
                music_clock,
                theme_rgb,
                baked,
                subtitle_track,
                tip_msg,
            })
        })();
        if let Ok(mut sh) = SHARED.lock()
            && sh.bake_generation == generation
        {
            sh.pending_baked = Some(res);
        }
    });

    Ok(None)
}

fn upload_preview_if_dirty_unlocked(host: &mut dyn ClientHost) {
    // 1. Kick off background thumbnail decode when selection changed (zero UI hitch on large photos!)
    let spawn_task = SHARED.lock().ok().and_then(|mut sh| {
        if !sh.editing.preview_dirty {
            return None;
        }
        sh.editing.preview_dirty = false;
        sh.preview_generation = sh.preview_generation.wrapping_add(1).max(1);
        let rev = sh.preview_generation;
        let dir = host.config_dir().to_path_buf();
        let path = config::resolve_image_path(&dir, &sh.editing.config.image_name);
        Some((rev, path))
    });
    if let Some((rev, path)) = spawn_task {
        std::thread::spawn(move || {
            let (w, h, rgba) = jigsaw::bake_preview_thumbnail(path.as_deref());
            let theme_rgb = jigsaw::extract_theme_rgb(&rgba);
            if let Ok(mut sh) = SHARED.lock()
                && sh.preview_generation == rev
            {
                sh.pending_preview = Some((rev, w, h, rgba, theme_rgb));
            }
        });
    }

    // 2. Upload finished background thumbnail onto the GPU cleanly outside the lock!
    let ready = SHARED
        .lock()
        .ok()
        .and_then(|mut sh| sh.pending_preview.take());
    if let Some((rev, w, h, rgba, theme_rgb)) = ready {
        let ok = renderer::upload_dynamic_unlocked(host, renderer::PREVIEW_TEX_ID, w, h, &rgba);
        if let Ok(mut sh) = SHARED.lock()
            && sh.preview_generation == rev
        {
            sh.editing.preview_ready = ok;
            if sh.editing.config.theme_rgb != theme_rgb {
                sh.editing.config.theme_rgb = theme_rgb;
                if !sh.editing.dimension.is_empty() {
                    sh.save_editing(host.config_dir());
                }
            }
        }
    }
}

pub(crate) static SHARED: LazyLock<Mutex<SharedState>> =
    LazyLock::new(|| Mutex::new(SharedState::default()));

struct ProjectorBlockPart;

#[mod_api::sunrise_part]
impl BlockPart for ProjectorBlockPart {
    fn use_item_on(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let is_wand = event
            .click
            .stack
            .is_some_and(|s| Some(s.item()) == WAND_ITEM_KEY.get().copied());
        if !is_wand {
            return None;
        }
        if let HostSide::Client(client) = host {
            let dir = client.config_dir().to_path_buf();
            let dim = event.click.dimension.key().id().to_owned();
            let pos = event.click.pos;
            let show_tips = if let Ok(mut sh) = SHARED.lock() {
                sh.ensure_store_loaded(&dir);
                let tips = sh.store.get(&dim, pos).show_chat_tips;
                sh.store.set_bound(&dim, pos, &dir);
                tips
            } else {
                false
            };
            let center = [
                f64::from(pos[0]) + 0.5,
                f64::from(pos[1]) + 1.0,
                f64::from(pos[2]) + 0.5,
            ];
            audio::play_cue(client, audio::AudioCue::WandChime(center));
            let _ = client.set_overlay_message(
                Text::literal(format!(
                    "§e[星辰指挥棒] §a已绑定投影仪 ({}, {}, {}) §7· 右键开演 / 潜行右键设参",
                    pos[0], pos[1], pos[2]
                )),
                false,
            );
            if show_tips {
                let _ = client.chat_line(Text::literal(format!(
                    "§e[星辰指挥棒]§r 已绑定投影仪 ({}, {}, {})！现在可以在远处右键挥棒遥控开演 / 切图 / 谢幕，潜行右键可远程设参。",
                    pos[0], pos[1], pos[2]
                )));
            }
            return Some(InteractionResult::Success);
        }
        Some(InteractionResult::Success)
    }

    fn use_without_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        if let HostSide::Client(client) = host {
            let dir = client.config_dir().to_path_buf();
            let dim = event.click.dimension.key().id().to_owned();
            let pos = event.click.pos;
            {
                if let Ok(mut sh) = SHARED.lock() {
                    sh.prepare_editor_for(&dir, &dim, pos);
                }
            }
            upload_preview_if_dirty_unlocked(client);
            client.mod_screen_open(MOD_ID);
            return Some(InteractionResult::Success);
        }
        Some(InteractionResult::Success)
    }

    fn remove_block(
        &self,
        _level: &dyn LevelHost,
        event: &mut RemoveBlockEvent,
    ) -> Option<BlockState> {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dim = event.dimension.key().id().to_owned();
        if let Ok(mut sh) = SHARED.lock() {
            sh.redstone_powered.remove(&projector_key(&dim, pos));
            sh.pending_removals.push_back((dim, pos));
        }
        None
    }

    fn neighbor_changed(&self, level: &mut dyn LevelWriteHost, event: &mut NeighborChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let powered = level.has_neighbor_signal(pos).unwrap_or(false);
        let dim = event.dimension.key().id().to_owned();
        let key = projector_key(&dim, pos);
        if let Ok(mut sh) = SHARED.lock() {
            let was_powered = sh.redstone_powered.insert(key, powered).unwrap_or(false);
            if powered && !was_powered {
                sh.pending_triggers.push_back(RedstoneTrigger {
                    dimension: dim,
                    pos,
                });
            }
        }
    }
}

struct ShowWandItemPart;

#[mod_api::sunrise_part]
impl ItemPart for ShowWandItemPart {
    fn tooltip(&self, _host: &dyn ClientHost, event: &mut TooltipEvent<'_, '_>) {
        let bound_line = SHARED
            .lock()
            .ok()
            .and_then(|sh| sh.store.bound_projector.clone())
            .map(|(_, [x, y, z])| format!("§a已绑定投影仪：({x}, {y}, {z})"))
            .unwrap_or_else(|| "§c尚未绑定投影仪（请先右键投影仪方块）".to_owned());
        event.lines.push((Text::literal(bound_line), u32::MAX));
        event
            .lines
            .push((Text::literal("§7右键投影仪方块：绑定遥控目标"), u32::MAX));
        event.lines.push((
            Text::literal("§7右键空气：远程开演 / 切下一张 / 谢幕"),
            u32::MAX,
        ));
        event
            .lines
            .push((Text::literal("§7潜行右键空气：远程打开设置面板"), u32::MAX));
    }

    fn use_item(
        &self,
        host: HostSide<'_>,
        event: &mut UseItemEvent<'_>,
    ) -> Option<InteractionResult> {
        if event.hand != Hand::Main {
            return None;
        }
        let HostSide::Client(client) = host else {
            return Some(InteractionResult::Success);
        };
        let dir = client.config_dir().to_path_buf();
        let sneaking = client
            .vanilla_key_mapping("key.sneak")
            .and_then(|k| k.is_down(client))
            .unwrap_or(false);

        enum WandAction {
            OpenSettings,
            Start {
                dim: String,
                pos: [i32; 3],
                cfg: ProjectorConfig,
            },
            NextSlide,
            Dissolve,
            Stop,
        }

        let (action, cam_pos, show_tips) = {
            let Ok(mut guard) = SHARED.lock() else {
                return Some(InteractionResult::Success);
            };
            let sh = &mut *guard;
            sh.ensure_store_loaded(&dir);
            let cam = sh.last_camera_pos;
            let Some((bdim, bpos)) = sh.store.bound_projector.clone() else {
                return {
                    drop(guard);
                    audio::play_cue(client, audio::AudioCue::WandDenied(cam));
                    let _ = client.set_overlay_message(
                        Text::literal(
                            "§e[星辰指挥棒] §c尚未绑定投影仪，请先右键投影仪方块进行绑定！",
                        ),
                        false,
                    );
                    Some(InteractionResult::Success)
                };
            };
            let bound_cfg = sh.store.get(&bdim, bpos);
            let tips = bound_cfg.show_chat_tips;
            if sneaking {
                sh.prepare_editor_for(&dir, &bdim, bpos);
                (WandAction::OpenSettings, cam, tips)
            } else {
                let has_multi_slide = sh.slideshow.as_ref().is_some_and(|s| s.playlist.len() > 1);
                let act = if let Some(show) = &mut sh.active_show {
                    match show.phase {
                        ShowPhase::Dissolving => WandAction::Stop,
                        ShowPhase::Completed
                            if show.play_mode == PlayMode::Slideshow && has_multi_slide =>
                        {
                            WandAction::NextSlide
                        }
                        ShowPhase::Assembling | ShowPhase::Completed => WandAction::Dissolve,
                    }
                } else {
                    WandAction::Start {
                        dim: bdim,
                        pos: bpos,
                        cfg: bound_cfg,
                    }
                };
                (act, cam, tips)
            }
        };

        match action {
            WandAction::OpenSettings => {
                audio::play_cue(client, audio::AudioCue::WandChime(cam_pos));
                upload_preview_if_dirty_unlocked(client);
                client.mod_screen_open(MOD_ID);
                let _ = client.set_overlay_message(
                    Text::literal("§e[星辰指挥棒] §f已远程打开投影仪设置面板"),
                    false,
                );
            }
            WandAction::Start { dim, pos, cfg } => {
                audio::play_cue(client, audio::AudioCue::WandChime(cam_pos));
                match request_trigger_show(client, &dim, pos, &cfg) {
                    Ok(Some(msg)) => {
                        let _ = client.chat_line(Text::literal(msg));
                    }
                    Ok(None) => {
                        let _ = client.set_overlay_message(
                            Text::literal("§e[星辰指挥棒] §f已远程启动夜空拼图演出"),
                            false,
                        );
                    }
                    Err(err) => {
                        let _ = client.chat_line(Text::literal(format!("§c[星辰指挥棒] {err}")));
                    }
                }
            }
            WandAction::NextSlide => {
                audio::play_cue(client, audio::AudioCue::WandChime(cam_pos));
                request_next_slide(client);
                let _ = client.set_overlay_message(
                    Text::literal("§e[星辰指挥棒] §f正在丝滑切入下一张相册图片…"),
                    false,
                );
                if show_tips {
                    let _ = client.chat_line(Text::literal(
                        "§e[星辰指挥棒]§r 正在丝滑切入下一张相册图片…",
                    ));
                }
            }
            WandAction::Dissolve => {
                audio::play_cue(client, audio::AudioCue::WandChime(cam_pos));
                request_dissolve_show(client);
                let _ = client.set_overlay_message(
                    Text::literal("§e[星辰指挥棒] §f已远程触发夜空谢幕"),
                    false,
                );
                if show_tips {
                    let _ =
                        client.chat_line(Text::literal("§e[星辰指挥棒]§r 已远程触发夜空谢幕！"));
                }
            }
            WandAction::Stop => {
                audio::play_cue(client, audio::AudioCue::WandChime(cam_pos));
                request_stop_show(client);
                let _ = client.set_overlay_message(
                    Text::literal("§e[星辰指挥棒] §f已停止当前演出与音乐"),
                    false,
                );
                if show_tips {
                    let _ = client
                        .chat_line(Text::literal("§e[星辰指挥棒]§r 已停止当前演出与背景音乐。"));
                }
            }
        }
        Some(InteractionResult::Success)
    }
}

#[derive(Default)]
pub struct ParticlePuzzleMod;

pub fn mod_hooks() -> Box<dyn Hooks> {
    Box::new(ParticlePuzzleMod)
}

#[mod_api::sunrise_mod]
impl Hooks for ParticlePuzzleMod {
    fn register(&self, registrar: &mut dyn Registrar, _context: &RegistrationContext) {
        let projector = registrar.block_key(PROJECTOR_BLOCK_ID);
        registrar.block_part(projector, ProjectorBlockPart);

        let wand = registrar.item_key(SHOW_WAND_ITEM_ID);
        let _ = WAND_ITEM_KEY.set(wand);
        registrar.item_part(wand, ShowWandItemPart);

        // Register bidirectional multiplayer sync payload!
        let (to_server, to_client) = registrar
            .payload_handlers()
            .registrar("1")
            .play_bidirectional_typed(
                PayloadId("particle_puzzle:show_sync".into()),
                // Server receives a show trigger/stop from any player -> broadcasts to everyone!
                |pkt: ShowSyncPacket, ctx: &mut dyn IPayloadContext| {
                    if let Ok(server) = ctx.server_host()
                        && let Some(down) = NET_TO_CLIENT.get()
                    {
                        let _ = down.send_to_all(server, &pkt);
                    }
                    Ok(())
                },
                // Every client queues the received packet for safe execution on `render_frame_pre`.
                |pkt: ShowSyncPacket, _ctx: &mut dyn IPayloadContext| {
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
        if event.tab != "minecraft:functional_blocks" && event.tab != "minecraft:redstone_blocks" {
            return;
        }
        let base_host: &dyn Host = match host {
            HostSide::Client(c) => c,
            HostSide::Server(s) => s,
        };
        for item_id in [PROJECTOR_BLOCK_ID, SHOW_WAND_ITEM_ID] {
            if let Ok(id) = Identifier::parse(item_id)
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
            sh.ensure_store_loaded(&dir);
            let _ = config::primary_puzzle_dir_hint(&dir);
            sh.render.refresh_pipelines(host.render_assets());
        }
    }

    fn client_resources_reloaded(
        &self,
        host: &dyn ClientReloadHost,
        _event: &mut ClientResourcesReloadedEvent,
    ) {
        if let Ok(mut sh) = SHARED.lock() {
            sh.render.refresh_pipelines(host.render_assets());
            sh.editing.preview_dirty = true;
            if sh.active_show.is_some() {
                let next_rev = sh.texture_revision.wrapping_add(1).max(1);
                sh.texture_revision = next_rev;
                if let Some(show) = &mut sh.active_show {
                    show.texture_revision = next_rev;
                }
            }
        }
    }

    fn register_client_commands(
        &self,
        _host: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        let help = "§e[粒子拼图]§r 用法：/puzzle play [图片名] | /puzzle text <字幕> | /puzzle hold | /puzzle list | /puzzle music | /puzzle dissolve | /puzzle stop | /puzzle open";
        event
            .commands
            .push(Command::new("puzzle").executes_client(move |host, _| {
                let _ = host.chat_line(Text::literal(help));
                Some(1)
            }));
        event
            .commands
            .push(
                Command::new("puzzle <args:text>").executes_client(move |host, inv| {
                    let raw = match inv.argument("args") {
                        Some(CommandArgumentValue::String(s)) => s.as_str(),
                        _ => "",
                    };
                    let words: Vec<&str> = raw.split_whitespace().collect();
                    let reply = run_command(host, &words);
                    let _ = host.chat_line(Text::literal(reply));
                    Some(1)
                }),
            );
    }

    fn client_player_logging_out(
        &self,
        host: &mut dyn ClientHost,
        _event: &mut ClientPlayerLoggingOutEvent,
    ) {
        stop_show_and_music_unlocked(host);
    }

    fn player_destroyed_block(&self, host: HostSide<'_>, event: &mut PlayerDestroyedBlockEvent) {
        if let HostSide::Client(client) = host {
            let is_projector = client
                .block_state_string(event.state)
                .is_some_and(|s| s.starts_with(PROJECTOR_BLOCK_ID));
            if is_projector {
                let dir = client.config_dir().to_path_buf();
                if let Ok(mut sh) = SHARED.lock() {
                    sh.ensure_store_loaded(&dir);
                    let dim = sh.last_dimension.clone();
                    sh.redstone_powered.remove(&projector_key(&dim, event.pos));
                    sh.store.remove(&dim, event.pos, &dir);
                }
            }
        }
    }

    fn render_frame_pre(&self, host: &mut dyn ClientHost, event: &mut RenderFramePreEvent) {
        let dir = host.config_dir().to_path_buf();

        // 0. Drain removed projector blocks so ghost idle particles vanish immediately!
        if let Ok(mut guard) = SHARED.lock() {
            let sh = &mut *guard;
            if !sh.pending_removals.is_empty() {
                sh.ensure_store_loaded(&dir);
                while let Some((dim, pos)) = sh.pending_removals.pop_front() {
                    sh.store.remove(&dim, pos, &dir);
                }
            }
        }

        // 1. Live thumbnail preview refresh
        if host.mod_screen() == Some(MOD_ID) {
            upload_preview_if_dirty_unlocked(host);
        }

        // 2. Clean UI refresh (close + reopen so `screen_init_post` always re-runs)
        let reopen = SHARED
            .lock()
            .map(|mut sh| std::mem::take(&mut sh.pending_reopen))
            .unwrap_or(false);
        if reopen && host.mod_screen() == Some(MOD_ID) {
            host.mod_screen_close(MOD_ID);
            host.mod_screen_open(MOD_ID);
        }

        // 3. Drain redstone triggers -> dispatch through multiplayer sync!
        let triggers: Vec<(String, [i32; 3], ProjectorConfig)> = if let Ok(mut sh) = SHARED.lock() {
            sh.ensure_store_loaded(&dir);
            let mut batch = Vec::new();
            while let Some(trig) = sh.pending_triggers.pop_front() {
                let cfg = sh.store.get(&trig.dimension, trig.pos);
                batch.push((trig.dimension, trig.pos, cfg));
            }
            batch
        } else {
            Vec::new()
        };
        for (dim, pos, cfg) in triggers {
            match request_trigger_show(host, &dim, pos, &cfg) {
                Ok(Some(msg)) => {
                    let _ = host.chat_line(Text::literal(msg));
                }
                Ok(None) => {}
                Err(err) => {
                    let _ = host.chat_line(Text::literal(format!("§c[粒子拼图] {err}")));
                }
            }
        }

        // 4. Drain synced multiplayer show packets received from the server!
        let net_batch: Vec<ShowSyncPacket> = if let Ok(mut sh) = SHARED.lock() {
            sh.pending_net.drain(..).collect()
        } else {
            Vec::new()
        };
        for pkt in net_batch {
            match pkt.action {
                ACTION_PLAY => {
                    let cfg: ProjectorConfig =
                        serde_json::from_str(&pkt.config_json).unwrap_or_default();
                    match trigger_show_local(
                        host,
                        &pkt.dimension,
                        pkt.pos,
                        &cfg,
                        pkt.yaw_deg,
                        pkt.seed,
                        false,
                        0.0,
                        true,
                    ) {
                        Ok(Some(msg)) => {
                            let _ = host.chat_line(Text::literal(msg));
                        }
                        Ok(None) => {}
                        Err(err) => {
                            let _ = host.chat_line(Text::literal(format!("§c[粒子拼图] {err}")));
                        }
                    }
                }
                ACTION_NEXT_SLIDE => {
                    if let Ok(mut sh) = SHARED.lock()
                        && let Some(show) = &mut sh.active_show
                    {
                        show.trigger_slideshow_handoff();
                    }
                }
                ACTION_DISSOLVE => {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.bake_generation = sh.bake_generation.wrapping_add(1);
                        sh.pending_baked = None;
                        sh.slideshow = None;
                        if let Some(show) = &mut sh.active_show {
                            show.begin_dissolve();
                        }
                    }
                }
                ACTION_STOP => {
                    stop_show_and_music_unlocked(host);
                }
                _ => {}
            }
        }

        // 4.5 Install finished background-baked show with ZERO main-thread bake stutter!
        let baked_ready = SHARED
            .lock()
            .ok()
            .and_then(|mut sh| sh.pending_baked.take());
        if let Some(result) = baked_ready {
            match result {
                Ok(job) => {
                    let installed = SHARED
                        .lock()
                        .ok()
                        .and_then(|mut sh| sh.install_baked_show(&dir, job));
                    if let Some((tip_msg, rev, aw, ah, argba, fw, fh, frgba)) = installed {
                        let ok1 = renderer::upload_dynamic_unlocked(
                            host,
                            renderer::ATLAS_TEX_ID,
                            aw,
                            ah,
                            &argba,
                        );
                        let ok2 = renderer::upload_dynamic_unlocked(
                            host,
                            renderer::FULL_TEX_ID,
                            fw,
                            fh,
                            &frgba,
                        );
                        if ok1
                            && ok2
                            && let Ok(mut sh) = SHARED.lock()
                        {
                            sh.render.mark_uploaded(rev);
                        }
                        if let Some(msg) = tip_msg {
                            let _ = host.chat_line(Text::literal(msg));
                        }
                    }
                }
                Err(err) => {
                    let _ = host.chat_line(Text::literal(format!("§c[粒子拼图] {err}")));
                }
            }
        }

        // 5. Advance active show, handle slideshow auto-advance, play cues & check re-uploads.
        let (cues, finished_music, next_slide, need_pipelines, pending_upload) =
            if let Ok(mut guard) = SHARED.lock() {
                let sh = &mut *guard;
                let mut frame_cues = Vec::new();
                let mut ended_music = None;
                let mut slide_req = None;
                let mut clear_show = false;
                if let Some(show) = &mut sh.active_show {
                    let out = show.tick(event.elapsed.as_secs_f32());
                    frame_cues = out.cues;
                    if out.advance_slideshow {
                        let clock = show.music_clock;
                        if let Some(ss) = &mut sh.slideshow {
                            if ss.playlist.len() > 1 {
                                ss.index = (ss.index + 1) % ss.playlist.len();
                                ss.seed = ss.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
                                let mut next_cfg = ss.base_cfg.clone();
                                next_cfg.image_name = ss.playlist[ss.index].clone();
                                slide_req = Some((
                                    ss.dimension.clone(),
                                    ss.pos,
                                    next_cfg,
                                    ss.yaw_deg,
                                    ss.seed,
                                    clock,
                                ));
                            } else {
                                show.begin_dissolve();
                            }
                        }
                    }
                    if !out.alive {
                        clear_show = true;
                    }
                }
                if clear_show {
                    sh.active_show = None;
                    ended_music = sh.active_music.take();
                }
                let need_pipe = sh.active_show.is_some() && sh.render.pipelines.is_empty();
                let upload = sh.active_show.as_ref().and_then(|show| {
                    sh.render.needs_upload(show.texture_revision).then(|| {
                        (
                            show.texture_revision,
                            show.puzzle.atlas_w,
                            show.puzzle.atlas_h,
                            show.puzzle.atlas_rgba.clone(),
                            show.puzzle.full_w,
                            show.puzzle.full_h,
                            show.puzzle.full_rgba.clone(),
                        )
                    })
                });
                (frame_cues, ended_music, slide_req, need_pipe, upload)
            } else {
                (Vec::new(), None, None, false, None)
            };

        for cue in cues {
            audio::play_cue(host, cue);
        }
        if let Some(music) = finished_music {
            music.stop(host);
        }
        if let Some((dim, pos, next_cfg, yaw, seed, clock)) = next_slide {
            // Keep background music playing continuously across slideshow photos with synced seed!
            if let Ok(Some(msg)) =
                trigger_show_local(host, &dim, pos, &next_cfg, yaw, seed, true, clock, false)
            {
                let _ = host.chat_line(Text::literal(msg));
            }
        }
        if need_pipelines {
            let pipes = renderer::resolve_pipelines(host.render_assets());
            if let Ok(mut sh) = SHARED.lock() {
                sh.render.pipelines = pipes;
            }
        }
        if let Some((rev, aw, ah, argba, fw, fh, frgba)) = pending_upload {
            let ok1 =
                renderer::upload_dynamic_unlocked(host, renderer::ATLAS_TEX_ID, aw, ah, &argba);
            let ok2 =
                renderer::upload_dynamic_unlocked(host, renderer::FULL_TEX_ID, fw, fh, &frgba);
            if ok1
                && ok2
                && let Ok(mut sh) = SHARED.lock()
            {
                sh.render.mark_uploaded(rev);
            }
        }
    }

    fn submit_custom_geometry(
        &self,
        host: &dyn ClientHost,
        event: &mut SubmitCustomGeometryEvent<'_>,
    ) {
        let pack_active = host.shader_pack_state().is_some();
        let Ok(mut sh) = SHARED.lock() else {
            return;
        };
        sh.last_camera_yaw = event.view.camera.yaw;
        sh.last_camera_pos = event.view.camera.position;
        if sh.last_dimension != event.view.camera.dimension {
            sh.last_dimension = event.view.camera.dimension.clone();
        }
        let idle_projectors = sh
            .store
            .projectors_with_theme_in(&event.view.camera.dimension);
        sh.render
            .submit_idle_projectors(event.view, event.draw, &idle_projectors);

        if let Some(taken) = sh.active_show.take() {
            sh.render
                .submit(event.view, event.draw, &taken, pack_active);
            sh.active_show = Some(taken);
        }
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
        "list" => {
            let imgs = config::scan_images(&dir);
            let hint = config::primary_puzzle_dir_hint(&dir);
            if imgs.len() <= 1 {
                format!(
                    "§e[粒子拼图]§r 图片目录 {hint} 暂无自定义图片，可使用内置示例图。放入 PNG/JPG/WebP 后即可选用。"
                )
            } else {
                let names: Vec<&str> = imgs.iter().skip(1).map(|i| i.display.as_str()).collect();
                format!(
                    "§e[粒子拼图]§r 目录 {hint} 中的图片（{}张）：{}",
                    names.len(),
                    names.join("、")
                )
            }
        }
        "music" => {
            let tracks = config::scan_music(&dir);
            let hint = config::primary_puzzle_dir_hint(&dir);
            let custom: Vec<&str> = tracks
                .iter()
                .filter(|t| t.key.starts_with("file:"))
                .map(|t| t.display.as_str())
                .collect();
            if custom.is_empty() {
                format!(
                    "§e[粒子拼图]§r 音乐目录 {hint}/music 暂无本地文件（支持 .ogg / .wav），目前可使用 8 首内置原版唱片。"
                )
            } else {
                let list = custom.join("、");
                format!(
                    "§e[粒子拼图]§r 目录 {hint}/music 中的本地音乐（{}首）：{list}",
                    custom.len()
                )
            }
        }
        "play" => {
            let image_name = words.get(1).copied().unwrap_or("").to_owned();
            let target = SHARED.lock().ok().map(|mut sh| {
                sh.ensure_store_loaded(&dir);
                let dim = sh.last_dimension.clone();
                let pos = [
                    sh.last_camera_pos[0].floor() as i32,
                    sh.last_camera_pos[1].floor() as i32,
                    sh.last_camera_pos[2].floor() as i32,
                ];
                (dim, pos)
            });
            if let Some((dim, pos)) = target {
                let cfg = ProjectorConfig {
                    image_name,
                    ..Default::default()
                };
                match request_trigger_show(host, &dim, pos, &cfg) {
                    Ok(Some(msg)) => msg,
                    Ok(None) => "§e[粒子拼图]§r 演出已启动。".to_owned(),
                    Err(err) => format!("§c[粒子拼图] {err}"),
                }
            } else {
                "§c[粒子拼图] 状态锁定失败".to_owned()
            }
        }
        "text" => {
            let new_text = words.get(1..).map(|s| s.join(" ")).unwrap_or_default();
            if let Ok(mut guard) = SHARED.lock() {
                let sh = &mut *guard;
                sh.ensure_store_loaded(&dir);
                sh.editing.config.custom_text = new_text.clone();
                sh.editing.config.subtitles = true;
                if !sh.editing.dimension.is_empty() {
                    sh.save_editing(&dir);
                }
                let img = sh.editing.config.image_name.clone();
                let mus = sh.editing.config.music_key.clone();
                if let Some(show) = &mut sh.active_show {
                    let track = if new_text.trim().is_empty() {
                        subtitles::SubtitleTrack::load(&dir, "", &img, &mus)
                    } else {
                        subtitles::SubtitleTrack::from_custom_text(&new_text)
                    };
                    show.set_live_subtitle(track);
                }
            }
            if new_text.trim().is_empty() {
                "§e[粒子拼图]§r 已清空自定义天空字幕（若目录有 .lrc/.txt 歌词则自动读取）。"
                    .to_owned()
            } else {
                format!("§e[粒子拼图]§r 已设置夜空字幕为：「{new_text}」")
            }
        }
        "hold" => {
            let paused = SHARED
                .lock()
                .ok()
                .and_then(|mut sh| sh.active_show.as_mut().map(|s| s.toggle_pause()));
            match paused {
                Some(true) => {
                    let _ = host.set_overlay_message(
                        Text::literal("§e[粒子拼图] §a时间已定格！可自由穿梭于 3D 拼图与烟花之间拍照"),
                        false,
                    );
                    "§e[粒子拼图]§r 时间已定格！所有 3D 飞行拼图、烟花与粒子已凝固在空中，再次执行 /puzzle hold 恢复流动。".to_owned()
                }
                Some(false) => {
                    let _ = host.set_overlay_message(
                        Text::literal("§e[粒子拼图] §f时间已恢复流动"),
                        false,
                    );
                    "§e[粒子拼图]§r 时间已恢复流动。".to_owned()
                }
                None => "§e[粒子拼图]§r 当前没有正在进行的演出。".to_owned(),
            }
        }
        "dissolve" => {
            request_dissolve_show(host);
            "§e[粒子拼图]§r 拼图已化作星尘消散。".to_owned()
        }
        "stop" => {
            request_stop_show(host);
            "§e[粒子拼图]§r 已停止当前演出与背景音乐。".to_owned()
        }
        "open" => {
            let ok = if let Ok(mut sh) = SHARED.lock() {
                let dim = sh.last_dimension.clone();
                let pos = [
                    sh.last_camera_pos[0].floor() as i32,
                    sh.last_camera_pos[1].floor() as i32,
                    sh.last_camera_pos[2].floor() as i32,
                ];
                sh.prepare_editor_for(&dir, &dim, pos);
                true
            } else {
                false
            };
            if ok {
                upload_preview_if_dirty_unlocked(host);
                host.mod_screen_open(MOD_ID);
                return "§e[粒子拼图]§r 已打开投影仪设置界面。".to_owned();
            }
            "§c[粒子拼图] 无法打开设置界面".to_owned()
        }
        _ => "§e[粒子拼图]§r 用法：/puzzle play [图片名] | /puzzle text <字幕> | /puzzle hold | /puzzle list | /puzzle music | /puzzle dissolve | /puzzle stop | /puzzle open".to_owned(),
    }
}
