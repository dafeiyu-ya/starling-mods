//! Ultra-clean SINGLE-PAGE Chinese UI for the Particle Puzzle Projector (`v0.5.0`):
//! - Live thumbnail preview on top-left + 5 clean, roomy rows + bottom action bar:
//!   Row 1: [◀] 图片选择 [▶] [↻ 刷新]
//!   Row 2: [◀] 音乐选择 [▶] [♪ 试听 / ■ 停听]
//!   Row 3: [夜空字幕输入框 (支持中文输入法，多句用 | 分隔，留空读 .lrc/.txt)]  [字色：金紫星光]
//!   Row 4: [模式：烟花绽放 / 星盘光束]  [亮度：柔和(防过曝) / 光影适中 / 夜空明亮]
//!   Row 5: [播放：单张停留 / 单张消散 / 相册连播]  [谢幕：星尘消散 / 烟花谢幕]  [音量：80%]

use crate::config::{ImageEntry, MusicEntry, PlayMode, ProjectorConfig};
use crate::renderer::PREVIEW_TEX_ID;
use crate::{MOD_ID, SHARED};
use mod_api::client::widgets::Button;
use mod_api::{
    ClientHost, GuiBlitRegion, Identifier, ScreenInitPostEvent, ScreenRenderBackgroundEvent, Text,
    TextAlign, TextLayoutSpec,
};

#[derive(Clone, Debug, Default)]
pub struct EditingSession {
    pub dimension: String,
    pub pos: [i32; 3],
    pub config: ProjectorConfig,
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
    hdr_x: f32,
    body_y: f32,
    footer_y: f32,
}

fn compute_layout(sw: f32, sh: f32) -> PanelLayout {
    let w = (sw - 28.0).clamp(306.0, 404.0);
    let h = 226.0;
    let x0 = ((sw - w) * 0.5).floor();
    let y0 = ((sh - h) * 0.5).max(10.0).floor();
    let thumb = 36.0;
    let preview_rect = [x0, y0 + 2.0, thumb, thumb];
    let hdr_x = x0 + thumb + 10.0;
    let body_y = y0 + 46.0;
    let footer_y = y0 + 186.0;
    PanelLayout {
        x0,
        y0,
        w,
        h,
        preview_rect,
        hdr_x,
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
    let row_gap = 26.0;

    let (snap, previewing, is_paused) = SHARED
        .lock()
        .map(|s| {
            (
                s.editing.clone(),
                s.previewing_music,
                s.active_show.as_ref().is_some_and(|a| a.paused),
            )
        })
        .unwrap_or_default();
    let cfg = snap.config.clone();

    let request_refresh = || {
        if let Ok(mut sh) = SHARED.lock() {
            sh.pending_reopen = true;
        }
    };

    let arrow = 24.0;
    let side_btn = 64.0;
    let main_w = (lay.w - arrow * 2.0 - side_btn - 12.0).max(120.0);

    // ---- Row 1: Image Selector + Refresh ----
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
    event.widgets.add_button(Button::new(
        [lay.x0 + arrow * 2.0 + main_w + 12.0, y1, side_btn, row_h],
        Text::literal("↻ 刷新"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                let dir = host.config_dir().to_path_buf();
                sh.editing.images = crate::config::scan_images(&dir);
                sh.editing.musics = crate::config::scan_music(&dir);
                sh.editing.folder_hint = crate::config::primary_puzzle_dir_hint(&dir);
                sh.editing.preview_dirty = true;
                let imgs = sh.editing.images.len().saturating_sub(1);
                let tracks = sh.editing.musics.len().saturating_sub(9);
                sh.editing.status_line = format!("已刷新：{imgs} 张图片 · {tracks} 首本地音乐");
            }
            request_refresh();
        },
    ));

    // ---- Row 2: Music Selector + Toggleable Preview / Stop Button ----
    let y2 = y1 + row_gap;
    event.widgets.add_button(Button::new(
        [lay.x0, y2, arrow, row_h],
        Text::literal("◀"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.step_music(-1);
                sh.save_editing(host.config_dir());
            }
            crate::switch_preview_music_if_active_unlocked(host);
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
            crate::switch_preview_music_if_active_unlocked(host);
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
            crate::switch_preview_music_if_active_unlocked(host);
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + arrow * 2.0 + main_w + 12.0, y2, side_btn, row_h],
        Text::literal(if previewing {
            "■ 停听"
        } else {
            "♪ 试听"
        }),
        move |_, host| {
            crate::toggle_preview_music_unlocked(host);
            request_refresh();
        },
    ));

    // ---- Row 3: Android-Friendly Sky Subtitle (Clipboard 1-Tap Paste + Clear + Glow Color) ----
    // Note: Starling Android's TextMirror currently handles Chinese IME on vanilla Chat/Sign fields
    // while mod TextFields fall back to NativeActivity (which drops CJK IME commits). Using 1-tap
    // clipboard paste (`host.clipboard_text()`) + `/puzzle text <文字>` works 100% with every Chinese IME!
    let y3 = y2 + row_gap;
    let paste_w = 54.0;
    let clear_w = 42.0;
    let color_btn_w = 90.0;
    let sub_disp_w = (lay.w - paste_w - clear_w - color_btn_w - 12.0).max(110.0);

    let sub_preview = if cfg.custom_text.trim().is_empty() {
        "字幕：无（点此切模板或粘贴）".to_owned()
    } else {
        let trimmed = cfg.custom_text.trim();
        let short: String = trimmed.chars().take(11).collect();
        if trimmed.chars().count() > 11 {
            format!("字幕：{short}…")
        } else {
            format!("字幕：{short}")
        }
    };

    event.widgets.add_button(Button::new(
        [lay.x0, y3, sub_disp_w, row_h],
        Text::literal(sub_preview),
        move |_, host| {
            const PRESETS: &[&str] = &[
                "",
                "祝你生日快乐，岁岁常欢愉",
                "星河滚烫，你是人间理想",
                "新年快乐，万事顺遂",
                "愿此间星海，永远为你闪耀",
            ];
            if let Ok(mut guard) = SHARED.lock() {
                let sh = &mut *guard;
                let cur = sh.editing.config.custom_text.trim();
                let next_idx = PRESETS
                    .iter()
                    .position(|&p| p == cur)
                    .map_or(1, |i| (i + 1) % PRESETS.len());
                let chosen = PRESETS[next_idx];
                sh.editing.config.custom_text = chosen.to_owned();
                sh.editing.config.subtitles = true;
                sh.save_editing(host.config_dir());
                let img = sh.editing.config.image_name.clone();
                let mus = sh.editing.config.music_key.clone();
                if let Some(show) = &mut sh.active_show {
                    let track = crate::subtitles::SubtitleTrack::load(
                        host.config_dir(),
                        chosen,
                        &img,
                        &mus,
                    );
                    show.set_live_subtitle(track);
                }
                sh.editing.status_line = if chosen.is_empty() {
                    "字幕已切回留空（可点「粘贴」或聊天栏 /puzzle text 自定义）".to_owned()
                } else {
                    format!("已切换快捷模板：{chosen}")
                };
            }
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + sub_disp_w + 4.0, y3, paste_w, row_h],
        Text::literal("📋 粘贴"),
        move |_, host| {
            let pasted = host.clipboard_text().unwrap_or_default();
            let clean = pasted
                .replace('\r', "")
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join(" | ");
            if clean.is_empty() {
                if let Ok(mut sh) = SHARED.lock() {
                    sh.editing.status_line =
                        "剪贴板为空：先在手机复制想显示的文字，再回来点「粘贴」".to_owned();
                }
            } else if let Ok(mut guard) = SHARED.lock() {
                let sh = &mut *guard;
                sh.editing.config.custom_text = clean.clone();
                sh.editing.config.subtitles = true;
                sh.save_editing(host.config_dir());
                let img = sh.editing.config.image_name.clone();
                let mus = sh.editing.config.music_key.clone();
                if let Some(show) = &mut sh.active_show {
                    let track = crate::subtitles::SubtitleTrack::load(
                        host.config_dir(),
                        &clean,
                        &img,
                        &mus,
                    );
                    show.set_live_subtitle(track);
                }
                let preview: String = clean.chars().take(18).collect();
                sh.editing.status_line = format!("已粘贴夜空字幕：{preview}");
            }
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + sub_disp_w + paste_w + 8.0, y3, clear_w, row_h],
        Text::literal("清空"),
        move |_, host| {
            if let Ok(mut guard) = SHARED.lock() {
                let sh = &mut *guard;
                sh.editing.config.custom_text.clear();
                sh.save_editing(host.config_dir());
                let img = sh.editing.config.image_name.clone();
                let mus = sh.editing.config.music_key.clone();
                if let Some(show) = &mut sh.active_show {
                    let track =
                        crate::subtitles::SubtitleTrack::load(host.config_dir(), "", &img, &mus);
                    show.set_live_subtitle(track);
                }
                sh.editing.status_line = "已清空自定义字幕（有同名歌词文件时自动读取）".to_owned();
            }
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [
            lay.x0 + sub_disp_w + paste_w + clear_w + 12.0,
            y3,
            color_btn_w,
            row_h,
        ],
        Text::literal(format!("字色：{}", cfg.subtitle_style.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.subtitle_style = sh.editing.config.subtitle_style.next();
                let style = sh.editing.config.subtitle_style;
                if let Some(show) = &mut sh.active_show {
                    show.subtitle_style = style;
                }
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("字色：{}", style.label()));
            }
        },
    ));

    // ---- Row 4: Launch Mode + Rhythm Duration + Shader-Calibrated Brightness (3 clean buttons) ----
    let y4 = y3 + row_gap;
    let r4_gap = 6.0;
    let r4_w = ((lay.w - r4_gap * 2.0) / 3.0).floor();

    event.widgets.add_button(Button::new(
        [lay.x0, y4, r4_w, row_h],
        Text::literal(format!("模式：{}", cfg.launch_style.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.launch_style = sh.editing.config.launch_style.next();
                let lbl = sh.editing.config.launch_style.label();
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("模式：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + r4_w + r4_gap, y4, r4_w, row_h],
        Text::literal(format!("节奏：{}", cfg.duration.short_label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.duration = sh.editing.config.duration.next();
                let lbl = sh.editing.config.duration.short_label();
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("节奏：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (r4_w + r4_gap) * 2.0, y4, r4_w, row_h],
        Text::literal(format!("亮度：{}", cfg.brightness.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.brightness = sh.editing.config.brightness.next();
                let br = sh.editing.config.brightness;
                if let Some(show) = &mut sh.active_show {
                    show.brightness = br;
                }
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("亮度：{}", br.label()));
            }
        },
    ));

    // ---- Row 5: Play Mode + Finale Curtain + Volume + Chat Tips Toggle (4 clean buttons) ----
    let y5 = y4 + row_gap;
    let q_gap = 4.0;
    let q_w = ((lay.w - q_gap * 3.0) / 4.0).floor();

    event.widgets.add_button(Button::new(
        [lay.x0, y5, q_w, row_h],
        Text::literal(format!("播放：{}", play_mode_label(&cfg))),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                cycle_play_mode(&mut sh.editing.config);
                let lbl = play_mode_label(&sh.editing.config);
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("播放：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + q_w + q_gap, y5, q_w, row_h],
        Text::literal(format!("谢幕：{}", cfg.finale_style.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.finale_style = sh.editing.config.finale_style.next();
                let fin = sh.editing.config.finale_style;
                if let Some(show) = &mut sh.active_show {
                    show.finale_style = fin;
                }
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("谢幕：{}", fin.label()));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (q_w + q_gap) * 2.0, y5, q_w, row_h],
        Text::literal(format!("音量：{}", cfg.volume_label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.cycle_music_volume();
                let lbl = sh.editing.config.volume_label();
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("音量：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (q_w + q_gap) * 3.0, y5, q_w, row_h],
        Text::literal(format!(
            "提示：{}",
            if cfg.show_chat_tips { "开" } else { "关" }
        )),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.show_chat_tips = !sh.editing.config.show_chat_tips;
                let on = sh.editing.config.show_chat_tips;
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("提示：{}", if on { "开" } else { "关" }));
            }
        },
    ));

    // ---- Bottom Action Bar (Start | Hold/Resume | Finale | Stop | Close) ----
    let trigger_w = (lay.w * 0.28).floor();
    let act_w = ((lay.w - trigger_w - 16.0) / 4.0).floor();

    event.widgets.add_button(Button::new(
        [lay.x0, lay.footer_y, trigger_w, row_h],
        Text::literal("▶ 开始演出"),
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
                Ok(Some(msg)) => {
                    let _ = host.chat_line(Text::literal(msg));
                    host.close_screen();
                }
                Ok(None) => {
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
        Text::literal(if is_paused {
            "▶ 继续"
        } else {
            "⏸ 定格"
        }),
        move |state, host| {
            let paused = SHARED
                .lock()
                .ok()
                .and_then(|mut sh| sh.active_show.as_mut().map(|s| s.toggle_pause()));
            match paused {
                Some(true) => {
                    state.message = Text::literal("▶ 继续");
                    let _ = host.set_overlay_message(
                        Text::literal(
                            "§e[粒子拼图] §a时间已定格！可自由穿梭于 3D 拼图与烟花之间拍照",
                        ),
                        false,
                    );
                }
                Some(false) => {
                    state.message = Text::literal("⏸ 定格");
                    let _ = host
                        .set_overlay_message(Text::literal("§e[粒子拼图] §f时间已恢复流动"), false);
                }
                None => {
                    let _ = host.set_overlay_message(
                        Text::literal("§e[粒子拼图] §7当前没有进行中的演出可定格"),
                        false,
                    );
                }
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + trigger_w + act_w + 8.0, lay.footer_y, act_w, row_h],
        Text::literal("✦ 谢幕"),
        move |_, host| {
            crate::request_dissolve_show(host);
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
        Text::literal("■ 停止"),
        move |_, host| {
            crate::request_stop_show(host);
            host.close_screen();
        },
    ));
    event.widgets.add_button(Button::new(
        [
            lay.x0 + trigger_w + act_w * 3.0 + 16.0,
            lay.footer_y,
            act_w,
            row_h,
        ],
        Text::literal("关闭"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.save_editing(host.config_dir());
            }
            crate::stop_preview_if_only_previewing_unlocked(host);
            host.close_screen();
        },
    ));
}

/// Draw minimal dark glass panel, framed live preview thumbnail, and crisp labels strictly UNDER widgets!
pub fn render_background(host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let [sw, sh] = event.draw.size();
    let lay = compute_layout(sw, sh);

    // Outer glass panel
    let card = [lay.x0 - 12.0, lay.y0 - 8.0, lay.w + 24.0, lay.h + 10.0];
    event.draw.fill(card, 0xD612_0F22);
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

    // Soft dividers above & below body area
    event
        .draw
        .fill([lay.x0, lay.body_y - 5.0, lay.w, 1.0], 0x44A0_90FF);
    event
        .draw
        .fill([lay.x0, lay.footer_y - 6.0, lay.w, 1.0], 0x44A0_90FF);

    // Thumbnail frame on top-left
    let p = lay.preview_rect;
    event.draw.fill(
        [p[0] - 1.0, p[1] - 1.0, p[2] + 2.0, p[3] + 2.0],
        0xFFC4_A8FF,
    );
    event.draw.fill(p, 0xFF17_1428);

    let (title, subtitle, footer, preview_ready) = if let Ok(sh) = SHARED.lock() {
        let title = "粒子拼图投影仪".to_owned();
        let sub = if sh.editing.status_line.is_empty() {
            format!(
                "目录：{}/  ·  空间位置与块数每次演出自动随机",
                sh.editing.folder_hint
            )
        } else {
            sh.editing.status_line.clone()
        };
        let footer =
            "潜行右键贴按钮或接红石触发 · 可用 /puzzle text <文字> 实时修改天空字幕".to_owned();
        (title, sub, footer, sh.editing.preview_ready)
    } else {
        (
            "粒子拼图投影仪".to_owned(),
            String::new(),
            String::new(),
            false,
        )
    };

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
        let hdr_w = lay.w - lay.preview_rect[2] - 12.0;
        canvas.text_with_word_wrap(
            &Text::literal(&title),
            [lay.hdr_x, lay.y0 + 3.0],
            TextLayoutSpec {
                max_width: hdr_w,
                align: TextAlign::Left,
                scale: 1.05,
            },
            0xFFFF_E68F,
            true,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(&subtitle),
            [lay.hdr_x, lay.y0 + 19.0],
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
            [lay.x0, lay.footer_y + 23.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Left,
                scale: 0.70,
            },
            0xFF9E_AACF,
            false,
        )?;
        Ok(())
    });
}
