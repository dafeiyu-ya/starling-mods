//! 3D Calligraphic Spirit Words (`言灵符笔` · v0.2.0):
//! - Authentic stroke-order Chinese calligraphy vector glyphs for 6 spells:
//!   `杀` (Slay & Wither), `治` (Heal & Purify), `雷` (Thunderbolt),
//!   `火` (Inferno), `镇` (Suppress Seal), `起` (Skyward Gale).
//! - Client-side mid-air stroke-by-stroke writing state + flying 3D glowing spell visuals.
//! - Server-side authoritative spell simulation (damage, healing, effects, lightning,
//!   vegetation withering "寸草不生", and optional terrain cleaving).

use mod_api::{ActiveEffect, BlockUpdateFlags, EntityRef, LevelRef, ServerHost};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ops::ControlFlow;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum SpiritWord {
    #[default]
    Kill = 0,
    Heal = 1,
    Thunder = 2,
    Fire = 3,
    Seal = 4,
    Rise = 5,
}

impl SpiritWord {
    pub const ALL: [Self; 6] = [
        Self::Kill,
        Self::Heal,
        Self::Thunder,
        Self::Fire,
        Self::Seal,
        Self::Rise,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Kill,
            1 => Self::Heal,
            2 => Self::Thunder,
            3 => Self::Fire,
            4 => Self::Seal,
            5 => Self::Rise,
            _ => Self::Kill,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim() {
            "杀" | "kill" | "sha" => Some(Self::Kill),
            "治" | "heal" | "zhi" => Some(Self::Heal),
            "雷" | "thunder" | "lei" => Some(Self::Thunder),
            "火" | "fire" | "huo" => Some(Self::Fire),
            "镇" | "seal" | "zhen" => Some(Self::Seal),
            "起" | "rise" | "qi" => Some(Self::Rise),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Kill => Self::Heal,
            Self::Heal => Self::Thunder,
            Self::Thunder => Self::Fire,
            Self::Fire => Self::Seal,
            Self::Seal => Self::Rise,
            Self::Rise => Self::Kill,
        }
    }

    pub fn glyph_char(self) -> &'static str {
        match self {
            Self::Kill => "杀",
            Self::Heal => "治",
            Self::Thunder => "雷",
            Self::Fire => "火",
            Self::Seal => "镇",
            Self::Rise => "起",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Kill => "【杀】破灭斩",
            Self::Heal => "【治】回春诀",
            Self::Thunder => "【雷】九天劫",
            Self::Fire => "【火】赤焰焚",
            Self::Seal => "【镇】玄金印",
            Self::Rise => "【起】凌空风",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Self::Kill => "沿准星高速破空重创生物，所过之处寸草不生",
            Self::Heal => "治愈前方生物与队友并赐予护盾，净化亡灵",
            Self::Thunder => "沿途及命中生物时召下真实天雷轰击",
            Self::Fire => "炽热赤焰横扫，点燃沿途一切敌人并灼烧地面",
            Self::Seal => "悬浮展开金色镇印法阵，极度迟缓并削弱敌人",
            Self::Rise => "卷起青风将前方所有敌人托举升空摔落",
        }
    }

    /// Primary & secondary RGB colors for dual-tone glowing ink gradients.
    pub fn colors(self) -> (u32, u32) {
        match self {
            Self::Kill => (0xFF_2A3C, 0xFF_B438),
            Self::Heal => (0x3C_FF96, 0xD2_FFE6),
            Self::Thunder => (0x9C_6EFF, 0xE8_F8FF),
            Self::Fire => (0xFF_5418, 0xFF_E05A),
            Self::Seal => (0xFF_CC38, 0xFF_F4BE),
            Self::Rise => (0x40_F2FF, 0xD8_FFFF),
        }
    }

    pub fn preview_argb(self) -> u32 {
        0xFF00_0000 | self.colors().0
    }

    /// Blocks traveled per server tick (20 ticks/sec).
    pub fn speed_per_tick(self) -> f64 {
        match self {
            Self::Kill => 1.30,
            Self::Heal => 0.85,
            Self::Thunder => 1.45,
            Self::Fire => 1.12,
            Self::Seal => 0.90,
            Self::Rise => 1.15,
        }
    }

    /// Active flight ticks (Seal hovers in place after its dash phase!).
    pub fn max_ticks(self) -> u32 {
        match self {
            Self::Kill => 28,
            Self::Heal => 24,
            Self::Thunder => 26,
            Self::Fire => 26,
            Self::Seal => 82,
            Self::Rise => 24,
        }
    }

    /// Base effect radius in blocks.
    pub fn base_radius(self) -> f64 {
        match self {
            Self::Kill => 3.3,
            Self::Heal => 4.6,
            Self::Thunder => 3.2,
            Self::Fire => 3.6,
            Self::Seal => 5.5,
            Self::Rise => 4.2,
        }
    }

    /// Normalized `[-1.0, 1.0]` calligraphy strokes in authentic Chinese stroke order.
    pub fn strokes(self) -> &'static [&'static [[f32; 2]]] {
        match self {
            Self::Kill => GLYPH_KILL,
            Self::Heal => GLYPH_HEAL,
            Self::Thunder => GLYPH_THUNDER,
            Self::Fire => GLYPH_FIRE,
            Self::Seal => GLYPH_SEAL,
            Self::Rise => GLYPH_RISE,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum DestroyMode {
    /// Scorch grass/moss to coarse dirt & clear flowers/leaves/crops/snow; buildings stay safe!
    #[default]
    Wither = 0,
    /// Cleave a full dramatic canyon through terrain (skips bedrock/obsidian/containers).
    Obliterate = 1,
    /// Entities only — zero block modification.
    Safe = 2,
}

impl DestroyMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Wither,
            1 => Self::Obliterate,
            2 => Self::Safe,
            _ => Self::Wither,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn next(self) -> Self {
        match self {
            Self::Wither => Self::Obliterate,
            Self::Obliterate => Self::Safe,
            Self::Safe => Self::Wither,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wither => "枯萎(寸草不生)",
            Self::Obliterate => "灭世(破岩开道)",
            Self::Safe => "护图(不毁方块)",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PowerTier {
    Normal = 0,
    #[default]
    Master = 1,
    Heavenly = 2,
}

impl PowerTier {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Normal,
            1 => Self::Master,
            2 => Self::Heavenly,
            _ => Self::Master,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Master,
            Self::Master => Self::Heavenly,
            Self::Heavenly => Self::Normal,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "灵气(标准)",
            Self::Master => "宗师(强力)",
            Self::Heavenly => "天劫(毁灭)",
        }
    }

    pub fn multiplier(self) -> f32 {
        match self {
            Self::Normal => 1.0,
            Self::Master => 1.75,
            Self::Heavenly => 3.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum WordScale {
    Small = 0,
    #[default]
    Medium = 1,
    Giant = 2,
}

impl WordScale {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Small,
            1 => Self::Medium,
            2 => Self::Giant,
            _ => Self::Medium,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn next(self) -> Self {
        match self {
            Self::Small => Self::Medium,
            Self::Medium => Self::Giant,
            Self::Giant => Self::Small,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "灵印(小)",
            Self::Medium => "法印(中)",
            Self::Giant => "天印(巨)",
        }
    }

    pub fn half_extent(self) -> f32 {
        match self {
            Self::Small => 1.25,
            Self::Medium => 1.95,
            Self::Giant => 2.95,
        }
    }
}

// ============================================================================
// Hand-crafted authentic Chinese calligraphic vector strokes ([-1.0, 1.0])
// ============================================================================

const GLYPH_KILL: &[&[[f32; 2]]] = &[
    // 杀: 上「乂」
    &[[0.44, 0.96], [0.12, 0.62], [-0.46, 0.14]],
    &[[-0.38, 0.84], [0.04, 0.56], [0.54, 0.14]],
    // 杀: 下「朩」
    &[[-0.78, -0.04], [0.00, 0.00], [0.78, 0.03]],
    &[[0.02, 0.18], [0.02, -0.45], [0.02, -0.94], [-0.18, -0.76]],
    &[[-0.14, -0.20], [-0.42, -0.52], [-0.74, -0.82]],
    &[[0.18, -0.20], [0.46, -0.52], [0.76, -0.80]],
];

const GLYPH_HEAL: &[&[[f32; 2]]] = &[
    // 治: 左「氵」
    &[[-0.86, 0.80], [-0.60, 0.64]],
    &[[-0.92, 0.34], [-0.64, 0.18]],
    &[[-0.84, -0.78], [-0.64, -0.26]],
    // 治: 右上「厶」
    &[[0.22, 0.94], [-0.10, 0.44], [-0.34, 0.16], [0.64, 0.24]],
    &[[0.44, 0.46], [0.78, 0.04]],
    // 治: 右下「口」
    &[[-0.24, -0.14], [-0.18, -0.86]],
    &[[-0.24, -0.14], [0.66, -0.10], [0.58, -0.84]],
    &[[-0.18, -0.82], [0.58, -0.80]],
];

const GLYPH_THUNDER: &[&[[f32; 2]]] = &[
    // 雷: 上「雨」
    &[[-0.68, 0.94], [0.68, 0.96]],
    &[[-0.84, 0.68], [-0.88, 0.28]],
    &[[-0.82, 0.66], [0.84, 0.68], [0.72, 0.36]],
    &[[0.00, 0.92], [0.00, 0.14]],
    &[[-0.56, 0.50], [-0.30, 0.42]],
    &[[-0.56, 0.26], [-0.30, 0.18]],
    &[[0.30, 0.50], [0.58, 0.42]],
    &[[0.30, 0.26], [0.58, 0.18]],
    // 雷: 下「田」
    &[[-0.58, -0.06], [-0.52, -0.92]],
    &[[-0.58, -0.06], [0.58, -0.04], [0.52, -0.92]],
    &[[-0.50, -0.48], [0.50, -0.46]],
    &[[0.00, -0.06], [0.00, -0.88]],
    &[[-0.52, -0.88], [0.52, -0.88]],
];

const GLYPH_FIRE: &[&[[f32; 2]]] = &[
    &[[-0.72, 0.48], [-0.52, 0.08]],
    &[[0.76, 0.54], [0.42, 0.14]],
    &[[0.00, 0.96], [-0.04, 0.16], [-0.32, -0.48], [-0.84, -0.94]],
    &[[0.02, 0.04], [0.34, -0.44], [0.86, -0.92]],
];

const GLYPH_SEAL: &[&[[f32; 2]]] = &[
    // 镇: 左「钅」
    &[[-0.64, 0.92], [-0.94, 0.34]],
    &[[-0.76, 0.56], [-0.42, 0.58]],
    &[[-0.86, 0.22], [-0.42, 0.24]],
    &[[-0.90, -0.14], [-0.42, -0.10]],
    &[[-0.64, 0.22], [-0.64, -0.80], [-0.38, -0.52]],
    // 镇: 右「真」
    &[[-0.24, 0.72], [0.84, 0.74]],
    &[[0.28, 0.96], [0.24, 0.44]],
    &[[-0.12, 0.44], [-0.12, -0.42]],
    &[[-0.12, 0.44], [0.68, 0.44], [0.68, -0.42]],
    &[[-0.10, 0.16], [0.66, 0.16]],
    &[[-0.10, -0.12], [0.66, -0.12]],
    &[[-0.30, -0.42], [0.90, -0.40]],
    &[[0.08, -0.56], [-0.24, -0.94]],
    &[[0.48, -0.56], [0.82, -0.92]],
];

const GLYPH_RISE: &[&[[f32; 2]]] = &[
    // 起: 左「走」
    &[[-0.82, 0.54], [-0.12, 0.56]],
    &[[-0.48, 0.94], [-0.48, 0.16]],
    &[[-0.94, 0.16], [0.02, 0.18]],
    &[[-0.48, 0.16], [-0.48, -0.58]],
    &[[-0.48, -0.22], [-0.12, -0.20]],
    &[[-0.78, -0.06], [-0.94, -0.84]],
    &[[-0.74, -0.44], [-0.16, -0.78], [0.88, -0.86]],
    // 起: 右「己」
    &[[0.22, 0.62], [0.84, 0.64], [0.80, 0.12]],
    &[[0.22, 0.14], [0.80, 0.14]],
    &[
        [0.24, 0.14],
        [0.22, -0.46],
        [0.46, -0.54],
        [0.86, -0.52],
        [0.88, -0.24],
    ],
];

/// Sample normalized 2D glyph strokes up to `progress` in `[0.0, 1.0]`, returning:
/// - completed/partial stroke polylines, and
/// - the live writing nib tip position in normalized `[-1.0, 1.0]` space.
pub fn sample_glyph_progress(word: SpiritWord, progress: f32) -> (Vec<Vec<[f32; 2]>>, [f32; 2]) {
    let strokes = word.strokes();
    let p = progress.clamp(0.0, 1.0);
    if strokes.is_empty() || p <= 0.001 {
        return (Vec::new(), [0.0, 0.0]);
    }
    let lengths: Vec<f32> = strokes.iter().map(|s| polyline_len(s)).collect();
    let total_len: f32 = lengths.iter().sum::<f32>().max(0.001);
    let mut budget = total_len * p;
    let mut out = Vec::with_capacity(strokes.len());
    let mut tip = strokes[0][0];

    for (stroke, &slen) in strokes.iter().zip(&lengths) {
        if budget <= 0.0 {
            break;
        }
        if budget >= slen {
            let dense = densify_2d(stroke, 0.14);
            if let Some(&last) = dense.last() {
                tip = last;
            }
            out.push(dense);
            budget -= slen;
        } else {
            let mut partial = Vec::new();
            partial.push(stroke[0]);
            let mut rem = budget;
            for w in stroke.windows(2) {
                let seg = dist2d(w[0], w[1]);
                if seg <= 1e-5 {
                    continue;
                }
                if rem >= seg {
                    partial.push(w[1]);
                    tip = w[1];
                    rem -= seg;
                } else {
                    let t = (rem / seg).clamp(0.0, 1.0);
                    let mid = [
                        w[0][0] + (w[1][0] - w[0][0]) * t,
                        w[0][1] + (w[1][1] - w[0][1]) * t,
                    ];
                    partial.push(mid);
                    tip = mid;
                    break;
                }
            }
            if partial.len() >= 2 {
                out.push(densify_2d(&partial, 0.14));
            }
            break;
        }
    }
    (out, tip)
}

fn dist2d(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    (dx * dx + dy * dy).sqrt()
}

fn polyline_len(pts: &[[f32; 2]]) -> f32 {
    pts.windows(2).map(|w| dist2d(w[0], w[1])).sum()
}

fn densify_2d(pts: &[[f32; 2]], max_step: f32) -> Vec<[f32; 2]> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len() * 3);
    out.push(pts[0]);
    for w in pts.windows(2) {
        let d = dist2d(w[0], w[1]);
        let steps = (d / max_step).ceil().max(1.0) as usize;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            out.push([
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
            ]);
        }
    }
    out
}

// ============================================================================
// Client-side writing & flying 3D calligraphy visuals
// ============================================================================

#[derive(Clone, Debug)]
pub struct WordWritingState {
    pub word: SpiritWord,
    pub dimension: String,
    pub origin: [f64; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub forward: [f32; 3],
    pub scale: f32,
    pub progress: f32,
    pub last_yaw: f32,
    pub last_pitch: f32,
    pub ready_chimed: bool,
    pub stroke_chime_step: usize,
}

#[derive(Clone, Debug)]
pub struct ClientWordProjectile {
    pub word: SpiritWord,
    pub dimension: String,
    pub origin: [f64; 3],
    pub dir: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub scale: f32,
    pub age: f32,
    pub max_age: f32,
    pub speed_per_sec: f64,
    pub spark_accum: f32,
}

impl ClientWordProjectile {
    pub fn current_pos(&self) -> [f64; 3] {
        let travel_secs = if self.word == SpiritWord::Seal {
            self.age.min(0.75)
        } else {
            self.age
        };
        let dist = f64::from(travel_secs) * self.speed_per_sec;
        [
            self.origin[0] + f64::from(self.dir[0]) * dist,
            self.origin[1] + f64::from(self.dir[1]) * dist,
            self.origin[2] + f64::from(self.dir[2]) * dist,
        ]
    }
}

// ============================================================================
// Server-side authoritative spell simulation
// ============================================================================

pub struct ServerWordSpell {
    pub word: SpiritWord,
    pub destroy_mode: DestroyMode,
    pub power: PowerTier,
    pub scale: WordScale,
    pub level: LevelRef,
    pub caster: Option<EntityRef>,
    pub pos: [f64; 3],
    pub dir: [f64; 3],
    pub ticks: u32,
    pub max_ticks: u32,
    pub hit_entities: HashSet<u32>,
}

impl ServerWordSpell {
    /// Advance 1 server tick (20Hz). Returns `true` if still active.
    pub fn tick(&mut self, host: &mut dyn ServerHost) -> bool {
        if self.ticks >= self.max_ticks {
            return false;
        }
        self.ticks += 1;

        // Advance position (Seal dashes forward for 14 ticks then hovers as a suppression array!)
        let moving = self.word != SpiritWord::Seal || self.ticks <= 14;
        if moving {
            let speed = self.word.speed_per_tick();
            self.pos[0] += self.dir[0] * speed;
            self.pos[1] += self.dir[1] * speed;
            self.pos[2] += self.dir[2] * speed;
        }

        let scale_mult = match self.scale {
            WordScale::Small => 0.80,
            WordScale::Medium => 1.0,
            WordScale::Giant => 1.38,
        };
        let radius = self.word.base_radius() * scale_mult;
        let power_mult = self.power.multiplier();

        // 1. Scan entities in AABB around the flying character
        let min = [
            self.pos[0] - radius,
            self.pos[1] - radius,
            self.pos[2] - radius,
        ];
        let max = [
            self.pos[0] + radius,
            self.pos[1] + radius,
            self.pos[2] + radius,
        ];
        let mut found: Vec<EntityRef> = Vec::new();
        let scan_ok = self.level.visit_entities_in(host, min, max, &mut |ent| {
            found.push(ent);
            ControlFlow::Continue(())
        });
        if scan_ok.is_err() {
            return false;
        }

        let caster_id = self.caster.map(|c| c.id().get());
        for ent in found {
            let eid = ent.id().get();
            let is_caster = caster_id == Some(eid);

            // Seal refreshes debuffs periodically; all other words hit each entity cleanly once.
            if self.word == SpiritWord::Seal {
                if is_caster || self.ticks % 8 != 1 {
                    continue;
                }
            } else if self.word != SpiritWord::Heal {
                if is_caster || !self.hit_entities.insert(eid) {
                    continue;
                }
            } else if !self.hit_entities.insert(eid) {
                continue;
            }

            apply_entity_effect(
                host,
                self.level,
                self.word,
                self.caster,
                ent,
                is_caster,
                self.dir,
                power_mult,
            );
        }

        // 2. Periodic lightning along Thunder flight path
        if self.word == SpiritWord::Thunder && self.ticks % 5 == 2 {
            let strike_pos = find_ground_y(host, self.level, self.pos);
            let _ = self.level.strike_lightning(host, strike_pos, false);
        }

        // 3. Block scorching / vegetation clearing ("所过之处寸草不生" for 杀, scorching for 火)
        if self.destroy_mode != DestroyMode::Safe {
            match self.word {
                SpiritWord::Kill => {
                    apply_kill_terrain(
                        host,
                        self.level,
                        self.caster,
                        self.pos,
                        radius.min(4.2),
                        self.destroy_mode,
                    );
                }
                SpiritWord::Fire if self.ticks % 2 == 0 => {
                    apply_fire_terrain(host, self.level, self.pos, (radius * 0.7).min(3.0));
                }
                _ => {}
            }
        }

        self.ticks < self.max_ticks
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_entity_effect(
    host: &mut dyn ServerHost,
    level: LevelRef,
    word: SpiritWord,
    caster: Option<EntityRef>,
    ent: EntityRef,
    is_caster: bool,
    dir: [f64; 3],
    power: f32,
) {
    let Some(living) = host.living(ent) else {
        return;
    };
    let is_undead = ent
        .kind(host)
        .and_then(|k| host.entity_type_key_id(k))
        .is_some_and(|name| is_undead_id(name.as_str()));

    match word {
        SpiritWord::Kill => {
            let dmg = 18.0 * power;
            let _ = ent.hurt(host, "minecraft:magic", dmg, caster, caster);
            let kb = f64::from(0.85 + 0.35 * power);
            let _ = ent.push(host, [dir[0] * kb, 0.38, dir[2] * kb]);
            let _ = ent.sync_velocity(host);
        }
        SpiritWord::Heal => {
            if is_undead && !is_caster {
                // Purify undead mobs with radiant light!
                let _ = ent.hurt(host, "minecraft:magic", 16.0 * power, caster, caster);
                let _ = ent.set_remaining_fire_ticks(host, 80);
            } else {
                let amount = if is_caster { 6.0 * power } else { 14.0 * power };
                let _ = living.heal(host, amount);
                add_mob_effect(host, living, "minecraft:regeneration", 140, 1);
                add_mob_effect(host, living, "minecraft:absorption", 240, 0);
            }
        }
        SpiritWord::Thunder => {
            let pos = ent.position(host).unwrap_or([0.0, 64.0, 0.0]);
            let _ = level.strike_lightning(host, pos, false);
            let _ = ent.hurt(
                host,
                "minecraft:lightning_bolt",
                14.0 * power,
                caster,
                caster,
            );
            add_mob_effect(host, living, "minecraft:glowing", 120, 0);
        }
        SpiritWord::Fire => {
            let _ = ent.set_remaining_fire_ticks(host, (140.0 * power) as i32);
            let _ = ent.hurt(host, "minecraft:on_fire", 11.0 * power, caster, caster);
            let _ = ent.push(host, [dir[0] * 0.55, 0.26, dir[2] * 0.55]);
            let _ = ent.sync_velocity(host);
        }
        SpiritWord::Seal => {
            add_mob_effect(host, living, "minecraft:slowness", 90, 5);
            add_mob_effect(host, living, "minecraft:weakness", 90, 2);
            add_mob_effect(host, living, "minecraft:glowing", 90, 0);
            let _ = ent.push(host, [0.0, -0.45, 0.0]);
            let _ = ent.sync_velocity(host);
        }
        SpiritWord::Rise => {
            let lift = f64::from((1.05 * power).clamp(0.85, 2.2));
            let _ = ent.set_delta_movement(host, [dir[0] * 0.45, lift, dir[2] * 0.45]);
            let _ = ent.sync_velocity(host);
            add_mob_effect(host, living, "minecraft:levitation", 36, 2);
            add_mob_effect(host, living, "minecraft:glowing", 80, 0);
        }
    }
}

fn add_mob_effect(
    host: &mut dyn ServerHost,
    living: mod_api::LivingRef,
    id: &str,
    duration: i32,
    amplifier: i32,
) {
    if let Some(key) = host.effect_key(id) {
        let eff = ActiveEffect {
            id: key,
            duration,
            amplifier,
            ambient: false,
            visible: true,
            show_icon: true,
        };
        let _ = living.add_effect(host, &eff);
    }
}

fn find_ground_y(host: &dyn ServerHost, level: LevelRef, pos: [f64; 3]) -> [f64; 3] {
    let bx = pos[0].floor() as i32;
    let by = pos[1].floor() as i32;
    let bz = pos[2].floor() as i32;
    for dy in 0..=14 {
        let y = by - dy;
        if let Some(state) = level.block_state(host, [bx, y, bz])
            && let Some(id) = host.block_key_id(state.block())
            && !is_air_id(id)
        {
            return [pos[0], f64::from(y + 1), pos[2]];
        }
    }
    pos
}

fn apply_kill_terrain(
    host: &mut dyn ServerHost,
    level: LevelRef,
    caster: Option<EntityRef>,
    center: [f64; 3],
    radius: f64,
    mode: DestroyMode,
) {
    let r = radius.ceil() as i32;
    let r_sq = radius * radius;
    let cx = center[0].floor() as i32;
    let cy = center[1].floor() as i32;
    let cz = center[2].floor() as i32;

    let coarse_dirt = host.block_state_id("minecraft:coarse_dirt");
    let dirt = host.block_state_id("minecraft:dirt");
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;

    // Also reach slightly below the flying character so grass directly underneath withers!
    let min_dy = if mode == DestroyMode::Wither {
        -(r + 2)
    } else {
        -r
    };

    for dx in -r..=r {
        for dz in -r..=r {
            let horiz_sq = f64::from(dx * dx + dz * dz);
            if horiz_sq > r_sq + 0.5 {
                continue;
            }
            for dy in min_dy..=r {
                let p = [cx + dx, cy + dy, cz + dz];
                let Some(state) = level.block_state(host, p) else {
                    continue;
                };
                let Some(id) = host.block_key_id(state.block()).map(str::to_owned) else {
                    continue;
                };
                if is_air_id(&id) || is_protected_block(&id) {
                    continue;
                }
                match mode {
                    DestroyMode::Wither => {
                        if is_foliage_or_soft_plant(&id) {
                            let _ = level.destroy_block(host, p, false, None, caster, false);
                        } else if id == "minecraft:grass_block" || id == "minecraft:podzol" {
                            if let Some(st) = coarse_dirt {
                                let _ = level.set_block(host, p, st, flags);
                            }
                        } else if id == "minecraft:moss_block"
                            || id == "minecraft:mycelium"
                            || id == "minecraft:farmland"
                        {
                            if let Some(st) = dirt {
                                let _ = level.set_block(host, p, st, flags);
                            }
                        }
                    }
                    DestroyMode::Obliterate => {
                        let d3_sq = horiz_sq + f64::from(dy * dy);
                        if d3_sq <= r_sq {
                            let _ = level.destroy_block(host, p, false, None, caster, false);
                        }
                    }
                    DestroyMode::Safe => {}
                }
            }
        }
    }
}

fn apply_fire_terrain(host: &mut dyn ServerHost, level: LevelRef, center: [f64; 3], radius: f64) {
    let Some(fire_state) = host.block_state_id("minecraft:fire") else {
        return;
    };
    let r = radius.ceil() as i32;
    let cx = center[0].floor() as i32;
    let cy = center[1].floor() as i32;
    let cz = center[2].floor() as i32;
    let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
    let mut placed = 0;

    for dx in -r..=r {
        for dz in -r..=r {
            if (dx + dz).abs() % 2 != 0 || placed >= 4 {
                continue;
            }
            for dy in (-r - 2)..=1 {
                let p = [cx + dx, cy + dy, cz + dz];
                let below = [cx + dx, cy + dy - 1, cz + dz];
                let is_p_air = level
                    .block_state(host, p)
                    .and_then(|s| host.block_key_id(s.block()))
                    .is_some_and(is_air_id);
                let is_below_solid = level
                    .block_state(host, below)
                    .and_then(|s| host.block_key_id(s.block()))
                    .is_some_and(|id| {
                        !is_air_id(id) && !is_liquid_id(id) && !is_foliage_or_soft_plant(id)
                    });
                if is_p_air && is_below_solid {
                    if level.set_block(host, p, fire_state, flags).is_ok() {
                        placed += 1;
                    }
                    break;
                }
            }
        }
    }
}

fn is_air_id(id: &str) -> bool {
    matches!(
        id,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

fn is_liquid_id(id: &str) -> bool {
    matches!(id, "minecraft:water" | "minecraft:lava")
}

fn is_protected_block(id: &str) -> bool {
    id.contains("bedrock")
        || id.contains("obsidian")
        || id.contains("command_block")
        || id.contains("barrier")
        || id.contains("end_portal")
        || id.contains("chest")
        || id.contains("shulker_box")
        || id.contains("spawner")
        || id.contains("beacon")
        || id.contains("projector")
        || is_liquid_id(id)
}

fn is_foliage_or_soft_plant(id: &str) -> bool {
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    name.contains("grass") && name != "grass_block"
        || name.contains("fern")
        || name.contains("leaves")
        || name.contains("flower")
        || name.contains("tulip")
        || name.contains("poppy")
        || name.contains("dandelion")
        || name.contains("orchid")
        || name.contains("allium")
        || name.contains("bluet")
        || name.contains("daisy")
        || name.contains("cornflower")
        || name.contains("lily")
        || name.contains("rose")
        || name.contains("sunflower")
        || name.contains("lilac")
        || name.contains("peony")
        || name.contains("bush")
        || name.contains("vine")
        || name.contains("sapling")
        || name.contains("mushroom")
        || name.contains("bamboo")
        || name.contains("sugar_cane")
        || name.contains("wheat")
        || name.contains("carrots")
        || name.contains("potatoes")
        || name.contains("beetroots")
        || name.contains("snow") && name != "snow_block"
        || name.contains("azalea")
        || name.contains("petals")
        || name.contains("moss_carpet")
        || name.contains("dead_bush")
        || name.contains("seagrass")
        || name.contains("kelp")
}

fn is_undead_id(id: &str) -> bool {
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    name.contains("zombie")
        || name.contains("skeleton")
        || name.contains("wither")
        || name.contains("phantom")
        || name.contains("drowned")
        || name.contains("husk")
        || name.contains("stray")
        || name.contains("zoglin")
        || name.contains("bogged")
        || name.contains("zombified")
}

pub fn lerp_rgb(a: u32, b: u32, t: f32) -> u32 {
    let k = t.clamp(0.0, 1.0);
    let r = (((a >> 16) & 0xFF) as f32 * (1.0 - k) + ((b >> 16) & 0xFF) as f32 * k)
        .round()
        .clamp(0.0, 255.0) as u32;
    let g = (((a >> 8) & 0xFF) as f32 * (1.0 - k) + ((b >> 8) & 0xFF) as f32 * k)
        .round()
        .clamp(0.0, 255.0) as u32;
    let bl = ((a & 0xFF) as f32 * (1.0 - k) + (b & 0xFF) as f32 * k)
        .round()
        .clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | bl
}
