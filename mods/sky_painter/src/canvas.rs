//! 3D stroke storage, mirror/6-petal mandala symmetry expansion, calligraphy curve smoothing,
//! animated stroke replay, and glowing brush/dissolve stardust particles (`v0.1.0`).

use crate::config::{BrushColor, BrushStyle, PainterSettings, SavedArtwork, SymmetryMode};
use serde::{Deserialize, Serialize};

const MAX_STROKES: usize = 360;
const MAX_POINTS_PER_STROKE: usize = 480;
const MAX_SPARKS: usize = 2400;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stroke {
    pub group_id: u64,
    pub dimension: String,
    pub style: BrushStyle,
    pub color: BrushColor,
    pub half_width: f32,
    pub points: Vec<[f64; 3]>,
}

#[derive(Clone, Copy, Debug)]
pub struct SymmetryAnchor {
    pub origin: [f64; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct Spark {
    pub pos: [f64; 3],
    pub vel: [f32; 3],
    pub age: f32,
    pub max_age: f32,
    pub size: f32,
    pub rgb: u32,
    pub is_star: bool,
}

#[derive(Clone, Debug)]
pub struct ActiveStroke {
    pub group_id: u64,
    pub dimension: String,
    pub style: BrushStyle,
    pub color: BrushColor,
    pub half_width: f32,
    pub symmetry: SymmetryMode,
    pub anchor: SymmetryAnchor,
    pub smoothed_tip: Option<[f64; 3]>,
    pub branches: Vec<Vec<[f64; 3]>>,
}

#[derive(Clone, Copy, Debug)]
pub struct ReplayState {
    /// Total points revealed so far across all strokes in the active dimension.
    pub revealed_points: f32,
    pub total_points: usize,
    pub speed_pts_per_sec: f32,
}

pub struct SkyCanvas {
    pub strokes: Vec<Stroke>,
    pub active: Option<ActiveStroke>,
    pub anchor: Option<SymmetryAnchor>,
    pub replay: Option<ReplayState>,
    pub sparks: Vec<Spark>,
    next_group_id: u64,
    rng: u64,
    ambient_accum: f32,
}

impl Default for SkyCanvas {
    fn default() -> Self {
        Self {
            strokes: Vec::new(),
            active: None,
            anchor: None,
            replay: None,
            sparks: Vec::with_capacity(800),
            next_group_id: 1,
            rng: 0x9E37_79B9_7F4A_7C15,
            ambient_accum: 0.0,
        }
    }
}

impl SkyCanvas {
    pub fn ensure_anchor(
        &mut self,
        cam_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
        distance: f32,
    ) -> SymmetryAnchor {
        if let Some(a) = self.anchor {
            return a;
        }
        let a = build_anchor(cam_pos, yaw_deg, pitch_deg, distance);
        self.anchor = Some(a);
        a
    }

    pub fn reset_anchor(&mut self) {
        self.anchor = None;
    }

    pub fn begin_stroke(
        &mut self,
        dimension: &str,
        settings: &PainterSettings,
        cam_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
    ) {
        self.replay = None;
        let anchor = if settings.symmetry == SymmetryMode::Free {
            build_anchor(cam_pos, yaw_deg, pitch_deg, settings.distance.blocks())
        } else {
            self.ensure_anchor(cam_pos, yaw_deg, pitch_deg, settings.distance.blocks())
        };
        let gid = self.next_group_id;
        self.next_group_id = self.next_group_id.wrapping_add(1).max(1);
        let branch_count = settings.symmetry.count();
        self.active = Some(ActiveStroke {
            group_id: gid,
            dimension: dimension.to_owned(),
            style: settings.style,
            color: settings.color,
            half_width: settings.width.half_width(),
            symmetry: settings.symmetry,
            anchor,
            smoothed_tip: None,
            branches: vec![Vec::with_capacity(64); branch_count],
        });
    }

    /// Sample the live 3D brush tip at render-frame rate for silky smooth VR-like calligraphy!
    pub fn sample_active_tip(
        &mut self,
        cam_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
        distance: f32,
        anim_time: f32,
    ) {
        let raw_tip = brush_tip_world(cam_pos, yaw_deg, pitch_deg, distance);
        let mut emit_sparks: Vec<([f64; 3], u32)> = Vec::new();
        if let Some(act) = &mut self.active {
            let tip = match act.smoothed_tip {
                Some(prev) => [
                    prev[0] * 0.42 + raw_tip[0] * 0.58,
                    prev[1] * 0.42 + raw_tip[1] * 0.58,
                    prev[2] * 0.42 + raw_tip[2] * 0.58,
                ],
                None => raw_tip,
            };
            act.smoothed_tip = Some(tip);

            let need_append = act
                .branches
                .first()
                .and_then(|b| b.last())
                .map_or(true, |last| dist_sq(*last, tip) >= 0.11 * 0.11);

            if need_append && act.branches[0].len() < MAX_POINTS_PER_STROKE {
                let count = act.symmetry.count();
                let t_col = (act.branches[0].len() as f32) * 0.03;
                let rgb = act.color.rgb_at(t_col, anim_time);
                for k in 0..count {
                    let pt = apply_symmetry(tip, act.anchor, act.symmetry, k);
                    act.branches[k].push(pt);
                    emit_sparks.push((pt, rgb));
                }
            }
        }
        for (pt, rgb) in emit_sparks {
            if self.sparks.len() < MAX_SPARKS {
                let is_star = next_f32(&mut self.rng) < 0.35;
                self.sparks.push(Spark {
                    pos: pt,
                    vel: [
                        (next_f32(&mut self.rng) - 0.5) * 0.75,
                        0.15 + next_f32(&mut self.rng) * 0.55,
                        (next_f32(&mut self.rng) - 0.5) * 0.75,
                    ],
                    age: 0.0,
                    max_age: 0.65 + next_f32(&mut self.rng) * 0.65,
                    size: if is_star { 0.13 } else { 0.075 },
                    rgb,
                    is_star,
                });
            }
        }
    }

    /// Finish active stroke, apply Chaikin curve smoothing, commit to canvas, and return the
    /// committed strokes (for multiplayer broadcast).
    pub fn finish_active_stroke(&mut self) -> Vec<Stroke> {
        let Some(act) = self.active.take() else {
            return Vec::new();
        };
        let mut committed = Vec::new();
        for branch in act.branches {
            if branch.len() < 2 {
                // Single tap still makes a glowing star dot (tiny 2-point micro-stroke)!
                if let Some(&p) = branch.first() {
                    let s = Stroke {
                        group_id: act.group_id,
                        dimension: act.dimension.clone(),
                        style: act.style,
                        color: act.color,
                        half_width: act.half_width,
                        points: vec![p, [p[0], p[1] + 0.03, p[2]]],
                    };
                    committed.push(s);
                }
                continue;
            }
            let smoothed = chaikin_smooth(&branch);
            committed.push(Stroke {
                group_id: act.group_id,
                dimension: act.dimension.clone(),
                style: act.style,
                color: act.color,
                half_width: act.half_width,
                points: smoothed,
            });
        }
        self.push_strokes(committed.clone());
        committed
    }

    pub fn push_strokes(&mut self, incoming: Vec<Stroke>) {
        for s in incoming {
            if self.strokes.len() >= MAX_STROKES {
                self.strokes.remove(0);
            }
            self.strokes.push(s);
        }
    }

    pub fn undo_last_group(&mut self, dimension: &str) -> bool {
        let Some(last_gid) = self
            .strokes
            .iter()
            .rev()
            .find(|s| s.dimension == dimension)
            .map(|s| s.group_id)
        else {
            return false;
        };
        let mut removed_pts = Vec::new();
        self.strokes.retain(|s| {
            if s.dimension == dimension && s.group_id == last_gid {
                for (i, &p) in s.points.iter().enumerate() {
                    if i % 2 == 0 {
                        removed_pts.push((p, s.color.rgb_at(i as f32 * 0.04, 0.0)));
                    }
                }
                false
            } else {
                true
            }
        });
        for (p, rgb) in removed_pts {
            self.spawn_dissolve_spark(p, rgb);
        }
        true
    }

    pub fn clear_dimension(&mut self, dimension: &str) -> usize {
        self.active = None;
        self.replay = None;
        let mut removed = 0usize;
        let mut pts = Vec::new();
        self.strokes.retain(|s| {
            if s.dimension == dimension {
                removed += 1;
                for (i, &p) in s.points.iter().enumerate() {
                    if i % 2 == 0 {
                        pts.push((p, s.color.rgb_at(i as f32 * 0.04, 0.0)));
                    }
                }
                false
            } else {
                true
            }
        });
        for (p, rgb) in pts {
            self.spawn_dissolve_spark(p, rgb);
        }
        removed
    }

    pub fn start_replay(&mut self, dimension: &str) -> bool {
        let total: usize = self
            .strokes
            .iter()
            .filter(|s| s.dimension == dimension)
            .map(|s| s.points.len())
            .sum();
        if total == 0 {
            return false;
        }
        let speed = (total as f32 / 6.5).clamp(28.0, 220.0);
        self.replay = Some(ReplayState {
            revealed_points: 1.0,
            total_points: total,
            speed_pts_per_sec: speed,
        });
        true
    }

    /// Place a saved relative-space artwork right in front of the player!
    pub fn place_saved_artwork(
        &mut self,
        dimension: &str,
        art: &SavedArtwork,
        cam_pos: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
        distance: f32,
    ) -> Vec<Stroke> {
        let anchor = build_anchor(cam_pos, yaw_deg, pitch_deg, distance);
        let gid = self.next_group_id;
        self.next_group_id = self.next_group_id.wrapping_add(1).max(1);
        let mut placed = Vec::with_capacity(art.strokes.len());
        for s in &art.strokes {
            let pts: Vec<[f64; 3]> = s
                .local_points
                .iter()
                .map(|lp| {
                    [
                        anchor.origin[0]
                            + f64::from(
                                anchor.right[0] * lp[0]
                                    + anchor.up[0] * lp[1]
                                    + anchor.forward[0] * lp[2],
                            ),
                        anchor.origin[1]
                            + f64::from(
                                anchor.right[1] * lp[0]
                                    + anchor.up[1] * lp[1]
                                    + anchor.forward[1] * lp[2],
                            ),
                        anchor.origin[2]
                            + f64::from(
                                anchor.right[2] * lp[0]
                                    + anchor.up[2] * lp[1]
                                    + anchor.forward[2] * lp[2],
                            ),
                    ]
                })
                .collect();
            if pts.len() >= 2 {
                placed.push(Stroke {
                    group_id: gid,
                    dimension: dimension.to_owned(),
                    style: s.style,
                    color: s.color,
                    half_width: s.half_width,
                    points: pts,
                });
            }
        }
        self.push_strokes(placed.clone());
        let _ = self.start_replay(dimension);
        placed
    }

    pub fn tick(&mut self, dt_raw: f32, dimension: &str, anim_time: f32) {
        let dt = dt_raw.clamp(0.0, 0.1);

        // Advance stroke replay and emit comet sparkles at the live replay head!
        if let Some(rep) = &mut self.replay {
            rep.revealed_points += rep.speed_pts_per_sec * dt;
            let cur_pt = rep.revealed_points as usize;
            if cur_pt >= rep.total_points {
                self.replay = None;
            } else if let Some((pos, rgb)) =
                self.point_at_global_index(dimension, cur_pt, anim_time)
                && self.sparks.len() < MAX_SPARKS
            {
                self.sparks.push(Spark {
                    pos,
                    vel: [
                        (next_f32(&mut self.rng) - 0.5) * 1.1,
                        0.2 + next_f32(&mut self.rng) * 0.7,
                        (next_f32(&mut self.rng) - 0.5) * 1.1,
                    ],
                    age: 0.0,
                    max_age: 0.65,
                    size: 0.14,
                    rgb,
                    is_star: true,
                });
            }
        }

        // Gentle ambient stardust motes drifting off existing strokes in the sky!
        self.ambient_accum += dt;
        if self.ambient_accum >= 0.09 && !self.strokes.is_empty() && self.sparks.len() < MAX_SPARKS
        {
            self.ambient_accum = 0.0;
            let idx = (next_u32(&mut self.rng) as usize) % self.strokes.len();
            if let Some(s) = self.strokes.get(idx)
                && s.dimension == dimension
                && !s.points.is_empty()
            {
                let pi = (next_u32(&mut self.rng) as usize) % s.points.len();
                let pos = s.points[pi];
                let rgb = s
                    .color
                    .rgb_at(pi as f32 / s.points.len().max(1) as f32, anim_time);
                let is_star = next_f32(&mut self.rng) < 0.35;
                self.sparks.push(Spark {
                    pos,
                    vel: [
                        (next_f32(&mut self.rng) - 0.5) * 0.35,
                        0.18 + next_f32(&mut self.rng) * 0.35,
                        (next_f32(&mut self.rng) - 0.5) * 0.35,
                    ],
                    age: 0.0,
                    max_age: 1.4 + next_f32(&mut self.rng) * 1.1,
                    size: if is_star { 0.11 } else { 0.065 },
                    rgb,
                    is_star,
                });
            }
        }

        let mut i = 0;
        while i < self.sparks.len() {
            let sp = &mut self.sparks[i];
            sp.age += dt;
            if sp.age >= sp.max_age {
                self.sparks.swap_remove(i);
                continue;
            }
            sp.pos[0] += f64::from(sp.vel[0] * dt);
            sp.pos[1] += f64::from(sp.vel[1] * dt);
            sp.pos[2] += f64::from(sp.vel[2] * dt);
            sp.vel[0] *= 0.97;
            sp.vel[1] *= 0.985;
            sp.vel[2] *= 0.97;
            i += 1;
        }
    }

    pub fn spawn_word_spark(&mut self, pos: [f64; 3], rgb: u32, is_star: bool) {
        if self.sparks.len() >= MAX_SPARKS {
            return;
        }
        self.sparks.push(Spark {
            pos,
            vel: [
                (next_f32(&mut self.rng) - 0.5) * 1.4,
                0.25 + next_f32(&mut self.rng) * 0.85,
                (next_f32(&mut self.rng) - 0.5) * 1.4,
            ],
            age: 0.0,
            max_age: 0.70 + next_f32(&mut self.rng) * 0.65,
            size: if is_star { 0.16 } else { 0.095 },
            rgb,
            is_star,
        });
    }

    fn spawn_dissolve_spark(&mut self, pos: [f64; 3], rgb: u32) {
        if self.sparks.len() >= MAX_SPARKS {
            return;
        }
        let is_star = next_f32(&mut self.rng) < 0.30;
        self.sparks.push(Spark {
            pos,
            vel: [
                (next_f32(&mut self.rng) - 0.5) * 1.6,
                0.5 + next_f32(&mut self.rng) * 1.6,
                (next_f32(&mut self.rng) - 0.5) * 1.6,
            ],
            age: 0.0,
            max_age: 1.3 + next_f32(&mut self.rng) * 1.2,
            size: if is_star { 0.14 } else { 0.085 },
            rgb,
            is_star,
        });
    }

    fn point_at_global_index(
        &self,
        dimension: &str,
        mut idx: usize,
        anim_time: f32,
    ) -> Option<([f64; 3], u32)> {
        for s in &self.strokes {
            if s.dimension != dimension {
                continue;
            }
            if idx < s.points.len() {
                let t = idx as f32 / s.points.len().max(1) as f32;
                return Some((s.points[idx], s.color.rgb_at(t, anim_time)));
            }
            idx -= s.points.len();
        }
        None
    }
}

pub fn brush_tip_world(cam_pos: [f64; 3], yaw_deg: f32, pitch_deg: f32, distance: f32) -> [f64; 3] {
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let fx = -yaw.sin() * pitch.cos();
    let fy = -pitch.sin();
    let fz = yaw.cos() * pitch.cos();
    [
        cam_pos[0] + f64::from(fx * distance),
        cam_pos[1] + f64::from(fy * distance),
        cam_pos[2] + f64::from(fz * distance),
    ]
}

pub fn build_anchor(
    cam_pos: [f64; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    distance: f32,
) -> SymmetryAnchor {
    let origin = brush_tip_world(cam_pos, yaw_deg, pitch_deg, distance);
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();
    let fwd = [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    let right = normalize_or([-yaw.cos(), 0.0, -yaw.sin()], [1.0, 0.0, 0.0]);
    let up = normalize_or(cross(right, fwd), [0.0, 1.0, 0.0]);
    SymmetryAnchor {
        origin,
        right,
        up,
        forward: fwd,
    }
}

pub fn apply_symmetry(
    pt: [f64; 3],
    anchor: SymmetryAnchor,
    mode: SymmetryMode,
    branch_idx: usize,
) -> [f64; 3] {
    if branch_idx == 0 || mode == SymmetryMode::Free {
        return pt;
    }
    let dx = (pt[0] - anchor.origin[0]) as f32;
    let dy = (pt[1] - anchor.origin[1]) as f32;
    let dz = (pt[2] - anchor.origin[2]) as f32;
    let lr = dx * anchor.right[0] + dy * anchor.right[1] + dz * anchor.right[2];
    let lu = dx * anchor.up[0] + dy * anchor.up[1] + dz * anchor.up[2];
    let lf = dx * anchor.forward[0] + dy * anchor.forward[1] + dz * anchor.forward[2];

    let (nr, nu) = match mode {
        SymmetryMode::Free => (lr, lu),
        SymmetryMode::MirrorLR => (-lr, lu),
        SymmetryMode::Mandala6 => {
            let ang = (branch_idx as f32) * (std::f32::consts::TAU / 6.0);
            let (sa, ca) = ang.sin_cos();
            (lr * ca - lu * sa, lr * sa + lu * ca)
        }
    };
    [
        anchor.origin[0]
            + f64::from(anchor.right[0] * nr + anchor.up[0] * nu + anchor.forward[0] * lf),
        anchor.origin[1]
            + f64::from(anchor.right[1] * nr + anchor.up[1] * nu + anchor.forward[1] * lf),
        anchor.origin[2]
            + f64::from(anchor.right[2] * nr + anchor.up[2] * nu + anchor.forward[2] * lf),
    ]
}

fn chaikin_smooth(pts: &[[f64; 3]]) -> Vec<[f64; 3]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * 2);
    out.push(pts[0]);
    for w in pts.windows(2) {
        let a = w[0];
        let b = w[1];
        out.push([
            a[0] * 0.75 + b[0] * 0.25,
            a[1] * 0.75 + b[1] * 0.25,
            a[2] * 0.75 + b[2] * 0.25,
        ]);
        out.push([
            a[0] * 0.25 + b[0] * 0.75,
            a[1] * 0.25 + b[1] * 0.75,
            a[2] * 0.25 + b[2] * 0.75,
        ]);
    }
    if let Some(&last) = pts.last() {
        out.push(last);
    }
    if out.len() > MAX_POINTS_PER_STROKE {
        // Keep bounded for memory & fast rendering
        let stride = (out.len() / MAX_POINTS_PER_STROKE).max(1);
        let mut reduced: Vec<[f64; 3]> = out.iter().step_by(stride).copied().collect();
        if let Some(&last) = pts.last()
            && reduced.last() != Some(&last)
        {
            reduced.push(last);
        }
        return reduced;
    }
    out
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
