//! Fluid, continuous piece-by-piece sky jigsaw animation (`v0.3.1`):
//! 0) Directed Optical Launch: silky laser beams & fine light comets fire directly from the ground
//!    projector lens to each piece's floating staging position in a smooth flowing wave.
//! 1) Fine Stardust Sketching: beam scan point sweeps gracefully across each piece while delicate
//!    circular stardust orbs & 4-point star sparkles spiral inward to condense the jigsaw piece,
//!    trailing slender golden starlight waterfalls below.
//! 2) Continuous Piece-by-Piece Glide: after a brief 3D hover beat, each piece glides along a
//!    smooth S-curve arc straight into its final canvas slot—one right after another like flowing
//!    light, with zero jarring big-chunk breaks!
//! 3) Showcase & Slideshow: seamless seam fade-out, shader-calibrated clear colors, glowing 3D
//!    sky subtitles/LRC lyrics, silky weeping-willow fireworks, warm rounded Kongming lanterns,
//!    and slideshow progression or stardust dissolve.

use crate::audio::AudioCue;
use crate::config::{PlayMode, ProjectorConfig, ShaderProfile};
use crate::jigsaw::{BakedPuzzle, PIECE_PAD};
use crate::subtitles::SubtitleTrack;

const MAX_PARTICLES: usize = 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowPhase {
    Assembling,
    Completed,
    Dissolving,
}

#[derive(Clone, Copy, Debug)]
pub struct DirectedBeam {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub rgb: u32,
    pub intensity: f32,
}

#[derive(Clone, Debug)]
struct PieceTrack {
    piece_idx: usize,
    target_right: f32,
    target_up: f32,
    stage_pos: [f64; 3],
    stage_rot: [f32; 3],
    t_beam_start: f32,
    t_gather_start: f32,
    t_gather_end: f32,
    t_fly_start: f32,
    t_fly_end: f32,
    beam_burst: bool,
    snapped: bool,
    beam_arc: [f32; 3],
    particle_seeds: Vec<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleKind {
    /// Silky circular glowing stardust orb.
    Spark,
    /// Delicate 4-point celestial star sparkle.
    StarSpark,
    /// Tapered luminous comet/beam pulse streak.
    BeamTrail,
    /// Slender golden starlight waterfall thread.
    GoldWaterfall,
    /// Rising firework rocket trail.
    FireworkRocket,
    /// Weeping-willow firework glowing streak.
    FireworkStreak,
    /// Warm rounded glowing Kongming sky lantern.
    Lantern,
}

#[derive(Clone, Copy, Debug)]
pub struct LiveParticle {
    pub pos: [f64; 3],
    pub vel: [f32; 3],
    pub gravity: f32,
    pub drag: f32,
    pub age: f32,
    pub max_age: f32,
    pub size: f32,
    pub rgb: u32,
    pub kind: ParticleKind,
}

#[derive(Clone, Copy, Debug)]
pub struct PiecePose {
    pub piece_idx: usize,
    pub center: [f64; 3],
    pub right_axis: [f32; 3],
    pub up_axis: [f32; 3],
    pub half_w: f32,
    pub half_h: f32,
    pub alpha: f32,
    pub flash: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct FullCanvasPose {
    pub center: [f64; 3],
    pub right_axis: [f32; 3],
    pub up_axis: [f32; 3],
    pub half_w: f32,
    pub half_h: f32,
    pub alpha: f32,
}

/// Frame step outcome returned by `ActiveShow::tick`.
pub struct TickOutcome {
    pub alive: bool,
    /// True once a slideshow slide has finished holding and wants the next photo to launch!
    pub advance_slideshow: bool,
    pub cues: Vec<AudioCue>,
}

pub struct ActiveShow {
    pub dimension: String,
    pub projector_pos: [i32; 3],
    pub origin: [f64; 3],
    pub canvas_center: [f64; 3],
    pub right_axis: [f32; 3],
    pub up_axis: [f32; 3],
    pub forward_axis: [f32; 3],
    pub cell_w: f32,
    pub cell_h: f32,
    pub puzzle: BakedPuzzle,
    pub shader_profile: ShaderProfile,
    pub play_mode: PlayMode,
    pub fireworks: bool,
    pub auto_dissolve: bool,
    pub seamless_finish: bool,
    pub sound_effects: bool,
    pub subtitles_enabled: bool,
    pub subtitle_track: SubtitleTrack,
    /// Elapsed music clock (continues seamlessly across slideshow photos when music stays playing).
    pub music_clock: f32,
    pub phase: ShowPhase,
    pub elapsed: f32,
    pub completed_at: f32,
    pub dissolve_start: f32,
    tracks: Vec<PieceTrack>,
    pub particles: Vec<LiveParticle>,
    rng: u64,
    launched_cue: bool,
    slideshow_dispatched: bool,
    firework_cooldown: f32,
    lantern_cooldown: f32,
    waterfall_accum: f32,
    beam_accum: f32,
    snapped_count: usize,
    pub texture_revision: u64,
}

impl ActiveShow {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        dimension: String,
        projector_pos: [i32; 3],
        cfg: &ProjectorConfig,
        fallback_yaw_deg: f32,
        puzzle: BakedPuzzle,
        subtitle_track: SubtitleTrack,
        initial_music_clock: f32,
        texture_revision: u64,
    ) -> Self {
        let origin = [
            f64::from(projector_pos[0]) + 0.5,
            f64::from(projector_pos[1]) + 1.06,
            f64::from(projector_pos[2]) + 0.5,
        ];
        let (right_2d, fwd_2d) = cfg.facing.basis(fallback_yaw_deg);
        let canvas_center = [
            origin[0] + f64::from(fwd_2d[0] * cfg.forward_offset),
            origin[1] + f64::from(cfg.height_offset),
            origin[2] + f64::from(fwd_2d[1] * cfg.forward_offset),
        ];

        let tilt = cfg.tilt.radians();
        let (st, ct) = tilt.sin_cos();
        let right_axis = [right_2d[0], 0.0, right_2d[1]];
        let up_axis = [-fwd_2d[0] * st, ct, -fwd_2d[1] * st];
        let forward_axis = [fwd_2d[0] * ct, st, fwd_2d[1] * ct];

        let total_w = cfg.width_blocks;
        let total_h = (total_w / puzzle.aspect).clamp(4.0, 48.0);
        let cell_w = total_w / f32::from(puzzle.cols);
        let cell_h = total_h / f32::from(puzzle.rows);
        let n = puzzle.pieces.len().max(1);
        let total_dur = cfg.duration.assembly_seconds();

        let mut rng = 0x9E37_79B9_7F4A_7C15_u64
            ^ ((projector_pos[0] as u64).wrapping_mul(73_856_093))
            ^ ((projector_pos[2] as u64).wrapping_mul(19_349_663))
            ^ (texture_revision.wrapping_mul(0x517C_C1B7_2722_0A95));

        // Continuous rhythmic bottom-to-top flowing diagonal wave so every piece connects
        // organically to its neighbors with zero jarring big-chunk jumps!
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| {
            let pa = &puzzle.pieces[a];
            let pb = &puzzle.pieces[b];
            let row_a = f32::from(puzzle.rows.saturating_sub(1 + pa.row));
            let row_b = f32::from(puzzle.rows.saturating_sub(1 + pb.row));
            let wave_a = row_a * 1.15 + f32::from(pa.col) * 0.42;
            let wave_b = row_b * 1.15 + f32::from(pb.col) * 0.42;
            wave_a
                .partial_cmp(&wave_b)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| pa.col.cmp(&pb.col))
        });

        let beam_len = 0.68_f32;
        let gather_len = (total_dur * 0.14).clamp(1.4, 2.6);
        let hover_beat = 0.30_f32;
        let fly_len = (total_dur * 0.11).clamp(0.95, 1.65);
        let stagger_span = (total_dur - beam_len - gather_len - hover_beat - fly_len).max(2.4);

        let mut tracks = Vec::with_capacity(n);
        let mut max_end = 0.0_f32;
        for (rank, &piece_idx) in order.iter().enumerate() {
            let p = &puzzle.pieces[piece_idx];
            let target_right = (f32::from(p.col) + 0.5 - f32::from(puzzle.cols) * 0.5) * cell_w;
            let target_up = (f32::from(puzzle.rows) * 0.5 - (f32::from(p.row) + 0.5)) * cell_h;

            let frac = if n > 1 {
                rank as f32 / (n - 1) as f32
            } else {
                0.0
            };
            let t_beam_start = 0.20 + frac * stagger_span;
            let t_gather_start = t_beam_start + beam_len;
            let t_gather_end = t_gather_start + gather_len;
            let t_fly_start = t_gather_end + hover_beat;
            let t_fly_end = t_fly_start + fly_len;
            max_end = max_end.max(t_fly_end);

            // Stage each piece gracefully slightly outward and forward from its own final slot
            // so the assembly reads like an effortless, continuous blooming wave!
            let spread_r = target_right * 1.32 + (next_f32(&mut rng) - 0.5) * cell_w * 1.25;
            let spread_u = target_up * 1.24 + (next_f32(&mut rng) - 0.35) * cell_h * 1.35 + 1.2;
            let spread_f = -2.2 - next_f32(&mut rng) * 4.2;
            let stage_pos = [
                canvas_center[0]
                    + f64::from(
                        right_axis[0] * spread_r
                            + up_axis[0] * spread_u
                            + forward_axis[0] * spread_f,
                    ),
                canvas_center[1]
                    + f64::from(
                        right_axis[1] * spread_r
                            + up_axis[1] * spread_u
                            + forward_axis[1] * spread_f,
                    ),
                canvas_center[2]
                    + f64::from(
                        right_axis[2] * spread_r
                            + up_axis[2] * spread_u
                            + forward_axis[2] * spread_f,
                    ),
            ];
            let stage_rot = [
                (next_f32(&mut rng) - 0.5) * 0.36,
                (next_f32(&mut rng) - 0.5) * 0.62,
                (next_f32(&mut rng) - 0.5) * 0.38,
            ];

            let arc_side = (next_f32(&mut rng) - 0.5) * 3.6;
            let arc_up = 1.4 + next_f32(&mut rng) * 2.8;
            let beam_arc = [right_axis[0] * arc_side, arc_up, right_axis[2] * arc_side];

            let mut particle_seeds = Vec::with_capacity(p.samples.len());
            for _ in 0..p.samples.len() {
                let ang = next_f32(&mut rng) * std::f32::consts::TAU;
                let rad = 1.0 + next_f32(&mut rng) * (total_w * 0.22).clamp(1.8, 5.2);
                let dy = (next_f32(&mut rng) - 0.52) * 2.8;
                particle_seeds.push([ang.cos() * rad, dy, ang.sin() * rad]);
            }

            tracks.push(PieceTrack {
                piece_idx,
                target_right,
                target_up,
                stage_pos,
                stage_rot,
                t_beam_start,
                t_gather_start,
                t_gather_end,
                t_fly_start,
                t_fly_end,
                beam_burst: false,
                snapped: false,
                beam_arc,
                particle_seeds,
            });
        }

        let mut show = Self {
            dimension,
            projector_pos,
            origin,
            canvas_center,
            right_axis,
            up_axis,
            forward_axis,
            cell_w,
            cell_h,
            puzzle,
            shader_profile: cfg.shader_profile,
            play_mode: cfg.play_mode,
            fireworks: cfg.fireworks,
            auto_dissolve: cfg.auto_dissolve,
            seamless_finish: cfg.seamless_finish,
            sound_effects: cfg.sound_effects,
            subtitles_enabled: cfg.subtitles,
            subtitle_track,
            music_clock: initial_music_clock,
            phase: ShowPhase::Assembling,
            elapsed: 0.0,
            completed_at: max_end,
            dissolve_start: 0.0,
            tracks,
            particles: Vec::with_capacity(1400),
            rng,
            launched_cue: false,
            slideshow_dispatched: false,
            firework_cooldown: 1.5,
            lantern_cooldown: 0.55,
            waterfall_accum: 0.0,
            beam_accum: 0.0,
            snapped_count: 0,
            texture_revision,
        };

        if cfg.fireworks {
            for _ in 0..10 {
                show.spawn_lantern(true);
            }
        }
        show
    }

    pub fn active_subtitle(&self) -> Option<(&str, f32)> {
        if !self.subtitles_enabled || self.phase == ShowPhase::Dissolving {
            return None;
        }
        let clock = if self.subtitle_track.is_timed {
            self.music_clock
        } else {
            self.elapsed
        };
        self.subtitle_track.active_at(clock)
    }

    pub fn seamless_blend(&self) -> f32 {
        if !self.seamless_finish || self.phase != ShowPhase::Completed {
            return 0.0;
        }
        let since = (self.elapsed - self.completed_at).max(0.0);
        ease_in_out_cubic((since / 1.4).clamp(0.0, 1.0))
    }

    pub fn full_canvas_pose(&self) -> Option<FullCanvasPose> {
        let mut alpha = self.seamless_blend();
        if self.phase == ShowPhase::Dissolving {
            let fade = (1.0 - (self.elapsed - self.dissolve_start) / 0.5).clamp(0.0, 1.0);
            alpha = if self.seamless_finish && self.dissolve_start > self.completed_at {
                fade
            } else {
                0.0
            };
        }
        if alpha <= 0.01 {
            return None;
        }
        Some(FullCanvasPose {
            center: self.canvas_center,
            right_axis: self.right_axis,
            up_axis: self.up_axis,
            half_w: self.cell_w * f32::from(self.puzzle.cols) * 0.5,
            half_h: self.cell_h * f32::from(self.puzzle.rows) * 0.5,
            alpha,
        })
    }

    pub fn begin_dissolve(&mut self) {
        if self.phase == ShowPhase::Dissolving {
            return;
        }
        self.phase = ShowPhase::Dissolving;
        self.dissolve_start = self.elapsed;

        let poses = self.piece_poses_raw(1.0);
        for pose in poses {
            let piece = &self.puzzle.pieces[pose.piece_idx];
            for (idx, sample) in piece.samples.iter().enumerate() {
                if self.particles.len() >= MAX_PARTICLES {
                    break;
                }
                let sx = sample.local_x * self.cell_w;
                let sy = -sample.local_y * self.cell_h;
                let px = pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy);
                let py = pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy);
                let pz = pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy);
                let spread_x = (next_f32(&mut self.rng) - 0.5) * 4.0;
                let spread_y = 0.6 + next_f32(&mut self.rng) * 3.0;
                let spread_z = (next_f32(&mut self.rng) - 0.5) * 4.0;
                self.particles.push(LiveParticle {
                    pos: [px, py, pz],
                    vel: [spread_x, spread_y, spread_z],
                    gravity: -0.75,
                    drag: 0.968,
                    age: 0.0,
                    max_age: 2.2 + next_f32(&mut self.rng) * 2.2,
                    size: (self.cell_w * 0.026).clamp(0.055, 0.13),
                    rgb: sample.rgb,
                    kind: if idx % 6 == 0 {
                        ParticleKind::StarSpark
                    } else {
                        ParticleKind::Spark
                    },
                });
            }
        }
    }

    pub fn tick(&mut self, dt_raw: f32) -> TickOutcome {
        let dt = dt_raw.clamp(0.0, 0.1);
        self.elapsed += dt;
        self.music_clock += dt;
        let mut cues = Vec::new();
        let mut advance_slideshow = false;

        if !self.launched_cue {
            self.launched_cue = true;
            if self.sound_effects {
                cues.push(AudioCue::ShowLaunch(self.origin));
            }
        }

        if self.phase == ShowPhase::Assembling && self.elapsed >= self.completed_at {
            self.phase = ShowPhase::Completed;
            if self.sound_effects {
                cues.push(AudioCue::ShowComplete(self.canvas_center));
            }
            if self.fireworks {
                self.launch_firework_rocket(&mut cues);
                self.launch_firework_rocket(&mut cues);
            }
        }

        if self.play_mode == PlayMode::Slideshow
            && self.phase == ShowPhase::Completed
            && !self.slideshow_dispatched
            && self.elapsed >= self.completed_at + 8.5
        {
            self.slideshow_dispatched = true;
            advance_slideshow = true;
        } else if self.play_mode == PlayMode::Single
            && self.phase == ShowPhase::Completed
            && self.auto_dissolve
            && self.elapsed >= self.completed_at + 14.0
        {
            self.begin_dissolve();
        }

        self.beam_accum += dt;
        let emit_beam = self.beam_accum >= 0.024;
        if emit_beam {
            self.beam_accum = 0.0;
        }
        self.waterfall_accum += dt;
        let emit_waterfall = self.waterfall_accum >= 0.028;
        if emit_waterfall {
            self.waterfall_accum = 0.0;
        }

        let mut comet_arrivals: Vec<([f64; 3], u32)> = Vec::new();
        let mut directed_pulses: Vec<([f64; 3], [f32; 3], u32)> = Vec::new();
        let mut scan_sparks: Vec<([f64; 3], u32)> = Vec::new();
        let mut snap_events: Vec<([f64; 3], u32)> = Vec::new();
        let mut waterfall_sources: Vec<([f64; 3], u32)> = Vec::new();
        let total_snaps = self.tracks.len().max(1);

        for track in &mut self.tracks {
            let accent = self.puzzle.pieces[track.piece_idx].accent_rgb;

            if emit_beam
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_beam_start
                && self.elapsed < track.t_gather_start
            {
                let u = ((self.elapsed - track.t_beam_start)
                    / (track.t_gather_start - track.t_beam_start))
                    .clamp(0.0, 1.0);
                let (pos, tangent) =
                    eval_beam_comet(self.origin, track.stage_pos, track.beam_arc, u);
                let len =
                    (tangent[0] * tangent[0] + tangent[1] * tangent[1] + tangent[2] * tangent[2])
                        .sqrt()
                        .max(0.1);
                let dir = [tangent[0] / len, tangent[1] / len, tangent[2] / len];
                directed_pulses.push((pos, [dir[0] * 14.0, dir[1] * 14.0, dir[2] * 14.0], accent));
            }

            if emit_beam
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_gather_start
                && self.elapsed < track.t_gather_end
            {
                let g_t = ((self.elapsed - track.t_gather_start)
                    / (track.t_gather_end - track.t_gather_start))
                    .clamp(0.0, 1.0);
                let scan_pt = scan_point_on_piece(
                    track,
                    self.elapsed,
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    self.forward_axis,
                    self.cell_w,
                    self.cell_h,
                    g_t,
                );
                let dx = (scan_pt[0] - self.origin[0]) as f32;
                let dy = (scan_pt[1] - self.origin[1]) as f32;
                let dz = (scan_pt[2] - self.origin[2]) as f32;
                let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.5);
                let dir = [dx / dist, dy / dist, dz / dist];
                let frac = (self.elapsed * 2.8 + track.piece_idx as f32 * 0.37).fract();
                let pulse_pos = [
                    self.origin[0] + f64::from(dx * frac),
                    self.origin[1] + f64::from(dy * frac),
                    self.origin[2] + f64::from(dz * frac),
                ];
                directed_pulses.push((
                    pulse_pos,
                    [dir[0] * 18.0, dir[1] * 18.0, dir[2] * 18.0],
                    accent,
                ));
                scan_sparks.push((scan_pt, accent));
            }

            if self.elapsed >= track.t_gather_start && !track.beam_burst {
                track.beam_burst = true;
                comet_arrivals.push((track.stage_pos, accent));
            }

            if self.elapsed >= track.t_fly_end && !track.snapped {
                track.snapped = true;
                let target = final_slot_pos(
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    track.target_right,
                    track.target_up,
                );
                snap_events.push((target, accent));
            }

            if emit_waterfall
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_gather_start
                && self.elapsed <= track.t_fly_end + 0.15
            {
                let pose = compute_track_pose(
                    track,
                    self.elapsed,
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    self.forward_axis,
                    self.cell_w,
                    self.cell_h,
                );
                waterfall_sources.push((pose.center, accent));
            }
        }

        for (pos, vel, accent) in directed_pulses {
            if self.particles.len() < MAX_PARTICLES {
                self.particles.push(LiveParticle {
                    pos,
                    vel,
                    gravity: 0.0,
                    drag: 0.99,
                    age: 0.0,
                    max_age: 0.24,
                    size: 0.085,
                    rgb: blend_rgb(0xFF_F0AC, accent, 0.55),
                    kind: ParticleKind::BeamTrail,
                });
            }
        }

        for (pt, accent) in scan_sparks {
            if self.particles.len() < MAX_PARTICLES {
                self.particles.push(LiveParticle {
                    pos: pt,
                    vel: [
                        (next_f32(&mut self.rng) - 0.5) * 1.8,
                        (next_f32(&mut self.rng) - 0.35) * 1.8,
                        (next_f32(&mut self.rng) - 0.5) * 1.8,
                    ],
                    gravity: -1.1,
                    drag: 0.94,
                    age: 0.0,
                    max_age: 0.45 + next_f32(&mut self.rng) * 0.30,
                    size: 0.085,
                    rgb: if next_f32(&mut self.rng) < 0.55 {
                        0xFF_F4BE
                    } else {
                        accent
                    },
                    kind: if next_f32(&mut self.rng) < 0.45 {
                        ParticleKind::StarSpark
                    } else {
                        ParticleKind::Spark
                    },
                });
            }
        }

        for (pos, accent) in comet_arrivals {
            self.spawn_ring_burst(pos, accent, 18, 2.5);
        }

        for (pos, accent) in snap_events {
            self.snapped_count += 1;
            self.spawn_ring_burst(pos, accent, 28, 3.6);
            if self.sound_effects {
                let progress = self.snapped_count as f32 / total_snaps as f32;
                cues.push(AudioCue::PieceSnap { pos, progress });
            }
        }

        for (center, rgb) in waterfall_sources {
            if self.particles.len() < MAX_PARTICLES {
                for _ in 0..2 {
                    let ox = (next_f32(&mut self.rng) - 0.5) * self.cell_w * 0.85;
                    let oy = (next_f32(&mut self.rng) - 0.5) * self.cell_h * 0.35;
                    let oz = (next_f32(&mut self.rng) - 0.5) * 0.35;
                    let is_gold = next_f32(&mut self.rng) < 0.80;
                    let color = if is_gold { 0xFF_E78C } else { rgb };
                    self.particles.push(LiveParticle {
                        pos: [
                            center[0]
                                + f64::from(self.right_axis[0] * ox + self.forward_axis[0] * oz),
                            center[1] + f64::from(oy - self.cell_h * 0.22),
                            center[2]
                                + f64::from(self.right_axis[2] * ox + self.forward_axis[2] * oz),
                        ],
                        vel: [
                            (next_f32(&mut self.rng) - 0.5) * 0.65,
                            -1.8 - next_f32(&mut self.rng) * 2.4,
                            (next_f32(&mut self.rng) - 0.5) * 0.65,
                        ],
                        gravity: -2.2,
                        drag: 0.986,
                        age: 0.0,
                        max_age: 1.2 + next_f32(&mut self.rng) * 1.3,
                        size: (self.cell_w * 0.022).clamp(0.048, 0.11),
                        rgb: color,
                        kind: ParticleKind::GoldWaterfall,
                    });
                }
            }
        }

        if self.fireworks && self.phase != ShowPhase::Dissolving {
            self.firework_cooldown -= dt;
            if self.firework_cooldown <= 0.0 {
                self.firework_cooldown = 2.8 + next_f32(&mut self.rng) * 2.5;
                self.launch_firework_rocket(&mut cues);
            }
            self.lantern_cooldown -= dt;
            if self.lantern_cooldown <= 0.0 && self.particles.len() < MAX_PARTICLES {
                self.lantern_cooldown = 1.15 + next_f32(&mut self.rng) * 0.95;
                self.spawn_lantern(false);
            }
        }

        let mut blasts: Vec<([f64; 3], u32)> = Vec::new();
        let mut i = 0;
        while i < self.particles.len() {
            let p = &mut self.particles[i];
            p.age += dt;
            if p.age >= p.max_age {
                if p.kind == ParticleKind::FireworkRocket {
                    blasts.push((p.pos, p.rgb));
                }
                self.particles.swap_remove(i);
                continue;
            }
            let drag_factor = p.drag.powf(dt * 60.0);
            p.vel[0] *= drag_factor;
            p.vel[1] = p.vel[1] * drag_factor + p.gravity * dt;
            p.vel[2] *= drag_factor;
            if p.kind == ParticleKind::Lantern {
                let sway = (self.elapsed * 0.75 + (i as f32) * 0.7).sin() * 0.22;
                p.pos[0] += f64::from((p.vel[0] + sway) * dt);
            } else {
                p.pos[0] += f64::from(p.vel[0] * dt);
            }
            p.pos[1] += f64::from(p.vel[1] * dt);
            p.pos[2] += f64::from(p.vel[2] * dt);
            i += 1;
        }

        for (pos, rgb) in blasts {
            self.detonate_willow_firework(pos, rgb);
            if self.sound_effects {
                cues.push(AudioCue::FireworkBlast(pos));
            }
        }

        let alive = if self.phase == ShowPhase::Dissolving {
            let since = self.elapsed - self.dissolve_start;
            since < 5.5 && !self.particles.is_empty()
        } else {
            true
        };
        TickOutcome {
            alive,
            advance_slideshow,
            cues,
        }
    }

    fn spawn_ring_burst(&mut self, center: [f64; 3], accent_rgb: u32, count: usize, max_spd: f32) {
        if self.particles.len() > MAX_PARTICLES {
            return;
        }
        for k in 0..count {
            let theta =
                (k as f32 / count as f32) * std::f32::consts::TAU + next_f32(&mut self.rng) * 0.18;
            let elev = (next_f32(&mut self.rng) - 0.5) * 0.85;
            let speed = max_spd * (0.42 + next_f32(&mut self.rng) * 0.72);
            let is_star = k % 3 == 0;
            let rgb = if is_star { 0xFF_F7CC } else { accent_rgb };
            self.particles.push(LiveParticle {
                pos: center,
                vel: [
                    theta.cos() * elev.cos() * speed,
                    elev.sin() * speed,
                    theta.sin() * elev.cos() * speed,
                ],
                gravity: -1.4,
                drag: 0.945,
                age: 0.0,
                max_age: 0.65 + next_f32(&mut self.rng) * 0.65,
                size: if is_star {
                    (self.cell_w * 0.042).clamp(0.095, 0.22)
                } else {
                    (self.cell_w * 0.028).clamp(0.06, 0.14)
                },
                rgb,
                kind: if is_star {
                    ParticleKind::StarSpark
                } else {
                    ParticleKind::Spark
                },
            });
        }
    }

    fn launch_firework_rocket(&mut self, cues: &mut Vec<AudioCue>) {
        if self.particles.len() > MAX_PARTICLES - 120 {
            return;
        }
        let total_w = self.cell_w * f32::from(self.puzzle.cols);
        let total_h = self.cell_h * f32::from(self.puzzle.rows);
        let side = if next_f32(&mut self.rng) < 0.5 {
            -1.0
        } else {
            1.0
        };
        let offset_r = side * (total_w * 0.62 + next_f32(&mut self.rng) * (total_w * 0.42));
        let offset_f = 2.5 + next_f32(&mut self.rng) * 6.5;
        let launch_pos = [
            self.canvas_center[0]
                + f64::from(self.right_axis[0] * offset_r + self.forward_axis[0] * offset_f),
            self.canvas_center[1] - f64::from(total_h * 0.52),
            self.canvas_center[2]
                + f64::from(self.right_axis[2] * offset_r + self.forward_axis[2] * offset_f),
        ];
        let palette = [0xFF_E47A, 0xFF_CC5C, 0x7A_F6FF, 0xB8_FF9E, 0xFF_A8DC];
        let rgb = palette[(next_u32(&mut self.rng) as usize) % palette.len()];
        let rise_h = total_h * (0.85 + next_f32(&mut self.rng) * 0.50);
        let fuse = 1.0 + next_f32(&mut self.rng) * 0.32;
        let vy = rise_h / fuse;
        self.particles.push(LiveParticle {
            pos: launch_pos,
            vel: [
                (next_f32(&mut self.rng) - 0.5) * 1.2,
                vy,
                (next_f32(&mut self.rng) - 0.5) * 1.2,
            ],
            gravity: -1.1,
            drag: 0.992,
            age: 0.0,
            max_age: fuse,
            size: 0.11,
            rgb,
            kind: ParticleKind::FireworkRocket,
        });
        if self.sound_effects {
            cues.push(AudioCue::FireworkLaunch(launch_pos));
        }
    }

    fn detonate_willow_firework(&mut self, center: [f64; 3], base_rgb: u32) {
        if self.particles.len() > MAX_PARTICLES - 120 {
            return;
        }
        for k in 0..96 {
            let z = next_f32(&mut self.rng) * 2.0 - 1.0;
            let phi = next_f32(&mut self.rng) * std::f32::consts::TAU;
            let r_xy = (1.0 - z * z).max(0.0).sqrt();
            let shell = if k % 4 == 0 { 0.60 } else { 1.0 };
            let speed = (4.8 + next_f32(&mut self.rng) * 4.5) * shell;
            let color = if k % 5 == 0 { 0xFF_F8D6 } else { base_rgb };
            self.particles.push(LiveParticle {
                pos: center,
                vel: [
                    r_xy * phi.cos() * speed,
                    z * speed,
                    r_xy * phi.sin() * speed,
                ],
                gravity: -2.6,
                drag: 0.945,
                age: 0.0,
                max_age: 1.7 + next_f32(&mut self.rng) * 1.1,
                size: 0.095,
                rgb: color,
                kind: ParticleKind::FireworkStreak,
            });
        }
        // Central delicate starburst flash
        for _ in 0..14 {
            let z = next_f32(&mut self.rng) * 2.0 - 1.0;
            let phi = next_f32(&mut self.rng) * std::f32::consts::TAU;
            let r_xy = (1.0 - z * z).max(0.0).sqrt();
            let speed = 1.6 + next_f32(&mut self.rng) * 2.2;
            self.particles.push(LiveParticle {
                pos: center,
                vel: [
                    r_xy * phi.cos() * speed,
                    z * speed,
                    r_xy * phi.sin() * speed,
                ],
                gravity: -0.6,
                drag: 0.93,
                age: 0.0,
                max_age: 0.75 + next_f32(&mut self.rng) * 0.45,
                size: 0.17,
                rgb: 0xFF_FCE2,
                kind: ParticleKind::StarSpark,
            });
        }
    }

    fn spawn_lantern(&mut self, pre_warm: bool) {
        let total_w = self.cell_w * f32::from(self.puzzle.cols);
        let total_h = self.cell_h * f32::from(self.puzzle.rows);
        let offset_r = (next_f32(&mut self.rng) - 0.5) * total_w * 2.2;
        let offset_f = (next_f32(&mut self.rng) - 0.35) * 15.0;
        let start_y = if pre_warm {
            self.canvas_center[1] + f64::from((next_f32(&mut self.rng) - 0.5) * total_h * 1.4)
        } else {
            self.canvas_center[1] - f64::from(total_h * 0.85)
        };
        let pos = [
            self.canvas_center[0]
                + f64::from(self.right_axis[0] * offset_r + self.forward_axis[0] * offset_f),
            start_y,
            self.canvas_center[2]
                + f64::from(self.right_axis[2] * offset_r + self.forward_axis[2] * offset_f),
        ];
        let max_age = 12.0 + next_f32(&mut self.rng) * 9.0;
        self.particles.push(LiveParticle {
            pos,
            vel: [0.0, 0.62 + next_f32(&mut self.rng) * 0.52, 0.0],
            gravity: 0.0,
            drag: 1.0,
            age: if pre_warm {
                next_f32(&mut self.rng) * max_age * 0.5
            } else {
                0.0
            },
            max_age,
            size: 0.46 + next_f32(&mut self.rng) * 0.24,
            rgb: 0xFF_8C3A,
            kind: ParticleKind::Lantern,
        });
    }

    pub fn directed_beams(&self) -> Vec<DirectedBeam> {
        if self.phase == ShowPhase::Dissolving {
            return Vec::new();
        }
        let mut out = Vec::new();
        for tr in &self.tracks {
            let accent = self.puzzle.pieces[tr.piece_idx].accent_rgb;
            if self.elapsed >= tr.t_beam_start && self.elapsed < tr.t_gather_start {
                let u = ((self.elapsed - tr.t_beam_start) / (tr.t_gather_start - tr.t_beam_start))
                    .clamp(0.0, 1.0);
                let (head, _) = eval_beam_comet(self.origin, tr.stage_pos, tr.beam_arc, u);
                out.push(DirectedBeam {
                    from: self.origin,
                    to: head,
                    rgb: accent,
                    intensity: 0.85,
                });
            } else if self.elapsed >= tr.t_gather_start && self.elapsed < tr.t_gather_end {
                let g_t = ((self.elapsed - tr.t_gather_start)
                    / (tr.t_gather_end - tr.t_gather_start))
                    .clamp(0.0, 1.0);
                let scan_pt = scan_point_on_piece(
                    tr,
                    self.elapsed,
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    self.forward_axis,
                    self.cell_w,
                    self.cell_h,
                    g_t,
                );
                let fade = if g_t > 0.78 {
                    (1.0 - (g_t - 0.78) / 0.22).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                out.push(DirectedBeam {
                    from: self.origin,
                    to: scan_pt,
                    rgb: accent,
                    intensity: fade * 0.85,
                });
            }
        }
        out
    }

    pub fn piece_poses(&self) -> Vec<PiecePose> {
        let seamless_fade = 1.0 - self.seamless_blend();
        if seamless_fade <= 0.01 {
            return Vec::new();
        }
        self.piece_poses_raw(seamless_fade)
    }

    fn piece_poses_raw(&self, global_alpha: f32) -> Vec<PiecePose> {
        if self.phase == ShowPhase::Dissolving {
            let fade = (1.0 - (self.elapsed - self.dissolve_start) / 0.5).clamp(0.0, 1.0);
            if fade <= 0.01 {
                return Vec::new();
            }
            return self
                .tracks
                .iter()
                .map(|tr| {
                    let mut p = compute_track_pose(
                        tr,
                        self.completed_at,
                        self.canvas_center,
                        self.right_axis,
                        self.up_axis,
                        self.forward_axis,
                        self.cell_w,
                        self.cell_h,
                    );
                    p.alpha *= fade * global_alpha;
                    p
                })
                .collect();
        }
        let mut out = Vec::with_capacity(self.tracks.len());
        for tr in &self.tracks {
            if self.elapsed < tr.t_gather_start {
                continue;
            }
            let mut pose = compute_track_pose(
                tr,
                self.elapsed,
                self.canvas_center,
                self.right_axis,
                self.up_axis,
                self.forward_axis,
                self.cell_w,
                self.cell_h,
            );
            pose.alpha *= global_alpha;
            if pose.alpha > 0.01 {
                out.push(pose);
            }
        }
        out
    }

    /// Fine converging stardust orbs `(pos, radius, argb, is_star)` for stage-1 sketching.
    pub fn gathering_particles(&self, out: &mut Vec<([f64; 3], f32, u32, bool)>) {
        if self.phase == ShowPhase::Dissolving {
            return;
        }
        let base_size = (self.cell_w * 0.032).clamp(0.065, 0.16);
        for tr in &self.tracks {
            if self.elapsed < tr.t_gather_start || self.elapsed > tr.t_gather_end + 0.10 {
                continue;
            }
            let raw_t = ((self.elapsed - tr.t_gather_start)
                / (tr.t_gather_end - tr.t_gather_start))
                .clamp(0.0, 1.0);
            let ease = ease_out_cubic(raw_t);
            let pose = compute_track_pose(
                tr,
                self.elapsed,
                self.canvas_center,
                self.right_axis,
                self.up_axis,
                self.forward_axis,
                self.cell_w,
                self.cell_h,
            );
            let piece = &self.puzzle.pieces[tr.piece_idx];
            let alpha_f = if raw_t < 0.14 {
                raw_t / 0.14
            } else if raw_t > 0.80 {
                (1.0 - (raw_t - 0.80) / 0.20).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let a8 = (alpha_f * 235.0).round() as u32;
            if a8 < 8 {
                continue;
            }
            let swirl = (1.0 - ease) * 3.2;
            let (sin_s, cos_s) = swirl.sin_cos();

            for (idx, (sample, seed)) in piece.samples.iter().zip(&tr.particle_seeds).enumerate() {
                let sx = sample.local_x * self.cell_w;
                let sy = -sample.local_y * self.cell_h;
                let dest_x =
                    pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy);
                let dest_y =
                    pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy);
                let dest_z =
                    pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy);

                let rem = 1.0 - ease;
                let rx = seed[0] * cos_s - seed[2] * sin_s;
                let rz = seed[0] * sin_s + seed[2] * cos_s;
                let px = dest_x + f64::from(rx * rem);
                let py = dest_y + f64::from(seed[1] * rem);
                let pz = dest_z + f64::from(rz * rem);

                let rgb = if raw_t < 0.28 {
                    blend_rgb(0xFF_F0AC, sample.rgb, raw_t / 0.28)
                } else {
                    sample.rgb
                };
                let is_star = idx % 7 == 0;
                let sz = if is_star {
                    base_size * (1.15 + 0.35 * rem)
                } else {
                    base_size * (0.68 + 0.38 * rem)
                };
                out.push(([px, py, pz], sz, (a8 << 24) | rgb, is_star));
            }
        }
    }
}

fn final_slot_pos(
    canvas_center: [f64; 3],
    base_right: [f32; 3],
    base_up: [f32; 3],
    target_right: f32,
    target_up: f32,
) -> [f64; 3] {
    [
        canvas_center[0] + f64::from(base_right[0] * target_right + base_up[0] * target_up),
        canvas_center[1] + f64::from(base_right[1] * target_right + base_up[1] * target_up),
        canvas_center[2] + f64::from(base_right[2] * target_right + base_up[2] * target_up),
    ]
}

#[allow(clippy::too_many_arguments)]
fn scan_point_on_piece(
    tr: &PieceTrack,
    elapsed: f32,
    canvas_center: [f64; 3],
    base_right: [f32; 3],
    base_up: [f32; 3],
    base_fwd: [f32; 3],
    cell_w: f32,
    cell_h: f32,
    gather_t: f32,
) -> [f64; 3] {
    let pose = compute_track_pose(
        tr,
        elapsed,
        canvas_center,
        base_right,
        base_up,
        base_fwd,
        cell_w,
        cell_h,
    );
    let ang = gather_t * std::f32::consts::TAU * 1.6 + tr.piece_idx as f32;
    let radius = (1.0 - gather_t * 0.55) * 0.52;
    let lx = ang.cos() * radius * cell_w;
    let ly = ang.sin() * radius * cell_h;
    [
        pose.center[0] + f64::from(pose.right_axis[0] * lx + pose.up_axis[0] * ly),
        pose.center[1] + f64::from(pose.right_axis[1] * lx + pose.up_axis[1] * ly),
        pose.center[2] + f64::from(pose.right_axis[2] * lx + pose.up_axis[2] * ly),
    ]
}

fn eval_beam_comet(start: [f64; 3], end: [f64; 3], arc: [f32; 3], u: f32) -> ([f64; 3], [f32; 3]) {
    let t = ease_in_out_cubic(u);
    let mid = [
        (start[0] + end[0]) * 0.5 + f64::from(arc[0]),
        (start[1] + end[1]) * 0.5 + f64::from(arc[1]),
        (start[2] + end[2]) * 0.5 + f64::from(arc[2]),
    ];
    let omt = 1.0 - t;
    let pos = [
        f64::from(omt * omt) * start[0]
            + f64::from(2.0 * omt * t) * mid[0]
            + f64::from(t * t) * end[0],
        f64::from(omt * omt) * start[1]
            + f64::from(2.0 * omt * t) * mid[1]
            + f64::from(t * t) * end[1],
        f64::from(omt * omt) * start[2]
            + f64::from(2.0 * omt * t) * mid[2]
            + f64::from(t * t) * end[2],
    ];
    let vel = [
        (2.0 * omt * (mid[0] - start[0]) as f32) + (2.0 * t * (end[0] - mid[0]) as f32),
        (2.0 * omt * (mid[1] - start[1]) as f32) + (2.0 * t * (end[1] - mid[1]) as f32),
        (2.0 * omt * (mid[2] - start[2]) as f32) + (2.0 * t * (end[2] - mid[2]) as f32),
    ];
    (pos, vel)
}

#[allow(clippy::too_many_arguments)]
fn compute_track_pose(
    tr: &PieceTrack,
    elapsed: f32,
    canvas_center: [f64; 3],
    base_right: [f32; 3],
    base_up: [f32; 3],
    base_fwd: [f32; 3],
    cell_w: f32,
    cell_h: f32,
) -> PiecePose {
    let target = final_slot_pos(
        canvas_center,
        base_right,
        base_up,
        tr.target_right,
        tr.target_up,
    );

    let (center, rot, alpha, scale, flash) = if elapsed < tr.t_gather_end {
        // Stage 1: Condensing from fine laser-scanned stardust.
        let t =
            ((elapsed - tr.t_gather_start) / (tr.t_gather_end - tr.t_gather_start)).clamp(0.0, 1.0);
        let alpha = ((t - 0.30) / 0.70).clamp(0.0, 1.0);
        let bob = (elapsed * 1.7 + tr.piece_idx as f32).sin() * 0.22;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        (
            c,
            tr.stage_rot,
            alpha,
            0.88 + 0.12 * ease_out_cubic(t),
            (1.0 - alpha) * 0.65,
        )
    } else if elapsed < tr.t_fly_start {
        // Brief 3D floating hover beat before gliding seamlessly into the canvas.
        let bob = (elapsed * 1.7 + tr.piece_idx as f32).sin() * 0.22;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        (c, tr.stage_rot, 1.0, 1.0, 0.20)
    } else if elapsed < tr.t_fly_end {
        // Stage 2: Smooth continuous S-curve glide straight into its exact final slot!
        let u = ((elapsed - tr.t_fly_start) / (tr.t_fly_end - tr.t_fly_start)).clamp(0.0, 1.0);
        let e = ease_in_out_cubic(u);
        let arc_h = (u * std::f32::consts::PI).sin() * 1.15;
        let c = [
            tr.stage_pos[0] + (target[0] - tr.stage_pos[0]) * f64::from(e),
            tr.stage_pos[1] + (target[1] - tr.stage_pos[1]) * f64::from(e) + f64::from(arc_h),
            tr.stage_pos[2] + (target[2] - tr.stage_pos[2]) * f64::from(e),
        ];
        let rem = 1.0 - e;
        let r = [
            tr.stage_rot[0] * rem,
            tr.stage_rot[1] * rem,
            tr.stage_rot[2] * rem,
        ];
        (c, r, 1.0, 1.0, 0.14 * (1.0 - u))
    } else {
        // Locked smoothly in its final canvas slot with a crisp settling sparkle!
        let snap_flash = (1.0 - (elapsed - tr.t_fly_end) / 0.42).clamp(0.0, 1.0) * 0.48;
        (target, [0.0, 0.0, 0.0], 1.0, 1.0, snap_flash)
    };

    let (right_axis, up_axis) = rotate_basis(base_right, base_up, base_fwd, rot[0], rot[1], rot[2]);
    let pad_scale = (1.0 + 2.0 * PIECE_PAD) * 0.5 * scale;
    PiecePose {
        piece_idx: tr.piece_idx,
        center,
        right_axis,
        up_axis,
        half_w: cell_w * pad_scale,
        half_h: cell_h * pad_scale,
        alpha,
        flash,
    }
}

fn rotate_basis(
    r: [f32; 3],
    u: [f32; 3],
    f: [f32; 3],
    pitch: f32,
    yaw: f32,
    roll: f32,
) -> ([f32; 3], [f32; 3]) {
    let (sr, cr) = roll.sin_cos();
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let lx = [cy * cr + sy * sp * sr, cp * sr, -sy * cr + cy * sp * sr];
    let ly = [-cy * sr + sy * sp * cr, cp * cr, sy * sr + cy * sp * cr];
    let map = |v: [f32; 3]| -> [f32; 3] {
        [
            r[0] * v[0] + u[0] * v[1] + f[0] * v[2],
            r[1] * v[0] + u[1] * v[1] + f[1] * v[2],
            r[2] * v[0] + u[2] * v[1] + f[2] * v[2],
        ]
    };
    (map(lx), map(ly))
}

fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t;
    1.0 - u * u * u
}

fn ease_in_out_cubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

fn blend_rgb(a: u32, b: u32, t: f32) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |ca: u32, cb: u32| -> u32 {
        (ca as f32 + (cb as f32 - ca as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u32
    };
    let r = mix((a >> 16) & 0xFF, (b >> 16) & 0xFF);
    let g = mix((a >> 8) & 0xFF, (b >> 8) & 0xFF);
    let bl = mix(a & 0xFF, b & 0xFF);
    (r << 16) | (g << 8) | bl
}

fn next_u32(state: &mut u64) -> u32 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    ((x.wrapping_mul(0x2545_F491_4F6C_DD1D)) >> 32) as u32
}

fn next_f32(state: &mut u64) -> f32 {
    (next_u32(state) >> 8) as f32 / (1u32 << 24) as f32
}
