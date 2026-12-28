//! World-space 3D rendering for the Particle Puzzle Projector v0.2:
//! - Draws interlocking textured jigsaw pieces (`ATLAS_TEX_ID`) and seamless full artwork
//!   (`FULL_TEX_ID`) via our optional double-sided translucent `RenderPipeline`.
//! - Draws luminous projector launch beams, glowing dual-layer stardust particles, golden
//!   cascading waterfalls, weeping-willow firework streaks, layered warm Kongming lanterns, and
//!   subtle idle crystal motes floating above nearby placed projectors.

use crate::animation::{ActiveShow, FullCanvasPose, ParticleKind, PiecePose};
use crate::config::ShaderProfile;
use mod_api::{
    ClientHost, DrawBindings, Identifier, MeshDraw, PipelineBlend, RegisterRenderPipelinesEvent,
    RenderPipeline, RenderPipelineRef, Sampler, SamplerAddress, SamplerFilter, Text, TextureSource,
    WorldDepth, WorldDrawContext, WorldLine, WorldQuad, WorldRenderView, WorldTextOptions,
};

pub const PIPELINE_STANDARD_ID: &str = "particle_puzzle:jigsaw_standard";
pub const PIPELINE_VIVID_ID: &str = "particle_puzzle:jigsaw_vivid";
pub const PIPELINE_BLOOM_ID: &str = "particle_puzzle:jigsaw_bloom";
pub const SHADER_ID: &str = "particle_puzzle:core/puzzle_piece";
pub const ATLAS_TEX_ID: &str = "particle_puzzle:dynamic/atlas";
pub const FULL_TEX_ID: &str = "particle_puzzle:dynamic/full";
pub const PREVIEW_TEX_ID: &str = "particle_puzzle:dynamic/preview";

pub fn register_pipelines(event: &mut RegisterRenderPipelinesEvent<'_>) {
    let Ok(shader) = Identifier::parse(SHADER_ID) else {
        return;
    };
    let Ok(vsh) = Identifier::parse("minecraft:core/position_tex_color") else {
        return;
    };
    let make = |id_str: &str, define: Option<&str>| {
        let Ok(id) = Identifier::parse(id_str) else {
            return;
        };
        let mut p = RenderPipeline::new(
            id,
            shader.clone(),
            PipelineBlend::Translucent,
            WorldDepth::Tested,
        )
        .vertex_shader(vsh.clone())
        .cull(false)
        .sampler(
            "PuzzleTex",
            Sampler::new(SamplerFilter::Linear, SamplerAddress::ClampToEdge),
        )
        .optional();
        if let Some(def) = define {
            p = p.define(def);
        }
        event.register(p);
    };
    make(PIPELINE_STANDARD_ID, None);
    make(PIPELINE_VIVID_ID, Some("SHADER_VIVID"));
    make(PIPELINE_BLOOM_ID, Some("SHADER_BLOOM"));
}

#[derive(Clone, Copy, Default)]
pub struct PipelineSet {
    pub standard: Option<RenderPipelineRef>,
    pub vivid: Option<RenderPipelineRef>,
    pub bloom: Option<RenderPipelineRef>,
}

impl PipelineSet {
    pub fn pick(&self, profile: ShaderProfile) -> Option<RenderPipelineRef> {
        match profile {
            ShaderProfile::Standard => self.standard.or(self.vivid).or(self.bloom),
            ShaderProfile::Vivid => self.vivid.or(self.standard).or(self.bloom),
            ShaderProfile::Bloom => self.bloom.or(self.vivid).or(self.standard),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.standard.is_none() && self.vivid.is_none() && self.bloom.is_none()
    }
}

#[derive(Default)]
pub struct RenderState {
    pub pipelines: PipelineSet,
    uploaded_revision: u64,
    vertex_bytes: Vec<u8>,
    full_vertex_bytes: Vec<u8>,
    world_lines: Vec<WorldLine>,
    world_quads: Vec<WorldQuad>,
    gather_scratch: Vec<([f64; 3], f32, u32)>,
}

pub fn resolve_pipelines(render_assets: &dyn mod_api::RenderAssets) -> PipelineSet {
    let get = |id_str: &str| {
        Identifier::parse(id_str)
            .ok()
            .and_then(|id| render_assets.render_pipeline(&id).ok())
    };
    PipelineSet {
        standard: get(PIPELINE_STANDARD_ID),
        vivid: get(PIPELINE_VIVID_ID),
        bloom: get(PIPELINE_BLOOM_ID),
    }
}

pub fn upload_dynamic_unlocked(
    host: &mut dyn ClientHost,
    tex_id_str: &str,
    w: u32,
    h: u32,
    rgba: &[u8],
) -> bool {
    let Ok(id) = Identifier::parse(tex_id_str) else {
        return false;
    };
    if host.update_dynamic_texture(&id, w, h, rgba).is_ok() {
        return true;
    }
    match host.create_dynamic_texture(&id, w, h, 1, rgba) {
        Ok(()) => true,
        Err(err) => {
            log::warn!("particle_puzzle: dynamic texture upload ({tex_id_str}) failed: {err:?}");
            false
        }
    }
}

impl RenderState {
    pub fn refresh_pipelines(&mut self, render_assets: &dyn mod_api::RenderAssets) {
        self.pipelines = resolve_pipelines(render_assets);
    }

    pub fn needs_upload(&self, revision: u64) -> bool {
        revision != 0 && self.uploaded_revision != revision
    }

    pub fn mark_uploaded(&mut self, revision: u64) {
        self.uploaded_revision = revision;
    }

    /// Draw subtle violet-gold idle crystal motes above nearby known projectors in this dimension.
    pub fn submit_idle_projectors(
        &mut self,
        view: &WorldRenderView<'_>,
        draw: &mut dyn WorldDrawContext,
        projectors: &[[i32; 3]],
    ) {
        if projectors.is_empty() {
            return;
        }
        let cam = view.camera.position;
        let (cam_right, cam_up) = camera_billboard_axes(view.camera.yaw, view.camera.pitch);
        let t = (view.animation_time as f32) * 0.05;
        self.world_quads.clear();

        for &[bx, by, bz] in projectors {
            let ox = f64::from(bx) + 0.5;
            let oy = f64::from(by) + 1.08;
            let oz = f64::from(bz) + 0.5;
            let dx = ox - cam[0];
            let dy = oy - cam[1];
            let dz = oz - cam[2];
            if dx * dx + dy * dy + dz * dz > 48.0 * 48.0 {
                continue;
            }
            for k in 0..4 {
                let phase =
                    (t * 0.65 + k as f32 * 0.25 + (bx.wrapping_mul(13) ^ bz) as f32 * 0.1).fract();
                let angle = (t * 2.2 + k as f32 * 1.57) + bx as f32;
                let r = 0.14 + phase * 0.18;
                let pos = [
                    ox + f64::from(angle.cos() * r),
                    oy + f64::from(phase * 0.85),
                    oz + f64::from(angle.sin() * r),
                ];
                let alpha = (phase * std::f32::consts::PI).sin().clamp(0.0, 1.0);
                let a8 = (alpha * 200.0).round() as u32;
                if a8 > 8 {
                    let rgb = if k % 2 == 0 { 0xFF_E692 } else { 0xB4_8CFF };
                    push_billboard(
                        &mut self.world_quads,
                        pos,
                        cam_right,
                        cam_up,
                        0.042,
                        0.042,
                        (a8 << 24) | rgb,
                    );
                }
            }
        }
        if !self.world_quads.is_empty() {
            let _ = draw.quads(&self.world_quads);
        }
    }

    pub fn submit(
        &mut self,
        view: &WorldRenderView<'_>,
        draw: &mut dyn WorldDrawContext,
        show: &ActiveShow,
    ) {
        if view.camera.dimension != show.dimension {
            return;
        }
        let cam = view.camera.position;
        let (cam_right, cam_up) = camera_billboard_axes(view.camera.yaw, view.camera.pitch);

        let poses = show.piece_poses();
        let full_pose = show.full_canvas_pose();
        let mut drew_textured = false;

        // 1a. Interlocking jigsaw pieces (using the active Standard / Vivid / Bloom shader variant!).
        if let Some(pipeline) = self.pipelines.pick(show.shader_profile)
            && self.uploaded_revision == show.texture_revision
        {
            if !poses.is_empty()
                && let Ok(tex_id) = Identifier::parse(ATLAS_TEX_ID)
            {
                self.vertex_bytes.clear();
                self.vertex_bytes.reserve(poses.len() * 4 * 24);
                for pose in &poses {
                    let piece = &show.puzzle.pieces[pose.piece_idx];
                    push_piece_quad_vertices(&mut self.vertex_bytes, cam, pose, piece.uv);
                }
                let vert_count = (self.vertex_bytes.len() / 24) as u32;
                if vert_count >= 4 {
                    let bindings = DrawBindings::default()
                        .texture("PuzzleTex", TextureSource::DynamicTexture(&tex_id));
                    if draw
                        .draw_vertices(
                            pipeline,
                            &[&self.vertex_bytes],
                            None,
                            MeshDraw::vertices(0..vert_count),
                            &bindings,
                        )
                        .is_ok()
                    {
                        drew_textured = true;
                    }
                }
            }

            // 1b. Seamless full artwork quad cross-fading in after all pieces lock together!
            if let Some(full) = full_pose
                && let Ok(full_id) = Identifier::parse(FULL_TEX_ID)
            {
                self.full_vertex_bytes.clear();
                push_full_quad_vertices(&mut self.full_vertex_bytes, cam, &full);
                let bindings = DrawBindings::default()
                    .texture("PuzzleTex", TextureSource::DynamicTexture(&full_id));
                if draw
                    .draw_vertices(
                        pipeline,
                        &[&self.full_vertex_bytes],
                        None,
                        MeshDraw::vertices(0..4),
                        &bindings,
                    )
                    .is_ok()
                {
                    drew_textured = true;
                }
            }
        }

        // 1.5 Crisp directed laser projection lines from the ground projector lens to each
        //     launching/scanning piece (gives unmistakable directional projection feel!).
        self.world_lines.clear();
        for beam in show.directed_beams() {
            let a_outer = (beam.intensity * 150.0).round() as u32;
            let a_core = (beam.intensity * 235.0).round() as u32;
            if a_outer > 8 {
                self.world_lines.push(WorldLine::new(
                    beam.from,
                    beam.to,
                    (a_outer << 24) | beam.rgb,
                    3.2,
                    WorldDepth::Tested,
                ));
                self.world_lines.push(WorldLine::new(
                    beam.from,
                    beam.to,
                    (a_core << 24) | 0xFF_F7D2,
                    1.35,
                    WorldDepth::Tested,
                ));
            }
        }
        if !self.world_lines.is_empty() {
            let _ = draw.lines(&self.world_lines);
        }

        // 2. Unlit WorldQuads: fine glowing particles, beams, waterfalls, willow fireworks & lanterns.
        self.world_quads.clear();

        if !drew_textured {
            for pose in &poses {
                push_fallback_mosaic_piece(&mut self.world_quads, show, pose);
            }
        }

        // Converging stage-1 stardust (dual-layer luminous core + tinted halo!)
        self.gather_scratch.clear();
        show.gathering_particles(&mut self.gather_scratch);
        for &(pos, size, argb) in &self.gather_scratch {
            let a = (argb >> 24) & 0xFF;
            let rgb = argb & 0x00FF_FFFF;
            let halo_a = ((a * 145) / 255).max(8);
            push_billboard(
                &mut self.world_quads,
                pos,
                cam_right,
                cam_up,
                size * 1.45,
                size * 1.45,
                (halo_a << 24) | rgb,
            );
            push_billboard(
                &mut self.world_quads,
                pos,
                cam_right,
                cam_up,
                size * 0.65,
                size * 0.65,
                (a << 24) | brighten_rgb(rgb),
            );
        }

        // Live physics particles
        for p in &show.particles {
            let life_t = (p.age / p.max_age).clamp(0.0, 1.0);
            match p.kind {
                ParticleKind::Lantern => {
                    // Three-tier warm glowing Kongming lantern (amber crown, golden body, white flame)
                    let fade = if life_t < 0.14 {
                        life_t / 0.14
                    } else if life_t > 0.84 {
                        (1.0 - life_t) / 0.16
                    } else {
                        1.0
                    };
                    let a_halo = (fade * 85.0).round() as u32;
                    let a_body = (fade * 215.0).round() as u32;
                    let a_core = (fade * 255.0).round() as u32;
                    if a_body > 8 {
                        // Soft warm atmospheric halo
                        push_billboard(
                            &mut self.world_quads,
                            p.pos,
                            cam_right,
                            [0.0, 1.0, 0.0],
                            p.size * 1.15,
                            p.size * 1.45,
                            (a_halo << 24) | 0xFF_8C38,
                        );
                        // Upper warm crimson-orange lantern dome
                        push_billboard(
                            &mut self.world_quads,
                            [p.pos[0], p.pos[1] + f64::from(p.size * 0.18), p.pos[2]],
                            cam_right,
                            [0.0, 1.0, 0.0],
                            p.size * 0.52,
                            p.size * 0.62,
                            (a_body << 24) | 0xE8_581E,
                        );
                        // Lower glowing amber belly
                        push_billboard(
                            &mut self.world_quads,
                            [p.pos[0], p.pos[1] - f64::from(p.size * 0.12), p.pos[2]],
                            cam_right,
                            [0.0, 1.0, 0.0],
                            p.size * 0.44,
                            p.size * 0.45,
                            (a_body << 24) | 0xFF_B44A,
                        );
                        // Incandescent flame wick at bottom
                        push_billboard(
                            &mut self.world_quads,
                            [p.pos[0], p.pos[1] - f64::from(p.size * 0.30), p.pos[2]],
                            cam_right,
                            [0.0, 1.0, 0.0],
                            p.size * 0.22,
                            p.size * 0.24,
                            (a_core << 24) | 0xFF_FAE0,
                        );
                    }
                }
                ParticleKind::FireworkRocket | ParticleKind::BeamTrail => {
                    let fade = (1.0 - life_t * 0.85).clamp(0.0, 1.0);
                    let a8 = (fade * 245.0).round() as u32;
                    if a8 > 8 {
                        push_velocity_streak(
                            &mut self.world_quads,
                            cam,
                            cam_right,
                            p.pos,
                            p.vel,
                            p.size * 0.42,
                            0.08,
                            0.25,
                            1.15,
                            (a8 << 24) | p.rgb,
                        );
                    }
                }
                ParticleKind::FireworkStreak => {
                    // Slender weeping-willow firework ray with twinkling tail spark!
                    let fade = (1.0 - life_t * life_t).clamp(0.0, 1.0);
                    let twinkle = if life_t > 0.62 {
                        (((p.age * 28.0).sin() * 0.5 + 0.5) * 0.75 + 0.25)
                    } else {
                        1.0
                    };
                    let a8 = (fade * twinkle * 248.0).round() as u32;
                    if a8 > 8 {
                        push_velocity_streak(
                            &mut self.world_quads,
                            cam,
                            cam_right,
                            p.pos,
                            p.vel,
                            p.size * 0.42,
                            0.16,
                            0.35,
                            1.85,
                            (a8 << 24) | p.rgb,
                        );
                    }
                }
                ParticleKind::GoldWaterfall => {
                    let fade = (1.0 - life_t).clamp(0.0, 1.0);
                    let a8 = (fade * 240.0).round() as u32;
                    if a8 > 8 {
                        // Elongated vertical golden starlight droplets
                        push_velocity_streak(
                            &mut self.world_quads,
                            cam,
                            cam_right,
                            p.pos,
                            p.vel,
                            p.size * 0.52,
                            0.11,
                            0.16,
                            0.78,
                            (a8 << 24) | p.rgb,
                        );
                    }
                }
                ParticleKind::Spark => {
                    let fade = (1.0 - life_t).clamp(0.0, 1.0);
                    let a8 = (fade * 240.0).round() as u32;
                    if a8 > 8 {
                        let sz = p.size * (0.55 + 0.45 * fade);
                        push_billboard(
                            &mut self.world_quads,
                            p.pos,
                            cam_right,
                            cam_up,
                            sz,
                            sz,
                            (a8 << 24) | p.rgb,
                        );
                    }
                }
            }
        }

        if !self.world_quads.is_empty() {
            let _ = draw.quads(&self.world_quads);
        }

        // 3. Glowing 3D floating sky subtitle / synchronized LRC lyric underneath the sky canvas!
        if let Some((line, alpha)) = show.active_subtitle() {
            let text = Text::literal(line);
            let width_px = draw.text_width(&text);
            let total_h = show.cell_h * f32::from(show.puzzle.rows);
            let sub_offset_down = total_h * 0.5 + (total_h * 0.14).clamp(1.2, 3.0);
            let origin = [
                show.canvas_center[0] - f64::from(show.up_axis[0] * sub_offset_down),
                show.canvas_center[1] - f64::from(show.up_axis[1] * sub_offset_down),
                show.canvas_center[2] - f64::from(show.up_axis[2] * sub_offset_down),
            ];
            let scale = (show.cell_w * 0.036).clamp(0.08, 0.24);
            // Row-major 3x4 pose: x = right * scale, y = -up * scale (font y-down), z = -forward (reads from viewer side).
            let r = show.right_axis;
            let u = show.up_axis;
            let f = show.forward_axis;
            let pose = [
                r[0] * scale,
                -u[0] * scale,
                -f[0] * scale,
                0.0,
                r[1] * scale,
                -u[1] * scale,
                -f[1] * scale,
                0.0,
                r[2] * scale,
                -u[2] * scale,
                -f[2] * scale,
                0.0,
            ];
            let a8 = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
            if a8 > 8 {
                let outline_a = ((a8 * 190) / 255).max(16);
                let opts = WorldTextOptions::default()
                    .with_at([-width_px * 0.5, 0.0])
                    .with_color((a8 << 24) | 0xFF_F9E2)
                    .with_glowing()
                    .with_outline((outline_a << 24) | 0x5A_3A9E);
                let _ = draw.text(origin, pose, &text, opts);
            }
        }
    }
}

fn push_full_quad_vertices(buf: &mut Vec<u8>, cam: [f64; 3], pose: &FullCanvasPose) {
    let rx = f64::from(pose.right_axis[0] * pose.half_w);
    let ry = f64::from(pose.right_axis[1] * pose.half_w);
    let rz = f64::from(pose.right_axis[2] * pose.half_w);
    let ux = f64::from(pose.up_axis[0] * pose.half_h);
    let uy = f64::from(pose.up_axis[1] * pose.half_h);
    let uz = f64::from(pose.up_axis[2] * pose.half_h);

    let cx = pose.center[0] - cam[0];
    let cy = pose.center[1] - cam[1];
    let cz = pose.center[2] - cam[2];

    let color = [
        255u8,
        255u8,
        255u8,
        (pose.alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    ];
    let verts: [([f32; 3], [f32; 2]); 4] = [
        (
            [
                (cx - rx + ux) as f32,
                (cy - ry + uy) as f32,
                (cz - rz + uz) as f32,
            ],
            [0.0, 0.0],
        ),
        (
            [
                (cx - rx - ux) as f32,
                (cy - ry - uy) as f32,
                (cz - rz - uz) as f32,
            ],
            [0.0, 1.0],
        ),
        (
            [
                (cx + rx - ux) as f32,
                (cy + ry - uy) as f32,
                (cz + rz - uz) as f32,
            ],
            [1.0, 1.0],
        ),
        (
            [
                (cx + rx + ux) as f32,
                (cy + ry + uy) as f32,
                (cz + rz + uz) as f32,
            ],
            [1.0, 0.0],
        ),
    ];
    for (pos, tex) in verts {
        buf.extend_from_slice(&pos[0].to_le_bytes());
        buf.extend_from_slice(&pos[1].to_le_bytes());
        buf.extend_from_slice(&pos[2].to_le_bytes());
        buf.extend_from_slice(&tex[0].to_le_bytes());
        buf.extend_from_slice(&tex[1].to_le_bytes());
        buf.extend_from_slice(&color);
    }
}

fn push_piece_quad_vertices(buf: &mut Vec<u8>, cam: [f64; 3], pose: &PiecePose, uv: [f32; 4]) {
    let rx = f64::from(pose.right_axis[0] * pose.half_w);
    let ry = f64::from(pose.right_axis[1] * pose.half_w);
    let rz = f64::from(pose.right_axis[2] * pose.half_w);
    let ux = f64::from(pose.up_axis[0] * pose.half_h);
    let uy = f64::from(pose.up_axis[1] * pose.half_h);
    let uz = f64::from(pose.up_axis[2] * pose.half_h);

    let cx = pose.center[0] - cam[0];
    let cy = pose.center[1] - cam[1];
    let cz = pose.center[2] - cam[2];

    let [u0, v0, u1, v1] = uv;
    let color = [
        255u8,
        255u8,
        255u8,
        (pose.alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    ];
    let verts: [([f32; 3], [f32; 2]); 4] = [
        (
            [
                (cx - rx + ux) as f32,
                (cy - ry + uy) as f32,
                (cz - rz + uz) as f32,
            ],
            [u0, v0],
        ),
        (
            [
                (cx - rx - ux) as f32,
                (cy - ry - uy) as f32,
                (cz - rz - uz) as f32,
            ],
            [u0, v1],
        ),
        (
            [
                (cx + rx - ux) as f32,
                (cy + ry - uy) as f32,
                (cz + rz - uz) as f32,
            ],
            [u1, v1],
        ),
        (
            [
                (cx + rx + ux) as f32,
                (cy + ry + uy) as f32,
                (cz + rz + uz) as f32,
            ],
            [u1, v0],
        ),
    ];

    for (pos, tex) in verts {
        buf.extend_from_slice(&pos[0].to_le_bytes());
        buf.extend_from_slice(&pos[1].to_le_bytes());
        buf.extend_from_slice(&pos[2].to_le_bytes());
        buf.extend_from_slice(&tex[0].to_le_bytes());
        buf.extend_from_slice(&tex[1].to_le_bytes());
        buf.extend_from_slice(&color);
    }

    if pose.flash > 0.05 {
        let glow_a = ((pose.flash * pose.alpha).clamp(0.0, 0.72) * 175.0).round() as u8;
        if glow_a > 6 {
            let glow_color = [225u8, 246u8, 255u8, glow_a];
            for (pos, tex) in verts {
                buf.extend_from_slice(&pos[0].to_le_bytes());
                buf.extend_from_slice(&pos[1].to_le_bytes());
                buf.extend_from_slice(&pos[2].to_le_bytes());
                buf.extend_from_slice(&tex[0].to_le_bytes());
                buf.extend_from_slice(&tex[1].to_le_bytes());
                buf.extend_from_slice(&glow_color);
            }
        }
    }
}

fn push_fallback_mosaic_piece(out: &mut Vec<WorldQuad>, show: &ActiveShow, pose: &PiecePose) {
    let piece = &show.puzzle.pieces[pose.piece_idx];
    let a8 = (pose.alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    if a8 < 8 {
        return;
    }
    let scale = pose.half_w / ((0.5 + crate::jigsaw::PIECE_PAD) * show.cell_w).max(0.001);
    let cw = show.cell_w * scale;
    let ch = show.cell_h * scale;
    for cell in &piece.fallback_cells {
        let sx = cell.local_x * cw;
        let sy = -cell.local_y * ch;
        let hw = cell.half_w * cw;
        let hh = cell.half_h * ch;
        let cx = pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy);
        let cy = pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy);
        let cz = pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy);
        let rx = f64::from(pose.right_axis[0] * hw);
        let ry = f64::from(pose.right_axis[1] * hw);
        let rz = f64::from(pose.right_axis[2] * hw);
        let ux = f64::from(pose.up_axis[0] * hh);
        let uy = f64::from(pose.up_axis[1] * hh);
        let uz = f64::from(pose.up_axis[2] * hh);
        let corners = [
            [cx - rx + ux, cy - ry + uy, cz - rz + uz],
            [cx - rx - ux, cy - ry - uy, cz - rz - uz],
            [cx + rx - ux, cy + ry - uy, cz + rz - uz],
            [cx + rx + ux, cy + ry + uy, cz + rz + uz],
        ];
        out.push(WorldQuad::new(
            corners,
            (a8 << 24) | cell.rgb,
            WorldDepth::Tested,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn push_velocity_streak(
    out: &mut Vec<WorldQuad>,
    cam: [f64; 3],
    cam_right: [f32; 3],
    pos: [f64; 3],
    vel: [f32; 3],
    half_width: f32,
    len_factor: f32,
    min_len: f32,
    max_len: f32,
    argb: u32,
) {
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2])
        .sqrt()
        .max(0.05);
    let dir = [vel[0] / speed, vel[1] / speed, vel[2] / speed];
    let tail_len = (speed * len_factor).clamp(min_len, max_len);
    let view_dir = [
        (cam[0] - pos[0]) as f32,
        (cam[1] - pos[1]) as f32,
        (cam[2] - pos[2]) as f32,
    ];
    let side = normalize_or(cross(dir, view_dir), cam_right);
    let tail = [
        pos[0] - f64::from(dir[0] * tail_len),
        pos[1] - f64::from(dir[1] * tail_len),
        pos[2] - f64::from(dir[2] * tail_len),
    ];
    let corners = [
        [
            pos[0] - f64::from(side[0] * half_width),
            pos[1] - f64::from(side[1] * half_width),
            pos[2] - f64::from(side[2] * half_width),
        ],
        [
            tail[0] - f64::from(side[0] * half_width * 0.25),
            tail[1] - f64::from(side[1] * half_width * 0.25),
            tail[2] - f64::from(side[2] * half_width * 0.25),
        ],
        [
            tail[0] + f64::from(side[0] * half_width * 0.25),
            tail[1] + f64::from(side[1] * half_width * 0.25),
            tail[2] + f64::from(side[2] * half_width * 0.25),
        ],
        [
            pos[0] + f64::from(side[0] * half_width),
            pos[1] + f64::from(side[1] * half_width),
            pos[2] + f64::from(side[2] * half_width),
        ],
    ];
    out.push(WorldQuad::new(corners, argb, WorldDepth::Tested));
}

fn push_billboard(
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

fn brighten_rgb(rgb: u32) -> u32 {
    let r = (((rgb >> 16) & 0xFF) + 90).min(255);
    let g = (((rgb >> 8) & 0xFF) + 90).min(255);
    let b = ((rgb & 0xFF) + 90).min(255);
    (r << 16) | (g << 8) | b
}

fn camera_billboard_axes(yaw_deg: f32, pitch_deg: f32) -> ([f32; 3], [f32; 3]) {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let right = [-yaw.cos(), 0.0, -yaw.sin()];
    let up = [
        -yaw.sin() * pitch.sin(),
        pitch.cos(),
        yaw.cos() * pitch.sin(),
    ];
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
    if len > 1e-4 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        fallback
    }
}
