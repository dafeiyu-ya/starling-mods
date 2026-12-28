//! World-space 3D rendering for the Particle Puzzle Projector (`v0.4.0`):
//! - Auto-detects active Iris/Photon/BSL/Complementary shader packs via `host.shader_pack_state()`:
//!   - With shader pack: uses `jigsaw_shaderpack` (`SHADER_PACK`) which decodes `sRGB -> linear`
//!     (`pow(rgb, 2.2)`) and applies calibrated exposure compensation (`vertexColor.rgb`) so images
//!     stay deep, vivid, and NEVER overexpose or turn milky white!
//!   - Without shader pack: uses `jigsaw_vanilla` for exact 1:1 faithful sRGB colors.
//! - Draws ALL particles (circular stardust orbs, 4-point celestial star sparkles, feathered optical
//!   beams / rocket trails / willow fireworks / golden waterfalls) in ONE silky GPU batch via
//!   `glow_particle` (`PipelineBlend::Additive`), and warm rounded glowing Kongming sky lanterns via
//!   `soft_lantern` (`PipelineBlend::Translucent`).

use crate::animation::{ActiveShow, FullCanvasPose, ParticleKind, PiecePose};
use mod_api::{
    ClientHost, DrawBindings, Identifier, MeshDraw, PipelineBlend, RegisterRenderPipelinesEvent,
    RenderPipeline, RenderPipelineRef, Sampler, SamplerAddress, SamplerFilter, Text, TextureSource,
    WorldDepth, WorldDrawContext, WorldQuad, WorldRenderView, WorldTextOptions,
};

pub const PIPELINE_VANILLA_ID: &str = "particle_puzzle:jigsaw_vanilla";
pub const PIPELINE_SHADERPACK_ID: &str = "particle_puzzle:jigsaw_shaderpack";
pub const PIPELINE_GLOW_PARTICLE_ID: &str = "particle_puzzle:glow_particle";
pub const PIPELINE_SOFT_LANTERN_ID: &str = "particle_puzzle:soft_lantern";

pub const SHADER_ID: &str = "particle_puzzle:core/puzzle_piece";
pub const PARTICLE_SHADER_ID: &str = "particle_puzzle:core/particle_glow";

pub const ATLAS_TEX_ID: &str = "particle_puzzle:dynamic/atlas";
pub const FULL_TEX_ID: &str = "particle_puzzle:dynamic/full";
pub const PREVIEW_TEX_ID: &str = "particle_puzzle:dynamic/preview";

const UV_ORB: [f32; 2] = [0.0, 1.0];
const UV_STAR: [f32; 2] = [2.0, 3.0];
const UV_STREAK: [f32; 2] = [4.0, 5.0];
const UV_LANTERN: [f32; 2] = [6.0, 7.0];

pub fn register_pipelines(event: &mut RegisterRenderPipelinesEvent<'_>) {
    let Ok(vsh) = Identifier::parse("minecraft:core/position_tex_color") else {
        return;
    };

    if let Ok(shader) = Identifier::parse(SHADER_ID) {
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
        make(PIPELINE_VANILLA_ID, None);
        make(PIPELINE_SHADERPACK_ID, Some("SHADER_PACK"));
    }

    if let Ok(pshader) = Identifier::parse(PARTICLE_SHADER_ID) {
        if let Ok(id) = Identifier::parse(PIPELINE_GLOW_PARTICLE_ID) {
            event.register(
                RenderPipeline::new(
                    id,
                    pshader.clone(),
                    PipelineBlend::Additive,
                    WorldDepth::Tested,
                )
                .vertex_shader(vsh.clone())
                .cull(false)
                .depth_write(false)
                .optional(),
            );
        }
        if let Ok(id) = Identifier::parse(PIPELINE_SOFT_LANTERN_ID) {
            event.register(
                RenderPipeline::new(id, pshader, PipelineBlend::Translucent, WorldDepth::Tested)
                    .vertex_shader(vsh)
                    .cull(false)
                    .depth_write(false)
                    .optional(),
            );
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct PipelineSet {
    pub vanilla: Option<RenderPipelineRef>,
    pub shaderpack: Option<RenderPipelineRef>,
    pub glow_particle: Option<RenderPipelineRef>,
    pub soft_lantern: Option<RenderPipelineRef>,
}

impl PipelineSet {
    pub fn pick_artwork(&self, pack_active: bool) -> Option<RenderPipelineRef> {
        if pack_active {
            self.shaderpack.or(self.vanilla)
        } else {
            self.vanilla.or(self.shaderpack)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.vanilla.is_none() && self.shaderpack.is_none()
    }
}

#[derive(Default)]
pub struct RenderState {
    pub pipelines: PipelineSet,
    uploaded_revision: u64,
    vertex_bytes: Vec<u8>,
    full_vertex_bytes: Vec<u8>,
    additive_particle_bytes: Vec<u8>,
    lantern_particle_bytes: Vec<u8>,
    fallback_quads: Vec<WorldQuad>,
    gather_scratch: Vec<([f64; 3], f32, u32, bool)>,
}

pub fn resolve_pipelines(render_assets: &dyn mod_api::RenderAssets) -> PipelineSet {
    let get = |id_str: &str| {
        Identifier::parse(id_str)
            .ok()
            .and_then(|id| render_assets.render_pipeline(&id).ok())
    };
    PipelineSet {
        vanilla: get(PIPELINE_VANILLA_ID),
        shaderpack: get(PIPELINE_SHADERPACK_ID),
        glow_particle: get(PIPELINE_GLOW_PARTICLE_ID),
        soft_lantern: get(PIPELINE_SOFT_LANTERN_ID),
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

    /// Draw silky glowing theme-colored idle crystal motes above nearby known projectors.
    pub fn submit_idle_projectors(
        &mut self,
        view: &WorldRenderView<'_>,
        draw: &mut dyn WorldDrawContext,
        projectors: &[([i32; 3], u32)],
    ) {
        if projectors.is_empty() {
            return;
        }
        let cam = view.camera.position;
        let (cam_right, cam_up) = camera_billboard_axes(view.camera.yaw, view.camera.pitch);
        let t = (view.animation_time as f32) * 0.05;
        self.additive_particle_bytes.clear();
        self.fallback_quads.clear();

        for &([bx, by, bz], theme_rgb) in projectors {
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
                    oy + f64::from(phase * 0.88),
                    oz + f64::from(angle.sin() * r),
                ];
                let alpha = (phase * std::f32::consts::PI).sin().clamp(0.0, 1.0);
                let a8 = (alpha * 205.0).round() as u32;
                if a8 > 8 {
                    let rgb = if k % 2 == 0 { 0xFF_ECE0 } else { theme_rgb };
                    let uv_v = if k == 0 { UV_STAR } else { UV_ORB };
                    let sz = if k == 0 { 0.12 } else { 0.085 };
                    if self.pipelines.glow_particle.is_some() {
                        push_gl_billboard(
                            &mut self.additive_particle_bytes,
                            cam,
                            pos,
                            cam_right,
                            cam_up,
                            sz,
                            sz,
                            uv_v,
                            (a8 << 24) | rgb,
                        );
                    } else {
                        push_fallback_billboard(
                            &mut self.fallback_quads,
                            pos,
                            cam_right,
                            cam_up,
                            0.04,
                            0.04,
                            (a8 << 24) | rgb,
                        );
                    }
                }
            }
        }
        if let Some(pipe) = self.pipelines.glow_particle {
            let vcount = (self.additive_particle_bytes.len() / 24) as u32;
            if vcount >= 4 {
                let _ = draw.draw_vertices(
                    pipe,
                    &[&self.additive_particle_bytes],
                    None,
                    MeshDraw::vertices(0..vcount),
                    &DrawBindings::default(),
                );
            }
        } else if !self.fallback_quads.is_empty() {
            let _ = draw.quads(&self.fallback_quads);
        }
    }

    pub fn submit(
        &mut self,
        view: &WorldRenderView<'_>,
        draw: &mut dyn WorldDrawContext,
        show: &ActiveShow,
        pack_active: bool,
    ) {
        if view.camera.dimension != show.dimension {
            return;
        }
        let cam = view.camera.position;
        let (cam_right, cam_up) = camera_billboard_axes(view.camera.yaw, view.camera.pitch);

        // Sort translucent 3D jigsaw pieces strictly FAR-TO-NEAR from the camera so foreground
        // and deep-background pieces NEVER suffer out-of-order alpha occlusion!
        let mut poses = show.piece_poses();
        poses.sort_by(|a, b| {
            let da = dist_sq(a.center, cam);
            let db = dist_sq(b.center, cam);
            db.total_cmp(&da)
        });
        let full_pose = show.full_canvas_pose();
        let mut drew_textured = false;

        let art_gain = if pack_active {
            show.brightness.shader_pack_rgb_u8()
        } else {
            show.brightness.vanilla_rgb_u8()
        };
        let p_alpha_scale = if pack_active { 0.72_f32 } else { 1.0_f32 };
        let scale_a =
            |a: u32| -> u32 { ((a as f32) * p_alpha_scale).round().clamp(0.0, 255.0) as u32 };

        // 1a. Interlocking jigsaw pieces (auto-calibrated for shader pack vs vanilla!).
        if let Some(pipeline) = self.pipelines.pick_artwork(pack_active)
            && self.uploaded_revision == show.texture_revision
        {
            if !poses.is_empty()
                && let Ok(tex_id) = Identifier::parse(ATLAS_TEX_ID)
            {
                self.vertex_bytes.clear();
                self.vertex_bytes.reserve(poses.len() * 4 * 24);
                for pose in &poses {
                    let piece = &show.puzzle.pieces[pose.piece_idx];
                    push_piece_quad_vertices(&mut self.vertex_bytes, cam, pose, piece.uv, art_gain);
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

            // 1b. Seamless 3D curved holographic crystal art slab (back plate + physical 3D side walls + curved front)!
            if let Some(full) = full_pose
                && let Ok(full_id) = Identifier::parse(FULL_TEX_ID)
            {
                self.full_vertex_bytes.clear();
                push_full_curved_slab_vertices(&mut self.full_vertex_bytes, cam, &full, art_gain);
                let full_verts = (self.full_vertex_bytes.len() / 24) as u32;
                if full_verts >= 4 {
                    let bindings = DrawBindings::default()
                        .texture("PuzzleTex", TextureSource::DynamicTexture(&full_id));
                    if draw
                        .draw_vertices(
                            pipeline,
                            &[&self.full_vertex_bytes],
                            None,
                            MeshDraw::vertices(0..full_verts),
                            &bindings,
                        )
                        .is_ok()
                    {
                        drew_textured = true;
                    }
                }
            }
        }

        // 2. Silky procedural GLSL particles (ONE additive batch + ONE lantern batch!)
        self.additive_particle_bytes.clear();
        self.lantern_particle_bytes.clear();
        self.fallback_quads.clear();

        if !drew_textured {
            for pose in &poses {
                push_fallback_mosaic_piece(&mut self.fallback_quads, show, pose);
            }
        }

        let use_glow_shader = self.pipelines.glow_particle.is_some();
        let use_lantern_shader = self.pipelines.soft_lantern.is_some();

        // 2.0 Subtle sky star-chart corner guide markers, active ground arcane star-ring, and completion shimmer!
        if use_glow_shader {
            // Rotating theme-colored arcane star-ring around the active ground projector block!
            if show.phase != crate::animation::ShowPhase::Dissolving {
                let ring_n = 16usize;
                let base_y = show.origin[1] - 0.88;
                let spin = show.elapsed * 0.85;
                let pulse = 0.82 + 0.18 * (show.elapsed * 2.6).sin();
                let ring_r = 1.25_f32;
                let a_ring = scale_a((pulse * 185.0).round() as u32);
                if a_ring > 8 {
                    for k in 0..ring_n {
                        let ang = spin + (k as f32 / ring_n as f32) * std::f32::consts::TAU;
                        let bob = (show.elapsed * 2.4 + k as f32 * 0.8).sin() * 0.06;
                        let pt = [
                            show.origin[0] + f64::from(ang.cos() * ring_r),
                            base_y + f64::from(bob),
                            show.origin[2] + f64::from(ang.sin() * ring_r),
                        ];
                        let is_star = k % 4 == 0;
                        let rgb = if k % 2 == 0 {
                            0xFF_F0B8
                        } else {
                            show.theme_rgb
                        };
                        let sz = if is_star { 0.14 } else { 0.085 };
                        push_gl_billboard(
                            &mut self.additive_particle_bytes,
                            cam,
                            pt,
                            cam_right,
                            cam_up,
                            sz,
                            sz,
                            if is_star { UV_STAR } else { UV_ORB },
                            (a_ring << 24) | rgb,
                        );
                    }
                }
            }

            for (pos, sz, argb) in show.guide_stars() {
                let a8 = scale_a((argb >> 24) & 0xFF);
                if a8 > 6 {
                    push_gl_billboard(
                        &mut self.additive_particle_bytes,
                        cam,
                        pos,
                        cam_right,
                        cam_up,
                        sz,
                        sz,
                        UV_STAR,
                        (a8 << 24) | (argb & 0x00FF_FFFF),
                    );
                }
            }
        }

        // 2a. Optical laser projection beams (Beam mode)
        for beam in show.directed_beams() {
            let a8 = scale_a((beam.intensity * 210.0).round() as u32);
            if a8 > 8 {
                if use_glow_shader {
                    push_gl_ribbon(
                        &mut self.additive_particle_bytes,
                        cam,
                        cam_right,
                        beam.to,
                        beam.from,
                        0.14,
                        UV_STREAK,
                        (a8 << 24) | beam.rgb,
                    );
                    push_gl_billboard(
                        &mut self.additive_particle_bytes,
                        cam,
                        beam.to,
                        cam_right,
                        cam_up,
                        0.30,
                        0.30,
                        UV_STAR,
                        (a8 << 24) | 0xFF_F8D4,
                    );
                } else {
                    push_fallback_ribbon(
                        &mut self.fallback_quads,
                        cam,
                        cam_right,
                        beam.to,
                        beam.from,
                        0.06,
                        (a8 << 24) | beam.rgb,
                    );
                }
            }
        }

        // 2b. High-density coalescing firework/stardust particles forming each jigsaw piece!
        self.gather_scratch.clear();
        show.gathering_particles(&mut self.gather_scratch);
        for &(pos, size, argb, is_star) in &self.gather_scratch {
            let a8 = scale_a((argb >> 24) & 0xFF);
            let rgb = argb & 0x00FF_FFFF;
            if a8 <= 6 {
                continue;
            }
            if use_glow_shader {
                let uv_v = if is_star { UV_STAR } else { UV_ORB };
                let r = size * 1.9;
                push_gl_billboard(
                    &mut self.additive_particle_bytes,
                    cam,
                    pos,
                    cam_right,
                    cam_up,
                    r,
                    r,
                    uv_v,
                    (a8 << 24) | rgb,
                );
            } else {
                push_fallback_billboard(
                    &mut self.fallback_quads,
                    pos,
                    cam_right,
                    cam_up,
                    size * 0.7,
                    size * 0.7,
                    (a8 << 24) | rgb,
                );
            }
        }

        // 2c. Live physics particles
        for p in &show.particles {
            let life_t = (p.age / p.max_age).clamp(0.0, 1.0);
            match p.kind {
                ParticleKind::Lantern => {
                    let fade = if life_t < 0.14 {
                        life_t / 0.14
                    } else if life_t > 0.84 {
                        (1.0 - life_t) / 0.16
                    } else {
                        1.0
                    };
                    let a8 = (fade * 238.0).round() as u32;
                    if a8 > 8 {
                        if use_lantern_shader {
                            push_gl_billboard(
                                &mut self.lantern_particle_bytes,
                                cam,
                                p.pos,
                                cam_right,
                                [0.0, 1.0, 0.0],
                                p.size * 0.92,
                                p.size * 1.15,
                                UV_LANTERN,
                                (a8 << 24) | p.rgb,
                            );
                        } else {
                            push_fallback_billboard(
                                &mut self.fallback_quads,
                                p.pos,
                                cam_right,
                                [0.0, 1.0, 0.0],
                                p.size * 0.4,
                                p.size * 0.55,
                                (a8 << 24) | 0xFF_A240,
                            );
                        }
                    }
                }
                ParticleKind::FireworkRocket | ParticleKind::BeamTrail => {
                    let fade = (1.0 - life_t * 0.82).clamp(0.0, 1.0);
                    let a8 = scale_a((fade * 240.0).round() as u32);
                    if a8 > 8 {
                        let tail = velocity_tail(p.pos, p.vel, 0.085, 0.28, 1.35);
                        if use_glow_shader {
                            push_gl_ribbon(
                                &mut self.additive_particle_bytes,
                                cam,
                                cam_right,
                                p.pos,
                                tail,
                                p.size * 1.15,
                                UV_STREAK,
                                (a8 << 24) | p.rgb,
                            );
                        } else {
                            push_fallback_ribbon(
                                &mut self.fallback_quads,
                                cam,
                                cam_right,
                                p.pos,
                                tail,
                                p.size * 0.35,
                                (a8 << 24) | p.rgb,
                            );
                        }
                    }
                }
                ParticleKind::FireworkStreak => {
                    let fade = (1.0 - life_t * life_t).clamp(0.0, 1.0);
                    let twinkle = if life_t > 0.60 {
                        ((p.age * 28.0).sin() * 0.5 + 0.5) * 0.72 + 0.28
                    } else {
                        1.0
                    };
                    let a8 = scale_a((fade * twinkle * 245.0).round() as u32);
                    if a8 > 8 {
                        let tail = velocity_tail(p.pos, p.vel, 0.17, 0.42, 2.25);
                        if use_glow_shader {
                            push_gl_ribbon(
                                &mut self.additive_particle_bytes,
                                cam,
                                cam_right,
                                p.pos,
                                tail,
                                p.size * 1.15,
                                UV_STREAK,
                                (a8 << 24) | p.rgb,
                            );
                        } else {
                            push_fallback_ribbon(
                                &mut self.fallback_quads,
                                cam,
                                cam_right,
                                p.pos,
                                tail,
                                p.size * 0.35,
                                (a8 << 24) | p.rgb,
                            );
                        }
                    }
                }
                ParticleKind::GoldWaterfall => {
                    let fade = (1.0 - life_t).clamp(0.0, 1.0);
                    let a8 = scale_a((fade * 228.0).round() as u32);
                    if a8 > 8 {
                        let tail = velocity_tail(p.pos, p.vel, 0.13, 0.24, 1.05);
                        if use_glow_shader {
                            push_gl_ribbon(
                                &mut self.additive_particle_bytes,
                                cam,
                                cam_right,
                                p.pos,
                                tail,
                                p.size * 1.25,
                                UV_STREAK,
                                (a8 << 24) | p.rgb,
                            );
                        } else {
                            push_fallback_ribbon(
                                &mut self.fallback_quads,
                                cam,
                                cam_right,
                                p.pos,
                                tail,
                                p.size * 0.4,
                                (a8 << 24) | p.rgb,
                            );
                        }
                    }
                }
                ParticleKind::StarSpark => {
                    let fade = (1.0 - life_t).clamp(0.0, 1.0);
                    let twinkle = ((p.age * 16.0).sin() * 0.25 + 0.75).clamp(0.4, 1.0);
                    let a8 = scale_a((fade * twinkle * 245.0).round() as u32);
                    if a8 > 8 {
                        let sz = p.size * (0.75 + 0.55 * fade) * 1.85;
                        if use_glow_shader {
                            push_gl_billboard(
                                &mut self.additive_particle_bytes,
                                cam,
                                p.pos,
                                cam_right,
                                cam_up,
                                sz,
                                sz,
                                UV_STAR,
                                (a8 << 24) | p.rgb,
                            );
                        } else {
                            push_fallback_billboard(
                                &mut self.fallback_quads,
                                p.pos,
                                cam_right,
                                cam_up,
                                p.size * 0.7,
                                p.size * 0.7,
                                (a8 << 24) | p.rgb,
                            );
                        }
                    }
                }
                ParticleKind::Spark => {
                    let fade = (1.0 - life_t).clamp(0.0, 1.0);
                    let a8 = scale_a((fade * 235.0).round() as u32);
                    if a8 > 8 {
                        let sz = p.size * (0.65 + 0.45 * fade) * 1.85;
                        if use_glow_shader {
                            push_gl_billboard(
                                &mut self.additive_particle_bytes,
                                cam,
                                p.pos,
                                cam_right,
                                cam_up,
                                sz,
                                sz,
                                UV_ORB,
                                (a8 << 24) | p.rgb,
                            );
                        } else {
                            push_fallback_billboard(
                                &mut self.fallback_quads,
                                p.pos,
                                cam_right,
                                cam_up,
                                p.size * 0.7,
                                p.size * 0.7,
                                (a8 << 24) | p.rgb,
                            );
                        }
                    }
                }
            }
        }

        if let Some(pipe) = self.pipelines.soft_lantern {
            let vcount = (self.lantern_particle_bytes.len() / 24) as u32;
            if vcount >= 4 {
                let _ = draw.draw_vertices(
                    pipe,
                    &[&self.lantern_particle_bytes],
                    None,
                    MeshDraw::vertices(0..vcount),
                    &DrawBindings::default(),
                );
            }
        }
        if let Some(pipe) = self.pipelines.glow_particle {
            let vcount = (self.additive_particle_bytes.len() / 24) as u32;
            if vcount >= 4 {
                let _ = draw.draw_vertices(
                    pipe,
                    &[&self.additive_particle_bytes],
                    None,
                    MeshDraw::vertices(0..vcount),
                    &DrawBindings::default(),
                );
            }
        }
        if !self.fallback_quads.is_empty() {
            let _ = draw.quads(&self.fallback_quads);
        }

        // 3. Glowing 3D floating sky subtitle (follows canvas 3D sway & breath in perfect unison!)
        if let Some((line, alpha, rise)) = show.active_subtitle() {
            let text = Text::literal(&line);
            let width_px = draw.text_width(&text).max(1.0);
            let total_w = show.cell_w * f32::from(show.puzzle.cols);
            let total_h = show.cell_h * f32::from(show.puzzle.rows);
            let breath = show.canvas_breath_offset();
            let (r, u, f) = show.completed_sway_axes();
            let glide_down = (1.0 - rise) * 0.65;
            let sub_offset_down = total_h * 0.5 + (total_h * 0.14).clamp(1.2, 2.8) + glide_down;
            let origin = [
                show.canvas_center[0] - f64::from(u[0] * sub_offset_down),
                show.canvas_center[1] - f64::from(u[1] * sub_offset_down) + f64::from(breath),
                show.canvas_center[2] - f64::from(u[2] * sub_offset_down),
            ];
            let ideal_scale = (show.cell_w * 0.040).clamp(0.09, 0.24);
            let max_world_w = (total_w * 0.94).max(4.0);
            let scale = ideal_scale.min(max_world_w / width_px).max(0.042);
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
                let (text_rgb, outline_rgb) = show.subtitle_style.colors();
                let outline_a = ((a8 * 195) / 255).max(16);
                let opts = WorldTextOptions::default()
                    .with_at([-width_px * 0.5, 0.0])
                    .with_color((a8 << 24) | text_rgb)
                    .with_glowing()
                    .with_outline((outline_a << 24) | outline_rgb);
                let _ = draw.text(origin, pose, &text, opts);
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
    head: [f64; 3],
    tail: [f64; 3],
    half_width: f32,
    v_range: [f32; 2],
    argb: u32,
) {
    let dir = [
        (head[0] - tail[0]) as f32,
        (head[1] - tail[1]) as f32,
        (head[2] - tail[2]) as f32,
    ];
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len < 0.005 {
        return;
    }
    let ndir = [dir[0] / len, dir[1] / len, dir[2] / len];
    let mid = [
        (head[0] + tail[0]) * 0.5,
        (head[1] + tail[1]) * 0.5,
        (head[2] + tail[2]) * 0.5,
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

    let hx = head[0] - cam[0];
    let hy = head[1] - cam[1];
    let hz = head[2] - cam[2];
    let tx = tail[0] - cam[0];
    let ty = tail[1] - cam[1];
    let tz = tail[2] - cam[2];

    let [v0, v1] = v_range;
    let color = argb_to_rgba_bytes(argb);
    let verts = [
        (
            [(hx - sx) as f32, (hy - sy) as f32, (hz - sz) as f32],
            [0.0, v0],
        ),
        (
            [(tx - sx) as f32, (ty - sy) as f32, (tz - sz) as f32],
            [0.0, v1],
        ),
        (
            [(tx + sx) as f32, (ty + sy) as f32, (tz + sz) as f32],
            [1.0, v1],
        ),
        (
            [(hx + sx) as f32, (hy + sy) as f32, (hz + sz) as f32],
            [1.0, v0],
        ),
    ];
    push_quad_bytes(buf, verts, color);
}

fn velocity_tail(
    pos: [f64; 3],
    vel: [f32; 3],
    len_factor: f32,
    min_len: f32,
    max_len: f32,
) -> [f64; 3] {
    let speed = (vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2])
        .sqrt()
        .max(0.05);
    let tail_len = (speed * len_factor).clamp(min_len, max_len);
    [
        pos[0] - f64::from(vel[0] / speed * tail_len),
        pos[1] - f64::from(vel[1] / speed * tail_len),
        pos[2] - f64::from(vel[2] / speed * tail_len),
    ]
}

/// Build a genuine 3D curved holographic crystal art slab (`CURVE_SEGS` smooth IMAX-style strips):
/// 1) Translucent twilight-crystal curved back plate (always placed on the side farther from camera),
/// 2) Physical 3D curved top, bottom, left, and right side-edge thickness walls tinted with subtle
///    pearl-gold / theme crystal sheen,
/// 3) Crisp curved front artwork face!
fn push_full_curved_slab_vertices(
    buf: &mut Vec<u8>,
    cam: [f64; 3],
    pose: &FullCanvasPose,
    rgb_gain: u8,
) {
    const CURVE_SEGS: usize = 16;
    let cx = pose.center[0] - cam[0];
    let cy = pose.center[1] - cam[1];
    let cz = pose.center[2] - cam[2];

    let dot_cam = (-cx as f32) * pose.normal_axis[0]
        + (-cy as f32) * pose.normal_axis[1]
        + (-cz as f32) * pose.normal_axis[2];
    let back_sign = if dot_cam >= 0.0 { -1.0_f32 } else { 1.0_f32 };
    let bx_off = f64::from(pose.normal_axis[0] * pose.slab_thickness * back_sign);
    let by_off = f64::from(pose.normal_axis[1] * pose.slab_thickness * back_sign);
    let bz_off = f64::from(pose.normal_axis[2] * pose.slab_thickness * back_sign);

    let sample_pt = |u: f32, y_sign: f32, inset: f32, back: bool| -> [f32; 3] {
        let s = (u * 2.0 - 1.0) * (1.0 - inset);
        let yr = y_sign * (1.0 - inset) * pose.half_h;
        let xr = s * pose.half_w;
        // Concave IMAX-style sky arc: edges curve gently toward viewer (`-normal_axis`)
        let z_curve = -(s * s - 0.35) * pose.curve_depth;
        let mut px = cx
            + f64::from(
                pose.right_axis[0] * xr + pose.up_axis[0] * yr + pose.normal_axis[0] * z_curve,
            );
        let mut py = cy
            + f64::from(
                pose.right_axis[1] * xr + pose.up_axis[1] * yr + pose.normal_axis[1] * z_curve,
            );
        let mut pz = cz
            + f64::from(
                pose.right_axis[2] * xr + pose.up_axis[2] * yr + pose.normal_axis[2] * z_curve,
            );
        if back {
            px += bx_off;
            py += by_off;
            pz += bz_off;
        }
        [px as f32, py as f32, pz as f32]
    };

    let alpha_u8 = (pose.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    if alpha_u8 < 4 {
        return;
    }

    let tr = ((pose.theme_rgb >> 16) & 0xFF) as f32 / 255.0;
    let tg = ((pose.theme_rgb >> 8) & 0xFF) as f32 / 255.0;
    let tb = (pose.theme_rgb & 0xFF) as f32 / 255.0;

    let back_fade = (pose.alpha.clamp(0.0, 1.0).powi(2) * 255.0).round() as u16;
    let back_color = [
        ((f32::from(rgb_gain) * (0.38 + tr * 0.24)).round() as u8),
        ((f32::from(rgb_gain) * (0.34 + tg * 0.24)).round() as u8),
        ((f32::from(rgb_gain) * (0.48 + tb * 0.28)).round() as u8),
        ((back_fade * 175) / 255) as u8,
    ];
    let rim_color = [
        ((f32::from(rgb_gain) * (0.72 + tr * 0.28))
            .clamp(0.0, 255.0)
            .round() as u8),
        ((f32::from(rgb_gain) * (0.68 + tg * 0.28))
            .clamp(0.0, 255.0)
            .round() as u8),
        ((f32::from(rgb_gain) * (0.78 + tb * 0.22))
            .clamp(0.0, 255.0)
            .round() as u8),
        ((back_fade * 215) / 255) as u8,
    ];
    let front_color = [rgb_gain, rgb_gain, rgb_gain, alpha_u8];

    // 1. Curved translucent back crystal bezel (1.045x wider than front artwork -> unmistakably 3D
    //    even from dead-center front view, with 0.90-block deep perspective parallax!)
    let bezel_outset = -0.045_f32;
    for i in 0..CURVE_SEGS {
        let u0 = i as f32 / CURVE_SEGS as f32;
        let u1 = (i + 1) as f32 / CURVE_SEGS as f32;
        let verts = [
            (sample_pt(u0, 1.0, bezel_outset, true), [u0, 0.0]),
            (sample_pt(u0, -1.0, bezel_outset, true), [u0, 1.0]),
            (sample_pt(u1, -1.0, bezel_outset, true), [u1, 1.0]),
            (sample_pt(u1, 1.0, bezel_outset, true), [u1, 0.0]),
        ];
        push_quad_bytes(buf, verts, back_color);
    }

    // 2. Angled 3D beveled crystal thickness walls sloping from front rim -> wider back bezel
    //    (visible from BOTH front view AND side/bottom angles like a floating 3D crystal relief!)
    let front_inset = 0.014_f32;
    for i in 0..CURVE_SEGS {
        let u0 = i as f32 / CURVE_SEGS as f32;
        let u1 = (i + 1) as f32 / CURVE_SEGS as f32;
        let su0 = 0.04 + u0 * 0.92;
        let su1 = 0.04 + u1 * 0.92;
        let top_wall = [
            (sample_pt(u0, 1.0, front_inset, false), [su0, 0.04]),
            (sample_pt(u0, 1.0, bezel_outset, true), [su0, 0.06]),
            (sample_pt(u1, 1.0, bezel_outset, true), [su1, 0.06]),
            (sample_pt(u1, 1.0, front_inset, false), [su1, 0.04]),
        ];
        push_quad_bytes(buf, top_wall, rim_color);
        let bot_wall = [
            (sample_pt(u0, -1.0, front_inset, false), [su0, 0.96]),
            (sample_pt(u0, -1.0, bezel_outset, true), [su0, 0.94]),
            (sample_pt(u1, -1.0, bezel_outset, true), [su1, 0.94]),
            (sample_pt(u1, -1.0, front_inset, false), [su1, 0.96]),
        ];
        push_quad_bytes(buf, bot_wall, rim_color);
    }
    let left_wall = [
        (sample_pt(0.0, 1.0, front_inset, false), [0.04, 0.04]),
        (sample_pt(0.0, -1.0, front_inset, false), [0.04, 0.96]),
        (sample_pt(0.0, -1.0, bezel_outset, true), [0.06, 0.96]),
        (sample_pt(0.0, 1.0, bezel_outset, true), [0.06, 0.04]),
    ];
    push_quad_bytes(buf, left_wall, rim_color);
    let right_wall = [
        (sample_pt(1.0, 1.0, front_inset, false), [0.96, 0.04]),
        (sample_pt(1.0, -1.0, front_inset, false), [0.96, 0.96]),
        (sample_pt(1.0, -1.0, bezel_outset, true), [0.94, 0.96]),
        (sample_pt(1.0, 1.0, bezel_outset, true), [0.94, 0.04]),
    ];
    push_quad_bytes(buf, right_wall, rim_color);

    // 3. Crisp 16-segment curved front artwork face!
    for i in 0..CURVE_SEGS {
        let u0 = i as f32 / CURVE_SEGS as f32;
        let u1 = (i + 1) as f32 / CURVE_SEGS as f32;
        let verts = [
            (sample_pt(u0, 1.0, 0.0, false), [u0, 0.0]),
            (sample_pt(u0, -1.0, 0.0, false), [u0, 1.0]),
            (sample_pt(u1, -1.0, 0.0, false), [u1, 1.0]),
            (sample_pt(u1, 1.0, 0.0, false), [u1, 0.0]),
        ];
        push_quad_bytes(buf, verts, front_color);
    }
}

fn push_piece_quad_vertices(
    buf: &mut Vec<u8>,
    cam: [f64; 3],
    pose: &PiecePose,
    uv: [f32; 4],
    rgb_gain: u8,
) {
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
    let alpha_u8 = (pose.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let make_verts = |ox: f64, oy: f64, oz: f64, scale: f64| -> [([f32; 3], [f32; 2]); 4] {
        let bx = cx + ox;
        let by = cy + oy;
        let bz = cz + oz;
        let srx = rx * scale;
        let sry = ry * scale;
        let srz = rz * scale;
        let sux = ux * scale;
        let suy = uy * scale;
        let suz = uz * scale;
        [
            (
                [
                    (bx - srx + sux) as f32,
                    (by - sry + suy) as f32,
                    (bz - srz + suz) as f32,
                ],
                [u0, v0],
            ),
            (
                [
                    (bx - srx - sux) as f32,
                    (by - sry - suy) as f32,
                    (bz - srz - suz) as f32,
                ],
                [u0, v1],
            ),
            (
                [
                    (bx + srx - sux) as f32,
                    (by + sry - suy) as f32,
                    (bz + srz - suz) as f32,
                ],
                [u1, v1],
            ),
            (
                [
                    (bx + srx + sux) as f32,
                    (by + sry + suy) as f32,
                    (bz + srz + suz) as f32,
                ],
                [u1, v0],
            ),
        ]
    };

    // Bold 3D holographic crystal backing slab (1.03x wider + 0.55-block deep on camera-far side!)
    if pose.depth_thickness > 0.015 {
        let dot_cam = (-cx as f32) * pose.normal_axis[0]
            + (-cy as f32) * pose.normal_axis[1]
            + (-cz as f32) * pose.normal_axis[2];
        let back_sign = if dot_cam >= 0.0 { -1.0_f32 } else { 1.0_f32 };
        let nx = f64::from(pose.normal_axis[0] * pose.depth_thickness * back_sign);
        let ny = f64::from(pose.normal_axis[1] * pose.depth_thickness * back_sign);
        let nz = f64::from(pose.normal_axis[2] * pose.depth_thickness * back_sign);
        let back_r = ((u16::from(rgb_gain) * 155) / 255) as u8;
        let back_g = ((u16::from(rgb_gain) * 140) / 255) as u8;
        let back_b = ((u16::from(rgb_gain) * 215) / 255) as u8;
        let back_a1 = ((u16::from(alpha_u8) * u16::from(alpha_u8) * 165) / (255 * 255)) as u8;
        let back_a2 = ((u16::from(alpha_u8) * u16::from(alpha_u8) * 205) / (255 * 255)) as u8;
        if back_a1 > 6 {
            push_quad_bytes(
                buf,
                make_verts(nx, ny, nz, 1.032),
                [back_r, back_g, back_b, back_a1],
            );
            push_quad_bytes(
                buf,
                make_verts(nx * 0.50, ny * 0.50, nz * 0.50, 1.016),
                [back_r, back_g, back_b, back_a2],
            );
        }
    }

    let verts = make_verts(0.0, 0.0, 0.0, 1.0);
    push_quad_bytes(buf, verts, [rgb_gain, rgb_gain, rgb_gain, alpha_u8]);

    if pose.flash > 0.05 {
        let glow_a = ((pose.flash * pose.alpha).clamp(0.0, 0.50) * 120.0).round() as u8;
        if glow_a > 6 {
            let fg = rgb_gain.saturating_add(40);
            push_quad_bytes(buf, verts, [fg, fg, fg, glow_a]);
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

fn push_fallback_ribbon(
    out: &mut Vec<WorldQuad>,
    cam: [f64; 3],
    cam_right: [f32; 3],
    head: [f64; 3],
    tail: [f64; 3],
    half_width: f32,
    argb: u32,
) {
    let dir = [
        (head[0] - tail[0]) as f32,
        (head[1] - tail[1]) as f32,
        (head[2] - tail[2]) as f32,
    ];
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    if len < 0.005 {
        return;
    }
    let ndir = [dir[0] / len, dir[1] / len, dir[2] / len];
    let view_dir = [
        (cam[0] - head[0]) as f32,
        (cam[1] - head[1]) as f32,
        (cam[2] - head[2]) as f32,
    ];
    let side = normalize_or(cross(ndir, view_dir), cam_right);
    let sx = f64::from(side[0] * half_width);
    let sy = f64::from(side[1] * half_width);
    let sz = f64::from(side[2] * half_width);
    let corners = [
        [head[0] - sx, head[1] - sy, head[2] - sz],
        [
            tail[0] - sx * 0.25,
            tail[1] - sy * 0.25,
            tail[2] - sz * 0.25,
        ],
        [
            tail[0] + sx * 0.25,
            tail[1] + sy * 0.25,
            tail[2] + sz * 0.25,
        ],
        [head[0] + sx, head[1] + sy, head[2] + sz],
    ];
    out.push(WorldQuad::new(corners, argb, WorldDepth::Tested));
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

fn dist_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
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
