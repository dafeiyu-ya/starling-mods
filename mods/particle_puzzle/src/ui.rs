//! Clean, uncluttered 3-tab Chinese settings screen for the Particle Puzzle Projector (`v0.3.0`):
//! - Tab 1 (素材与音乐): Image selector, Music selector, Volume, SFX toggle, Music Preview & Refresh
//! - Tab 2 (空间与网格): Grid, Tilt, Width, Height, Distance & Facing
//! - Tab 3 (演出与特效): Shader HDR/Bloom profile, Play Mode (Single/Auto-Dissolve/Slideshow),
//!   Duration, Fireworks/Lanterns, Seamless Finish & Glowing 3D Sky Subtitles
//! - Live thumbnail preview on top-left; every button updates immediately.

use crate::config::{ImageEntry, MusicEntry, PlayMode, ProjectorConfig};
use crate::renderer::PREVIEW_TEX_ID;
use crate::{MOD_ID, SHARED};
use mod_api::client::widgets::Button;
use mod_api::{
    ClientHost, GuiBlitRegion, Identifier, ScreenInitPostEvent, ScreenRenderBackgroundEvent, Text,
    TextAlign, TextLayoutSpec,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Media,
    Space,
    Effects,
}

#[derive(Clone, Debug, Default)]
pub struct EditingSession {
    pub dimension: String,
    pub pos: [i32; 3],
    pub config: ProjectorConfig,
    pub tab: SettingsTab,
    pub images: Vec<ImageEntry>,
    pub musics: Vec<MusicEntry>,
    pub folder_hint: String,
    pub status_line: String,
    pub preview_ready: bool,
    pub preview_dirty: bool,
}

impl EditingSession {
    pub fn current_image_index(&self) -> usize {
        self.images
            .iter()
            .position(|img| img.key == self.config.image_name)
            .unwrap_or(0)
    }

    pub fn current_image_label(&self) -> String {
        self.images
            .get(self.current_image_index())
            .map(|e| e.display.clone())
            .unwrap_or_else(|| "内置示例：星空皇冠狐".to_owned())
    }

    pub fn step_image(&mut self, delta: isize) {
        if self.images.is_empty() {
            return;
        }
        let len = self.images.len() as isize;
        let cur = self.current_image_index() as isize;
        let next = (cur + delta).rem_euclid(len) as usize;
        self.config.image_name = self.images[next].key.clone();
        self.preview_dirty = true;
    }

    pub fn current_music_index(&self) -> usize {
        self.musics
            .iter()
            .position(|m| m.key == self.config.music_key)
            .unwrap_or(0)
    }

    pub fn current_music_label(&self) -> String {
        self.musics
            .get(self.current_music_index())
            .map(|e| e.display.clone())
            .unwrap_or_else(|| "关闭背景音乐".to_owned())
    }

    pub fn step_music(&mut self, delta: isize) {
        if self.musics.is_empty() {
            return;
        }
        let len = self.musics.len() as isize;
        let cur = self.current_music_index() as isize;
        let next = (cur + delta).rem_euclid(len) as usize;
        self.config.music_key = self.musics[next].key.clone();
    }
}

fn play_mode_label(cfg: &ProjectorConfig) -> &'static str {
    match (cfg.play_mode, cfg.auto_dissolve) {
        (PlayMode::Slideshow, _) => "相册连播",
        (PlayMode::Single, true) => "单张消散",
        (PlayMode::Single, false) => "单张停留",
    }
}

fn cycle_play_mode(cfg: &mut ProjectorConfig) {
    match (cfg.play_mode, cfg.auto_dissolve) {
        (PlayMode::Single, false) => {
            cfg.play_mode = PlayMode::Single;
            cfg.auto_dissolve = true;
        }
        (PlayMode::Single, true) => {
            cfg.play_mode = PlayMode::Slideshow;
            cfg.auto_dissolve = false;
        }
        (PlayMode::Slideshow, _) => {
            cfg.play_mode = PlayMode::Single;
            cfg.auto_dissolve = false;
        }
    }
}

struct PanelLayout {
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    preview_rect: [f32; 4],
    tab_x: f32,
    tab_y: f32,
    tab_w: f32,
    body_y: f32,
    footer_y: f32,
}

fn compute_layout(sw: f32, sh: f32) -> PanelLayout {
    let w = (sw - 32.0).clamp(296.0, 392.0);
    let h = 194.0;
    let x0 = ((sw - w) * 0.5).floor();
    let y0 = ((sh - h) * 0.5).max(16.0).floor();
    let thumb = 44.0;
    let preview_rect = [x0, y0 + 2.0, thumb, thumb];
    let tab_x = x0 + thumb + 10.0;
    let tab_w = ((w - thumb - 10.0 - 8.0) / 3.0).floor();
    let tab_y = y0 + 26.0;
    let body_y = y0 + 58.0;
    let footer_y = y0 + 154.0;
    PanelLayout {
        x0,
        y0,
        w,
        h,
        preview_rect,
        tab_x,
        tab_y,
        tab_w,
        body_y,
        footer_y,
    }
}

pub fn init_screen(host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }

    let lay = compute_layout(event.screen.rect[2], event.screen.rect[3]);
    let row_h = 20.0;
    let row_gap = 28.0;

    let snap = SHARED.lock().map(|s| s.editing.clone()).unwrap_or_default();
    let cfg = snap.config.clone();
    let active_tab = snap.tab;

    let request_refresh = || {
        if let Ok(mut sh) = SHARED.lock() {
            sh.pending_reopen = true;
        }
    };

    // ---- Top 3 Tab buttons (beside live thumbnail preview) ----
    let tabs = [
        (SettingsTab::Media, "素材与音乐"),
        (SettingsTab::Space, "空间与网格"),
        (SettingsTab::Effects, "演出与特效"),
    ];
    for (idx, (tab, name)) in tabs.into_iter().enumerate() {
        let tx = lay.tab_x + (lay.tab_w + 4.0) * idx as f32;
        let label = if active_tab == tab {
            format!("● {name}")
        } else {
            name.to_owned()
        };
        event.widgets.add_button(Button::new(
            [tx, lay.tab_y, lay.tab_w, row_h],
            Text::literal(label),
            move |_, _| {
                if let Ok(mut sh) = SHARED.lock()
                    && sh.editing.tab != tab
                {
                    sh.editing.tab = tab;
                    sh.pending_reopen = true;
                }
            },
        ));
    }

    // ---- Active Tab Body (clean, spacious, at most 3 rows per tab!) ----
    let half_w = ((lay.w - 8.0) * 0.5).floor();
    let rx = lay.x0 + half_w + 8.0;

    match active_tab {
        SettingsTab::Media => {
            let arrow = 26.0;
            let main_w = (lay.w - arrow * 2.0 - 8.0).max(120.0);

            // Row 1: Image selector
            let y1 = lay.body_y;
            event.widgets.add_button(Button::new(
                [lay.x0, y1, arrow, row_h],
                Text::literal("◀"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.step_image(-1);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + arrow + 4.0, y1, main_w, row_h],
                Text::literal(format!("图片：{}", snap.current_image_label())),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.step_image(1);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + arrow + main_w + 8.0, y1, arrow, row_h],
                Text::literal("▶"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.step_image(1);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));

            // Row 2: Music selector
            let y2 = y1 + row_gap;
            event.widgets.add_button(Button::new(
                [lay.x0, y2, arrow, row_h],
                Text::literal("◀"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.step_music(-1);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + arrow + 4.0, y2, main_w, row_h],
                Text::literal(format!("音乐：{}", snap.current_music_label())),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.step_music(1);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + arrow + main_w + 8.0, y2, arrow, row_h],
                Text::literal("▶"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.step_music(1);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));

            // Row 3: 4 equal buttons — Volume | SFX | Preview Music | Refresh Folders
            let y3 = y2 + row_gap;
            let q_gap = 4.0;
            let q_w = ((lay.w - q_gap * 3.0) / 4.0).floor();
            event.widgets.add_button(Button::new(
                [lay.x0, y3, q_w, row_h],
                Text::literal(format!("音量：{}%", cfg.music_volume)),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.cycle_music_volume();
                        let vol = sh.editing.config.music_volume;
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!("音量：{vol}%"));
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + q_w + q_gap, y3, q_w, row_h],
                Text::literal(format!(
                    "音效：{}",
                    if cfg.sound_effects { "开" } else { "关" }
                )),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.sound_effects = !sh.editing.config.sound_effects;
                        let on = sh.editing.config.sound_effects;
                        sh.save_editing(host.config_dir());
                        state.message =
                            Text::literal(format!("音效：{}", if on { "开" } else { "关" }));
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + (q_w + q_gap) * 2.0, y3, q_w, row_h],
                Text::literal("♪ 试听音乐"),
                move |_, host| {
                    crate::preview_editing_music_unlocked(host);
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + (q_w + q_gap) * 3.0, y3, q_w, row_h],
                Text::literal("↻ 刷新素材"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        let dir = host.config_dir().to_path_buf();
                        sh.editing.images = crate::config::scan_images(&dir);
                        sh.editing.musics = crate::config::scan_music(&dir);
                        sh.editing.folder_hint = crate::config::primary_puzzle_dir_hint(&dir);
                        sh.editing.preview_dirty = true;
                        let imgs = sh.editing.images.len().saturating_sub(1);
                        let tracks = sh.editing.musics.len().saturating_sub(9);
                        sh.editing.status_line =
                            format!("已刷新：{imgs} 张自定义图片 · {tracks} 首本地音乐");
                    }
                    request_refresh();
                },
            ));
        }

        SettingsTab::Space => {
            let step = 24.0;
            let val_w = (half_w - step * 2.0 - 6.0).max(60.0);

            // Row 1: Grid + Tilt
            let y1 = lay.body_y;
            event.widgets.add_button(Button::new(
                [lay.x0, y1, half_w, row_h],
                Text::literal(format!("拼图网格：{}", cfg.grid_label())),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.cycle_grid();
                        let lbl = sh.editing.config.grid_label();
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!("拼图网格：{lbl}"));
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [rx, y1, half_w, row_h],
                Text::literal(format!("画布仰角：{}", cfg.tilt.label())),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.tilt = sh.editing.config.tilt.next();
                        let lbl = sh.editing.config.tilt.label();
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!("画布仰角：{lbl}"));
                    }
                },
            ));

            // Row 2: Width stepper + Height stepper
            let y2 = y1 + row_gap;
            event.widgets.add_button(Button::new(
                [lay.x0, y2, step, row_h],
                Text::literal("-"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.adjust_width(-2.0);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + step + 3.0, y2, val_w, row_h],
                Text::literal(format!("宽度：{:.0} 格", cfg.width_blocks)),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.width_blocks = 18.0;
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal("宽度：18 格");
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + step + val_w + 6.0, y2, step, row_h],
                Text::literal("+"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.adjust_width(2.0);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));

            event.widgets.add_button(Button::new(
                [rx, y2, step, row_h],
                Text::literal("-"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.adjust_height(-2.0);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [rx + step + 3.0, y2, val_w, row_h],
                Text::literal(format!("升空：{:.0} 格", cfg.height_offset)),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.height_offset = 18.0;
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal("升空：18 格");
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [rx + step + val_w + 6.0, y2, step, row_h],
                Text::literal("+"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.adjust_height(2.0);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));

            // Row 3: Distance stepper + Facing
            let y3 = y2 + row_gap;
            event.widgets.add_button(Button::new(
                [lay.x0, y3, step, row_h],
                Text::literal("-"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.adjust_distance(-2.0);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + step + 3.0, y3, val_w, row_h],
                Text::literal(format!("距离：{:.0} 格", cfg.forward_offset)),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.forward_offset = 14.0;
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal("距离：14 格");
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [lay.x0 + step + val_w + 6.0, y3, step, row_h],
                Text::literal("+"),
                move |_, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.adjust_distance(2.0);
                        sh.save_editing(host.config_dir());
                    }
                    request_refresh();
                },
            ));

            event.widgets.add_button(Button::new(
                [rx, y3, half_w, row_h],
                Text::literal(format!("朝向：{}", cfg.facing.label())),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.facing = sh.editing.config.facing.next();
                        let lbl = sh.editing.config.facing.label();
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!("朝向：{lbl}"));
                    }
                },
            ));
        }

        SettingsTab::Effects => {
            // Row 1: Shader HDR/Bloom Profile + Play Mode (Single Stay / Auto Dissolve / Slideshow)
            let y1 = lay.body_y;
            event.widgets.add_button(Button::new(
                [lay.x0, y1, half_w, row_h],
                Text::literal(format!("光影适配：{}", cfg.shader_profile.label())),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.shader_profile = sh.editing.config.shader_profile.next();
                        let lbl = sh.editing.config.shader_profile.label();
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!("光影适配：{lbl}"));
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [rx, y1, half_w, row_h],
                Text::literal(format!("播放模式：{}", play_mode_label(&cfg))),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        cycle_play_mode(&mut sh.editing.config);
                        let lbl = play_mode_label(&sh.editing.config);
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!("播放模式：{lbl}"));
                    }
                },
            ));

            // Row 2: Duration + Fireworks & Lanterns
            let y2 = y1 + row_gap;
            event.widgets.add_button(Button::new(
                [lay.x0, y2, half_w, row_h],
                Text::literal(format!("演出节奏：{}", cfg.duration.label())),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.duration = sh.editing.config.duration.next();
                        let lbl = sh.editing.config.duration.label();
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!("演出节奏：{lbl}"));
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [rx, y2, half_w, row_h],
                Text::literal(format!(
                    "烟花与孔明灯：{}",
                    if cfg.fireworks { "开启" } else { "关闭" }
                )),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.fireworks = !sh.editing.config.fireworks;
                        let on = sh.editing.config.fireworks;
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!(
                            "烟花与孔明灯：{}",
                            if on { "开启" } else { "关闭" }
                        ));
                    }
                },
            ));

            // Row 3: Seamless finish + Glowing 3D sky subtitles
            let y3 = y2 + row_gap;
            event.widgets.add_button(Button::new(
                [lay.x0, y3, half_w, row_h],
                Text::literal(format!(
                    "拼完无缝融合：{}",
                    if cfg.seamless_finish {
                        "开启"
                    } else {
                        "关闭"
                    }
                )),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.seamless_finish = !sh.editing.config.seamless_finish;
                        let on = sh.editing.config.seamless_finish;
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!(
                            "拼完无缝融合：{}",
                            if on { "开启" } else { "关闭" }
                        ));
                    }
                },
            ));
            event.widgets.add_button(Button::new(
                [rx, y3, half_w, row_h],
                Text::literal(format!(
                    "夜空发光字幕：{}",
                    if cfg.subtitles { "开启" } else { "关闭" }
                )),
                move |state, host| {
                    if let Ok(mut sh) = SHARED.lock() {
                        sh.editing.config.subtitles = !sh.editing.config.subtitles;
                        let on = sh.editing.config.subtitles;
                        sh.save_editing(host.config_dir());
                        state.message = Text::literal(format!(
                            "夜空发光字幕：{}",
                            if on { "开启" } else { "关闭" }
                        ));
                    }
                },
            ));
        }
    }

    // ---- Bottom Action Bar (always visible) ----
    let trigger_w = (lay.w * 0.38).floor();
    let act_w = ((lay.w - trigger_w - 12.0) / 3.0).floor();

    event.widgets.add_button(Button::new(
        [lay.x0, lay.footer_y, trigger_w, row_h],
        Text::literal("▶ 触发拼图演出"),
        move |_, host| {
            let params = if let Ok(mut sh) = SHARED.lock() {
                let dir = host.config_dir().to_path_buf();
                sh.save_editing(&dir);
                Some((
                    sh.editing.dimension.clone(),
                    sh.editing.pos,
                    sh.editing.config.clone(),
                ))
            } else {
                None
            };
            let result = match params {
                Some((dim, pos, cfg)) => crate::request_trigger_show(host, &dim, pos, &cfg),
                None => Err("内部状态锁定失败".to_owned()),
            };
            match result {
                Ok(msg) => {
                    let _ = host.chat_line(Text::literal(msg));
                    host.close_screen();
                }
                Err(err) => {
                    let _ = host.chat_line(Text::literal(format!("§c[粒子拼图] {err}")));
                }
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + trigger_w + 4.0, lay.footer_y, act_w, row_h],
        Text::literal("✦ 消散"),
        move |_, host| {
            crate::request_dissolve_show(host);
            host.close_screen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + trigger_w + act_w + 8.0, lay.footer_y, act_w, row_h],
        Text::literal("■ 停止"),
        move |_, host| {
            crate::request_stop_show(host);
            host.close_screen();
        },
    ));
    event.widgets.add_button(Button::new(
        [
            lay.x0 + trigger_w + act_w * 2.0 + 12.0,
            lay.footer_y,
            act_w,
            row_h,
        ],
        Text::literal("完成"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.save_editing(host.config_dir());
            }
            host.close_screen();
        },
    ));
}

/// Draw clean dark glass panel, framed live preview thumbnail, active tab underline and crisp labels
/// strictly UNDER mounted widgets!
pub fn render_background(host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let [sw, sh] = event.draw.size();
    let lay = compute_layout(sw, sh);

    // Outer glass panel
    let card = [lay.x0 - 12.0, lay.y0 - 8.0, lay.w + 24.0, lay.h + 12.0];
    event.draw.fill(card, 0xD412_0F22);
    event
        .draw
        .fill([card[0], card[1], card[2], 2.0], 0xFF9E_7BFF);
    event.draw.fill(
        [card[0], card[1] + card[3] - 1.0, card[2], 1.0],
        0x885A_4E90,
    );
    event
        .draw
        .fill([card[0], card[1], 1.0, card[3]], 0x885A_4E90);
    event.draw.fill(
        [card[0] + card[2] - 1.0, card[1], 1.0, card[3]],
        0x885A_4E90,
    );

    // Soft divider above & below body area
    event
        .draw
        .fill([lay.x0, lay.body_y - 6.0, lay.w, 1.0], 0x44A0_90FF);
    event
        .draw
        .fill([lay.x0, lay.footer_y - 8.0, lay.w, 1.0], 0x44A0_90FF);

    // Thumbnail frame on top-left
    let p = lay.preview_rect;
    event.draw.fill(
        [p[0] - 1.0, p[1] - 1.0, p[2] + 2.0, p[3] + 2.0],
        0xFFC4_A8FF,
    );
    event.draw.fill(p, 0xFF17_1428);

    let (title, subtitle, footer, preview_ready, active_tab) = if let Ok(sh) = SHARED.lock() {
        let [bx, by, bz] = sh.editing.pos;
        let title = format!("粒子拼图投影仪  ({bx}, {by}, {bz})");
        let sub = if sh.editing.status_line.is_empty() {
            match sh.editing.tab {
                SettingsTab::Media => {
                    format!(
                        "图片/字幕：{}/  ·  音乐：{}/music/",
                        sh.editing.folder_hint, sh.editing.folder_hint
                    )
                }
                SettingsTab::Space => "调整拼图块数、空中位置、尺寸与俯倾视角".to_owned(),
                SettingsTab::Effects => {
                    "支持光影 HDR 泛光、相册连播、LRC 字幕与联机同步".to_owned()
                }
            }
        } else {
            sh.editing.status_line.clone()
        };
        let footer =
            "潜行右键方块可贴原版按钮或接红石，按下自动发射光束并同步给联机队友".to_owned();
        (title, sub, footer, sh.editing.preview_ready, sh.editing.tab)
    } else {
        (
            "粒子拼图投影仪".to_owned(),
            String::new(),
            String::new(),
            false,
            SettingsTab::Media,
        )
    };

    // Active tab glowing indicator underline
    let tab_idx = match active_tab {
        SettingsTab::Media => 0,
        SettingsTab::Space => 1,
        SettingsTab::Effects => 2,
    };
    let active_x = lay.tab_x + (lay.tab_w + 4.0) * tab_idx as f32;
    event
        .draw
        .fill([active_x, lay.tab_y + 21.0, lay.tab_w, 2.0], 0xFFFF_D86B);

    let _ = event.draw.draw_gui(&mut |canvas| {
        if preview_ready && let Ok(preview_id) = Identifier::parse(PREVIEW_TEX_ID) {
            let _ = canvas.texture(
                &preview_id,
                p,
                GuiBlitRegion {
                    uv: [0.0, 0.0],
                    src: [96, 96],
                    tex: [96, 96],
                },
                0xFFFF_FFFF,
            );
        }
        // Left-aligned header next to thumbnail preview (clean and never off-center!)
        let hdr_w = lay.w - lay.preview_rect[2] - 12.0;
        canvas.text_with_word_wrap(
            &Text::literal(&title),
            [lay.tab_x, lay.y0 + 2.0],
            TextLayoutSpec {
                max_width: hdr_w,
                align: TextAlign::Left,
                scale: 1.0,
            },
            0xFFFF_E68F,
            true,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(&subtitle),
            [lay.tab_x, lay.y0 + 14.0],
            TextLayoutSpec {
                max_width: hdr_w,
                align: TextAlign::Left,
                scale: 0.74,
            },
            0xFFB8_C8FF,
            false,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(&footer),
            [lay.x0, lay.footer_y + 26.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Left,
                scale: 0.72,
            },
            0xFF9E_AACF,
            false,
        )?;
        Ok(())
    });
}
