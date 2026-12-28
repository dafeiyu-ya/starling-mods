//! Cinematic particle-coalescing sky jigsaw animation (`v0.4.0`):
//! - **Smart organic randomness**: automatically picks harmonious sky altitude, distance, gentle
//!   tilt, slight yaw variation, aspect-matched jigsaw grid, and 1 of 4 flowing wave patterns each
//!   time — no manual spatial sliders needed!
//! - **Two launch styles**:
//!   - `LaunchStyle::Firework` (default): nearby ground firework rockets launch around the player,
//!     explode high in the night sky into ~170 vivid glowing sparks, and those exact exploded
//!     firework particles stream magnetically inward to **coalesce into each jigsaw piece**!
//!   - `LaunchStyle::Beam`: projector fires silky optical laser beams up into the sky, sketching
//!     and coalescing dense pixel-colored stardust directly into each jigsaw piece.
//! - **True particle crystallization**: solid jigsaw pieces stay hidden (`alpha = 0`) while the
//!   ~170 pixel-colored particles assemble into the recognizable jigsaw silhouette, then crystallize
//!   crisp & solid at the climax (`t = 0.80..1.00`) as the particles fuse right into the artwork!

use crate::audio::AudioCue;
use crate::config::{
    BrightnessPreset, FinaleStyle, LaunchStyle, PlayMode, ProjectorConfig, SubtitleStyle,
};
use crate::jigsaw::{BakedPuzzle, PIECE_PAD};
use crate::subtitles::SubtitleTrack;

const MAX_PARTICLES: usize = 4400;

/// Pick a fresh, aspect-harmonious jigsaw grid `(cols, rows)` with enough pieces (12–20)
/// so staggered random assembly shows dramatic interlocking jigsaw gaps in the night sky!
pub fn pick_random_grid(aspect: f32, seed: u64) -> (u8, u8) {
    let mut rng = seed ^ 0xA076_1D64_78BD_642F;
    let pick = (next_u32(&mut rng) as usize) % 3;
    if aspect >= 1.45 {
        [(4, 3), (5, 3), (5, 4)][pick]
    } else if aspect <= 0.80 {
        [(3, 4), (3, 5), (4, 5)][pick]
    } else {
        [(4, 3), (4, 4), (5, 4)][pick]
    }
}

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
    /// Ground launch spot for Firework mode (nearby random position around projector/viewer).
    launch_origin: [f64; 3],
    /// Sky detonation center for Firework mode (right around `stage_pos`).
    burst_pos: [f64; 3],
    /// Bright festive tint of this piece's firework shell before transitioning into artwork colors.
    firework_tint: u32,
    t_launch_start: f32,
    t_burst: f32,
    t_coalesce_end: f32,
    t_fly_start: f32,
    t_fly_end: f32,
    launch_cued: bool,
    burst_cued: bool,
    snapped: bool,
    launch_arc: [f32; 3],
    /// 3D lateral + vertical curve offset during the piece's swooping flight into its canvas slot!
    fly_arc: [f32; 3],
    /// Per-sample explosion/swirl vector: in Firework mode, outward burst velocity from `burst_pos`;
    /// in Beam mode, spiral offset around `stage_pos`.
    particle_seeds: Vec<[f32; 3]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleKind {
    /// Silky circular glowing stardust orb.
    Spark,
    /// Delicate 4-point celestial star sparkle.
    StarSpark,
    /// Tapered luminous comet/beam/rocket streak.
    BeamTrail,
    /// Slender golden starlight waterfall thread.
    GoldWaterfall,
    /// Ambient rising celebratory firework rocket.
    FireworkRocket,
    /// Ambient weeping-willow firework glowing streak.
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
    pub normal_axis: [f32; 3],
    pub half_w: f32,
    pub half_h: f32,
    pub alpha: f32,
    pub flash: f32,
    /// 3D extruded crystal slab thickness while floating/flying (retracts smoothly to 0 on lock-in).
    pub depth_thickness: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct FullCanvasPose {
    pub center: [f64; 3],
    pub right_axis: [f32; 3],
    pub up_axis: [f32; 3],
    pub normal_axis: [f32; 3],
    pub half_w: f32,
    pub half_h: f32,
    /// Gentle concave IMAX-style 3D curve depth in blocks (morphs smoothly from 0 on completion).
    pub curve_depth: f32,
    /// Physical 3D extruded crystal slab thickness in blocks!
    pub slab_thickness: f32,
    pub theme_rgb: u32,
    pub alpha: f32,
}

/// Frame step outcome returned by `ActiveShow::tick`.
pub struct TickOutcome {
    pub alive: bool,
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
    pub launch_style: LaunchStyle,
    pub brightness: BrightnessPreset,
    pub subtitle_style: SubtitleStyle,
    pub finale_style: FinaleStyle,
    pub theme_rgb: u32,
    pub play_mode: PlayMode,
    pub fireworks: bool,
    pub auto_dissolve: bool,
    pub seamless_finish: bool,
    pub sound_effects: bool,
    pub subtitles_enabled: bool,
    pub subtitle_track: SubtitleTrack,
    /// Elapsed moment when non-LRC subtitles begin their character-by-character reveal
    /// (defaults to ~78% of `completed_at`, or immediately when edited live!).
    pub subtitle_reveal_at: f32,
    pub music_clock: f32,
    pub phase: ShowPhase,
    pub elapsed: f32,
    pub completed_at: f32,
    pub dissolve_start: f32,
    tracks: Vec<PieceTrack>,
    pub particles: Vec<LiveParticle>,
    rng: u64,
    launched_cue: bool,
    dissolve_cued: bool,
    /// When true, pauses auto-advance / auto-dissolve on the completed 3D canvas for photo/video shooting!
    pub slideshow_held: bool,
    slideshow_handoff_at: Option<f32>,
    slideshow_dispatched: bool,
    firework_cooldown: f32,
    lantern_cooldown: f32,
    frame_mote_accum: f32,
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
        show_seed: u64,
    ) -> Self {
        let origin = [
            f64::from(projector_pos[0]) + 0.5,
            f64::from(projector_pos[1]) + 1.06,
            f64::from(projector_pos[2]) + 0.5,
        ];

        let mut rng = 0x9E37_79B9_7F4A_7C15_u64
            ^ ((projector_pos[0] as u64).wrapping_mul(73_856_093))
            ^ ((projector_pos[2] as u64).wrapping_mul(19_349_663))
            ^ (show_seed.wrapping_mul(0x517C_C1B7_2722_0A95));

        // Smart automatic + organic randomized sky placement right in front of the viewer!
        let yaw_jitter = (next_f32(&mut rng) - 0.5) * 26.0;
        let yaw_rad = (fallback_yaw_deg + yaw_jitter).to_radians();
        let fwd_2d = [-yaw_rad.sin(), yaw_rad.cos()];
        let right_2d = [-fwd_2d[1], fwd_2d[0]];

        let forward_offset = 14.5 + next_f32(&mut rng) * 5.0; // 14.5..19.5 blocks away
        let height_offset = 14.5 + next_f32(&mut rng) * 5.5; // 14.5..20.0 blocks high
        let lateral_drift = (next_f32(&mut rng) - 0.5) * 4.5;
        let canvas_center = [
            origin[0] + f64::from(fwd_2d[0] * forward_offset + right_2d[0] * lateral_drift),
            origin[1] + f64::from(height_offset),
            origin[2] + f64::from(fwd_2d[1] * forward_offset + right_2d[1] * lateral_drift),
        ];

        let tilt = (11.0 + next_f32(&mut rng) * 9.0).to_radians(); // gentle 11°..20° viewer tilt
        let (st, ct) = tilt.sin_cos();
        let right_axis = [right_2d[0], 0.0, right_2d[1]];
        let up_axis = [-fwd_2d[0] * st, ct, -fwd_2d[1] * st];
        let forward_axis = [fwd_2d[0] * ct, st, fwd_2d[1] * ct];

        // Scale harmonious sky canvas width cleanly for both landscapes and portraits!
        let base_w = 16.5 + next_f32(&mut rng) * 4.5;
        let mut total_w = base_w;
        let mut total_h = total_w / puzzle.aspect.max(0.25);
        if total_h > 17.5 {
            total_h = 17.5;
            total_w = (total_h * puzzle.aspect).clamp(7.0, 24.0);
        } else if total_h < 8.0 {
            total_h = 8.0;
            total_w = (total_h * puzzle.aspect).clamp(10.0, 26.0);
        }
        let cell_w = total_w / f32::from(puzzle.cols);
        let cell_h = total_h / f32::from(puzzle.rows);
        let n = puzzle.pieces.len().max(1);
        // Snappy, rhythmic pace in Slideshow mode (~14.5s) vs full showcase pace in Single mode!
        let total_dur = if cfg.play_mode == PlayMode::Slideshow {
            (cfg.duration.assembly_seconds() * 0.62).clamp(11.0, 15.5)
        } else {
            cfg.duration.assembly_seconds()
        };

        // True scattered / staggered random piece order (Fisher-Yates shuffle) so pieces appear
        // across different corners & slots with dramatic starry interlocking holes in between —
        // never a predictable row-by-row or column-by-column sweep!
        let mut pool: Vec<usize> = (0..n).collect();
        for i in (1..pool.len()).rev() {
            let j = (next_u32(&mut rng) as usize) % (i + 1);
            pool.swap(i, j);
        }

        // Partition into dynamic random salvos of 1–3 simultaneous fireworks, picking spaced-apart
        // non-adjacent pieces within each salvo so 2–3 distant slots light up across the sky at once!
        let mut salvos: Vec<Vec<usize>> = Vec::new();
        while !pool.is_empty() {
            let want = match (next_u32(&mut rng) % 10) as usize {
                0..=2 => 1,
                3..=6 => 2,
                _ => 3,
            };
            let take = want.min(pool.len());
            let mut group = Vec::with_capacity(take);
            group.push(pool.remove(0));
            while group.len() < take && !pool.is_empty() {
                let mut best_idx = 0usize;
                let mut best_min_d2 = -1i32;
                let scan_limit = pool.len().min(6);
                for (ci, &cand) in pool.iter().take(scan_limit).enumerate() {
                    let pc = &puzzle.pieces[cand];
                    let min_d2 = group
                        .iter()
                        .map(|&g| {
                            let pg = &puzzle.pieces[g];
                            let dc = i32::from(pc.col) - i32::from(pg.col);
                            let dr = i32::from(pc.row) - i32::from(pg.row);
                            dc * dc + dr * dr
                        })
                        .min()
                        .unwrap_or(99);
                    if min_d2 > best_min_d2 {
                        best_min_d2 = min_d2;
                        best_idx = ci;
                    }
                }
                group.push(pool.remove(best_idx));
            }
            salvos.push(group);
        }

        let is_firework = cfg.launch_style == LaunchStyle::Firework;
        let launch_len = if is_firework { 0.86_f32 } else { 0.62_f32 };
        let coalesce_len = if is_firework {
            (total_dur * 0.14).clamp(2.05, 2.85)
        } else {
            (total_dur * 0.13).clamp(1.65, 2.45)
        };
        let hover_beat = 0.28_f32;
        let fly_len = (total_dur * 0.105).clamp(0.95, 1.48);
        let stagger_span = (total_dur - launch_len - coalesce_len - hover_beat - fly_len).max(3.6);

        let firework_palette = [
            0xFF_E278, 0xFF_96C8, 0x7A_ECFF, 0xA8_FF9E, 0xFF_B464, 0xC8_A2FF,
        ];
        let salvo_count = salvos.len().max(1);

        let mut tracks = Vec::with_capacity(n);
        let mut max_end = 0.0_f32;
        for (s_idx, salvo) in salvos.iter().enumerate() {
            let salvo_frac = if salvo_count > 1 {
                s_idx as f32 / (salvo_count - 1) as f32
            } else {
                0.0
            };
            let salvo_base_t = 0.18 + salvo_frac * stagger_span;
            let salvo_len = salvo.len();
            let base_azim = next_f32(&mut rng) * std::f32::consts::TAU;
            let palette_offset = (next_u32(&mut rng) as usize) % firework_palette.len();

            for (k, &piece_idx) in salvo.iter().enumerate() {
                let p = &puzzle.pieces[piece_idx];
                let target_right = (f32::from(p.col) + 0.5 - f32::from(puzzle.cols) * 0.5) * cell_w;
                let target_up = (f32::from(puzzle.rows) * 0.5 - (f32::from(p.row) + 0.5)) * cell_h;

                let micro_delay = (k as f32) * (0.10 + next_f32(&mut rng) * 0.08);
                let t_launch_start = salvo_base_t + micro_delay;
                let t_burst = t_launch_start + launch_len + (next_f32(&mut rng) - 0.5) * 0.10;
                let t_coalesce_end = t_burst + coalesce_len;
                let t_fly_start = t_coalesce_end + hover_beat;
                let t_fly_end = t_fly_start + fly_len;
                max_end = max_end.max(t_fly_end);

                // True 3D volumetric staging across 3 distinct depth zones so every 1–3 salvo
                // showcases unmistakable foreground close-up, deep starry background, and wide
                // lateral wing parallax — NEVER squashed onto a flat plane in front of the canvas!
                let zone = (s_idx + k) % 3;
                let (off_r, off_u, off_f) = match zone {
                    0 => {
                        // Foreground close-up (5.5..9.5 blocks closer to the viewer, dramatic parallax!)
                        let r = target_right * 0.85 + (next_f32(&mut rng) - 0.5) * total_w * 0.36;
                        let u =
                            target_up * 0.90 + (next_f32(&mut rng) - 0.30) * total_h * 0.35 + 1.4;
                        let f = -(5.5 + next_f32(&mut rng) * 4.0);
                        (r, u, f)
                    }
                    1 => {
                        // Deep starry background (4.5..9.0 blocks BEHIND the canvas plane!)
                        let r = target_right * 1.30 + (next_f32(&mut rng) - 0.5) * total_w * 0.40;
                        let u =
                            target_up * 1.20 + (next_f32(&mut rng) - 0.35) * total_h * 0.40 + 1.8;
                        let f = 4.5 + next_f32(&mut rng) * 4.5;
                        (r, u, f)
                    }
                    _ => {
                        // Wide dramatic lateral flank (sweeps inward along a curved 3D bank!)
                        let flank = if target_right >= 0.0 { 1.0 } else { -1.0 };
                        let r =
                            target_right + flank * (total_w * (0.32 + next_f32(&mut rng) * 0.26));
                        let u = target_up + (next_f32(&mut rng) - 0.4) * total_h * 0.45 + 1.2;
                        let f = (next_f32(&mut rng) - 0.5) * 6.0;
                        (r, u, f)
                    }
                };
                let stage_pos = [
                    canvas_center[0]
                        + f64::from(
                            right_axis[0] * off_r + up_axis[0] * off_u + forward_axis[0] * off_f,
                        ),
                    canvas_center[1]
                        + f64::from(
                            right_axis[1] * off_r + up_axis[1] * off_u + forward_axis[1] * off_f,
                        ),
                    canvas_center[2]
                        + f64::from(
                            right_axis[2] * off_r + up_axis[2] * off_u + forward_axis[2] * off_f,
                        ),
                ];
                // Noticeable 3D perspective yaw/pitch/roll so rotating pieces show real 3D depth!
                let yaw_sign = if off_r >= target_right { -1.0 } else { 1.0 };
                let stage_rot = [
                    (next_f32(&mut rng) - 0.5) * 0.72,
                    yaw_sign * (0.34 + next_f32(&mut rng) * 0.38),
                    (next_f32(&mut rng) - 0.5) * 0.62,
                ];

                // Sweeping 3D curved flight arc from `stage_pos` -> final canvas slot
                let fly_side = (next_f32(&mut rng) - 0.5) * 4.2;
                let fly_up = 1.4 + next_f32(&mut rng) * 2.4;
                let fly_arc = [
                    right_axis[0] * fly_side + up_axis[0] * fly_up,
                    right_axis[1] * fly_side + up_axis[1] * fly_up,
                    right_axis[2] * fly_side + up_axis[2] * fly_up,
                ];

                // Distinct ground launch sectors around the player/projector for each rocket in the salvo!
                let launch_origin = if is_firework {
                    let sector = base_azim
                        + (k as f32) * (std::f32::consts::TAU / salvo_len as f32)
                        + (next_f32(&mut rng) - 0.5) * 0.75;
                    let dist = 4.5 + next_f32(&mut rng) * 10.5;
                    [
                        origin[0] + f64::from(sector.cos() * dist),
                        origin[1] + 0.25,
                        origin[2] + f64::from(sector.sin() * dist),
                    ]
                } else {
                    origin
                };
                let burst_pos = [
                    stage_pos[0] + f64::from((next_f32(&mut rng) - 0.5) * 1.5),
                    stage_pos[1] + f64::from(0.8 + next_f32(&mut rng) * 1.5),
                    stage_pos[2] + f64::from((next_f32(&mut rng) - 0.5) * 1.5),
                ];
                // Give each firework in the same salvo a distinct vibrant shell color!
                let firework_tint =
                    firework_palette[(palette_offset + k * 2) % firework_palette.len()];

                let arc_side = (next_f32(&mut rng) - 0.5) * 3.0;
                let arc_up = 1.6 + next_f32(&mut rng) * 2.8;
                let launch_arc = [right_axis[0] * arc_side, arc_up, right_axis[2] * arc_side];

                let burst_r = (cell_w * 0.85).clamp(2.4, 5.4);
                let mut particle_seeds = Vec::with_capacity(p.samples.len());
                for _ in 0..p.samples.len() {
                    if is_firework {
                        let z = next_f32(&mut rng) * 2.0 - 1.0;
                        let phi = next_f32(&mut rng) * std::f32::consts::TAU;
                        let r_xy = (1.0 - z * z).max(0.0).sqrt();
                        let radius = burst_r * (0.45 + next_f32(&mut rng) * 0.65);
                        particle_seeds.push([
                            r_xy * phi.cos() * radius,
                            z * radius,
                            r_xy * phi.sin() * radius,
                        ]);
                    } else {
                        let ang = next_f32(&mut rng) * std::f32::consts::TAU;
                        let rad = 0.9 + next_f32(&mut rng) * (total_w * 0.20).clamp(1.8, 4.6);
                        let dy = (next_f32(&mut rng) - 0.5) * 2.4;
                        particle_seeds.push([ang.cos() * rad, dy, ang.sin() * rad]);
                    }
                }

                tracks.push(PieceTrack {
                    piece_idx,
                    target_right,
                    target_up,
                    stage_pos,
                    stage_rot,
                    launch_origin,
                    burst_pos,
                    firework_tint,
                    t_launch_start,
                    t_burst,
                    t_coalesce_end,
                    t_fly_start,
                    t_fly_end,
                    launch_cued: false,
                    burst_cued: false,
                    snapped: false,
                    launch_arc,
                    fly_arc,
                    particle_seeds,
                });
            }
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
            launch_style: cfg.launch_style,
            brightness: cfg.brightness,
            subtitle_style: cfg.subtitle_style,
            finale_style: cfg.finale_style,
            theme_rgb: cfg.theme_rgb,
            play_mode: cfg.play_mode,
            fireworks: cfg.fireworks,
            auto_dissolve: cfg.auto_dissolve,
            seamless_finish: cfg.seamless_finish,
            sound_effects: cfg.sound_effects,
            subtitles_enabled: cfg.subtitles,
            subtitle_track,
            subtitle_reveal_at: (max_end * 0.78).max(1.8),
            music_clock: initial_music_clock,
            phase: ShowPhase::Assembling,
            elapsed: 0.0,
            completed_at: max_end,
            dissolve_start: 0.0,
            tracks,
            particles: Vec::with_capacity(1800),
            rng,
            launched_cue: false,
            dissolve_cued: false,
            slideshow_held: false,
            slideshow_handoff_at: None,
            slideshow_dispatched: false,
            firework_cooldown: 2.2,
            lantern_cooldown: 0.65,
            frame_mote_accum: 0.0,
            waterfall_accum: 0.0,
            beam_accum: 0.0,
            snapped_count: 0,
            texture_revision,
        };

        if cfg.fireworks {
            for _ in 0..9 {
                show.spawn_lantern(true);
            }
        }
        show
    }

    /// Inherit lingering dissolving stardust / firework particles from the previous slideshow photo
    /// so transitions between album photos feel completely seamless with zero frame pops!
    pub fn absorb_lingering_particles(&mut self, mut old: Vec<LiveParticle>) {
        if old.is_empty() {
            return;
        }
        let room = MAX_PARTICLES.saturating_sub(self.particles.len());
        if old.len() > room {
            old.truncate(room);
        }
        self.particles.extend(old);
    }

    /// Toggle hold/freeze on the completed 3D artwork (returns the new `held` state).
    pub fn toggle_hold(&mut self) -> bool {
        self.slideshow_held = !self.slideshow_held;
        if !self.slideshow_held
            && self.play_mode == PlayMode::Slideshow
            && self.phase == ShowPhase::Completed
            && self.elapsed >= self.completed_at + 3.2
        {
            self.trigger_slideshow_handoff();
        }
        self.slideshow_held
    }

    /// Initiate a graceful dissolve-to-next-slide transition (auto or wand-triggered).
    pub fn trigger_slideshow_handoff(&mut self) {
        if self.slideshow_handoff_at.is_some() || self.slideshow_dispatched {
            return;
        }
        self.slideshow_held = false;
        self.slideshow_handoff_at = Some(self.elapsed);
        self.begin_dissolve();
    }

    /// Update subtitle live (from paste button or `/puzzle text`) and start revealing smoothly right away!
    pub fn set_live_subtitle(&mut self, track: SubtitleTrack) {
        self.subtitle_track = track;
        if self.phase == ShowPhase::Completed || self.elapsed >= self.subtitle_reveal_at {
            self.subtitle_reveal_at = self.elapsed;
        }
    }

    /// Returns `(visible_text, alpha, rise_01)` when subtitle should be drawn.
    pub fn active_subtitle(&self) -> Option<(String, f32, f32)> {
        if !self.subtitles_enabled || self.phase == ShowPhase::Dissolving {
            return None;
        }
        if self.subtitle_track.is_lrc {
            self.subtitle_track.active_revealed(self.music_clock)
        } else {
            let local_clock = self.elapsed - self.subtitle_reveal_at;
            self.subtitle_track.active_revealed(local_clock)
        }
    }

    pub fn seamless_blend(&self) -> f32 {
        if !self.seamless_finish || self.phase != ShowPhase::Completed {
            return 0.0;
        }
        let since = (self.elapsed - self.completed_at).max(0.0);
        ease_in_out_cubic((since / 1.35).clamp(0.0, 1.0))
    }

    /// Smooth, weightless vertical breathing offset for the completed floating canvas & subtitle.
    pub fn canvas_breath_offset(&self) -> f32 {
        if self.phase != ShowPhase::Completed {
            return 0.0;
        }
        let since = (self.elapsed - self.completed_at).max(0.0);
        let ramp = (since / 1.6).clamp(0.0, 1.0);
        let smooth = ramp * ramp * (3.0 - 2.0 * ramp);
        (since * 1.15).sin() * 0.28 * smooth
    }

    /// Ultra-gentle 3D floating sway basis `(right, up, forward)` once completed (`±2.8°` yaw, `±1.6°` pitch)
    /// so the finished sky painting feels suspended in true 3D space from every viewing angle!
    pub fn completed_sway_axes(&self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        if self.phase != ShowPhase::Completed {
            return (self.right_axis, self.up_axis, self.forward_axis);
        }
        let since = (self.elapsed - self.completed_at).max(0.0);
        let ramp = (since / 2.0).clamp(0.0, 1.0);
        let smooth = ramp * ramp * (3.0 - 2.0 * ramp);
        let pitch = (since * 0.42 + 1.1).sin() * 0.028 * smooth;
        let yaw = (since * 0.56).sin() * 0.048 * smooth;
        rotate_basis(
            self.right_axis,
            self.up_axis,
            self.forward_axis,
            pitch,
            yaw,
            0.0,
        )
    }

    pub fn full_canvas_pose(&self) -> Option<FullCanvasPose> {
        let blend = self.seamless_blend();
        let mut alpha = blend;
        if self.phase == ShowPhase::Dissolving {
            let fade = (1.0 - (self.elapsed - self.dissolve_start) / 0.45).clamp(0.0, 1.0);
            alpha = if self.seamless_finish && self.dissolve_start > self.completed_at {
                fade
            } else {
                0.0
            };
        }
        if alpha <= 0.01 {
            return None;
        }
        let breath = self.canvas_breath_offset();
        let (r_ax, u_ax, n_ax) = self.completed_sway_axes();
        let total_w = self.cell_w * f32::from(self.puzzle.cols);
        let max_curve = (total_w * 0.082).clamp(0.90, 1.90);
        // Morph smoothly from flat (0) into the graceful 3D curved panorama arc as seams fuse!
        let curve_factor = if self.phase == ShowPhase::Dissolving {
            1.0
        } else {
            let since = (self.elapsed - self.completed_at).max(0.0);
            ease_in_out_cubic(((since - 0.35) / 1.45).clamp(0.0, 1.0))
        };
        Some(FullCanvasPose {
            center: [
                self.canvas_center[0],
                self.canvas_center[1] + f64::from(breath),
                self.canvas_center[2],
            ],
            right_axis: r_ax,
            up_axis: u_ax,
            normal_axis: n_ax,
            half_w: total_w * 0.5,
            half_h: self.cell_h * f32::from(self.puzzle.rows) * 0.5,
            curve_depth: max_curve * curve_factor,
            slab_thickness: 0.26 + 0.12 * curve_factor,
            theme_rgb: self.theme_rgb,
            alpha,
        })
    }

    pub fn begin_dissolve(&mut self) {
        if self.phase == ShowPhase::Dissolving {
            return;
        }
        self.phase = ShowPhase::Dissolving;
        self.dissolve_start = self.elapsed;
        let is_curtain = self.finale_style == FinaleStyle::FireworkCurtain;
        let curved_meta = self.full_canvas_pose();

        let poses = self.piece_poses_raw(1.0);
        for pose in poses {
            let piece = &self.puzzle.pieces[pose.piece_idx];
            for (idx, sample) in piece.samples.iter().enumerate() {
                if self.particles.len() >= MAX_PARTICLES {
                    break;
                }
                let sx = sample.local_x * self.cell_w;
                let sy = -sample.local_y * self.cell_h;
                let mut px =
                    pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy);
                let mut py =
                    pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy);
                let mut pz =
                    pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy);
                if let Some(fc) = curved_meta
                    && fc.curve_depth > 0.02
                {
                    let dx = (px - fc.center[0]) as f32;
                    let dy = (py - fc.center[1]) as f32;
                    let dz = (pz - fc.center[2]) as f32;
                    let proj_r =
                        dx * fc.right_axis[0] + dy * fc.right_axis[1] + dz * fc.right_axis[2];
                    let s = (proj_r / fc.half_w.max(0.1)).clamp(-1.0, 1.0);
                    let z_off = -(s * s - 0.35) * fc.curve_depth;
                    px += f64::from(fc.normal_axis[0] * z_off);
                    py += f64::from(fc.normal_axis[1] * z_off);
                    pz += f64::from(fc.normal_axis[2] * z_off);
                }

                if is_curtain {
                    let dx = (px - self.canvas_center[0]) as f32;
                    let dy = (py - self.canvas_center[1]) as f32;
                    let dz = (pz - self.canvas_center[2]) as f32;
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.4);
                    let spd = 3.2 + next_f32(&mut self.rng) * 4.4;
                    let is_streak = idx % 3 != 0;
                    self.particles.push(LiveParticle {
                        pos: [px, py, pz],
                        vel: [
                            (dx / dist) * spd + (next_f32(&mut self.rng) - 0.5) * 2.2,
                            (dy / dist) * spd + 1.4 + next_f32(&mut self.rng) * 2.4,
                            (dz / dist) * spd + (next_f32(&mut self.rng) - 0.5) * 2.2,
                        ],
                        gravity: -2.1,
                        drag: 0.948,
                        age: 0.0,
                        max_age: 1.8 + next_f32(&mut self.rng) * 1.4,
                        size: if is_streak { 0.088 } else { 0.14 },
                        rgb: if idx % 7 == 0 { 0xFF_F7C8 } else { sample.rgb },
                        kind: if is_streak {
                            ParticleKind::FireworkStreak
                        } else {
                            ParticleKind::StarSpark
                        },
                    });
                } else {
                    let spread_x = (next_f32(&mut self.rng) - 0.5) * 4.2;
                    let spread_y = 0.6 + next_f32(&mut self.rng) * 3.0;
                    let spread_z = (next_f32(&mut self.rng) - 0.5) * 4.2;
                    self.particles.push(LiveParticle {
                        pos: [px, py, pz],
                        vel: [spread_x, spread_y, spread_z],
                        gravity: -0.75,
                        drag: 0.968,
                        age: 0.0,
                        max_age: 2.2 + next_f32(&mut self.rng) * 2.2,
                        size: (self.cell_w * 0.022).clamp(0.05, 0.115),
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

        if is_curtain {
            for _ in 0..8 {
                if self.particles.len() < MAX_PARTICLES {
                    self.spawn_lantern(false);
                }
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
            if self.sound_effects && self.launch_style == LaunchStyle::Beam {
                cues.push(AudioCue::LaunchBeam(self.origin));
            }
        }
        if self.phase == ShowPhase::Dissolving
            && self.finale_style == FinaleStyle::FireworkCurtain
            && !self.dissolve_cued
        {
            self.dissolve_cued = true;
            if self.sound_effects {
                cues.push(AudioCue::FireworkBlast(self.canvas_center));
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

        // Smooth Slideshow handoff: gracefully dissolve the finished masterpiece first, then
        // launch the next photo's firework salvo right inside the lingering stardust after 1.05s!
        if let Some(handoff_t) = self.slideshow_handoff_at {
            if !self.slideshow_dispatched && self.elapsed >= handoff_t + 1.05 {
                self.slideshow_dispatched = true;
                advance_slideshow = true;
            }
        } else if self.play_mode == PlayMode::Slideshow
            && !self.slideshow_held
            && self.phase == ShowPhase::Completed
            && !self.slideshow_dispatched
            && self.elapsed >= self.completed_at + 3.2
        {
            self.trigger_slideshow_handoff();
        } else if self.play_mode == PlayMode::Single
            && !self.slideshow_held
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

        let is_firework = self.launch_style == LaunchStyle::Firework;
        let mut ground_ignitions: Vec<[f64; 3]> = Vec::new();
        let mut burst_flashes: Vec<([f64; 3], u32)> = Vec::new();
        let mut directed_pulses: Vec<([f64; 3], [f32; 3], u32)> = Vec::new();
        let mut scan_sparks: Vec<([f64; 3], u32)> = Vec::new();
        let mut snap_events: Vec<([f64; 3], u32)> = Vec::new();
        let mut waterfall_sources: Vec<([f64; 3], u32)> = Vec::new();
        let total_snaps = self.tracks.len().max(1);

        for track in &mut self.tracks {
            let accent = self.puzzle.pieces[track.piece_idx].accent_rgb;

            // Firework rocket launch sound + ground ignition fountain right when it leaves the ground!
            if is_firework && self.elapsed >= track.t_launch_start && !track.launch_cued {
                track.launch_cued = true;
                ground_ignitions.push(track.launch_origin);
                if self.sound_effects {
                    cues.push(AudioCue::FireworkLaunch(track.launch_origin));
                }
            }

            // Rising rocket trail (Firework mode) or rising comet pulse (Beam mode)
            if emit_beam
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_launch_start
                && self.elapsed < track.t_burst
            {
                let u = ((self.elapsed - track.t_launch_start)
                    / (track.t_burst - track.t_launch_start))
                    .clamp(0.0, 1.0);
                let end_pt = if is_firework {
                    track.burst_pos
                } else {
                    track.stage_pos
                };
                let (pos, tangent) = eval_launch_curve(
                    track.launch_origin,
                    end_pt,
                    track.launch_arc,
                    u,
                    is_firework,
                );
                let len =
                    (tangent[0] * tangent[0] + tangent[1] * tangent[1] + tangent[2] * tangent[2])
                        .sqrt()
                        .max(0.1);
                let dir = [tangent[0] / len, tangent[1] / len, tangent[2] / len];
                let trail_col = if is_firework {
                    blend_rgb(0xFF_F0A8, track.firework_tint, 0.45)
                } else {
                    blend_rgb(0xFF_F0AC, accent, 0.55)
                };
                directed_pulses.push((
                    pos,
                    [dir[0] * 14.0, dir[1] * 14.0, dir[2] * 14.0],
                    trail_col,
                ));
                if is_firework {
                    scan_sparks.push((pos, 0xFF_E698));
                }
            }

            // Firework detonation moment OR beam arrival burst!
            if self.elapsed >= track.t_burst && !track.burst_cued {
                track.burst_cued = true;
                let center = if is_firework {
                    track.burst_pos
                } else {
                    track.stage_pos
                };
                let burst_col = if is_firework {
                    track.firework_tint
                } else {
                    accent
                };
                burst_flashes.push((center, burst_col));
                if is_firework && self.sound_effects {
                    cues.push(AudioCue::FireworkBlast(center));
                }
            }

            // Beam mode scanning laser sparks while condensing
            if !is_firework
                && emit_beam
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_burst
                && self.elapsed < track.t_coalesce_end
            {
                let g_t = ((self.elapsed - track.t_burst) / (track.t_coalesce_end - track.t_burst))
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

            // Piece snaps cleanly into its final canvas slot!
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

            // Sweeping 3D comet ribbons trailing from the corners of gliding pieces!
            if emit_beam
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_fly_start
                && self.elapsed < track.t_fly_end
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
                let next_pose = compute_track_pose(
                    track,
                    (self.elapsed + 0.04).min(track.t_fly_end),
                    self.canvas_center,
                    self.right_axis,
                    self.up_axis,
                    self.forward_axis,
                    self.cell_w,
                    self.cell_h,
                );
                let vx = ((next_pose.center[0] - pose.center[0]) / 0.04) as f32;
                let vy = ((next_pose.center[1] - pose.center[1]) / 0.04) as f32;
                let vz = ((next_pose.center[2] - pose.center[2]) / 0.04) as f32;
                let hw = pose.half_w * 0.62;
                let hh = pose.half_h * 0.62;
                for &(sx, sy) in &[(-hw, -hh), (hw, hh)] {
                    let pt = [
                        pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy),
                        pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy),
                        pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy),
                    ];
                    directed_pulses.push((pt, [vx * 0.65, vy * 0.65, vz * 0.65], accent));
                }
            }

            // Delicate golden starlight droplets beneath gliding pieces
            if emit_waterfall
                && self.phase != ShowPhase::Dissolving
                && self.elapsed >= track.t_coalesce_end - 0.3
                && self.elapsed <= track.t_fly_end + 0.12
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

        for (pos, vel, rgb) in directed_pulses {
            if self.particles.len() < MAX_PARTICLES {
                self.particles.push(LiveParticle {
                    pos,
                    vel,
                    gravity: 0.0,
                    drag: 0.99,
                    age: 0.0,
                    max_age: 0.24,
                    size: 0.09,
                    rgb,
                    kind: ParticleKind::BeamTrail,
                });
            }
        }

        for (pt, accent) in scan_sparks {
            if self.particles.len() < MAX_PARTICLES {
                self.particles.push(LiveParticle {
                    pos: pt,
                    vel: [
                        (next_f32(&mut self.rng) - 0.5) * 1.6,
                        (next_f32(&mut self.rng) - 0.5) * 1.4,
                        (next_f32(&mut self.rng) - 0.5) * 1.6,
                    ],
                    gravity: -1.3,
                    drag: 0.94,
                    age: 0.0,
                    max_age: 0.42 + next_f32(&mut self.rng) * 0.28,
                    size: 0.075,
                    rgb: accent,
                    kind: if next_f32(&mut self.rng) < 0.4 {
                        ParticleKind::StarSpark
                    } else {
                        ParticleKind::Spark
                    },
                });
            }
        }

        for origin in ground_ignitions {
            self.spawn_ground_ignition(origin);
        }

        for (pos, tint) in burst_flashes {
            if is_firework {
                self.spawn_shockwave_ring(pos, tint);
                self.spawn_ring_burst(pos, tint, 18, 3.0);
            } else {
                self.spawn_ring_burst(pos, tint, 14, 3.0);
            }
        }

        if self.phase == ShowPhase::Completed {
            self.frame_mote_accum += dt;
            if self.frame_mote_accum >= 0.095 && self.particles.len() < MAX_PARTICLES {
                self.frame_mote_accum = 0.0;
                self.spawn_frame_border_mote();
            }
        }

        for (pos, accent) in snap_events {
            self.snapped_count += 1;
            self.spawn_ring_burst(pos, accent, 24, 3.2);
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
                            (next_f32(&mut self.rng) - 0.5) * 0.6,
                            -1.7 - next_f32(&mut self.rng) * 2.2,
                            (next_f32(&mut self.rng) - 0.5) * 0.6,
                        ],
                        gravity: -2.2,
                        drag: 0.986,
                        age: 0.0,
                        max_age: 1.1 + next_f32(&mut self.rng) * 1.2,
                        size: (self.cell_w * 0.020).clamp(0.045, 0.10),
                        rgb: color,
                        kind: ParticleKind::GoldWaterfall,
                    });
                }
            }
        }

        // Celebratory ambient fireworks (mostly after assembly completes in Firework mode, or throughout in Beam mode)
        if self.fireworks && self.phase != ShowPhase::Dissolving {
            let allow_ambient_fw = !is_firework || self.phase == ShowPhase::Completed;
            if allow_ambient_fw {
                self.firework_cooldown -= dt;
                if self.firework_cooldown <= 0.0 {
                    self.firework_cooldown = 2.8 + next_f32(&mut self.rng) * 2.4;
                    self.launch_firework_rocket(&mut cues);
                }
            }
            self.lantern_cooldown -= dt;
            if self.lantern_cooldown <= 0.0 && self.particles.len() < MAX_PARTICLES {
                self.lantern_cooldown = 1.2 + next_f32(&mut self.rng) * 1.0;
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

    fn spawn_ground_ignition(&mut self, origin: [f64; 3]) {
        if self.particles.len() > MAX_PARTICLES - 16 {
            return;
        }
        for k in 0..10 {
            let ang = next_f32(&mut self.rng) * std::f32::consts::TAU;
            let spd_h = 0.8 + next_f32(&mut self.rng) * 1.9;
            let spd_y = 2.0 + next_f32(&mut self.rng) * 2.8;
            self.particles.push(LiveParticle {
                pos: origin,
                vel: [ang.cos() * spd_h, spd_y, ang.sin() * spd_h],
                gravity: -4.8,
                drag: 0.93,
                age: 0.0,
                max_age: 0.35 + next_f32(&mut self.rng) * 0.25,
                size: if k % 3 == 0 { 0.105 } else { 0.068 },
                rgb: if k % 2 == 0 { 0xFF_F0A0 } else { 0xFF_A848 },
                kind: if k % 3 == 0 {
                    ParticleKind::StarSpark
                } else {
                    ParticleKind::Spark
                },
            });
        }
    }

    fn spawn_shockwave_ring(&mut self, center: [f64; 3], tint_rgb: u32) {
        if self.particles.len() > MAX_PARTICLES - 30 {
            return;
        }
        let ring_n = 20usize;
        for k in 0..ring_n {
            let ang = (k as f32 / ring_n as f32) * std::f32::consts::TAU;
            let (sa, ca) = ang.sin_cos();
            let spd = 4.6 + next_f32(&mut self.rng) * 0.7;
            let vx = (self.right_axis[0] * ca + self.up_axis[0] * sa) * spd;
            let vy = (self.right_axis[1] * ca + self.up_axis[1] * sa) * spd;
            let vz = (self.right_axis[2] * ca + self.up_axis[2] * sa) * spd;
            self.particles.push(LiveParticle {
                pos: center,
                vel: [vx, vy, vz],
                gravity: -0.25,
                drag: 0.915,
                age: 0.0,
                max_age: 0.52 + next_f32(&mut self.rng) * 0.22,
                size: 0.095,
                rgb: if k % 2 == 0 { 0xFF_FAE0 } else { tint_rgb },
                kind: if k % 4 == 0 {
                    ParticleKind::StarSpark
                } else {
                    ParticleKind::Spark
                },
            });
        }
    }

    fn spawn_frame_border_mote(&mut self) {
        let half_w = self.cell_w * f32::from(self.puzzle.cols) * 0.5;
        let half_h = self.cell_h * f32::from(self.puzzle.rows) * 0.5;
        let breath = self.canvas_breath_offset();
        let edge = (next_u32(&mut self.rng) as usize) % 4;
        let t = next_f32(&mut self.rng) * 2.0 - 1.0;
        let (lr, lu, tr, tu) = match edge {
            0 => (t * half_w, half_h, 0.55, 0.12),
            1 => (t * half_w, -half_h, -0.55, -0.08),
            2 => (-half_w, t * half_h, -0.10, 0.50),
            _ => (half_w, t * half_h, 0.10, -0.45),
        };
        let pos = [
            self.canvas_center[0] + f64::from(self.right_axis[0] * lr + self.up_axis[0] * lu),
            self.canvas_center[1]
                + f64::from(self.right_axis[1] * lr + self.up_axis[1] * lu + breath),
            self.canvas_center[2] + f64::from(self.right_axis[2] * lr + self.up_axis[2] * lu),
        ];
        let is_star = next_f32(&mut self.rng) < 0.42;
        self.particles.push(LiveParticle {
            pos,
            vel: [
                self.right_axis[0] * tr + self.up_axis[0] * tu,
                self.right_axis[1] * tr + self.up_axis[1] * tu + 0.12,
                self.right_axis[2] * tr + self.up_axis[2] * tu,
            ],
            gravity: 0.0,
            drag: 0.985,
            age: 0.0,
            max_age: 1.5 + next_f32(&mut self.rng) * 1.1,
            size: if is_star { 0.115 } else { 0.07 },
            rgb: if is_star { 0xFF_F4C4 } else { 0xD8_C4FF },
            kind: if is_star {
                ParticleKind::StarSpark
            } else {
                ParticleKind::Spark
            },
        });
    }

    fn spawn_ring_burst(&mut self, center: [f64; 3], accent_rgb: u32, count: usize, max_spd: f32) {
        if self.particles.len() > MAX_PARTICLES {
            return;
        }
        for k in 0..count {
            let theta =
                (k as f32 / count as f32) * std::f32::consts::TAU + next_f32(&mut self.rng) * 0.18;
            let elev = (next_f32(&mut self.rng) - 0.5) * 0.9;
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
                max_age: 0.65 + next_f32(&mut self.rng) * 0.55,
                size: if is_star {
                    (self.cell_w * 0.038).clamp(0.085, 0.20)
                } else {
                    (self.cell_w * 0.024).clamp(0.055, 0.12)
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
        let offset_r = side * (total_w * 0.58 + next_f32(&mut self.rng) * (total_w * 0.48));
        // Alternate between mid-foreground flanks and deep starry background for theatrical 3D sky depth!
        let offset_f = if next_f32(&mut self.rng) < 0.38 {
            -2.0 - next_f32(&mut self.rng) * 5.0
        } else {
            6.0 + next_f32(&mut self.rng) * 12.0
        };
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
        for k in 0..92 {
            let z = next_f32(&mut self.rng) * 2.0 - 1.0;
            let phi = next_f32(&mut self.rng) * std::f32::consts::TAU;
            let r_xy = (1.0 - z * z).max(0.0).sqrt();
            let shell = if k % 4 == 0 { 0.60 } else { 1.0 };
            let speed = (4.6 + next_f32(&mut self.rng) * 4.4) * shell;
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
                max_age: 1.65 + next_f32(&mut self.rng) * 1.05,
                size: 0.09,
                rgb: color,
                kind: ParticleKind::FireworkStreak,
            });
        }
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
                max_age: 0.72 + next_f32(&mut self.rng) * 0.42,
                size: 0.16,
                rgb: 0xFF_FCE2,
                kind: ParticleKind::StarSpark,
            });
        }
    }

    fn spawn_lantern(&mut self, pre_warm: bool) {
        let total_w = self.cell_w * f32::from(self.puzzle.cols);
        let total_h = self.cell_h * f32::from(self.puzzle.rows);
        // Dual-depth night sky theater: 38% close warm foreground lanterns, 62% deep starry horizon lanterns!
        let foreground = next_f32(&mut self.rng) < 0.38;
        let offset_r = if foreground {
            let side = if next_f32(&mut self.rng) < 0.5 {
                -1.0
            } else {
                1.0
            };
            side * (total_w * 0.35 + next_f32(&mut self.rng) * total_w * 0.65)
        } else {
            (next_f32(&mut self.rng) - 0.5) * total_w * 2.6
        };
        let offset_f = if foreground {
            -(4.5 + next_f32(&mut self.rng) * 6.5)
        } else {
            6.0 + next_f32(&mut self.rng) * 14.0
        };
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
        let size = if foreground {
            0.54 + next_f32(&mut self.rng) * 0.24
        } else {
            0.34 + next_f32(&mut self.rng) * 0.18
        };
        self.particles.push(LiveParticle {
            pos,
            vel: [0.0, 0.58 + next_f32(&mut self.rng) * 0.52, 0.0],
            gravity: 0.0,
            drag: 1.0,
            age: if pre_warm {
                next_f32(&mut self.rng) * max_age * 0.5
            } else {
                0.0
            },
            max_age,
            size,
            rgb: 0xFF_8C3A,
            kind: ParticleKind::Lantern,
        });
    }

    /// Subtle 4-corner star-chart guide markers while the sky puzzle is assembling (fades out at completion).
    pub fn guide_stars(&self) -> Vec<([f64; 3], f32, u32)> {
        if self.phase != ShowPhase::Assembling {
            return Vec::new();
        }
        let fade_in = (self.elapsed / 0.8).clamp(0.0, 1.0);
        let fade_out = ((self.completed_at - self.elapsed) / 1.2).clamp(0.0, 1.0);
        let alpha = fade_in * fade_out;
        if alpha <= 0.03 {
            return Vec::new();
        }
        let half_w = self.cell_w * f32::from(self.puzzle.cols) * 0.5;
        let half_h = self.cell_h * f32::from(self.puzzle.rows) * 0.5;
        let pulse = 0.78 + 0.22 * (self.elapsed * 3.2).sin();
        let a_corner = (alpha * pulse * 175.0).round() as u32;
        let a_edge = (alpha * pulse * 95.0).round() as u32;
        let mut out = Vec::with_capacity(12);
        let at = |lr: f32, lu: f32| -> [f64; 3] {
            [
                self.canvas_center[0] + f64::from(self.right_axis[0] * lr + self.up_axis[0] * lu),
                self.canvas_center[1] + f64::from(self.right_axis[1] * lr + self.up_axis[1] * lu),
                self.canvas_center[2] + f64::from(self.right_axis[2] * lr + self.up_axis[2] * lu),
            ]
        };
        for &(sx, sy) in &[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            out.push((
                at(sx * half_w, sy * half_h),
                0.34,
                (a_corner << 24) | 0xFF_F2BE,
            ));
        }
        for &(sx, sy) in &[
            (-0.5, 1.0),
            (0.5, 1.0),
            (-0.5, -1.0),
            (0.5, -1.0),
            (-1.0, 0.0),
            (1.0, 0.0),
        ] {
            out.push((
                at(sx * half_w, sy * half_h),
                0.17,
                (a_edge << 24) | 0xC8_B8FF,
            ));
        }
        out
    }

    /// Active optical projection laser beams (Beam mode only; Firework mode uses rising rockets!).
    pub fn directed_beams(&self) -> Vec<DirectedBeam> {
        if self.phase == ShowPhase::Dissolving || self.launch_style == LaunchStyle::Firework {
            return Vec::new();
        }
        let mut out = Vec::new();
        for tr in &self.tracks {
            let accent = self.puzzle.pieces[tr.piece_idx].accent_rgb;
            if self.elapsed >= tr.t_launch_start && self.elapsed < tr.t_burst {
                let u = ((self.elapsed - tr.t_launch_start) / (tr.t_burst - tr.t_launch_start))
                    .clamp(0.0, 1.0);
                let (head, _) =
                    eval_launch_curve(self.origin, tr.stage_pos, tr.launch_arc, u, false);
                out.push(DirectedBeam {
                    from: self.origin,
                    to: head,
                    rgb: accent,
                    intensity: 0.85,
                });
            } else if self.elapsed >= tr.t_burst && self.elapsed < tr.t_coalesce_end {
                let g_t = ((self.elapsed - tr.t_burst) / (tr.t_coalesce_end - tr.t_burst))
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
            let fade = (1.0 - (self.elapsed - self.dissolve_start) / 0.45).clamp(0.0, 1.0);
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
        let (sway_r, sway_u, sway_f) = self.completed_sway_axes();
        let breath = self.canvas_breath_offset();
        for tr in &self.tracks {
            if self.elapsed < tr.t_burst {
                continue;
            }
            let (r_ax, u_ax, f_ax) = if self.phase == ShowPhase::Completed {
                (sway_r, sway_u, sway_f)
            } else {
                (self.right_axis, self.up_axis, self.forward_axis)
            };
            let mut pose = compute_track_pose(
                tr,
                self.elapsed,
                self.canvas_center,
                r_ax,
                u_ax,
                f_ax,
                self.cell_w,
                self.cell_h,
            );
            if self.phase == ShowPhase::Completed {
                pose.center[1] += f64::from(breath);
            }
            pose.alpha *= global_alpha;
            if pose.alpha > 0.01 {
                out.push(pose);
            }
        }
        out
    }

    /// True particle-to-jigsaw coalescence particles `(pos, radius, argb, is_star)`!
    /// - In **Firework mode**: explodes spherically outward from `burst_pos` (`0.0..0.32`), then
    ///   curves magnetically inward (`0.32..0.90`) to assemble pixel-by-pixel into the jigsaw piece!
    /// - In **Beam mode**: dense pixel-colored stardust streams inward onto exact jigsaw pixels!
    pub fn gathering_particles(&self, out: &mut Vec<([f64; 3], f32, u32, bool)>) {
        if self.phase == ShowPhase::Dissolving {
            return;
        }
        let is_firework = self.launch_style == LaunchStyle::Firework;
        let base_size = (self.cell_w * 0.025).clamp(0.055, 0.13);

        for tr in &self.tracks {
            if self.elapsed < tr.t_burst || self.elapsed > tr.t_coalesce_end + 0.06 {
                continue;
            }
            let raw_t =
                ((self.elapsed - tr.t_burst) / (tr.t_coalesce_end - tr.t_burst)).clamp(0.0, 1.0);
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

            // Stay super crisp & visible while coalescing, then shrink & fuse smoothly right as
            // the solid piece crystallizes at `raw_t = 0.84..1.00`!
            let alpha_f = if raw_t < 0.06 {
                raw_t / 0.06
            } else if raw_t > 0.86 {
                (1.0 - (raw_t - 0.86) / 0.14).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let a8 = (alpha_f * 245.0).round() as u32;
            if a8 < 8 {
                continue;
            }

            if is_firework {
                let explode_t = (raw_t / 0.34).clamp(0.0, 1.0);
                let bloom = ease_out_cubic(explode_t);
                let gather_t = ((raw_t - 0.34) / 0.54).clamp(0.0, 1.0);
                let gather = ease_in_out_cubic(gather_t);
                let swirl = (1.0 - gather) * gather_t * 2.4;
                let (sin_s, cos_s) = swirl.sin_cos();
                let color_t = ((raw_t - 0.24) / 0.40).clamp(0.0, 1.0);

                for (idx, (sample, burst_vec)) in
                    piece.samples.iter().zip(&tr.particle_seeds).enumerate()
                {
                    let sx = sample.local_x * self.cell_w;
                    let sy = -sample.local_y * self.cell_h;
                    let dest = [
                        pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy),
                        pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy),
                        pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy),
                    ];

                    // Exploded shell position with slight firework gravity droop
                    let droop = -0.65 * bloom * bloom;
                    let shell_pos = [
                        tr.burst_pos[0] + f64::from(burst_vec[0] * bloom),
                        tr.burst_pos[1] + f64::from(burst_vec[1] * bloom + droop),
                        tr.burst_pos[2] + f64::from(burst_vec[2] * bloom),
                    ];

                    let pos = if gather <= 0.001 {
                        shell_pos
                    } else {
                        let dx = (shell_pos[0] - dest[0]) as f32;
                        let dy = (shell_pos[1] - dest[1]) as f32;
                        let dz = (shell_pos[2] - dest[2]) as f32;
                        let rx = dx * cos_s - dz * sin_s;
                        let rz = dx * sin_s + dz * cos_s;
                        let rem = 1.0 - gather;
                        [
                            dest[0] + f64::from(rx * rem),
                            dest[1] + f64::from(dy * rem),
                            dest[2] + f64::from(rz * rem),
                        ]
                    };

                    let rgb = if color_t < 1.0 {
                        blend_rgb(tr.firework_tint, sample.rgb, color_t)
                    } else {
                        sample.rgb
                    };
                    let is_star = idx % 8 == 0 && raw_t < 0.78;
                    let size_mul = if raw_t < 0.32 {
                        1.15 - 0.25 * bloom
                    } else {
                        0.92 + 0.25 * (1.0 - gather)
                    };
                    out.push((pos, base_size * size_mul, (a8 << 24) | rgb, is_star));
                }
            } else {
                // Beam mode: dense pixel-colored stardust spirals directly into exact jigsaw pixels!
                let gather = ease_out_cubic((raw_t / 0.88).clamp(0.0, 1.0));
                let rem = 1.0 - gather;
                let swirl = rem * 3.0;
                let (sin_s, cos_s) = swirl.sin_cos();

                for (idx, (sample, seed)) in
                    piece.samples.iter().zip(&tr.particle_seeds).enumerate()
                {
                    let sx = sample.local_x * self.cell_w;
                    let sy = -sample.local_y * self.cell_h;
                    let dest_x =
                        pose.center[0] + f64::from(pose.right_axis[0] * sx + pose.up_axis[0] * sy);
                    let dest_y =
                        pose.center[1] + f64::from(pose.right_axis[1] * sx + pose.up_axis[1] * sy);
                    let dest_z =
                        pose.center[2] + f64::from(pose.right_axis[2] * sx + pose.up_axis[2] * sy);

                    let rx = seed[0] * cos_s - seed[2] * sin_s;
                    let rz = seed[0] * sin_s + seed[2] * cos_s;
                    let px = dest_x + f64::from(rx * rem);
                    let py = dest_y + f64::from(seed[1] * rem);
                    let pz = dest_z + f64::from(rz * rem);

                    let rgb = if raw_t < 0.26 {
                        blend_rgb(0xFF_F0AC, sample.rgb, raw_t / 0.26)
                    } else {
                        sample.rgb
                    };
                    let is_star = idx % 8 == 0 && raw_t < 0.78;
                    out.push((
                        [px, py, pz],
                        base_size * (0.85 + 0.35 * rem),
                        (a8 << 24) | rgb,
                        is_star,
                    ));
                }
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

fn eval_launch_curve(
    start: [f64; 3],
    end: [f64; 3],
    arc: [f32; 3],
    u: f32,
    is_firework: bool,
) -> ([f64; 3], [f32; 3]) {
    // Firework rockets launch fast from ground and decelerate gently right at apex detonation!
    let t = if is_firework {
        ease_out_cubic(u)
    } else {
        ease_in_out_cubic(u)
    };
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

    let (center, rot, alpha, scale, flash, depth_thickness) = if elapsed < tr.t_coalesce_end {
        let t = ((elapsed - tr.t_burst) / (tr.t_coalesce_end - tr.t_burst)).clamp(0.0, 1.0);
        let alpha = ((t - 0.80) / 0.20).clamp(0.0, 1.0);
        let flash = if t >= 0.78 {
            ((1.0 - (t - 0.78) / 0.22).clamp(0.0, 1.0)) * 0.72
        } else {
            0.0
        };
        let bob = (elapsed * 1.7 + tr.piece_idx as f32).sin() * 0.24;
        let spin = (elapsed - tr.t_burst) * 0.16;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        let r = [tr.stage_rot[0], tr.stage_rot[1] + spin, tr.stage_rot[2]];
        (c, r, alpha, 0.96 + 0.04 * alpha, flash, 0.24)
    } else if elapsed < tr.t_fly_start {
        let bob = (elapsed * 1.7 + tr.piece_idx as f32).sin() * 0.24;
        let spin = (elapsed - tr.t_burst) * 0.16;
        let mut c = tr.stage_pos;
        c[1] += f64::from(bob);
        let r = [tr.stage_rot[0], tr.stage_rot[1] + spin, tr.stage_rot[2]];
        (c, r, 1.0, 1.0, 0.16, 0.24)
    } else if elapsed < tr.t_fly_end {
        // True 3D curved Bezier swoop from foreground/background/flank into final canvas slot!
        let u = ((elapsed - tr.t_fly_start) / (tr.t_fly_end - tr.t_fly_start)).clamp(0.0, 1.0);
        let e = ease_in_out_cubic(u);
        let arc_s = (u * std::f32::consts::PI).sin();
        let c = [
            tr.stage_pos[0]
                + (target[0] - tr.stage_pos[0]) * f64::from(e)
                + f64::from(tr.fly_arc[0] * arc_s),
            tr.stage_pos[1]
                + (target[1] - tr.stage_pos[1]) * f64::from(e)
                + f64::from(tr.fly_arc[1] * arc_s),
            tr.stage_pos[2]
                + (target[2] - tr.stage_pos[2]) * f64::from(e)
                + f64::from(tr.fly_arc[2] * arc_s),
        ];
        let rem = 1.0 - e;
        let spin_end = (tr.t_fly_start - tr.t_burst) * 0.16;
        let r = [
            tr.stage_rot[0] * rem,
            (tr.stage_rot[1] + spin_end) * rem,
            tr.stage_rot[2] * rem,
        ];
        (c, r, 1.0, 1.0, 0.12 * (1.0 - u), 0.26)
    } else {
        let since = (elapsed - tr.t_fly_end).max(0.0);
        let snap_flash = (1.0 - since / 0.38).clamp(0.0, 1.0) * 0.42;
        (target, [0.0, 0.0, 0.0], 1.0, 1.0, snap_flash, 0.26)
    };

    let (right_axis, up_axis, normal_axis) =
        rotate_basis(base_right, base_up, base_fwd, rot[0], rot[1], rot[2]);
    let pad_scale = (1.0 + 2.0 * PIECE_PAD) * 0.5 * scale;
    PiecePose {
        piece_idx: tr.piece_idx,
        center,
        right_axis,
        up_axis,
        normal_axis,
        half_w: cell_w * pad_scale,
        half_h: cell_h * pad_scale,
        alpha,
        flash,
        depth_thickness,
    }
}

fn rotate_basis(
    r: [f32; 3],
    u: [f32; 3],
    f: [f32; 3],
    pitch: f32,
    yaw: f32,
    roll: f32,
) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let (sr, cr) = roll.sin_cos();
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let lx = [cy * cr + sy * sp * sr, cp * sr, -sy * cr + cy * sp * sr];
    let ly = [-cy * sr + sy * sp * cr, cp * cr, sy * sr + cy * sp * cr];
    let lz = [sy * cp, -sp, cy * cp];
    let map = |v: [f32; 3]| -> [f32; 3] {
        [
            r[0] * v[0] + u[0] * v[1] + f[0] * v[2],
            r[1] * v[0] + u[1] * v[1] + f[1] * v[2],
            r[2] * v[0] + u[2] * v[1] + f[2] * v[2],
        ]
    };
    (map(lx), map(ly), map(lz))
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
