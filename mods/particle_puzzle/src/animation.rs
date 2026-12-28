//! Four-stage cinematic sky jigsaw animation:
//! 0) Launch: the 3D projector lens erupts with a violet-gold energy beam and fires glowing
//!    comet projectiles up into the sky toward every piece's staging point.
//! 1) Gathering: comets burst into converging fine stardust that sketches each glowing piece
//!    while golden waterfall sparks cascade underneath.
//! 2) Floating & Snapping: pieces hover with gentle tilt, then arc cleanly into the tilted sky
//!    canvas with an amethyst chime & starburst on snap.
//! 3) Completed showcase: optional seamless cross-fade erases interior jigsaw seams into one
//!    luminous artwork, flanked by rising rockets that burst into weeping willow fireworks and
//!    layered warm Kongming lanterns; dissolves into drifting stardust on demand or timer.

use crate::audio::AudioCue;
use crate::config::ProjectorConfig;
use crate::jigsaw::{BakedPuzzle, PIECE_PAD};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowPhase {
    Assembling,
    Completed,
    Dissolving,
}

#[derive(Clone, Debug)]
struct PieceTrack {
    piece_idx: usize,
    target_right: f32,
    target_up: f32,
    stage_pos: [f64; 3],
    stage_rot: [f32; 3],
    /// Stage 0: comet shoots from projector lens -> `stage_pos`.
    t_beam_start: f32,
    t_gather_start: f32,
    t_gather_end: f32,
    t_fly_start: f32,
    t_fly_end: f32,
    beam_burst: bool,
    snapped_burst: bool,
    /// Curved midpoint offset so each comet arcs gracefully out of the projector lens.
    beam_arc: [f32; 3],
    particle_seeds: Vec<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleKind {
    Spark,
    BeamTrail,
    GoldWaterfall,
    FireworkRocket,
    FireworkStreak,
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

/// Extracted pose for the unified seamless full-picture quad once assembly completes.
#[derive(Clone, Copy, Debug)]
pub struct FullCanvasPose {
    pub center: [f64; 3],
    pub right_axis: [f32; 3],
    pub up_axis: [f32; 3],
    pub half_w: f32,
    pub half_h: f32,
    pub alpha: f32,
}

/// A crisp, directed laser-like projection ray linking the projector lens directly to a piece
/// currently being launched or scanned into existence in the sky!
#[derive(Clone, Copy, Debug)]
pub struct DirectedBeam {
    pub from: [f64; 3],
    pub to: [f64; 3],
    pub rgb: u32,
    pub intensity: f32,
}

pub struct ActiveShow {
    pub dimension: String,
    /// Exact lens top of the projector block (`[x+0.5, y+1.06, z+0.5]`).
    pub origin: [f64; 3],
    pub canvas_center: [f64; 3],
    pub right_axis: [f32; 3],
    pub up_axis: [f32; 3],
    pub forward_axis: [f32; 3],
    pub cell_w: f32,
    pub cell_h: f32,
    pub puzzle: BakedPuzzle,
    pub fireworks: bool,
    pub auto_dissolve: bool,
    pub seamless_finish: bool,
    pub sound_effects: bool,
    pub phase: ShowPhase,
    pub elapsed: f32,
    pub completed_at: f32,
    pub dissolve_start: f32,
    tracks: Vec<PieceTrack>,
    pub particles: Vec<LiveParticle>,
    rng: u64,
    launched_cue: bool,
    firework_cooldown: f32,
    lantern_cooldown: f32,
    waterfall_accum: f32,
    beam_accum: f32,
    snapped_count: usize,
    pub texture_revision: u64,
}

impl ActiveShow {
    pub fn start(
        dimension: String,
        projector_pos: [i32; 3],
        cfg: &ProjectorConfig,
        fallback_yaw_deg: f32,
        puzzle: BakedPuzzle,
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

        // Tilt the sky canvas slightly downward toward the viewer for comfortable viewing from ground.
        let tilt = cfg.tilt.radians();
        let (st, ct) = tilt.sin_cos();
        let right_axis = [right_2d[0], 0.0, right_2d[1]];
        // Top of canvas tilts slightly toward the viewer (-fwd) as `tilt` increases.
        let up_axis = [-fwd_2d[0] * st, ct, -fwd_2d[1] * st];
        let forward_axis = [fwd_2d[0] * ct, st, fwd_2d[1] * ct];

        let total_w = cfg.width_blocks;
        let total_h = (total_w / puzzle.aspect).clamp(4.0, 48.0);
        let cell_w = total_w / f32::from(puzzle.cols);
        let cell_h = total_h / f32::from(puzzle.rows);

        let n = puzzle.pieces.len().max(1);
        let total_dur = cfg.duration.assembly_seconds();

        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| {
            let pa = &puzzle.pieces[a];
            let pb = &puzzle.pieces[b];
            let score_a = i32::from(puzzle.rows - 1 - pa.row) * 10
                + ((i32::from(pa.col) * 2 - i32::from(puzzle.cols)).abs());
            let score_b = i32::from(puzzle.rows - 1 - pb.row) * 10
                + ((i32::from(pb.col) * 2 - i32::from(puzzle.cols)).abs());
            score_a.cmp(&score_b).then_with(|| a.cmp(&b))
        });

        let mut rng = 0x9E37_79B9_7F4A_7C15_u64
            ^ ((projector_pos[0] as u64).wrapping_mul(73_856_093))
            ^ ((projector_pos[2] as u64).wrapping_mul(19_349_663))
            ^ (texture_revision.wrapping_mul(0x517C_C1B7_2722_0A95));

        let beam_len = 1.05_f32;
        let gather_len = (total_dur * 0.19).clamp(1.8, 4.0);
        let float_len = (total_dur * 0.12).clamp(0.9, 2.4);
        let fly_len = (total_dur * 0.17).clamp(1.3, 3.0);
        let stagger_span = (total_dur - beam_len - gather_len - float_len - fly_len).max(1.8);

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
            let wave = (frac * 3.0).floor() / 3.0;
            // Start first beam shortly after projector lens erupts (0.25s).
            let t_beam_start = 0.25 + frac * stagger_span * 0.72 + wave * stagger_span * 0.28;
            let t_gather_start = t_beam_start + beam_len;
            let t_gather_end = t_gather_start + gather_len;
            let t_fly_start = t_gather_end + float_len;
            let t_fly_end = t_fly_start + fly_len;
            max_end = max_end.max(t_fly_end);

            let spread_x = (next_f32(&mut rng) - 0.5) * total_w * 1.35;
            let spread_y = (next_f32(&mut rng) - 0.35) * total_h * 1.05 + 2.8;
            let spread_z = (next_f32(&mut rng) - 0.5) * 9.0;
            let stage_pos = [
                canvas_center[0]
                    + f64::from(right_axis[0] * (target_right * 0.72 + spread_x))
                    + f64::from(up_axis[0] * (target_up * 0.65 + spread_y))
                    + f64::from(forward_axis[0] * spread_z),
                canvas_center[1]
                    + f64::from(right_axis[1] * (target_right * 0.72 + spread_x))
                    + f64::from(up_axis[1] * (target_up * 0.65 + spread_y))
                    + f64::from(forward_axis[1] * spread_z),
                canvas_center[2]
                    + f64::from(right_axis[2] * (target_right * 0.72 + spread_x))
                    + f64::from(up_axis[2] * (target_up * 0.65 + spread_y))
                    + f64::from(forward_axis[2] * spread_z),
            ];
            let stage_rot = [
                (next_f32(&mut rng) - 0.5) * 0.42,
                (next_f32(&mut rng) - 0.5) * 0.70,
                (next_f32(&mut rng) - 0.5) * 0.50,
            ];

            // Graceful outward sweep curve for the comet launched from the projector lens.
            let arc_side = (next_f32(&mut rng) - 0.5) * 6.5;
            let arc_up = 2.0 + next_f32(&mut rng) * 4.5;
            let beam_arc = [right_axis[0] * arc_side, arc_up, right_axis[2] * arc_side];

            let mut particle_seeds = Vec::with_capacity(p.samples.len());
            for _ in 0..p.samples.len() {
                let ang = next_f32(&mut rng) * std::f32::consts::TAU;
                let rad = 1.6 + next_f32(&mut rng) * (total_w * 0.32).clamp(2.8, 7.5);
                let dy = (next_f32(&mut rng) - 0.55) * 4.2;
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
                snapped_burst: false,
                beam_arc,
                particle_seeds,
            });
        }

        let mut show = Self {
            dimension,
            origin,
            canvas_center,
            right_axis,
            up_axis,
            forward_axis,
            cell_w,
            cell_h,
            puzzle,
            fireworks: cfg.fireworks,
            auto_dissolve: cfg.auto_dissolve,
            seamless_finish: cfg.seamless_finish,
            sound_effects: cfg.sound_effects,
            phase: ShowPhase::Assembling,
            elapsed: 0.0,
            completed_at: max_end,
            dissolve_start: 0.0,
            tracks,
            particles: Vec::with_capacity(3200),
            rng,
            launched_cue: false,
            firework_cooldown: 2.2,
            lantern_cooldown: 0.55,
            waterfall_accum: 0.0,
            beam_accum: 0.0,
            snapped_count: 0,
            texture_revision,
        };

        if show.fireworks {
            for _ in 0..9 {
                show.spawn_lantern(true);
            }
        }
        show
    }

    /// Seam fade-out factor in `[0.0, 1.0]`: 0 = individual jigsaw pieces, 1 = seamless full picture.
    pub fn seamless_blend(&self) -> f32 {
        if !self.seamless_finish || self.phase != ShowPhase::Completed {
            return 0.0;
        }
        ((self.elapsed - self.completed_at - 0.25) / 1.15).clamp(0.0, 1.0)
    }

    pub fn full_canvas_pose(&self) -> Option<FullCanvasPose> {
        let blend = self.seamless_blend();
        if blend <= 0.01 {
            return None;
        }
        Some(FullCanvasPose {
            center: self.canvas_center,
            right_axis: self.right_axis,
            up_axis: self.up_axis,
            half_w: self.cell_w * f32::from(self.puzzle.cols) * 0.5,
            half_h: self.cell_h * f32::from(self.puzzle.rows) * 0.5,
            alpha: blend,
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
            for sample in &piece.samples {
                let sx = sample.local_x * self.cell_w;
                let sy = -sample.local_y * self.cell_h;
                let wx = pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy);
                let wy = pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy);
                let wz = pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy);
                let vx = (next_f32(&mut self.rng) - 0.5) * 2.2;
                let vy = 0.7 + next_f32(&mut self.rng) * 2.5;
                let vz = (next_f32(&mut self.rng) - 0.5) * 2.2;
                let life = 2.6 + next_f32(&mut self.rng) * 2.4;
                self.particles.push(LiveParticle {
                    pos: [wx, wy, wz],
                    vel: [vx, vy, vz],
                    gravity: -0.12,
                    drag: 0.985,
                    age: 0.0,
                    max_age: life,
                    size: (self.cell_w * 0.044).clamp(0.08, 0.22),
                    rgb: sample.rgb,
                    kind: ParticleKind::Spark,
                });
            }
        }
    }

    /// Advance animation by `dt` seconds. Returns `(alive, audio_cues)`.
    pub fn tick(&mut self, dt: f32) -> (bool, Vec<AudioCue>) {
        let dt = dt.clamp(0.0, 0.1);
        self.elapsed += dt;
        let mut cues = Vec::new();

        if !self.launched_cue {
            self.launched_cue = true;
            if self.sound_effects {
                cues.push(AudioCue::LaunchBeam(self.origin));
            }
            // Initial upward fountain burst from the 3D projector emitter lens!
            for _ in 0..48 {
                let ang = next_f32(&mut self.rng) * std::f32::consts::TAU;
                let spread = 0.4 + next_f32(&mut self.rng) * 1.4;
                let up_spd = 5.0 + next_f32(&mut self.rng) * 8.0;
                let rgb = if next_f32(&mut self.rng) < 0.55 {
                    0xFF_E792
                } else {
                    0xB0_8CFF
                };
                self.particles.push(LiveParticle {
                    pos: self.origin,
                    vel: [ang.cos() * spread, up_spd, ang.sin() * spread],
                    gravity: -1.6,
                    drag: 0.96,
                    age: 0.0,
                    max_age: 1.0 + next_f32(&mut self.rng) * 0.9,
                    size: 0.14,
                    rgb,
                    kind: ParticleKind::BeamTrail,
                });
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

        if self.phase == ShowPhase::Completed
            && self.auto_dissolve
            && self.elapsed >= self.completed_at + 14.0
        {
            self.begin_dissolve();
        }

        // Stage 0: Directed energy beams shooting from the projector lens straight to each piece!
        // (No aimless vertical smoke pillars — every particle travels explicitly along `origin -> sky`.)
        self.beam_accum += dt;
        let emit_beam = self.beam_accum >= 0.022;
        if emit_beam {
            self.beam_accum = 0.0;
        }

        self.waterfall_accum += dt;
        let emit_waterfall = self.waterfall_accum >= 0.032;
        if emit_waterfall {
            self.waterfall_accum = 0.0;
        }

        let mut comet_arrivals: Vec<([f64; 3], u32)> = Vec::new();
        let mut directed_pulses: Vec<([f64; 3], [f32; 3], u32)> = Vec::new();
        let mut scan_sparks: Vec<([f64; 3], u32)> = Vec::new();
        let mut snap_events: Vec<([f64; 3], u32)> = Vec::new();
        let mut waterfall_sources: Vec<([f64; 3], u32)> = Vec::new();
        let total_pieces = self.tracks.len().max(1);

        for track in &mut self.tracks {
            let accent = self.puzzle.pieces[track.piece_idx].accent_rgb;

            // Stage 0: High-speed directed comet & particle stream flying explicitly from
            // `origin` (projector lens) -> `stage_pos` (piece sky position)!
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
                // Normalize direction & give crisp forward speed along the trajectory
                let len =
                    (tangent[0] * tangent[0] + tangent[1] * tangent[1] + tangent[2] * tangent[2])
                        .sqrt()
                        .max(0.1);
                let dir = [tangent[0] / len, tangent[1] / len, tangent[2] / len];
                directed_pulses.push((pos, [dir[0] * 14.0, dir[1] * 14.0, dir[2] * 14.0], accent));
            }

            // Stage 1: While piece is being sketched, keep firing fast directed energy pulses
            // straight from the projector lens to the piece's moving scan point!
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
                    g_t,
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    self.forward_axis,
                    self.cell_w,
                    self.cell_h,
                );
                let dx = (scan_pt[0] - self.origin[0]) as f32;
                let dy = (scan_pt[1] - self.origin[1]) as f32;
                let dz = (scan_pt[2] - self.origin[2]) as f32;
                let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.1);
                let speed = (dist / 0.55).clamp(22.0, 48.0);
                let vel = [dx / dist * speed, dy / dist * speed, dz / dist * speed];
                // Spawn energy pulse right at the projector lens aimed squarely at `scan_pt`!
                directed_pulses.push((self.origin, vel, accent));
                scan_sparks.push((scan_pt, accent));
            }

            // Comet arrives at sky point -> burst open to start sketching this piece!
            if self.elapsed >= track.t_gather_start && !track.beam_burst {
                track.beam_burst = true;
                comet_arrivals.push((track.stage_pos, accent));
            }

            // Piece snaps cleanly into its target slot!
            if self.elapsed >= track.t_fly_end && !track.snapped_burst {
                track.snapped_burst = true;
                let target = [
                    self.canvas_center[0]
                        + f64::from(
                            self.right_axis[0] * track.target_right
                                + self.up_axis[0] * track.target_up,
                        ),
                    self.canvas_center[1]
                        + f64::from(
                            self.right_axis[1] * track.target_right
                                + self.up_axis[1] * track.target_up,
                        ),
                    self.canvas_center[2]
                        + f64::from(
                            self.right_axis[2] * track.target_right
                                + self.up_axis[2] * track.target_up,
                        ),
                ];
                snap_events.push((target, accent));
            }

            // Dense fine golden waterfall pouring beneath assembling & flying pieces!
            if emit_waterfall
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_gather_start
                && self.elapsed <= track.t_fly_end + 1.0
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
            if self.particles.len() < 4200 {
                // Crisp directional starlight packet flying straight along the beam vector!
                self.particles.push(LiveParticle {
                    pos,
                    vel,
                    gravity: 0.0,
                    drag: 0.995,
                    age: 0.0,
                    max_age: 0.56,
                    size: 0.095,
                    rgb: if next_f32(&mut self.rng) < 0.55 {
                        0xFF_F3B8
                    } else {
                        accent
                    },
                    kind: ParticleKind::BeamTrail,
                });
            }
        }

        for (pt, accent) in scan_sparks {
            if self.particles.len() < 4200 {
                // Fine sparks spraying off the laser scan point as it draws the piece!
                for _ in 0..2 {
                    self.particles.push(LiveParticle {
                        pos: pt,
                        vel: [
                            (next_f32(&mut self.rng) - 0.5) * 2.4,
                            (next_f32(&mut self.rng) - 0.4) * 2.4,
                            (next_f32(&mut self.rng) - 0.5) * 2.4,
                        ],
                        gravity: -1.4,
                        drag: 0.94,
                        age: 0.0,
                        max_age: 0.42 + next_f32(&mut self.rng) * 0.35,
                        size: 0.075,
                        rgb: if next_f32(&mut self.rng) < 0.5 {
                            0xFF_F0A8
                        } else {
                            accent
                        },
                        kind: ParticleKind::Spark,
                    });
                }
            }
        }

        for (pos, accent) in comet_arrivals {
            self.spawn_ring_burst(pos, accent, 24, 3.2);
        }

        for (pos, accent) in snap_events {
            self.snapped_count += 1;
            self.spawn_ring_burst(pos, accent, 36, 4.2);
            if self.sound_effects {
                let progress = self.snapped_count as f32 / total_pieces as f32;
                cues.push(AudioCue::PieceSnap { pos, progress });
            }
        }

        for (center, rgb) in waterfall_sources {
            if self.particles.len() < 4200 {
                for _ in 0..4 {
                    let ox = (next_f32(&mut self.rng) - 0.5) * self.cell_w * 0.95;
                    let oy = (next_f32(&mut self.rng) - 0.5) * self.cell_h * 0.4;
                    let oz = (next_f32(&mut self.rng) - 0.5) * 0.45;
                    let is_gold = next_f32(&mut self.rng) < 0.78;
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
                            (next_f32(&mut self.rng) - 0.5) * 0.9,
                            -1.8 - next_f32(&mut self.rng) * 2.6,
                            (next_f32(&mut self.rng) - 0.5) * 0.9,
                        ],
                        gravity: -2.4,
                        drag: 0.985,
                        age: 0.0,
                        max_age: 1.2 + next_f32(&mut self.rng) * 1.5,
                        size: (self.cell_w * 0.028).clamp(0.065, 0.16),
                        rgb: color,
                        kind: ParticleKind::GoldWaterfall,
                    });
                }
            }
        }

        // Launch rising fireworks rockets & warm Kongming lanterns.
        if self.fireworks && self.phase != ShowPhase::Dissolving {
            self.firework_cooldown -= dt;
            if self.firework_cooldown <= 0.0 {
                self.firework_cooldown = 3.0 + next_f32(&mut self.rng) * 2.8;
                self.launch_firework_rocket(&mut cues);
            }
            self.lantern_cooldown -= dt;
            if self.lantern_cooldown <= 0.0 && self.particles.len() < 4200 {
                self.lantern_cooldown = 1.05 + next_f32(&mut self.rng) * 0.9;
                self.spawn_lantern(false);
            }
        }

        // Integrate particles & detonate rising firework rockets at apex!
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
                let sway = (self.elapsed * 0.8 + (i as f32) * 0.7).sin() * 0.22;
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
        (alive, cues)
    }

    fn spawn_ring_burst(&mut self, center: [f64; 3], accent_rgb: u32, count: usize, max_spd: f32) {
        if self.particles.len() > 4300 {
            return;
        }
        for k in 0..count {
            let theta =
                (k as f32 / count as f32) * std::f32::consts::TAU + next_f32(&mut self.rng) * 0.18;
            let elev = (next_f32(&mut self.rng) - 0.5) * 0.9;
            let speed = max_spd * (0.45 + next_f32(&mut self.rng) * 0.75);
            let rgb = if k % 3 == 0 { 0xFF_F5BA } else { accent_rgb };
            self.particles.push(LiveParticle {
                pos: center,
                vel: [
                    theta.cos() * elev.cos() * speed,
                    elev.sin() * speed,
                    theta.sin() * elev.cos() * speed,
                ],
                gravity: -1.6,
                drag: 0.945,
                age: 0.0,
                max_age: 0.7 + next_f32(&mut self.rng) * 0.75,
                size: (self.cell_w * 0.032).clamp(0.075, 0.18),
                rgb,
                kind: ParticleKind::Spark,
            });
        }
    }

    fn launch_firework_rocket(&mut self, cues: &mut Vec<AudioCue>) {
        if self.particles.len() > 4000 {
            return;
        }
        let total_w = self.cell_w * f32::from(self.puzzle.cols);
        let total_h = self.cell_h * f32::from(self.puzzle.rows);
        let side = if next_f32(&mut self.rng) < 0.5 {
            -1.0
        } else {
            1.0
        };
        let offset_r = side * (total_w * 0.65 + next_f32(&mut self.rng) * (total_w * 0.45));
        let offset_f = 3.0 + next_f32(&mut self.rng) * 7.0;
        let launch_pos = [
            self.canvas_center[0]
                + f64::from(self.right_axis[0] * offset_r + self.forward_axis[0] * offset_f),
            self.canvas_center[1] - f64::from(total_h * 0.55),
            self.canvas_center[2]
                + f64::from(self.right_axis[2] * offset_r + self.forward_axis[2] * offset_f),
        ];
        let palette = [0xFF_E47A, 0xFF_CC5C, 0x7A_F6FF, 0xB8_FF9E, 0xFF_A8DC];
        let rgb = palette[(next_u32(&mut self.rng) as usize) % palette.len()];
        let rise_h = total_h * (0.85 + next_f32(&mut self.rng) * 0.55);
        let fuse = 1.05 + next_f32(&mut self.rng) * 0.35;
        let vy = rise_h / fuse;
        self.particles.push(LiveParticle {
            pos: launch_pos,
            vel: [
                (next_f32(&mut self.rng) - 0.5) * 1.4,
                vy,
                (next_f32(&mut self.rng) - 0.5) * 1.4,
            ],
            gravity: -1.2,
            drag: 0.992,
            age: 0.0,
            max_age: fuse,
            size: 0.16,
            rgb,
            kind: ParticleKind::FireworkRocket,
        });
        if self.sound_effects {
            cues.push(AudioCue::FireworkLaunch(launch_pos));
        }
    }

    fn detonate_willow_firework(&mut self, center: [f64; 3], base_rgb: u32) {
        if self.particles.len() > 4100 {
            return;
        }
        // 108 slender weeping-willow firework rays matching the night-sky golden burst.
        for k in 0..108 {
            let z = next_f32(&mut self.rng) * 2.0 - 1.0;
            let phi = next_f32(&mut self.rng) * std::f32::consts::TAU;
            let r_xy = (1.0 - z * z).max(0.0).sqrt();
            let shell = if k % 4 == 0 { 0.62 } else { 1.0 };
            let speed = (5.2 + next_f32(&mut self.rng) * 4.8) * shell;
            let color = if k % 5 == 0 { 0xFF_F8D6 } else { base_rgb };
            self.particles.push(LiveParticle {
                pos: center,
                vel: [
                    r_xy * phi.cos() * speed,
                    z * speed,
                    r_xy * phi.sin() * speed,
                ],
                gravity: -2.8,
                drag: 0.945,
                age: 0.0,
                max_age: 1.7 + next_f32(&mut self.rng) * 1.2,
                size: 0.13,
                rgb: color,
                kind: ParticleKind::FireworkStreak,
            });
        }
    }

    fn spawn_lantern(&mut self, pre_warm: bool) {
        let total_w = self.cell_w * f32::from(self.puzzle.cols);
        let total_h = self.cell_h * f32::from(self.puzzle.rows);
        let offset_r = (next_f32(&mut self.rng) - 0.5) * total_w * 2.4;
        let offset_f = (next_f32(&mut self.rng) - 0.35) * 16.0;
        let start_y = if pre_warm {
            self.canvas_center[1] + f64::from((next_f32(&mut self.rng) - 0.5) * total_h * 1.5)
        } else {
            self.canvas_center[1] - f64::from(total_h * 0.9)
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
            vel: [0.0, 0.65 + next_f32(&mut self.rng) * 0.55, 0.0],
            gravity: 0.0,
            drag: 1.0,
            age: if pre_warm {
                next_f32(&mut self.rng) * max_age * 0.5
            } else {
                0.0
            },
            max_age,
            size: 0.30 + next_f32(&mut self.rng) * 0.16,
            rgb: 0xFF_8638,
            kind: ParticleKind::Lantern,
        });
    }

    /// Active sharp projection beams from the ground projector lens to every piece currently
    /// launching or being sketched in the sky!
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
                    g_t,
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    self.forward_axis,
                    self.cell_w,
                    self.cell_h,
                );
                let fade = if g_t > 0.8 {
                    (1.0 - (g_t - 0.8) / 0.2).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                out.push(DirectedBeam {
                    from: self.origin,
                    to: scan_pt,
                    rgb: accent,
                    intensity: fade,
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

    /// Fine starry particles converging into each piece right after its projector beam arrives.
    pub fn gathering_particles(&self, out: &mut Vec<([f64; 3], f32, u32)>) {
        if self.phase == ShowPhase::Dissolving {
            return;
        }
        let base_size = (self.cell_w * 0.036).clamp(0.07, 0.19);
        for tr in &self.tracks {
            if self.elapsed < tr.t_gather_start || self.elapsed > tr.t_gather_end + 0.12 {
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
            let a8 = (alpha_f * 245.0).round() as u32;
            if a8 < 8 {
                continue;
            }
            let swirl = (1.0 - ease) * 3.4;
            let (sin_s, cos_s) = swirl.sin_cos();

            for (sample, seed) in piece.samples.iter().zip(&tr.particle_seeds) {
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

                let rgb = if raw_t < 0.30 {
                    blend_rgb(0xFF_EE9E, sample.rgb, raw_t / 0.30)
                } else {
                    sample.rgb
                };
                out.push((
                    [px, py, pz],
                    base_size * (0.75 + 0.45 * rem),
                    (a8 << 24) | rgb,
                ));
            }
        }
    }
}

/// Moving laser-scan point sweeping around a piece as the projector draws it into existence.
#[allow(clippy::too_many_arguments)]
fn scan_point_on_piece(
    tr: &PieceTrack,
    elapsed: f32,
    gather_t: f32,
    canvas_center: [f64; 3],
    base_right: [f32; 3],
    base_up: [f32; 3],
    base_fwd: [f32; 3],
    cell_w: f32,
    cell_h: f32,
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
    let radius = (1.0 - gather_t * 0.55) * 0.55;
    let lx = ang.cos() * radius * cell_w;
    let ly = ang.sin() * radius * cell_h;
    [
        pose.center[0] + f64::from(pose.right_axis[0] * lx + pose.up_axis[0] * ly),
        pose.center[1] + f64::from(pose.right_axis[1] * lx + pose.up_axis[1] * ly),
        pose.center[2] + f64::from(pose.right_axis[2] * lx + pose.up_axis[2] * ly),
    ]
}

/// Quadratic Bézier trajectory from projector lens `start` up to sky point `end`.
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
    let target = [
        canvas_center[0] + f64::from(base_right[0] * tr.target_right + base_up[0] * tr.target_up),
        canvas_center[1] + f64::from(base_right[1] * tr.target_right + base_up[1] * tr.target_up),
        canvas_center[2] + f64::from(base_right[2] * tr.target_right + base_up[2] * tr.target_up),
    ];

    let (center, rot, alpha, scale, flash) = if elapsed < tr.t_gather_end {
        let t =
            ((elapsed - tr.t_gather_start) / (tr.t_gather_end - tr.t_gather_start)).clamp(0.0, 1.0);
        let alpha = ((t - 0.36) / 0.64).clamp(0.0, 1.0);
        let bob = (elapsed * 1.8 + tr.piece_idx as f32).sin() * 0.32;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        let flash = (1.0 - alpha) * 0.85;
        (
            c,
            tr.stage_rot,
            alpha,
            0.86 + 0.14 * ease_out_cubic(t),
            flash,
        )
    } else if elapsed < tr.t_fly_start {
        let bob = (elapsed * 1.8 + tr.piece_idx as f32).sin() * 0.35;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        let mut r = tr.stage_rot;
        r[1] += (elapsed - tr.t_gather_end) * 0.24;
        let post_glow = (1.0 - (elapsed - tr.t_gather_end) / 0.85).clamp(0.0, 1.0) * 0.42;
        (c, r, 1.0, 1.0, post_glow)
    } else if elapsed < tr.t_fly_end {
        let u = ((elapsed - tr.t_fly_start) / (tr.t_fly_end - tr.t_fly_start)).clamp(0.0, 1.0);
        let e = ease_in_out_cubic(u);
        let arc_h = (u * std::f32::consts::PI).sin() * 2.0;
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
        (c, r, 1.0, 1.0, 0.10 * (1.0 - u))
    } else {
        let since_snap = elapsed - tr.t_fly_end;
        let flash = (1.0 - since_snap / 0.50).clamp(0.0, 1.0) * 0.62;
        (target, [0.0, 0.0, 0.0], 1.0, 1.0, flash)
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
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 32) as u32
}

fn next_f32(state: &mut u64) -> f32 {
    (next_u32(state) as f32) / (u32::MAX as f32)
}
