//! Silky GPU-batched 3D light-stroke renderer for Sky Painter (`v0.1.0`):
//! - Uses one procedural GLSL `Additive` pipeline (`sky_painter:stroke_glow`, zero textures!)
//!   to render ALL 4 brush styles (Ribbon, Stardust, StarChain, Aurora), live brush nib cursors,
//!   symmetry guides, and floating stardust motes in ONE draw call!
//! - Automatically scales additive intensity when a shader pack is active (`pack_active`) to
//!   prevent bloom blow-out under Photon / BSL / Complementary.

use crate::canvas::{SkyCanvas, apply_symmetry, brush_tip_world};
use crate::config::{BrushColor, BrushStyle, PainterSettings, SymmetryMode};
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
        holding_brush: bool,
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

        // 1. Committed strokes in this dimension (respecting replay progress if replaying!)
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

        // 2. Live actively-drawn stroke branches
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
            // Subtle symmetry axis / center indicator while drawing in MirrorLR or Mandala6 mode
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

        // 3. Live glowing 3D brush nib cursor when holding the brush (or actively drawing!)
        if holding_brush || canvas.active.is_some() {
            let tip = brush_tip_world(
                cam,
                view.camera.yaw,
                view.camera.pitch,
                settings.distance.blocks(),
            );
            let tip_rgb = settings.color.rgb_at(0.0, anim_time);
            let pulse = 0.85 + 0.15 * (anim_time * 6.0).sin();
            let a_main = scale_a((pulse * 225.0).round() as u32);
            let sz = settings.width.half_width() * 1.45;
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
                // Show faint symmetric ghost nibs if an anchor & symmetry mode are active!
                if settings.symmetry != SymmetryMode::Free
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

        // 4. Floating sparks & dissolve stardust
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
                    // Gentle calligraphy taper at the start & end of each stroke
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
                // Fine connecting thread + gleaming 4-point celestial diamond stars!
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
