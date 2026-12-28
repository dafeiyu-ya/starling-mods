//! Upgraded Chinese settings screen for the Particle Puzzle Projector (`v0.2.0`):
//! - Background panel, framed preview thumbnail, centered titles & tips render in
//!   `screen_render_background` (strictly UNDER buttons so widgets stay crisp and bright!).
//! - Live thumbnail preview of the selected photo + custom music & SFX selectors.

use crate::config::{ImageEntry, MusicEntry, ProjectorConfig};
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

struct PanelLayout {
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    preview_rect: [f32; 4],
    right_x: f32,
    right_w: f32,
}

fn compute_layout(sw: f32, sh: f32) -> PanelLayout {
    let w = (sw - 24.0).clamp(300.0, 412.0);
    let h = 212.0;
    let x0 = ((sw - w) * 0.5).floor();
    let y0 = ((sh - h) * 0.5).max(14.0).floor();
    let thumb = 46.0;
    let preview_rect = [x0, y0 + 28.0, thumb, thumb];
    let right_x = x0 + thumb + 8.0;
    let right_w = w - thumb - 8.0;
    PanelLayout {
        x0,
        y0,
        w,
        h,
        preview_rect,
        right_x,
        right_w,
    }
}

pub fn init_screen(host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }

    let lay = compute_layout(event.screen.rect[2], event.screen.rect[3]);
    let row_h = 20.0;
    let gap = 24.0;

    let snap = SHARED.lock().map(|s| s.editing.clone()).unwrap_or_default();
    let cfg = snap.config.clone();

    let request_reopen = || {
        if let Ok(mut sh) = SHARED.lock() {
            sh.pending_reopen = true;
        }
    };

    // Row 1 (beside live preview thumbnail): Image selector [◀] [Image] [▶] [刷新]
    let y1 = lay.y0 + 28.0;
    let arrow = 22.0;
    let refresh_w = 38.0;
    let img_w = (lay.right_w - arrow * 2.0 - refresh_w - 9.0).max(80.0);

    event.widgets.add_button(Button::new(
        [lay.right_x, y1, arrow, row_h],
        Text::literal("◀"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.step_image(-1);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.right_x + arrow + 3.0, y1, img_w, row_h],
        Text::literal(format!("图片：{}", snap.current_image_label())),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.step_image(1);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.right_x + arrow + img_w + 6.0, y1, arrow, row_h],
        Text::literal("▶"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.step_image(1);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [
            lay.right_x + arrow * 2.0 + img_w + 9.0,
            y1,
            refresh_w,
            row_h,
        ],
        Text::literal("刷新"),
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
                    format!("已扫描：{imgs} 张自定义图片 · {tracks} 首本地音乐");
            }
            request_reopen();
        },
    ));

    // Row 2 (beside live preview thumbnail): Music selector [◀] [Music] [▶] [音效:开/关]
    let y2 = y1 + 26.0;
    let sfx_w = 56.0;
    let music_w = (lay.right_w - arrow * 2.0 - sfx_w - 9.0).max(70.0);

    event.widgets.add_button(Button::new(
        [lay.right_x, y2, arrow, row_h],
        Text::literal("◀"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.step_music(-1);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.right_x + arrow + 3.0, y2, music_w, row_h],
        Text::literal(snap.current_music_label()),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.step_music(1);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.right_x + arrow + music_w + 6.0, y2, arrow, row_h],
        Text::literal("▶"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.step_music(1);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.right_x + arrow * 2.0 + music_w + 9.0, y2, sfx_w, row_h],
        Text::literal(format!(
            "音效:{}",
            if cfg.sound_effects { "开" } else { "关" }
        )),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.sound_effects = !sh.editing.config.sound_effects;
                let on = sh.editing.config.sound_effects;
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("音效:{}", if on { "开" } else { "关" }));
            }
        },
    ));

    // Row 3 (full width): Grid + Tilt + Width stepper
    let y3 = lay.y0 + 82.0;
    let third = ((lay.w - 8.0) / 3.0).floor();
    let step_btn = 20.0;
    let step_val = (third - step_btn * 2.0 - 4.0).max(40.0);

    event.widgets.add_button(Button::new(
        [lay.x0, y3, third, row_h],
        Text::literal(format!("网格:{}", cfg.grid_label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.cycle_grid();
                let lbl = sh.editing.config.grid_label();
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("网格:{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + third + 4.0, y3, third, row_h],
        Text::literal(format!("仰角:{}", cfg.tilt.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.tilt = sh.editing.config.tilt.next();
                let lbl = sh.editing.config.tilt.label();
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("仰角:{lbl}"));
            }
        },
    ));
    let c3 = lay.x0 + (third + 4.0) * 2.0;
    event.widgets.add_button(Button::new(
        [c3, y3, step_btn, row_h],
        Text::literal("-"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.adjust_width(-2.0);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [c3 + step_btn + 2.0, y3, step_val, row_h],
        Text::literal(format!("宽{:.0}格", cfg.width_blocks)),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.width_blocks = 18.0;
                sh.save_editing(host.config_dir());
                state.message = Text::literal("宽18格");
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [c3 + step_btn + step_val + 4.0, y3, step_btn, row_h],
        Text::literal("+"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.adjust_width(2.0);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));

    // Row 4: Height stepper + Distance stepper + Facing
    let y4 = y3 + gap;
    event.widgets.add_button(Button::new(
        [lay.x0, y4, step_btn, row_h],
        Text::literal("-"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.adjust_height(-2.0);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + step_btn + 2.0, y4, step_val, row_h],
        Text::literal(format!("高{:.0}格", cfg.height_offset)),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.height_offset = 18.0;
                sh.save_editing(host.config_dir());
                state.message = Text::literal("高18格");
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + step_btn + step_val + 4.0, y4, step_btn, row_h],
        Text::literal("+"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.adjust_height(2.0);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));

    let c2 = lay.x0 + third + 4.0;
    event.widgets.add_button(Button::new(
        [c2, y4, step_btn, row_h],
        Text::literal("-"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.adjust_distance(-2.0);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));
    event.widgets.add_button(Button::new(
        [c2 + step_btn + 2.0, y4, step_val, row_h],
        Text::literal(format!("距{:.0}格", cfg.forward_offset)),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.forward_offset = 14.0;
                sh.save_editing(host.config_dir());
                state.message = Text::literal("距14格");
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [c2 + step_btn + step_val + 4.0, y4, step_btn, row_h],
        Text::literal("+"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.adjust_distance(2.0);
                sh.save_editing(host.config_dir());
            }
            request_reopen();
        },
    ));

    event.widgets.add_button(Button::new(
        [c3, y4, third, row_h],
        Text::literal(format!("朝向:{}", cfg.facing.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.facing = sh.editing.config.facing.next();
                let lbl = sh.editing.config.facing.label();
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("朝向:{lbl}"));
            }
        },
    ));

    // Row 5: Duration + Fireworks/Lanterns + Seamless Finish + Auto Dissolve
    let y5 = y4 + gap;
    let q = ((lay.w - 12.0) / 4.0).floor();
    event.widgets.add_button(Button::new(
        [lay.x0, y5, q, row_h],
        Text::literal(cfg.duration.label()),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.duration = sh.editing.config.duration.next();
                let lbl = sh.editing.config.duration.label();
                sh.save_editing(host.config_dir());
                state.message = Text::literal(lbl);
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (q + 4.0), y5, q, row_h],
        Text::literal(format!(
            "烟花灯笼:{}",
            if cfg.fireworks { "开" } else { "关" }
        )),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.fireworks = !sh.editing.config.fireworks;
                let on = sh.editing.config.fireworks;
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("烟花灯笼:{}", if on { "开" } else { "关" }));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (q + 4.0) * 2.0, y5, q, row_h],
        Text::literal(format!(
            "无缝融合:{}",
            if cfg.seamless_finish { "开" } else { "关" }
        )),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.seamless_finish = !sh.editing.config.seamless_finish;
                let on = sh.editing.config.seamless_finish;
                sh.save_editing(host.config_dir());
                state.message = Text::literal(format!("无缝融合:{}", if on { "开" } else { "关" }));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (q + 4.0) * 3.0, y5, q, row_h],
        Text::literal(if cfg.auto_dissolve {
            "拼完:自动消散"
        } else {
            "拼完:停留展示"
        }),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.editing.config.auto_dissolve = !sh.editing.config.auto_dissolve;
                let on = sh.editing.config.auto_dissolve;
                sh.save_editing(host.config_dir());
                state.message = Text::literal(if on {
                    "拼完:自动消散"
                } else {
                    "拼完:停留展示"
                });
            }
        },
    ));

    // Row 6: Primary action bar [▶ 触发拼图演出] [✦ 消散] [■ 停止] [保存关闭]
    let y6 = y5 + gap + 6.0;
    let trigger_w = (lay.w * 0.37).floor();
    let act_w = ((lay.w - trigger_w - 12.0) / 3.0).floor();

    event.widgets.add_button(Button::new(
        [lay.x0, y6, trigger_w, row_h],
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
                Some((dim, pos, cfg)) => crate::trigger_show_unlocked(host, &dim, pos, &cfg),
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
        [lay.x0 + trigger_w + 4.0, y6, act_w, row_h],
        Text::literal("✦ 星尘消散"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock()
                && let Some(show) = &mut sh.active_show
            {
                show.begin_dissolve();
            }
            host.close_screen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + trigger_w + act_w + 8.0, y6, act_w, row_h],
        Text::literal("■ 停止演出"),
        move |_, host| {
            crate::stop_show_and_music_unlocked(host);
            host.close_screen();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + trigger_w + act_w * 2.0 + 12.0, y6, act_w, row_h],
        Text::literal("保存关闭"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.save_editing(host.config_dir());
            }
            host.close_screen();
        },
    ));
}

/// Render panel backdrop, live image thumbnail preview, and strictly centered titles UNDER widgets!
pub fn render_background(host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let [sw, sh] = event.draw.size();
    let lay = compute_layout(sw, sh);

    // Outer deep-space glass card (rendered BEFORE widgets so buttons stay crisp & bright).
    let card = [lay.x0 - 12.0, lay.y0 - 10.0, lay.w + 24.0, lay.h + 18.0];
    event.draw.fill(card, 0xD811_0E20);
    // Subtle luminous violet-gold border
    event
        .draw
        .fill([card[0], card[1], card[2], 2.0], 0xFF9E_7BFF);
    event.draw.fill(
        [card[0], card[1] + card[3] - 1.0, card[2], 1.0],
        0x8858_4A8A,
    );
    event
        .draw
        .fill([card[0], card[1], 1.0, card[3]], 0x8858_4A8A);
    event.draw.fill(
        [card[0] + card[2] - 1.0, card[1], 1.0, card[3]],
        0x8858_4A8A,
    );

    // Divider line between media preview section and layout controls
    event
        .draw
        .fill([lay.x0, lay.y0 + 77.0, lay.w, 1.0], 0x44A0_90FF);

    // Framed live image thumbnail preview box on the top-left!
    let p = lay.preview_rect;
    event.draw.fill(
        [p[0] - 1.0, p[1] - 1.0, p[2] + 2.0, p[3] + 2.0],
        0xFFA8_8CFF,
    );
    event.draw.fill(p, 0xFF14_1224);

    let (title, subtitle, footer, preview_ready) = if let Ok(sh) = SHARED.lock() {
        let [bx, by, bz] = sh.editing.pos;
        let title = format!("✦ 粒子拼图投影仪  ({bx}, {by}, {bz}) ✦");
        let sub = if sh.editing.status_line.is_empty() {
            format!(
                "图片目录：{}   ·   自定义音乐：{}/music（.ogg / .wav）",
                sh.editing.folder_hint, sh.editing.folder_hint
            )
        } else {
            sh.editing.status_line.clone()
        };
        let footer =
            "提示：潜行右键可在方块表面贴按钮，按下或接入红石即自动发射光束触发演出".to_owned();
        (title, sub, footer, sh.editing.preview_ready)
    } else {
        (
            "✦ 粒子拼图投影仪 ✦".to_owned(),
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
        // Pass left edge `lay.x0` with `max_width = lay.w` so `TextAlign::Centre` centers cleanly!
        canvas.text_with_word_wrap(
            &Text::literal(&title),
            [lay.x0, lay.y0 - 2.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Centre,
                scale: 1.0,
            },
            0xFFFF_E68F,
            true,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(&subtitle),
            [lay.x0, lay.y0 + 12.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Centre,
                scale: 0.74,
            },
            0xFFC2_CEFF,
            false,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(&footer),
            [lay.x0, lay.y0 + lay.h - 9.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Centre,
                scale: 0.72,
            },
            0xFFA6_B2D6,
            false,
        )?;
        Ok(())
    });
}
