//! Clean single-page Chinese Sky Painter Palette UI (`v0.1.0`):
//! - Row 1: [笔刷：流光丝带] [颜色：七彩流光] (with live color accent bar)
//! - Row 2: [对称：自由绘制] [粗细：适中] [画距：适中 5.5格]
//! - Row 3: [↩ 撤销上一笔] [▶ 重播绘制] [⌖ 重置对称中心]
//! - Row 4: [◀] 作品选择 [▶] [📂 读取]
//! - Footer: [💾 保存作品] [🗑 消散清空] [完成]

use crate::{MOD_ID, SHARED};
use mod_api::client::widgets::Button;
use mod_api::{
    ClientHost, ScreenInitPostEvent, ScreenRenderBackgroundEvent, Text, TextAlign, TextLayoutSpec,
};

#[derive(Clone, Debug, Default)]
pub struct PaletteUiState {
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
    let w = (sw - 30.0).clamp(304.0, 396.0);
    let h = 210.0;
    let x0 = ((sw - w) * 0.5).floor();
    let y0 = ((sh - h) * 0.5).max(12.0).floor();
    let body_y = y0 + 38.0;
    let footer_y = y0 + 168.0;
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

    // ---- Row 1: Brush Style + Color ----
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

    // ---- Row 2: Symmetry + Width + Distance ----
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

    // ---- Row 3: Undo + Replay + Reset Symmetry Anchor ----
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

    // ---- Row 4: Blueprint Selector + Load ----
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

    // ---- Footer: Save | Dissolve Clear | Done ----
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

    let (accent, stroke_cnt, status) = SHARED
        .lock()
        .map(|s| {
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
            (s.settings.color.preview_argb(), cnt, sub)
        })
        .unwrap_or((0xFF7A_ECFF, 0, String::new()));
    let _ = stroke_cnt;

    // Glass card with live brush-color top highlight bar!
    let card = [lay.x0 - 12.0, lay.y0 - 8.0, lay.w + 24.0, lay.h + 10.0];
    event.draw.fill(card, 0xD610_1426);
    event.draw.fill([card[0], card[1], card[2], 2.0], accent);
    event.draw.fill(
        [card[0], card[1] + card[3] - 1.0, card[2], 1.0],
        0x8848_6898,
    );
    event
        .draw
        .fill([card[0], card[1], 1.0, card[3]], 0x8848_6898);
    event.draw.fill(
        [card[0] + card[2] - 1.0, card[1], 1.0, card[3]],
        0x8848_6898,
    );

    event
        .draw
        .fill([lay.x0, lay.body_y - 6.0, lay.w, 1.0], 0x4480_C8FF);
    event
        .draw
        .fill([lay.x0, lay.footer_y - 7.0, lay.w, 1.0], 0x4480_C8FF);

    let _ = event.draw.draw_gui(&mut |canvas| {
        canvas.text_with_word_wrap(
            &Text::literal("星光画师 · 3D 空中绘光笔"),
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
            &Text::literal(&status),
            [lay.x0, lay.y0 + 17.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Left,
                scale: 0.74,
            },
            0xFFB2_D8FF,
            false,
        )?;
        canvas.text_with_word_wrap(
            &Text::literal(
                "作品保存目录：Starling/skypaint/ · 指令 /paint undo|replay|save|load|clear",
            ),
            [lay.x0, lay.footer_y + 24.0],
            TextLayoutSpec {
                max_width: lay.w,
                align: TextAlign::Left,
                scale: 0.70,
            },
            0xFF94_B0CC,
            false,
        )?;
        Ok(())
    });
}
