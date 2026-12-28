//! Five-stage cinematic two-tier sky jigsaw animation (`v0.3.0`):
//! 0) Directed Launch: sharp violet-gold laser beams & high-speed starlight packets fire straight
//!    from the 3D projector lens to each piece's sky staging position.
//! 1) Particle Sketching: beam scan point sweeps around each piece while fine dual-layer stardust
//!    condenses into luminous interlocking jigsaw pieces with golden waterfalls underneath.
//! 2A) Sub-Cluster Assembly: neighboring pieces lock together in mid-air into 2–3 large pre-assembled
//!    jigsaw clusters that hover and gently rotate at staggered depths!
//! 2B) Grand Finale Merge: those large interlocked clusters sweep together and snap seamlessly into
//!    the complete sky artwork!
//! 3) Showcase & Slideshow: optional seamless seam fade-out, shader HDR/Bloom glow, glowing 3D
//!    subtitles/LRC lyrics, rising weeping-willow fireworks, warm Kongming lanterns, and automatic
//!    slideshow progression or stardust dissolve.

use crate::audio::AudioCue;
use crate::config::{PlayMode, ProjectorConfig, ShaderProfile};
use crate::jigsaw::{BakedPuzzle, PIECE_PAD};
use crate::subtitles::SubtitleTrack;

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
struct ClusterTrack {
    /// Center of this sub-cluster in grid coordinates `(right, up)` relative to the final canvas.
    local_center_right: f32,
    local_center_up: f32,
    /// Mid-air hover position where this cluster assembles before merging into the final picture.
    hover_pos: [f64; 3],
    /// Mid-air 3D tilt `(pitch, yaw, roll)` of the whole assembled sub-cluster!
    hover_rot: [f32; 3],
    /// Timing window for this big cluster flying into the final unified picture.
    t_merge_start: f32,
    t_merge_end: f32,
    merged_burst: bool,
    accent_rgb: u32,
}

#[derive(Clone, Debug)]
struct PieceTrack {
    piece_idx: usize,
    cluster_idx: usize,
    target_right: f32,
    target_up: f32,
    /// Offset from its parent cluster's center so the whole cluster moves as one rigid interlocked block!
    cluster_rel_right: f32,
    cluster_rel_up: f32,
    stage_pos: [f64; 3],
    stage_rot: [f32; 3],
    t_beam_start: f32,
    t_gather_start: f32,
    t_gather_end: f32,
    /// Stage 2A: individual piece flies into its parent sub-cluster.
    t_sub_start: f32,
    t_sub_end: f32,
    beam_burst: bool,
    sub_snapped: bool,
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
    clusters: Vec<ClusterTrack>,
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

        // Partition grid into 2–3 spatially contiguous clusters so adjacent pieces interlock
        // into big floating blocks BEFORE those big blocks merge into the complete picture!
        let cluster_count: usize = if puzzle.cols >= 4 && puzzle.rows >= 3 {
            3
        } else {
            2
        };
        let assign_cluster = |col: u8, row: u8| -> usize {
            if cluster_count == 3 {
                let half_c = puzzle.cols / 2;
                let lower_r = puzzle.rows - (puzzle.rows / 3).max(1);
                if row >= lower_r {
                    0 // Bottom wide cluster
                } else if col < half_c {
                    1 // Upper-left cluster
                } else {
                    2 // Upper-right cluster
                }
            } else if col < (puzzle.cols / 2).max(1) {
                0
            } else {
                1
            }
        };

        // Compute each cluster's centroid in final canvas coordinates.
        let mut c_sum = vec![(0.0_f32, 0.0_f32, 0usize, 0xFF_E690u32); cluster_count];
        for p in &puzzle.pieces {
            let ci = assign_cluster(p.col, p.row);
            let tr = (f32::from(p.col) + 0.5 - f32::from(puzzle.cols) * 0.5) * cell_w;
            let tu = (f32::from(puzzle.rows) * 0.5 - (f32::from(p.row) + 0.5)) * cell_h;
            c_sum[ci].0 += tr;
            c_sum[ci].1 += tu;
            c_sum[ci].2 += 1;
            c_sum[ci].3 = p.accent_rgb;
        }

        // Phase timing budget:
        // [0 .. ~65%]  Stage 0/1/2A: beam launch -> piece sketch -> snap into local sub-clusters
        // [~65%..~77%] Cluster hold: 2-3 large interlocked chunks hover dramatically in the sky!
        // [~77%..100%] Stage 2B: big clusters rotate upright and merge into one complete picture!
        let beam_len = 0.95_f32;
        let gather_len = (total_dur * 0.14).clamp(1.5, 3.2);
        let sub_fly_len = (total_dur * 0.11).clamp(1.1, 2.2);
        let cluster_hold = (total_dur * 0.11).clamp(1.4, 2.6);
        let grand_merge_len = (total_dur * 0.16).clamp(1.8, 3.4);
        let stagger_span =
            (total_dur - beam_len - gather_len - sub_fly_len - cluster_hold - grand_merge_len)
                .max(2.0);

        let mut clusters = Vec::with_capacity(cluster_count);
        let mut cluster_sub_done = vec![0.0_f32; cluster_count];

        for ci in 0..cluster_count {
            let (sr, su, cnt, accent) = c_sum[ci];
            let local_r = if cnt > 0 { sr / cnt as f32 } else { 0.0 };
            let local_u = if cnt > 0 { su / cnt as f32 } else { 0.0 };

            // Spread the 2–3 sub-clusters cleanly apart in sky space (left, right, elevated/forward)
            let (off_r, off_u, off_f, rot) = match (cluster_count, ci) {
                (3, 0) => (0.0, -total_h * 0.34, -2.8, [0.10, -0.14, 0.06]),
                (3, 1) => (-total_w * 0.36, total_h * 0.28, 2.6, [-0.12, 0.24, -0.10]),
                (3, _) => (total_w * 0.36, total_h * 0.26, 1.8, [-0.08, -0.24, 0.12]),
                (_, 0) => (-total_w * 0.34, total_h * 0.10, -2.0, [0.08, 0.22, -0.09]),
                _ => (total_w * 0.34, -total_h * 0.08, 2.2, [-0.08, -0.22, 0.09]),
            };

            let hover_pos = [
                canvas_center[0]
                    + f64::from(
                        right_axis[0] * (local_r + off_r)
                            + up_axis[0] * (local_u + off_u)
                            + forward_axis[0] * off_f,
                    ),
                canvas_center[1]
                    + f64::from(
                        right_axis[1] * (local_r + off_r)
                            + up_axis[1] * (local_u + off_u)
                            + forward_axis[1] * off_f,
                    ),
                canvas_center[2]
                    + f64::from(
                        right_axis[2] * (local_r + off_r)
                            + up_axis[2] * (local_u + off_u)
                            + forward_axis[2] * off_f,
                    ),
            ];

            clusters.push(ClusterTrack {
                local_center_right: local_r,
                local_center_up: local_u,
                hover_pos,
                hover_rot: rot,
                t_merge_start: 0.0,
                t_merge_end: 0.0,
                merged_burst: false,
                accent_rgb: accent,
            });
        }

        // Order pieces cluster-by-cluster so each big chunk visibly locks together!
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| {
            let pa = &puzzle.pieces[a];
            let pb = &puzzle.pieces[b];
            let ca = assign_cluster(pa.col, pa.row);
            let cb = assign_cluster(pb.col, pb.row);
            ca.cmp(&cb)
                .then_with(|| pb.row.cmp(&pa.row))
                .then_with(|| pa.col.cmp(&pb.col))
        });

        let mut tracks = Vec::with_capacity(n);
        for (rank, &piece_idx) in order.iter().enumerate() {
            let p = &puzzle.pieces[piece_idx];
            let ci = assign_cluster(p.col, p.row);
            let cl = &clusters[ci];
            let target_right = (f32::from(p.col) + 0.5 - f32::from(puzzle.cols) * 0.5) * cell_w;
            let target_up = (f32::from(puzzle.rows) * 0.5 - (f32::from(p.row) + 0.5)) * cell_h;
            let cluster_rel_right = target_right - cl.local_center_right;
            let cluster_rel_up = target_up - cl.local_center_up;

            let frac = if n > 1 {
                rank as f32 / (n - 1) as f32
            } else {
                0.0
            };
            let t_beam_start = 0.25 + frac * stagger_span;
            let t_gather_start = t_beam_start + beam_len;
            let t_gather_end = t_gather_start + gather_len;
            let t_sub_start = t_gather_end + 0.35;
            let t_sub_end = t_sub_start + sub_fly_len;
            cluster_sub_done[ci] = cluster_sub_done[ci].max(t_sub_end);

            // Spawn each individual piece near its parent cluster hover area so Stage 2A reads cleanly.
            let spread_x = (next_f32(&mut rng) - 0.5) * total_w * 0.85;
            let spread_y = (next_f32(&mut rng) - 0.4) * total_h * 0.75 + 2.0;
            let spread_z = (next_f32(&mut rng) - 0.5) * 6.5;
            let stage_pos = [
                cl.hover_pos[0]
                    + f64::from(
                        right_axis[0] * (cluster_rel_right * 1.45 + spread_x)
                            + up_axis[0] * (cluster_rel_up * 1.45 + spread_y)
                            + forward_axis[0] * spread_z,
                    ),
                cl.hover_pos[1]
                    + f64::from(
                        right_axis[1] * (cluster_rel_right * 1.45 + spread_x)
                            + up_axis[1] * (cluster_rel_up * 1.45 + spread_y)
                            + forward_axis[1] * spread_z,
                    ),
                cl.hover_pos[2]
                    + f64::from(
                        right_axis[2] * (cluster_rel_right * 1.45 + spread_x)
                            + up_axis[2] * (cluster_rel_up * 1.45 + spread_y)
                            + forward_axis[2] * spread_z,
                    ),
            ];
            let stage_rot = [
                (next_f32(&mut rng) - 0.5) * 0.45,
                (next_f32(&mut rng) - 0.5) * 0.75,
                (next_f32(&mut rng) - 0.5) * 0.50,
            ];

            let arc_side = (next_f32(&mut rng) - 0.5) * 5.0;
            let arc_up = 1.8 + next_f32(&mut rng) * 3.8;
            let beam_arc = [right_axis[0] * arc_side, arc_up, right_axis[2] * arc_side];

            let mut particle_seeds = Vec::with_capacity(p.samples.len());
            for _ in 0..p.samples.len() {
                let ang = next_f32(&mut rng) * std::f32::consts::TAU;
                let rad = 1.4 + next_f32(&mut rng) * (total_w * 0.28).clamp(2.4, 6.5);
                let dy = (next_f32(&mut rng) - 0.55) * 3.6;
                particle_seeds.push([ang.cos() * rad, dy, ang.sin() * rad]);
            }

            tracks.push(PieceTrack {
                piece_idx,
                cluster_idx: ci,
                target_right,
                target_up,
                cluster_rel_right,
                cluster_rel_up,
                stage_pos,
                stage_rot,
                t_beam_start,
                t_gather_start,
                t_gather_end,
                t_sub_start,
                t_sub_end,
                beam_burst: false,
                sub_snapped: false,
                beam_arc,
                particle_seeds,
            });
        }

        // Schedule Stage 2B: once ALL sub-clusters have formed and hovered for `cluster_hold`,
        // launch the grand merge in a tight dramatic crescendo!
        let all_clusters_formed = cluster_sub_done.iter().copied().fold(0.0_f32, f32::max);
        let mut max_end = 0.0_f32;
        for (ci, cl) in clusters.iter_mut().enumerate() {
            cl.t_merge_start = all_clusters_formed + cluster_hold + (ci as f32) * 0.35;
            cl.t_merge_end = cl.t_merge_start + grand_merge_len;
            max_end = max_end.max(cl.t_merge_end);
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
            clusters,
            tracks,
            particles: Vec::with_capacity(3400),
            rng,
            launched_cue: false,
            slideshow_dispatched: false,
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

    /// Active glowing 3D subtitle line & alpha for the current frame.
    pub fn active_subtitle(&self) -> Option<(&str, f32)> {
        if !self.subtitles_enabled || self.phase == ShowPhase::Dissolving {
            return None;
        }
        self.subtitle_track.active_at(self.music_clock)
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

    pub fn tick(&mut self, dt: f32) -> TickOutcome {
        let dt = dt.clamp(0.0, 0.1);
        self.elapsed += dt;
        self.music_clock += dt;
        let mut cues = Vec::new();
        let mut advance_slideshow = false;

        if !self.launched_cue {
            self.launched_cue = true;
            if self.sound_effects {
                cues.push(AudioCue::LaunchBeam(self.origin));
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

        // Slideshow mode: hold the completed masterpiece for 8.5s, then request the next photo!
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
        let total_snaps = (self.tracks.len() + self.clusters.len()).max(1);

        // Stage 2B: grand cluster merge bursts!
        for cl in &mut self.clusters {
            if self.elapsed >= cl.t_merge_end && !cl.merged_burst {
                cl.merged_burst = true;
                let target = [
                    self.canvas_center[0]
                        + f64::from(
                            self.right_axis[0] * cl.local_center_right
                                + self.up_axis[0] * cl.local_center_up,
                        ),
                    self.canvas_center[1]
                        + f64::from(
                            self.right_axis[1] * cl.local_center_right
                                + self.up_axis[1] * cl.local_center_up,
                        ),
                    self.canvas_center[2]
                        + f64::from(
                            self.right_axis[2] * cl.local_center_right
                                + self.up_axis[2] * cl.local_center_up,
                        ),
                ];
                snap_events.push((target, cl.accent_rgb));
            }
        }

        for track in &mut self.tracks {
            let accent = self.puzzle.pieces[track.piece_idx].accent_rgb;
            let cl = &self.clusters[track.cluster_idx];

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
                    cl,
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
                let speed = (dist / 0.52).clamp(24.0, 48.0);
                let vel = [dx / dist * speed, dy / dist * speed, dz / dist * speed];
                directed_pulses.push((self.origin, vel, accent));
                scan_sparks.push((scan_pt, accent));
            }

            if self.elapsed >= track.t_gather_start && !track.beam_burst {
                track.beam_burst = true;
                comet_arrivals.push((track.stage_pos, accent));
            }

            if self.elapsed >= track.t_sub_end && !track.sub_snapped {
                track.sub_snapped = true;
                let pose = compute_track_pose(
                    track,
                    cl,
                    self.elapsed,
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    self.forward_axis,
                    self.cell_w,
                    self.cell_h,
                );
                snap_events.push((pose.center, accent));
            }

            if emit_waterfall
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_gather_start
                && self.elapsed <= cl.t_merge_end + 0.6
            {
                let pose = compute_track_pose(
                    track,
                    cl,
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
                self.particles.push(LiveParticle {
                    pos,
                    vel,
                    gravity: 0.0,
                    drag: 0.995,
                    age: 0.0,
                    max_age: 0.54,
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
            self.spawn_ring_burst(pos, accent, 22, 3.0);
        }

        for (pos, accent) in snap_events {
            self.snapped_count += 1;
            self.spawn_ring_burst(pos, accent, 34, 4.2);
            if self.sound_effects {
                let progress = self.snapped_count as f32 / total_snaps as f32;
                cues.push(AudioCue::PieceSnap { pos, progress });
            }
        }

        for (center, rgb) in waterfall_sources {
            if self.particles.len() < 4200 {
                for _ in 0..3 {
                    let ox = (next_f32(&mut self.rng) - 0.5) * self.cell_w * 0.9;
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
                            (next_f32(&mut self.rng) - 0.5) * 0.85,
                            -1.8 - next_f32(&mut self.rng) * 2.5,
                            (next_f32(&mut self.rng) - 0.5) * 0.85,
                        ],
                        gravity: -2.4,
                        drag: 0.985,
                        age: 0.0,
                        max_age: 1.2 + next_f32(&mut self.rng) * 1.4,
                        size: (self.cell_w * 0.028).clamp(0.065, 0.16),
                        rgb: color,
                        kind: ParticleKind::GoldWaterfall,
                    });
                }
            }
        }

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
        TickOutcome {
            alive,
            advance_slideshow,
            cues,
        }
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

    pub fn directed_beams(&self) -> Vec<DirectedBeam> {
        if self.phase == ShowPhase::Dissolving {
            return Vec::new();
        }
        let mut out = Vec::new();
        for tr in &self.tracks {
            let accent = self.puzzle.pieces[tr.piece_idx].accent_rgb;
            let cl = &self.clusters[tr.cluster_idx];
            if self.elapsed >= tr.t_beam_start && self.elapsed < tr.t_gather_start {
                let u = ((self.elapsed - tr.t_beam_start) / (tr.t_gather_start - tr.t_beam_start))
                    .clamp(0.0, 1.0);
                let (head, _) = eval_beam_comet(self.origin, tr.stage_pos, tr.beam_arc, u);
                out.push(DirectedBeam {
                    from: self.origin,
                    to: head,
                    rgb: accent,
                    intensity: 0.90,
                });
            } else if self.elapsed >= tr.t_gather_start && self.elapsed < tr.t_gather_end {
                let g_t = ((self.elapsed - tr.t_gather_start)
                    / (tr.t_gather_end - tr.t_gather_start))
                    .clamp(0.0, 1.0);
                let scan_pt = scan_point_on_piece(
                    tr,
                    cl,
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
                    let cl = &self.clusters[tr.cluster_idx];
                    let mut p = compute_track_pose(
                        tr,
                        cl,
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
            let cl = &self.clusters[tr.cluster_idx];
            let mut pose = compute_track_pose(
                tr,
                cl,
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
            let cl = &self.clusters[tr.cluster_idx];
            let pose = compute_track_pose(
                tr,
                cl,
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

#[allow(clippy::too_many_arguments)]
fn scan_point_on_piece(
    tr: &PieceTrack,
    cl: &ClusterTrack,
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
        cl,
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

/// Evaluate the parent sub-cluster's rigid 3D pose `(center, rot)` at `elapsed`.
fn cluster_pose(
    cl: &ClusterTrack,
    elapsed: f32,
    canvas_center: [f64; 3],
    base_right: [f32; 3],
    base_up: [f32; 3],
) -> ([f64; 3], [f32; 3]) {
    let final_center = [
        canvas_center[0]
            + f64::from(base_right[0] * cl.local_center_right + base_up[0] * cl.local_center_up),
        canvas_center[1]
            + f64::from(base_right[1] * cl.local_center_right + base_up[1] * cl.local_center_up),
        canvas_center[2]
            + f64::from(base_right[2] * cl.local_center_right + base_up[2] * cl.local_center_up),
    ];

    if elapsed < cl.t_merge_start {
        let bob = (elapsed * 1.4).sin() * 0.28;
        let mut pos = cl.hover_pos;
        pos[1] += f64::from(bob);
        let sway = (elapsed * 0.7).sin() * 0.04;
        let rot = [cl.hover_rot[0], cl.hover_rot[1] + sway, cl.hover_rot[2]];
        (pos, rot)
    } else if elapsed < cl.t_merge_end {
        let u =
            ((elapsed - cl.t_merge_start) / (cl.t_merge_end - cl.t_merge_start)).clamp(0.0, 1.0);
        let e = ease_in_out_cubic(u);
        let arc_h = (u * std::f32::consts::PI).sin() * 1.8;
        let pos = [
            cl.hover_pos[0] + (final_center[0] - cl.hover_pos[0]) * f64::from(e),
            cl.hover_pos[1] + (final_center[1] - cl.hover_pos[1]) * f64::from(e) + f64::from(arc_h),
            cl.hover_pos[2] + (final_center[2] - cl.hover_pos[2]) * f64::from(e),
        ];
        let rem = 1.0 - e;
        let rot = [
            cl.hover_rot[0] * rem,
            cl.hover_rot[1] * rem,
            cl.hover_rot[2] * rem,
        ];
        (pos, rot)
    } else {
        (final_center, [0.0, 0.0, 0.0])
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_track_pose(
    tr: &PieceTrack,
    cl: &ClusterTrack,
    elapsed: f32,
    canvas_center: [f64; 3],
    base_right: [f32; 3],
    base_up: [f32; 3],
    base_fwd: [f32; 3],
    cell_w: f32,
    cell_h: f32,
) -> PiecePose {
    // Compute this piece's locked rigid slot inside its parent sub-cluster at current `elapsed`.
    let (cl_center, cl_rot) = cluster_pose(cl, elapsed, canvas_center, base_right, base_up);
    let (cl_right, cl_up) = rotate_basis(
        base_right, base_up, base_fwd, cl_rot[0], cl_rot[1], cl_rot[2],
    );
    let slot_in_cluster = [
        cl_center[0] + f64::from(cl_right[0] * tr.cluster_rel_right + cl_up[0] * tr.cluster_rel_up),
        cl_center[1] + f64::from(cl_right[1] * tr.cluster_rel_right + cl_up[1] * tr.cluster_rel_up),
        cl_center[2] + f64::from(cl_right[2] * tr.cluster_rel_right + cl_up[2] * tr.cluster_rel_up),
    ];

    let (center, rot, alpha, scale, flash) = if elapsed < tr.t_gather_end {
        // Stage 1: Condensing from laser-scanned stardust.
        let t =
            ((elapsed - tr.t_gather_start) / (tr.t_gather_end - tr.t_gather_start)).clamp(0.0, 1.0);
        let alpha = ((t - 0.34) / 0.66).clamp(0.0, 1.0);
        let bob = (elapsed * 1.8 + tr.piece_idx as f32).sin() * 0.25;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        (
            c,
            tr.stage_rot,
            alpha,
            0.86 + 0.14 * ease_out_cubic(t),
            (1.0 - alpha) * 0.85,
        )
    } else if elapsed < tr.t_sub_start {
        // Brief hover before locking into its sub-cluster.
        let bob = (elapsed * 1.8 + tr.piece_idx as f32).sin() * 0.25;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        (c, tr.stage_rot, 1.0, 1.0, 0.25)
    } else if elapsed < tr.t_sub_end {
        // Stage 2A: Individual piece sweeps cleanly into its parent sub-cluster!
        let u = ((elapsed - tr.t_sub_start) / (tr.t_sub_end - tr.t_sub_start)).clamp(0.0, 1.0);
        let e = ease_in_out_cubic(u);
        let arc_h = (u * std::f32::consts::PI).sin() * 1.4;
        let c = [
            tr.stage_pos[0] + (slot_in_cluster[0] - tr.stage_pos[0]) * f64::from(e),
            tr.stage_pos[1]
                + (slot_in_cluster[1] - tr.stage_pos[1]) * f64::from(e)
                + f64::from(arc_h),
            tr.stage_pos[2] + (slot_in_cluster[2] - tr.stage_pos[2]) * f64::from(e),
        ];
        let r = [
            tr.stage_rot[0] + (cl_rot[0] - tr.stage_rot[0]) * e,
            tr.stage_rot[1] + (cl_rot[1] - tr.stage_rot[1]) * e,
            tr.stage_rot[2] + (cl_rot[2] - tr.stage_rot[2]) * e,
        ];
        (c, r, 1.0, 1.0, 0.12 * (1.0 - u))
    } else {
        // Locked rigidly inside its sub-cluster -> rides the whole sub-cluster through Stage 2B
        // grand merge into the final unified picture!
        let sub_flash = (1.0 - (elapsed - tr.t_sub_end) / 0.45).clamp(0.0, 1.0) * 0.50;
        let grand_flash = if elapsed >= cl.t_merge_end {
            (1.0 - (elapsed - cl.t_merge_end) / 0.55).clamp(0.0, 1.0) * 0.65
        } else {
            0.0
        };
        (
            slot_in_cluster,
            cl_rot,
            1.0,
            1.0,
            sub_flash.max(grand_flash),
        )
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
