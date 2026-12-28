//! Settings, brush presets, and JSON 3D artwork blueprint storage for Sky Painter (`v0.1.0`).

use crate::canvas::Stroke;
use crate::words::{DestroyMode, PowerTier, SpiritWord, WordScale};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrushStyle {
    #[default]
    Ribbon,
    Stardust,
    StarChain,
    Aurora,
}

impl BrushStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Ribbon => Self::Stardust,
            Self::Stardust => Self::StarChain,
            Self::StarChain => Self::Aurora,
            Self::Aurora => Self::Ribbon,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ribbon => "流光丝带",
            Self::Stardust => "星尘光珠",
            Self::StarChain => "四角星芒",
            Self::Aurora => "极光星河",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrushColor {
    #[default]
    Rainbow,
    Gold,
    Sakura,
    Cyan,
    Violet,
    Emerald,
    Crimson,
    IceWhite,
}

impl BrushColor {
    pub fn next(self) -> Self {
        match self {
            Self::Rainbow => Self::Gold,
            Self::Gold => Self::Sakura,
            Self::Sakura => Self::Cyan,
            Self::Cyan => Self::Violet,
            Self::Violet => Self::Emerald,
            Self::Emerald => Self::Crimson,
            Self::Crimson => Self::IceWhite,
            Self::IceWhite => Self::Rainbow,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rainbow => "七彩流光",
            Self::Gold => "星辰金",
            Self::Sakura => "粉樱桃",
            Self::Cyan => "极光蓝",
            Self::Violet => "星云紫",
            Self::Emerald => "翡翠绿",
            Self::Crimson => "烈焰红",
            Self::IceWhite => "月光白",
        }
    }

    pub fn preview_argb(self) -> u32 {
        match self {
            Self::Rainbow => 0xFF7A_ECFF,
            Self::Gold => 0xFFFF_D86B,
            Self::Sakura => 0xFFFF_8EC8,
            Self::Cyan => 0xFF66_F0FF,
            Self::Violet => 0xFFB8_84FF,
            Self::Emerald => 0xFF72_FFAA,
            Self::Crimson => 0xFFFF_6472,
            Self::IceWhite => 0xFFF2_F8FF,
        }
    }

    pub fn rgb_at(self, stroke_t: f32, anim_time: f32) -> u32 {
        match self {
            Self::Rainbow => hsv_to_rgb(
                (stroke_t * 0.85 - anim_time * 0.14).rem_euclid(1.0),
                0.72,
                1.0,
            ),
            Self::Gold => 0xFF_DC72,
            Self::Sakura => 0xFF_8AC8,
            Self::Cyan => 0x62_EEFF,
            Self::Violet => 0xB8_84FF,
            Self::Emerald => 0x6E_FFA8,
            Self::Crimson => 0xFF_5C6E,
            Self::IceWhite => 0xEE_F7FF,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SymmetryMode {
    #[default]
    Free,
    MirrorLR,
    Mandala6,
}

impl SymmetryMode {
    pub fn next(self) -> Self {
        match self {
            Self::Free => Self::MirrorLR,
            Self::MirrorLR => Self::Mandala6,
            Self::Mandala6 => Self::Free,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Free => "自由绘制",
            Self::MirrorLR => "左右镜像",
            Self::Mandala6 => "六芒星阵",
        }
    }

    pub fn count(self) -> usize {
        match self {
            Self::Free => 1,
            Self::MirrorLR => 2,
            Self::Mandala6 => 6,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrushWidth {
    Fine,
    #[default]
    Medium,
    Bold,
}

impl BrushWidth {
    pub fn next(self) -> Self {
        match self {
            Self::Fine => Self::Medium,
            Self::Medium => Self::Bold,
            Self::Bold => Self::Fine,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fine => "纤细",
            Self::Medium => "适中",
            Self::Bold => "大气",
        }
    }

    pub fn half_width(self) -> f32 {
        match self {
            Self::Fine => 0.085,
            Self::Medium => 0.145,
            Self::Bold => 0.245,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrushDistance {
    Near,
    #[default]
    Mid,
    Far,
}

impl BrushDistance {
    pub fn next(self) -> Self {
        match self {
            Self::Near => Self::Mid,
            Self::Mid => Self::Far,
            Self::Far => Self::Near,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Near => "近手 3.5格",
            Self::Mid => "适中 5.5格",
            Self::Far => "远空 9.5格",
        }
    }

    pub fn blocks(self) -> f32 {
        match self {
            Self::Near => 3.5,
            Self::Mid => 5.5,
            Self::Far => 9.5,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PainterSettings {
    pub style: BrushStyle,
    pub color: BrushColor,
    pub symmetry: SymmetryMode,
    pub width: BrushWidth,
    pub distance: BrushDistance,
    pub word: SpiritWord,
    pub destroy_mode: DestroyMode,
    pub power: PowerTier,
    pub word_scale: WordScale,
}

impl PainterSettings {
    fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join("sky_painter").join("settings.json")
    }

    pub fn load(config_dir: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(Self::file_path(config_dir)) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let path = Self::file_path(config_dir);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(&path, json);
        }
    }
}

pub fn blueprint_directories(config_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "android")]
    {
        for shared in [
            "/sdcard/Starling/skypaint",
            "/storage/emulated/0/Starling/skypaint",
        ] {
            let p = PathBuf::from(shared);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    if let Some(game_dir) = config_dir.parent() {
        let p = game_dir.join("skypaint");
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    let fallback = config_dir.join("sky_painter").join("blueprints");
    if !dirs.contains(&fallback) {
        dirs.push(fallback);
    }
    dirs
}

pub fn primary_blueprint_dir(config_dir: &Path) -> PathBuf {
    let dirs = blueprint_directories(config_dir);
    for dir in &dirs {
        if std::fs::create_dir_all(dir).is_ok() {
            return dir.clone();
        }
    }
    dirs.into_iter()
        .next()
        .unwrap_or_else(|| config_dir.join("sky_painter"))
}

pub fn scan_blueprints(config_dir: &Path) -> Vec<String> {
    let _ = primary_blueprint_dir(config_dir);
    let mut names = BTreeSet::new();
    for dir in blueprint_directories(config_dir) {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in read.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
            {
                names.insert(stem.to_owned());
            }
        }
    }
    names.into_iter().collect()
}

/// Relative-space 3D artwork blueprint (can be placed right in front of the player in any world!).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedStroke {
    pub style: BrushStyle,
    pub color: BrushColor,
    pub half_width: f32,
    /// Local `(right, up, forward)` coordinates relative to the artwork centroid.
    pub local_points: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedArtwork {
    pub name: String,
    pub strokes: Vec<SavedStroke>,
}

pub fn save_artwork(
    config_dir: &Path,
    name: &str,
    strokes: &[Stroke],
    right_axis: [f32; 3],
    up_axis: [f32; 3],
    forward_axis: [f32; 3],
) -> Result<PathBuf, String> {
    if strokes.is_empty() {
        return Err("当前画布为空，先在空中画几笔再保存吧".to_owned());
    }
    let mut sum = [0.0_f64; 3];
    let mut count = 0usize;
    for s in strokes {
        for p in &s.points {
            sum[0] += p[0];
            sum[1] += p[1];
            sum[2] += p[2];
            count += 1;
        }
    }
    if count == 0 {
        return Err("画布没有可保存的轨迹点".to_owned());
    }
    let center = [
        sum[0] / count as f64,
        sum[1] / count as f64,
        sum[2] / count as f64,
    ];
    let saved_strokes: Vec<SavedStroke> = strokes
        .iter()
        .filter(|s| s.points.len() >= 2)
        .map(|s| {
            let local_points = s
                .points
                .iter()
                .map(|p| {
                    let dx = (p[0] - center[0]) as f32;
                    let dy = (p[1] - center[1]) as f32;
                    let dz = (p[2] - center[2]) as f32;
                    [
                        dx * right_axis[0] + dy * right_axis[1] + dz * right_axis[2],
                        dx * up_axis[0] + dy * up_axis[1] + dz * up_axis[2],
                        dx * forward_axis[0] + dy * forward_axis[1] + dz * forward_axis[2],
                    ]
                })
                .collect();
            SavedStroke {
                style: s.style,
                color: s.color,
                half_width: s.half_width,
                local_points,
            }
        })
        .collect();

    let safe_name: String = name
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let final_name = if safe_name.trim().is_empty() {
        "starlight_art".to_owned()
    } else {
        safe_name.trim().to_owned()
    };
    let artwork = SavedArtwork {
        name: final_name.clone(),
        strokes: saved_strokes,
    };
    let dir = primary_blueprint_dir(config_dir);
    let path = dir.join(format!("{final_name}.json"));
    let json = serde_json::to_string_pretty(&artwork).map_err(|e| format!("序列化失败：{e}"))?;
    std::fs::write(&path, json).map_err(|e| format!("写入文件失败：{e}"))?;
    Ok(path)
}

pub fn load_artwork(config_dir: &Path, name: &str) -> Result<SavedArtwork, String> {
    let fname = if name.ends_with(".json") {
        name.to_owned()
    } else {
        format!("{name}.json")
    };
    for dir in blueprint_directories(config_dir) {
        let p = dir.join(&fname);
        if p.is_file() {
            let raw = std::fs::read_to_string(&p).map_err(|e| format!("读取作品失败：{e}"))?;
            return serde_json::from_str(&raw).map_err(|e| format!("作品文件格式无效：{e}"));
        }
    }
    Err(format!("找不到作品：{name}"))
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - ((h6 % 2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match h6 as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let r8 = ((r + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let g8 = ((g + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    let b8 = ((b + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (r8 << 16) | (g8 << 8) | b8
}
