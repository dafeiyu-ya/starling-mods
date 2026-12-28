//! Silky GPU-batched 3D light-stroke & calligraphic Spirit Word renderer (`v0.2.0`):
//! - Uses one procedural GLSL `Additive` pipeline (`sky_painter:stroke_glow`, zero textures!)
//!   to render ALL 4 brush styles, live brush nib cursors, symmetry guides, floating stardust,
//!   mid-air calligraphy writing guide + live strokes + Daoist seal rings, AND giant flying
//!   3D glowing Chinese Spirit Words (`杀/治/雷/火/镇/起`) in ONE draw call!
//! - Automatically scales additive intensity when a shader pack is active (`pack_active`).

use crate::canvas::{SkyCanvas, apply_symmetry, brush_tip_world};
use crate::config::{BrushColor, BrushStyle, PainterSettings, SymmetryMode};
use crate::words::{
    ClientWordProjectile, SpiritWord, WordWritingState, lerp_rgb, sample_glyph_progress,
};
use mod_api::{
    DrawBindings, Identifier, MeshDraw, PipelineBlend, RegisterRenderPipelinesEvent,
    RenderPipeline, RenderPipelineRef, WorldDepth, WorldDrawContext, WorldQuad, WorldRenderView,
};

pub const PIPELINE_STROKE_ID: &str = "sky_painter:stroke_glow";
pub const SHADER_STROKE_ID: &str = "sky_painter:core/stroke_glow";

const UV_ORB: [f32; 2] = [0.0, 1.0];
const UV_STAR: [f32; 2] = [2.0, 3.0];
const UV_RIBBON: [f32; 2] = [4.0, 5.0];
const UV_AURORA: [f32; 2] = [6.0, 7.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldBrushKind {
    None,
    LightBrush,
    WordBrush,
}

pub fn register_pipelines(event: &mut RegisterRenderPipelinesEvent<'_>) {
    let Ok(vsh) = Identifier::parse("minecraft:core/position_tex_color") else {
        return;
    };
    let Ok(fsh) = Identifier::parse(SHADER_STROKE_ID) else {
        return;
    };
    let Ok(id) = Identifier::parse(PIPELINE_STROKE_ID) else {
        return;
    };
    event.register(
        RenderPipeline::new(id, fsh, PipelineBlend::Additive, WorldDepth::Tested)
            .vertex_shader(vsh)
            .cull(false)
            .depth_write(false)
            .optional(),
    );
}

#[derive(Default)]
pub struct RenderState {
    pub pipeline: Option<RenderPipelineRef>,
    verts: Vec<u8>,
    fallback_quads: Vec<WorldQuad>,
}

impl RenderState {
    pub fn refresh_pipeline(&mut self, render_assets: &dyn mod_api::RenderAssets) {
        self.pipeline = Identifier::parse(PIPELINE_STROKE_ID)
            .ok()
            .and_then(|id| render_assets.render_pipeline(&id).ok());
    }

    #[allow(clippy::too_many_arguments)]
    pub fn submit(
        &mut self,
        view: &WorldRenderView<'_>,
        draw: &mut dyn WorldDrawContext,
        canvas: &SkyCanvas,
        settings: &PainterSettings,
        word_writing: Option<&WordWritingState>,
        word_projectiles: &[ClientWordProjectile],
        held: HeldBrushKind,
        pack_active: bool,
    ) {
        let dim = view.camera.dimension.as_str();
        let cam = view.camera.position;
        let (cam_right, cam_up) = camera_billboard_axes(view.camera.yaw, view.camera.pitch);
        let anim_time = (view.animation_time as f32) * 0.05;
        let alpha_scale = if pack_active { 0.68_f32 } else { 1.0_f32 };
        let scale_a =
            |a: u32| -> u32 { ((a as f32) * alpha_scale).round().clamp(0.0, 255.0) as u32 };

        self.verts.clear();
        self.fallback_quads.clear();
        let use_shader = self.pipeline.is_some();

        // 1. Committed Light Brush strokes in this dimension (respecting replay progress)
        let mut budget: Option<usize> = canvas.replay.map(|r| r.revealed_points.ceil() as usize);
        for stroke in &canvas.strokes {
            if stroke.dimension != dim {
                continue;
            }
            let take_n = match &mut budget {
                Some(rem) => {
                    if *rem == 0 {
                        break;
                    }
                    let n = stroke.points.len().min(*rem);
                    *rem -= n;
                    n
                }
                None => stroke.points.len(),
            };
            if take_n >= 2 {
                self.push_stroke(
                    cam,
                    cam_right,
                    cam_up,
                    &stroke.points[..take_n],
                    stroke.style,
                    stroke.color,
                    stroke.half_width,
                    anim_time,
                    use_shader,
                    &scale_a,
                );
            }
        }

        // 2. Live actively-drawn Light Brush stroke branches
        if let Some(act) = &canvas.active
            && act.dimension == dim
        {
            for branch in &act.branches {
                if branch.len() >= 2 {
                    self.push_stroke(
                        cam,
                        cam_right,
                        cam_up,
                        branch,
                        act.style,
                        act.color,
                        act.half_width,
                        anim_time,
                        use_shader,
                        &scale_a,
                    );
                }
            }
            if use_shader && act.symmetry != SymmetryMode::Free {
                let a = act.anchor;
                let guide_a = scale_a(115);
                if act.symmetry == SymmetryMode::MirrorLR {
                    let top = [
                        a.origin[0] + f64::from(a.up[0] * 3.2),
                        a.origin[1] + f64::from(a.up[1] * 3.2),
                        a.origin[2] + f64::from(a.up[2] * 3.2),
                    ];
                    let bot = [
                        a.origin[0] - f64::from(a.up[0] * 3.2),
                        a.origin[1] - f64::from(a.up[1] * 3.2),
                        a.origin[2] - f64::from(a.up[2] * 3.2),
                    ];
                    push_gl_ribbon(
                        &mut self.verts,
                        cam,
                        cam_right,
                        top,
                        bot,
                        0.045,
                        UV_RIBBON,
                        (guide_a << 24) | 0xA8_E6FF,
                    );
                } else {
                    push_gl_billboard(
                        &mut self.verts,
                        cam,
                        a.origin,
                        cam_right,
                        cam_up,
                        0.28,
                        0.28,
                        UV_STAR,
                        (guide_a << 24) | 0xFF_F0AA,
                    );
                }
            }
        }

        // 3. Active mid-air Calligraphy Writing (`言灵符笔` Scheme A!)
        if let Some(w) = word_writing
            && w.dimension == dim
        {
            self.push_word_writing(cam, cam_right, cam_up, w, anim_time, use_shader, &scale_a);
        }

        // 4. Giant Flying 3D Glowing Spirit Words (`杀/治/雷/火/镇/起`)
        for proj in word_projectiles {
            if proj.dimension == dim {
                self.push_word_projectile(
                    cam, cam_right, cam_up, proj, anim_time, use_shader, &scale_a,
                );
            }
        }

        // 5. Live glowing 3D brush nib cursor when holding either brush
        if held != HeldBrushKind::None || canvas.active.is_some() {
            let (dist, tip_rgb, sz) = match held {
                HeldBrushKind::WordBrush => (3.8, settings.word.colors().0, 0.18),
                _ => (
                    settings.distance.blocks(),
                    settings.color.rgb_at(0.0, anim_time),
                    settings.width.half_width() * 1.45,
                ),
            };
            if word_writing.is_none() {
                let tip = brush_tip_world(cam, view.camera.yaw, view.camera.pitch, dist);
                let pulse = 0.85 + 0.15 * (anim_time * 6.0).sin();
                let a_main = scale_a((pulse * 225.0).round() as u32);
                if use_shader {
                    push_gl_billboard(
                        &mut self.verts,
                        cam,
                        tip,
                        cam_right,
                        cam_up,
                        sz,
                        sz,
                        UV_STAR,
                        (a_main << 24) | tip_rgb,
                    );
                    if held == HeldBrushKind::LightBrush
                        && settings.symmetry != SymmetryMode::Free
                        && let Some(anchor) = canvas.anchor
                    {
                        let a_ghost = scale_a(115);
                        for k in 1..settings.symmetry.count() {
                            let gp = apply_symmetry(tip, anchor, settings.symmetry, k);
                            push_gl_billboard(
                                &mut self.verts,
                                cam,
                                gp,
                                cam_right,
                                cam_up,
                                sz * 0.78,
                                sz * 0.78,
                                UV_STAR,
                                (a_ghost << 24) | tip_rgb,
                            );
                        }
                    }
                }
            }
        }

        // 6. Floating sparks, ink splashes & dissolve stardust
        for sp in &canvas.sparks {
            let life = (sp.age / sp.max_age).clamp(0.0, 1.0);
            let fade = (1.0 - life * life).clamp(0.0, 1.0);
            let a8 = scale_a((fade * 235.0).round() as u32);
            if a8 > 8 {
                let sz = sp.size * (0.65 + 0.45 * fade) * 1.8;
                if use_shader {
                    push_gl_billboard(
                        &mut self.verts,
                        cam,
                        sp.pos,
                        cam_right,
                        cam_up,
                        sz,
                        sz,
                        if sp.is_star { UV_STAR } else { UV_ORB },
                        (a8 << 24) | sp.rgb,
                    );
                } else {
                    push_fallback_billboard(
                        &mut self.fallback_quads,
                        sp.pos,
                        cam_right,
                        cam_up,
                        sp.size * 0.5,
                        sp.size * 0.5,
                        (a8 << 24) | sp.rgb,
                    );
                }
            }
        }

        if let Some(pipe) = self.pipeline {
            let vcount = (self.verts.len() / 24) as u32;
            if vcount >= 4 {
                let _ = draw.draw_vertices(
                    pipe,
                    &[&self.verts],
                    None,
                    MeshDraw::vertices(0..vcount),
                    &DrawBindings::default(),
                );
            }
        } else if !self.fallback_quads.is_empty() {
            let _ = draw.quads(&self.fallback_quads);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_word_writing(
        &mut self,
        cam: [f64; 3],
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        w: &WordWritingState,
        anim_time: f32,
        use_shader: bool,
        scale_a: &impl Fn(u32) -> u32,
    ) {
        let (c_primary, c_secondary) = w.word.colors();
        let half_ext = w.scale;
        let to_world = |p2: [f32; 2]| -> [f64; 3] {
            [
                w.origin[0] + f64::from((w.right[0] * p2[0] + w.up[0] * p2[1]) * half_ext),
                w.origin[1] + f64::from((w.right[1] * p2[0] + w.up[1] * p2[1]) * half_ext),
                w.origin[2] + f64::from((w.right[2] * p2[0] + w.up[2] * p2[1]) * half_ext),
            ]
        };

        // A. Faint golden guide watermark of the full character so the player sees what they're writing
        if use_shader {
            let guide_a = scale_a(62);
            let (full_strokes, _) = sample_glyph_progress(w.word, 1.0);
            for stroke in &full_strokes {
                for seg in stroke.windows(2) {
                    push_gl_ribbon(
                        &mut self.verts,
                        cam,
                        cam_right,
                        to_world(seg[0]),
                        to_world(seg[1]),
                        half_ext * 0.048,
                        UV_RIBBON,
                        (guide_a << 24) | c_secondary,
                    );
                }
            }
        }

        // B. Live blazing written calligraphy strokes up to `w.progress`!
        let (written, tip_2d) = sample_glyph_progress(w.word, w.progress);
        let ready_boost = if w.progress >= 0.99 {
            1.0 + 0.18 * (anim_time * 12.0).sin()
        } else {
            1.0
        };
        let stroke_hw = half_ext * 0.095 * ready_boost;
        let core_a = scale_a(245);
        for (si, stroke) in written.iter().enumerate() {
            let n = stroke.len().max(2) as f32;
            for (i, seg) in stroke.windows(2).enumerate() {
                let t = i as f32 / n;
                let taper = (t * 6.0).min(1.0).min(((1.0 - t) * 6.0).min(1.0)).max(0.45);
                let col_t = (t * 0.7 + (si as f32) * 0.11).fract();
                let rgb = lerp_rgb(c_primary, c_secondary, col_t);
                let p0 = to_world(seg[0]);
                let p1 = to_world(seg[1]);
                if use_shader {
                    push_gl_ribbon(
                        &mut self.verts,
                        cam,
                        cam_right,
                        p0,
                        p1,
                        stroke_hw * taper,
                        UV_RIBBON,
                        (core_a << 24) | rgb,
                    );
                } else {
                    push_fallback_billboard(
                        &mut self.fallback_quads,
                        p0,
                        cam_right,
                        cam_up,
                        stroke_hw,
                        stroke_hw,
                        (core_a << 24) | rgb,
                    );
                }
            }
        }

        // C. Daoist Seal Ring forming around the character as progress fills up!
        if use_shader {
            let ring_r = half_ext * 1.28;
            let segs = 28usize;
            let draw_segs = ((segs as f32) * w.progress.clamp(0.05, 1.0)).ceil() as usize;
            let ring_a = scale_a(if w.progress >= 0.99 { 215 } else { 130 });
            let rot = anim_time * 1.4;
            for i in 0..draw_segs {
                let a0 = rot + (i as f32) * (std::f32::consts::TAU / segs as f32);
                let a1 = rot + ((i + 1) as f32) * (std::f32::consts::TAU / segs as f32);
                let q0 = to_world([
                    a0.cos() * (ring_r / half_ext),
                    a0.sin() * (ring_r / half_ext),
                ]);
                let q1 = to_world([
                    a1.cos() * (ring_r / half_ext),
                    a1.sin() * (ring_r / half_ext),
                ]);
                push_gl_ribbon(
                    &mut self.verts,
                    cam,
                    cam_right,
                    q0,
                    q1,
                    half_ext * 0.042,
                    UV_RIBBON,
                    (ring_a << 24) | c_secondary,
                );
            }

            // D. Blazing pen-tip star moving at the exact active ink stroke head!
            let tip_world = to_world(tip_2d);
            let tip_sz = half_ext * (if w.progress >= 0.99 { 0.32 } else { 0.24 });
            push_gl_billboard(
                &mut self.verts,
                cam,
                tip_world,
                cam_right,
                cam_up,
                tip_sz,
                tip_sz,
                UV_STAR,
                (scale_a(250) << 24) | 0xFF_FFF0,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_word_projectile(
        &mut self,
        cam: [f64; 3],
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        proj: &ClientWordProjectile,
        anim_time: f32,
        use_shader: bool,
        scale_a: &impl Fn(u32) -> u32,
    ) {
        let life = (proj.age / proj.max_age.max(0.05)).clamp(0.0, 1.0);
        // Dramatic scale-up flash on launch, crisp hold, then smooth dissolve fade at the end!
        let launch_pop = (proj.age * 7.5).min(1.0);
        let fade = if life > 0.80 {
            ((1.0 - life) / 0.20).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let half_ext = proj.scale * (0.85 + 0.35 * launch_pop);
        let center = proj.current_pos();
        let (c_primary, c_secondary) = proj.word.colors();

        // For Seal (`镇`), lay the giant golden character horizontally hovering over targets once settled!
        let (ax_r, ax_u) = if proj.word == SpiritWord::Seal && proj.age > 0.55 {
            let spin = (proj.age - 0.55) * 1.1;
            let (s, c) = spin.sin_cos();
            ([c, 0.0, s], [-s, 0.0, c])
        } else {
            (proj.right, proj.up)
        };

        let to_world = |p2: [f32; 2]| -> [f64; 3] {
            [
                center[0] + f64::from((ax_r[0] * p2[0] + ax_u[0] * p2[1]) * half_ext),
                center[1] + f64::from((ax_r[1] * p2[0] + ax_u[1] * p2[1]) * half_ext),
                center[2] + f64::from((ax_r[2] * p2[0] + ax_u[2] * p2[1]) * half_ext),
            ]
        };

        let (strokes, _) = sample_glyph_progress(proj.word, 1.0);
        let core_a = scale_a((245.0 * fade).round() as u32);
        let halo_a = scale_a((125.0 * fade).round() as u32);
        let base_hw = half_ext * 0.115;

        for (si, stroke) in strokes.iter().enumerate() {
            let n = stroke.len().max(2) as f32;
            for (i, seg) in stroke.windows(2).enumerate() {
                let t = i as f32 / n;
                let taper = (t * 5.0).min(1.0).min(((1.0 - t) * 5.0).min(1.0)).max(0.5);
                let col_t = (t * 0.75 + anim_time * 0.6 + (si as f32) * 0.13).fract();
                let rgb = lerp_rgb(c_primary, c_secondary, col_t);
                let p0 = to_world(seg[0]);
                let p1 = to_world(seg[1]);
                if use_shader {
                    // Wide radiant outer aura pass
                    push_gl_ribbon(
                        &mut self.verts,
                        cam,
                        cam_right,
                        p0,
                        p1,
                        base_hw * taper * 1.95,
                        UV_RIBBON,
                        (halo_a << 24) | c_primary,
                    );
                    // Crisp blazing calligraphy core pass
                    push_gl_ribbon(
                        &mut self.verts,
                        cam,
                        cam_right,
                        p0,
                        p1,
                        base_hw * taper,
                        UV_RIBBON,
                        (core_a << 24) | rgb,
                    );
                } else {
                    push_fallback_billboard(
                        &mut self.fallback_quads,
                        p0,
                        cam_right,
                        cam_up,
                        base_hw,
                        base_hw,
                        (core_a << 24) | rgb,
                    );
                }
            }
        }

        // Rotating spiritual seal halo ring around the flying Chinese character!
        if use_shader {
            let ring_r = 1.32_f32;
            let segs = 24usize;
            let rot = anim_time * 2.8;
            let ring_a = scale_a((165.0 * fade).round() as u32);
            for i in 0..segs {
                let a0 = rot + (i as f32) * (std::f32::consts::TAU / segs as f32);
                let a1 = rot + ((i + 1) as f32) * (std::f32::consts::TAU / segs as f32);
                let q0 = to_world([a0.cos() * ring_r, a0.sin() * ring_r]);
                let q1 = to_world([a1.cos() * ring_r, a1.sin() * ring_r]);
                push_gl_ribbon(
                    &mut self.verts,
                    cam,
                    cam_right,
                    q0,
                    q1,
                    half_ext * 0.055,
                    UV_RIBBON,
                    (ring_a << 24) | c_secondary,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_stroke(
        &mut self,
        cam: [f64; 3],
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        pts: &[[f64; 3]],
        style: BrushStyle,
        color: BrushColor,
        half_width: f32,
        anim_time: f32,
        use_shader: bool,
        scale_a: &impl Fn(u32) -> u32,
    ) {
        let len_f = pts.len().max(2) as f32;
        match style {
            BrushStyle::Ribbon => {
                let a8 = scale_a(228);
                for (i, w) in pts.windows(2).enumerate() {
                    let t = i as f32 / len_f;
                    let end_taper = (t * 8.0).min(1.0).min(((1.0 - t) * 8.0).min(1.0)).max(0.32);
                    let rgb = color.rgb_at(t, anim_time);
                    let hw = half_width * end_taper;
                    if use_shader {
                        push_gl_ribbon(
                            &mut self.verts,
                            cam,
                            cam_right,
                            w[0],
                            w[1],
                            hw,
                            UV_RIBBON,
                            (a8 << 24) | rgb,
                        );
                    } else {
                        push_fallback_billboard(
                            &mut self.fallback_quads,
                            w[0],
                            cam_right,
                            cam_up,
                            hw * 0.6,
                            hw * 0.6,
                            (a8 << 24) | rgb,
                        );
                    }
                }
            }
            BrushStyle::Stardust => {
                for (i, &p) in pts.iter().enumerate() {
                    let t = i as f32 / len_f;
                    let pulse = 0.78 + 0.22 * (anim_time * 4.5 + i as f32 * 0.65).sin();
                    let a8 = scale_a((pulse * 235.0).round() as u32);
                    let rgb = color.rgb_at(t, anim_time);
                    let r = half_width * 1.45 * pulse;
                    if use_shader {
                        push_gl_billboard(
                            &mut self.verts,
                            cam,
                            p,
                            cam_right,
                            cam_up,
                            r,
                            r,
                            UV_ORB,
                            (a8 << 24) | rgb,
                        );
                    } else {
                        push_fallback_billboard(
                            &mut self.fallback_quads,
                            p,
                            cam_right,
                            cam_up,
                            half_width * 0.6,
                            half_width * 0.6,
                            (a8 << 24) | rgb,
                        );
                    }
                }
            }
            BrushStyle::StarChain => {
                let a_link = scale_a(110);
                for (i, w) in pts.windows(2).enumerate() {
                    let t = i as f32 / len_f;
                    let rgb = color.rgb_at(t, anim_time);
                    if use_shader {
                        push_gl_ribbon(
                            &mut self.verts,
                            cam,
                            cam_right,
                            w[0],
                            w[1],
                            half_width * 0.36,
                            UV_RIBBON,
                            (a_link << 24) | rgb,
                        );
                    }
                }
                for (i, &p) in pts.iter().enumerate() {
                    if i % 2 != 0 && i + 1 != pts.len() {
                        continue;
                    }
                    let t = i as f32 / len_f;
                    let twinkle = 0.70 + 0.30 * (anim_time * 6.0 + i as f32 * 0.9).sin();
                    let a8 = scale_a((twinkle * 245.0).round() as u32);
                    let rgb = color.rgb_at(t, anim_time);
                    let sz = half_width * 2.15 * (0.85 + 0.25 * twinkle);
                    if use_shader {
                        push_gl_billboard(
                            &mut self.verts,
                            cam,
                            p,
                            cam_right,
                            cam_up,
                            sz,
                            sz,
                            UV_STAR,
                            (a8 << 24) | rgb,
                        );
                    } else {
                        push_fallback_billboard(
                            &mut self.fallback_quads,
                            p,
                            cam_right,
                            cam_up,
                            half_width * 0.7,
                            half_width * 0.7,
                            (a8 << 24) | rgb,
                        );
                    }
                }
            }
            BrushStyle::Aurora => {
                let a8 = scale_a(185);
                let veil_h = half_width * 3.8;
                for (i, w) in pts.windows(2).enumerate() {
                    let t = i as f32 / len_f;
                    let rgb = color.rgb_at(t, anim_time);
                    let wave = (anim_time * 2.4 + i as f32 * 0.25).sin() * 0.14;
                    let p0 = [w[0][0], w[0][1] + f64::from(wave), w[0][2]];
                    let p1 = [w[1][0], w[1][1] + f64::from(wave), w[1][2]];
                    if use_shader {
                        push_aurora_quad(&mut self.verts, cam, p0, p1, veil_h, (a8 << 24) | rgb);
                    } else {
                        push_fallback_billboard(
                            &mut self.fallback_quads,
                            p0,
                            cam_right,
                            cam_up,
                            half_width,
                            half_width * 1.8,
                            (a8 << 24) | rgb,
                        );
                    }
                }
            }
        }
    }
}

fn push_quad_bytes(buf: &mut Vec<u8>, verts: [([f32; 3], [f32; 2]); 4], color: [u8; 4]) {
    for (pos, tex) in verts {
        buf.extend_from_slice(&pos[0].to_le_bytes());
        buf.extend_from_slice(&pos[1].to_le_bytes());
        buf.extend_from_slice(&pos[2].to_le_bytes());
        buf.extend_from_slice(&tex[0].to_le_bytes());
        buf.extend_from_slice(&tex[1].to_le_bytes());
        buf.extend_from_slice(&color);
    }
}

fn argb_to_rgba_bytes(argb: u32) -> [u8; 4] {
    [
        ((argb >> 16) & 0xFF) as u8,
        ((argb >> 8) & 0xFF) as u8,
        (argb & 0xFF) as u8,
        ((argb >> 24) & 0xFF) as u8,
    ]
}

#[allow(clippy::too_many_arguments)]
fn push_gl_billboard(
    buf: &mut Vec<u8>,
    cam: [f64; 3],
    center: [f64; 3],
    right: [f32; 3],
    up: [f32; 3],
    half_w: f32,
    half_h: f32,
    v_range: [f32; 2],
    argb: u32,
) {
    let cx = center[0] - cam[0];
    let cy = center[1] - cam[1];
    let cz = center[2] - cam[2];
    let rx = f64::from(right[0] * half_w);
    let ry = f64::from(right[1] * half_w);
    let rz = f64::from(right[2] * half_w);
    let ux = f64::from(up[0] * half_h);
    let uy = f64::from(up[1] * half_h);
    let uz = f64::from(up[2] * half_h);
    let [v0, v1] = v_range;
    let color = argb_to_rgba_bytes(argb);
    let verts = [
        (
            [
                (cx - rx + ux) as f32,
                (cy - ry + uy) as f32,
                (cz - rz + uz) as f32,
            ],
            [0.0, v0],
        ),
        (
            [
                (cx - rx - ux) as f32,
                (cy - ry - uy) as f32,
                (cz - rz - uz) as f32,
            ],
            [0.0, v1],
        ),
        (
            [
                (cx + rx - ux) as f32,
                (cy + ry - uy) as f32,
                (cz + rz - uz) as f32,
            ],
            [1.0, v1],
        ),
        (
            [
                (cx + rx + ux) as f32,
                (cy + ry + uy) as f32,
                (cz + rz + uz) as f32,
            ],
            [1.0, v0],
        ),
    ];
    push_quad_bytes(buf, verts, color);
}

#[allow(clippy::too_many_arguments)]
fn push_gl_ribbon(
    buf: &mut Vec<u8>,
    cam: [f64; 3],
    cam_right: [f32; 3],
    p0: [f64; 3],
    p1: [f64; 3],
    half_width: f32,
    v_range: [f32; 2],
    argb: u32,
) {
    let dir = [
        (p1[0] - p0[0]) as f32,
        (p1[1] - p0[1]) as f32,
        (p1[2] - p0[2]) as f32,
    ];
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len < 0.002 {
        return;
    }
    let ndir = [dir[0] / len, dir[1] / len, dir[2] / len];
    let mid = [
        (p0[0] + p1[0]) * 0.5,
        (p0[1] + p1[1]) * 0.5,
        (p0[2] + p1[2]) * 0.5,
    ];
    let view_dir = [
        (cam[0] - mid[0]) as f32,
        (cam[1] - mid[1]) as f32,
        (cam[2] - mid[2]) as f32,
    ];
    let side = normalize_or(cross(ndir, view_dir), cam_right);
    let sx = f64::from(side[0] * half_width);
    let sy = f64::from(side[1] * half_width);
    let sz = f64::from(side[2] * half_width);

    let ax = p0[0] - cam[0];
    let ay = p0[1] - cam[1];
    let az = p0[2] - cam[2];
    let bx = p1[0] - cam[0];
    let by = p1[1] - cam[1];
    let bz = p1[2] - cam[2];

    let [v0, v1] = v_range;
    let color = argb_to_rgba_bytes(argb);
    let verts = [
        (
            [(ax - sx) as f32, (ay - sy) as f32, (az - sz) as f32],
            [0.0, v0],
        ),
        (
            [(bx - sx) as f32, (by - sy) as f32, (bz - sz) as f32],
            [0.0, v1],
        ),
        (
            [(bx + sx) as f32, (by + sy) as f32, (bz + sz) as f32],
            [1.0, v1],
        ),
        (
            [(ax + sx) as f32, (ay + sy) as f32, (az + sz) as f32],
            [1.0, v0],
        ),
    ];
    push_quad_bytes(buf, verts, color);
}

fn push_aurora_quad(
    buf: &mut Vec<u8>,
    cam: [f64; 3],
    p0: [f64; 3],
    p1: [f64; 3],
    height: f32,
    argb: u32,
) {
    let ax = p0[0] - cam[0];
    let ay = p0[1] - cam[1];
    let az = p0[2] - cam[2];
    let bx = p1[0] - cam[0];
    let by = p1[1] - cam[1];
    let bz = p1[2] - cam[2];
    let hh = f64::from(height * 0.5);
    let [v0, v1] = UV_AURORA;
    let color = argb_to_rgba_bytes(argb);
    let verts = [
        ([ax as f32, (ay + hh) as f32, az as f32], [0.0, v0]),
        ([ax as f32, (ay - hh) as f32, az as f32], [1.0, v0]),
        ([bx as f32, (by - hh) as f32, bz as f32], [1.0, v1]),
        ([bx as f32, (by + hh) as f32, bz as f32], [0.0, v1]),
    ];
    push_quad_bytes(buf, verts, color);
}

fn push_fallback_billboard(
    out: &mut Vec<WorldQuad>,
    center: [f64; 3],
    right: [f32; 3],
    up: [f32; 3],
    half_w: f32,
    half_h: f32,
    argb: u32,
) {
    let rx = f64::from(right[0] * half_w);
    let ry = f64::from(right[1] * half_w);
    let rz = f64::from(right[2] * half_w);
    let ux = f64::from(up[0] * half_h);
    let uy = f64::from(up[1] * half_h);
    let uz = f64::from(up[2] * half_h);
    let corners = [
        [
            center[0] - rx + ux,
            center[1] - ry + uy,
            center[2] - rz + uz,
        ],
        [
            center[0] - rx - ux,
            center[1] - ry - uy,
            center[2] - rz - uz,
        ],
        [
            center[0] + rx - ux,
            center[1] + ry - uy,
            center[2] + rz - uz,
        ],
        [
            center[0] + rx + ux,
            center[1] + ry + uy,
            center[2] + rz + uz,
        ],
    ];
    out.push(WorldQuad::new(corners, argb, WorldDepth::Tested));
}

fn camera_billboard_axes(yaw_deg: f32, pitch_deg: f32) -> ([f32; 3], [f32; 3]) {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let fwd = [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    let right = normalize_or([-yaw.cos(), 0.0, -yaw.sin()], [1.0, 0.0, 0.0]);
    let up = normalize_or(cross(right, fwd), [0.0, 1.0, 0.0]);
    (right, up)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize_or(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-5 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        fallback
    }
}
