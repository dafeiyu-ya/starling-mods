//! Clean single-page Chinese UIs for Sky Painter v0.2.0:
//! 1. `UiScreenMode::LightPalette` — Art Palette for「星光画笔」
//! 2. `UiScreenMode::WordGrimoire` — Spirit Word Grimoire for「言灵符笔」

use crate::words::SpiritWord;
use crate::{MOD_ID, SHARED};
use mod_api::client::widgets::Button;
use mod_api::{
    ClientHost, ScreenInitPostEvent, ScreenRenderBackgroundEvent, Text, TextAlign, TextLayoutSpec,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiScreenMode {
    #[default]
    LightPalette,
    WordGrimoire,
}

#[derive(Clone, Debug, Default)]
pub struct PaletteUiState {
    pub mode: UiScreenMode,
    pub blueprints: Vec<String>,
    pub selected_idx: usize,
    pub status_line: String,
}

impl PaletteUiState {
    pub fn current_blueprint(&self) -> Option<&str> {
        self.blueprints.get(self.selected_idx).map(String::as_str)
    }

    pub fn step_blueprint(&mut self, delta: isize) {
        if self.blueprints.is_empty() {
            return;
        }
        let len = self.blueprints.len() as isize;
        self.selected_idx = (self.selected_idx as isize + delta).rem_euclid(len) as usize;
    }
}

struct Layout {
    x0: f32,
    y0: f32,
    w: f32,
    h: f32,
    body_y: f32,
    footer_y: f32,
}

fn compute_layout(sw: f32, sh: f32) -> Layout {
    let w = (sw - 30.0).clamp(308.0, 404.0);
    let h = 212.0;
    let x0 = ((sw - w) * 0.5).floor();
    let y0 = ((sh - h) * 0.5).max(12.0).floor();
    let body_y = y0 + 38.0;
    let footer_y = y0 + 170.0;
    Layout {
        x0,
        y0,
        w,
        h,
        body_y,
        footer_y,
    }
}

pub fn init_screen(host: &dyn ClientHost, event: &mut ScreenInitPostEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let mode = SHARED
        .lock()
        .map(|s| s.ui.mode)
        .unwrap_or(UiScreenMode::LightPalette);
    match mode {
        UiScreenMode::LightPalette => init_light_palette(event),
        UiScreenMode::WordGrimoire => init_word_grimoire(event),
    }
}

fn init_word_grimoire(event: &mut ScreenInitPostEvent<'_>) {
    let lay = compute_layout(event.screen.rect[2], event.screen.rect[3]);
    let row_h = 22.0;
    let row_gap = 28.0;
    let t_gap = 6.0;
    let t_w = ((lay.w - t_gap * 2.0) / 3.0).floor();

    let cfg = SHARED
        .lock()
        .map(|s| s.settings.clone())
        .unwrap_or_default();

    let request_refresh = || {
        if let Ok(mut sh) = SHARED.lock() {
            sh.pending_reopen = true;
        }
    };

    // Row 1 & Row 2: The 6 Spirit Words (`杀/治/雷` and `火/镇/起`)
    for (idx, word) in SpiritWord::ALL.iter().copied().enumerate() {
        let row = idx / 3;
        let col = idx % 3;
        let bx = lay.x0 + (t_w + t_gap) * (col as f32);
        let by = lay.body_y + row_gap * (row as f32);
        let selected = cfg.word == word;
        let label = if selected {
            format!("✦ {}", word.title())
        } else {
            word.title().to_owned()
        };
        event.widgets.add_button(Button::new(
            [bx, by, t_w, row_h],
            Text::literal(label),
            move |_, host| {
                if let Ok(mut sh) = SHARED.lock() {
                    sh.settings.word = word;
                    sh.settings.save(host.config_dir());
                    sh.ui.status_line = format!("已切换真言 {}：{}", word.title(), word.desc());
                }
                let _ = host.set_overlay_message(
                    Text::literal(format!("§6[言灵符笔] §f当前真言：§e{}", word.title())),
                    false,
                );
                request_refresh();
            },
        ));
    }

    // Row 3: Terrain Destroy Mode + Power Tier + Character Scale
    let y3 = lay.body_y + row_gap * 2.0 + 4.0;
    event.widgets.add_button(Button::new(
        [lay.x0, y3, t_w, row_h],
        Text::literal(format!("地形：{}", cfg.destroy_mode.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.destroy_mode = sh.settings.destroy_mode.next();
                let lbl = sh.settings.destroy_mode.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("地形：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + t_w + t_gap, y3, t_w, row_h],
        Text::literal(format!("威力：{}", cfg.power.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.power = sh.settings.power.next();
                let lbl = sh.settings.power.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("威力：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (t_w + t_gap) * 2.0, y3, t_w, row_h],
        Text::literal(format!("字号：{}", cfg.word_scale.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.word_scale = sh.settings.word_scale.next();
                let lbl = sh.settings.word_scale.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("字号：{lbl}"));
            }
        },
    ));

    // Footer: Instant Cast Current Word | Switch to Art Palette | Done
    let half_w = ((lay.w - 8.0) * 0.5).floor();
    event.widgets.add_button(Button::new(
        [lay.x0, lay.footer_y, half_w, 20.0],
        Text::literal(format!("⚡ 立即释放 {}", cfg.word.glyph_char())),
        move |_, host| {
            crate::cast_selected_word_now(host);
            host.mod_screen_close(MOD_ID);
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + half_w + 8.0, lay.footer_y, half_w, 20.0],
        Text::literal("完成"),
        move |_, host| {
            host.mod_screen_close(MOD_ID);
        },
    ));
}

fn init_light_palette(event: &mut ScreenInitPostEvent<'_>) {
    let lay = compute_layout(event.screen.rect[2], event.screen.rect[3]);
    let row_h = 20.0;
    let row_gap = 28.0;

    let (cfg, bp_label) = SHARED
        .lock()
        .map(|s| {
            let lbl =
                s.ui.current_blueprint()
                    .map(|n| format!("作品：{n}"))
                    .unwrap_or_else(|| "作品：暂无已保存蓝图".to_owned());
            (s.settings.clone(), lbl)
        })
        .unwrap_or_default();

    let request_refresh = || {
        if let Ok(mut sh) = SHARED.lock() {
            sh.pending_reopen = true;
        }
    };

    let y1 = lay.body_y;
    let half_w = ((lay.w - 8.0) * 0.5).floor();
    let rx = lay.x0 + half_w + 8.0;

    event.widgets.add_button(Button::new(
        [lay.x0, y1, half_w, row_h],
        Text::literal(format!("笔刷：{}", cfg.style.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.style = sh.settings.style.next();
                let lbl = sh.settings.style.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("笔刷：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [rx, y1, half_w, row_h],
        Text::literal(format!("颜色：{}", cfg.color.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.color = sh.settings.color.next();
                let lbl = sh.settings.color.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("颜色：{lbl}"));
            }
        },
    ));

    let y2 = y1 + row_gap;
    let t_gap = 6.0;
    let t_w = ((lay.w - t_gap * 2.0) / 3.0).floor();

    event.widgets.add_button(Button::new(
        [lay.x0, y2, t_w, row_h],
        Text::literal(format!("对称：{}", cfg.symmetry.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.symmetry = sh.settings.symmetry.next();
                let lbl = sh.settings.symmetry.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("对称：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + t_w + t_gap, y2, t_w, row_h],
        Text::literal(format!("粗细：{}", cfg.width.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.width = sh.settings.width.next();
                let lbl = sh.settings.width.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("粗细：{lbl}"));
            }
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (t_w + t_gap) * 2.0, y2, t_w, row_h],
        Text::literal(format!("画距：{}", cfg.distance.label())),
        move |state, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.settings.distance = sh.settings.distance.next();
                let lbl = sh.settings.distance.label();
                sh.settings.save(host.config_dir());
                state.message = Text::literal(format!("画距：{lbl}"));
            }
        },
    ));

    let y3 = y2 + row_gap;
    event.widgets.add_button(Button::new(
        [lay.x0, y3, t_w, row_h],
        Text::literal("↩ 撤销上一笔"),
        move |_, host| {
            crate::request_undo(host);
            host.mod_screen_close(MOD_ID);
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + t_w + t_gap, y3, t_w, row_h],
        Text::literal("▶ 重播绘制"),
        move |_, host| {
            crate::request_replay(host);
            host.mod_screen_close(MOD_ID);
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (t_w + t_gap) * 2.0, y3, t_w, row_h],
        Text::literal("⌖ 重置对称轴"),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.canvas.reset_anchor();
                sh.ui.status_line = "已重置对称中心，下一笔将以当前视角建立对称轴".to_owned();
            }
            let _ = host.set_overlay_message(
                Text::literal("§b[星光画师] §f对称中心已重置，下一笔将以当前位置居中"),
                false,
            );
            request_refresh();
        },
    ));

    let y4 = y3 + row_gap;
    let arrow = 24.0;
    let load_w = 64.0;
    let bp_w = (lay.w - arrow * 2.0 - load_w - 12.0).max(110.0);

    event.widgets.add_button(Button::new(
        [lay.x0, y4, arrow, row_h],
        Text::literal("◀"),
        move |_, _| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.ui.step_blueprint(-1);
            }
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + arrow + 4.0, y4, bp_w, row_h],
        Text::literal(bp_label),
        move |_, host| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.ui.blueprints = crate::config::scan_blueprints(host.config_dir());
                sh.ui.step_blueprint(1);
            }
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + arrow + bp_w + 8.0, y4, arrow, row_h],
        Text::literal("▶"),
        move |_, _| {
            if let Ok(mut sh) = SHARED.lock() {
                sh.ui.step_blueprint(1);
            }
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + arrow * 2.0 + bp_w + 12.0, y4, load_w, row_h],
        Text::literal("📂 读取"),
        move |_, host| {
            let name = SHARED
                .lock()
                .ok()
                .and_then(|s| s.ui.current_blueprint().map(str::to_owned));
            if let Some(n) = name {
                crate::load_blueprint_unlocked(host, &n);
                host.mod_screen_close(MOD_ID);
            } else {
                let _ = host.set_overlay_message(
                    Text::literal("§b[星光画师] §7暂无已保存的作品可读取"),
                    false,
                );
            }
        },
    ));

    event.widgets.add_button(Button::new(
        [lay.x0, lay.footer_y, t_w, row_h],
        Text::literal("💾 保存作品"),
        move |_, host| {
            crate::save_current_artwork_unlocked(host, None);
            request_refresh();
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + t_w + t_gap, lay.footer_y, t_w, row_h],
        Text::literal("🗑 消散清空"),
        move |_, host| {
            crate::request_clear(host);
            host.mod_screen_close(MOD_ID);
        },
    ));
    event.widgets.add_button(Button::new(
        [lay.x0 + (t_w + t_gap) * 2.0, lay.footer_y, t_w, row_h],
        Text::literal("完成"),
        move |_, host| {
            host.mod_screen_close(MOD_ID);
        },
    ));
}

pub fn render_background(host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
    if host.mod_screen() != Some(MOD_ID) {
        return;
    }
    let [sw, sh] = event.draw.size();
    let lay = compute_layout(sw, sh);

    let (mode, accent, title, subtitle, foot_tip) = SHARED
        .lock()
        .map(|s| match s.ui.mode {
            UiScreenMode::WordGrimoire => {
                let sub = if s.ui.status_line.is_empty() {
                    format!("{}：{}", s.settings.word.title(), s.settings.word.desc())
                } else {
                    s.ui.status_line.clone()
                };
                (
                    UiScreenMode::WordGrimoire,
                    s.settings.word.preview_argb(),
                    "言灵符笔 · 虚空写字施法阁".to_owned(),
                    sub,
                    "按住右键在空中挥毫写字，松手即沿准星破空飞出 · 快捷切换：/word 杀|治|雷|火|镇|起"
                        .to_owned(),
                )
            }
            UiScreenMode::LightPalette => {
                let cnt = s
                    .canvas
                    .strokes
                    .iter()
                    .filter(|st| st.dimension == s.last_dimension)
                    .count();
                let sub = if s.ui.status_line.is_empty() {
                    format!("当前夜空已有 {cnt} 条光轨 · 按住右键挥笔作画，潜行右键开调色板")
                } else {
                    s.ui.status_line.clone()
                };
                (
                    UiScreenMode::LightPalette,
                    s.settings.color.preview_argb(),
                    "星光画师 · 3D 空中绘光笔".to_owned(),
                    sub,
                    "作品保存目录：Starling/skypaint/ · 指令 /paint undo|replay|save|load|clear"
                        .to_owned(),
                )
            }
        })
        .unwrap_or((
            UiScreenMode::LightPalette,
            0xFF7A_ECFF,
            "星光画师".to_owned(),
            String::new(),
            String::new(),
        ));

    let bg_color = if mode == UiScreenMode::WordGrimoire {
        0xDC1B_0F1A
    } else {
        0xD610_1426
    };
    let border_col = if mode == UiScreenMode::WordGrimoire {
        0x99B8_7A48
    } else {
        0x8848_6898
    };

    let card = [lay.x0 - 12.0, lay.y0 - 8.0, lay.w + 24.0, lay.h + 10.0];
    event.draw.fill(card, bg_color);
    event.draw.fill([card[0], card[1], card[2], 2.0], accent);
    event
        .draw
        .fill([card[0], card[1] + card[3] - 1.0, card[2], 1.0], border_col);
    event
        .draw
        .fill([card[0], card[1], 1.0, card[3]], border_col);
    event
        .draw
        .fill([card[0] + card[2] - 1.0, card[1], 1.0, card[3]], border_col);

    event
        .draw
        .fill([lay.x0, lay.body_y - 6.0, lay.w, 1.0], 0x44FF_D488);
    event
        .draw
        .fill([lay.x0, lay.footer_y - 7.0, lay.w, 1.0], 0x44FF_D488);

    let _ = event.draw.draw_gui(&mut |canvas| {
        canvas.text_with_word_wrap(
            &Text::literal(&title),
            [lay.x0, lay.y0 + 1.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Left,
                scale: 1.05,
            },
            0xFFFF_EC9E,
            true,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(&subtitle),
            [lay.x0, lay.y0 + 17.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Left,
                scale: 0.74,
            },
            0xFFE2_D6FF,
            false,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(&foot_tip),
            [lay.x0, lay.footer_y + 24.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Left,
                scale: 0.68,
            },
            0xFFB8_B8CC,
            false,
        )?;
        Ok(())
    });
}
