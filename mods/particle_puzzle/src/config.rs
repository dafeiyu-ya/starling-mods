//! Per-projector persistent configuration, image & custom music folder discovery (`v0.3.0`).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const BUILTIN_IMAGE: &str = "";
pub const MUSIC_NONE: &str = "none";
pub const DEFAULT_MUSIC: &str = "disc:minecraft:music_disc.otherside";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FacingMode {
    #[default]
    AutoPlayer,
    North,
    South,
    East,
    West,
}

impl FacingMode {
    pub fn next(self) -> Self {
        match self {
            Self::AutoPlayer => Self::North,
            Self::North => Self::East,
            Self::East => Self::South,
            Self::South => Self::West,
            Self::West => Self::AutoPlayer,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AutoPlayer => "面向玩家",
            Self::North => "朝北 (-Z)",
            Self::South => "朝南 (+Z)",
            Self::East => "朝东 (+X)",
            Self::West => "朝西 (-X)",
        }
    }

    pub fn basis(self, fallback_yaw_deg: f32) -> ([f32; 2], [f32; 2]) {
        let yaw_rad = match self {
            Self::AutoPlayer => fallback_yaw_deg.to_radians(),
            Self::South => 0.0_f32,
            Self::West => 90.0_f32.to_radians(),
            Self::North => 180.0_f32.to_radians(),
            Self::East => 270.0_f32.to_radians(),
        };
        let fwd_x = -yaw_rad.sin();
        let fwd_z = yaw_rad.cos();
        let right_x = -fwd_z;
        let right_z = fwd_x;
        ([right_x, right_z], [fwd_x, fwd_z])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TiltPreset {
    Vertical,
    #[default]
    Slight,
    Medium,
}

impl TiltPreset {
    pub fn next(self) -> Self {
        match self {
            Self::Vertical => Self::Slight,
            Self::Slight => Self::Medium,
            Self::Medium => Self::Vertical,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Vertical => "垂直 0°",
            Self::Slight => "微俯倾 15°",
            Self::Medium => "俯倾 30°",
        }
    }

    pub fn radians(self) -> f32 {
        match self {
            Self::Vertical => 0.0,
            Self::Slight => 15.0_f32.to_radians(),
            Self::Medium => 30.0_f32.to_radians(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubtitleStyle {
    #[default]
    Starlight,
    Sakura,
    Aurora,
    ClassicGold,
}

impl SubtitleStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Starlight => Self::Sakura,
            Self::Sakura => Self::Aurora,
            Self::Aurora => Self::ClassicGold,
            Self::ClassicGold => Self::Starlight,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Starlight => "金紫星光",
            Self::Sakura => "粉樱浪漫",
            Self::Aurora => "冰蓝极光",
            Self::ClassicGold => "暖金复古",
        }
    }

    /// Returns `(text_rgb, outline_rgb)` in `0x00RRGGBB`.
    pub fn colors(self) -> (u32, u32) {
        match self {
            Self::Starlight => (0xFF_F9E2, 0x5A_3A9E),
            Self::Sakura => (0xFF_EBF4, 0xB8_3878),
            Self::Aurora => (0xE4_FBFF, 0x1C_6E9C),
            Self::ClassicGold => (0xFF_E48A, 0x7A_4410),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinaleStyle {
    #[default]
    Stardust,
    FireworkCurtain,
}

impl FinaleStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Stardust => Self::FireworkCurtain,
            Self::FireworkCurtain => Self::Stardust,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Stardust => "星尘消散",
            Self::FireworkCurtain => "烟花谢幕",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaunchStyle {
    #[default]
    Firework,
    Beam,
}

impl LaunchStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Firework => Self::Beam,
            Self::Beam => Self::Firework,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Firework => "烟花绽放",
            Self::Beam => "星盘光束",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrightnessPreset {
    Soft,
    #[default]
    Balanced,
    Bright,
}

impl BrightnessPreset {
    pub fn next(self) -> Self {
        match self {
            Self::Soft => Self::Balanced,
            Self::Balanced => Self::Bright,
            Self::Bright => Self::Soft,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Soft => "柔和(防过曝)",
            Self::Balanced => "光影适中",
            Self::Bright => "夜空明亮",
        }
    }

    /// Linear exposure-compensation gain written into vertexColor.rgb when a shader pack is active.
    pub fn shader_pack_rgb_u8(self) -> u8 {
        match self {
            Self::Soft => 46,     // ~0.18 linear (strong night auto-exposure shaders)
            Self::Balanced => 77, // ~0.30 linear (balanced Photon/BSL/Complementary)
            Self::Bright => 128,  // ~0.50 linear (daytime or dark shaders)
        }
    }

    /// Faithful sRGB vertexColor.rgb gain when NO shader pack is active.
    pub fn vanilla_rgb_u8(self) -> u8 {
        match self {
            Self::Soft => 205,
            Self::Balanced => 242,
            Self::Bright => 255,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShaderProfile {
    Standard,
    #[default]
    Vivid,
    Bloom,
}

impl ShaderProfile {
    pub fn next(self) -> Self {
        match self {
            Self::Standard => Self::Vivid,
            Self::Vivid => Self::Bloom,
            Self::Bloom => Self::Standard,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "原版标准",
            Self::Vivid => "光影清透",
            Self::Bloom => "夜空柔光",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayMode {
    #[default]
    Single,
    Slideshow,
}

impl PlayMode {
    pub fn next(self) -> Self {
        match self {
            Self::Single => Self::Slideshow,
            Self::Slideshow => Self::Single,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "单张图片",
            Self::Slideshow => "相册连播",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DurationPreset {
    Fast,
    #[default]
    Standard,
    Cinematic,
}

impl DurationPreset {
    pub fn next(self) -> Self {
        match self {
            Self::Fast => Self::Standard,
            Self::Standard => Self::Cinematic,
            Self::Cinematic => Self::Fast,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => "紧凑 (15秒)",
            Self::Standard => "标准 (24秒)",
            Self::Cinematic => "电影 (34秒)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Fast => "紧凑",
            Self::Standard => "标准",
            Self::Cinematic => "电影",
        }
    }

    pub fn assembly_seconds(self) -> f32 {
        match self {
            Self::Fast => 15.0,
            Self::Standard => 24.0,
            Self::Cinematic => 34.0,
        }
    }
}

pub const GRID_PRESETS: &[(u8, u8)] = &[
    (2, 2),
    (3, 2),
    (3, 3),
    (4, 3),
    (4, 4),
    (5, 3),
    (5, 4),
    (6, 4),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectorConfig {
    pub image_name: String,
    pub cols: u8,
    pub rows: u8,
    pub width_blocks: f32,
    pub height_offset: f32,
    pub forward_offset: f32,
    pub facing: FacingMode,
    pub tilt: TiltPreset,
    pub launch_style: LaunchStyle,
    pub brightness: BrightnessPreset,
    pub subtitle_style: SubtitleStyle,
    pub finale_style: FinaleStyle,
    pub custom_text: String,
    pub shader_profile: ShaderProfile,
    pub play_mode: PlayMode,
    pub duration: DurationPreset,
    pub fireworks: bool,
    pub auto_dissolve: bool,
    pub glow_border: bool,
    pub seamless_finish: bool,
    pub subtitles: bool,
    pub music_key: String,
    /// Music volume percentage (`0`, `50`, `80`, or `100`).
    pub music_volume: u8,
    pub sound_effects: bool,
    /// Whether to post routine show status tips into the chat bar (default `false` for clean zero-hitch viewing!).
    pub show_chat_tips: bool,
    /// Dominant theme RGB (`0x00RRGGBB`) extracted from the selected image for the projector's ambient glow!
    pub theme_rgb: u32,
}

impl Default for ProjectorConfig {
    fn default() -> Self {
        Self {
            image_name: String::new(),
            cols: 4,
            rows: 3,
            width_blocks: 18.0,
            height_offset: 18.0,
            forward_offset: 14.0,
            facing: FacingMode::AutoPlayer,
            tilt: TiltPreset::Slight,
            launch_style: LaunchStyle::Firework,
            brightness: BrightnessPreset::Balanced,
            subtitle_style: SubtitleStyle::Starlight,
            finale_style: FinaleStyle::Stardust,
            custom_text: String::new(),
            shader_profile: ShaderProfile::Vivid,
            play_mode: PlayMode::Single,
            duration: DurationPreset::Standard,
            fireworks: true,
            auto_dissolve: false,
            glow_border: true,
            seamless_finish: true,
            subtitles: true,
            music_key: DEFAULT_MUSIC.to_owned(),
            music_volume: 80,
            sound_effects: true,
            show_chat_tips: false,
            theme_rgb: 0xB8_8CFF,
        }
    }
}

impl ProjectorConfig {
    #[allow(dead_code)]
    pub fn cycle_grid(&mut self) {
        let cur = (self.cols, self.rows);
        let idx = GRID_PRESETS
            .iter()
            .position(|&p| p == cur)
            .map_or(0, |i| (i + 1) % GRID_PRESETS.len());
        let (c, r) = GRID_PRESETS[idx];
        self.cols = c;
        self.rows = r;
    }

    #[allow(dead_code)]
    pub fn grid_label(&self) -> String {
        format!(
            "{}×{} ({}块)",
            self.cols,
            self.rows,
            u16::from(self.cols) * u16::from(self.rows)
        )
    }

    pub fn cycle_music_volume(&mut self) {
        self.music_volume = match self.music_volume {
            0 => 50,
            1..=55 => 80,
            56..=85 => 100,
            _ => 0,
        };
    }

    pub fn volume_label(&self) -> String {
        if self.music_volume == 0 {
            "静音".to_owned()
        } else {
            format!("{}%", self.music_volume)
        }
    }

    #[allow(dead_code)]
    pub fn adjust_width(&mut self, delta: f32) {
        self.width_blocks = (self.width_blocks + delta).clamp(6.0, 48.0);
    }

    #[allow(dead_code)]
    pub fn adjust_height(&mut self, delta: f32) {
        self.height_offset = (self.height_offset + delta).clamp(4.0, 60.0);
    }

    #[allow(dead_code)]
    pub fn adjust_distance(&mut self, delta: f32) {
        self.forward_offset = (self.forward_offset + delta).clamp(0.0, 40.0);
    }
}

#[derive(Clone, Debug)]
pub struct ImageEntry {
    pub key: String,
    pub display: String,
    pub path: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct MusicEntry {
    pub key: String,
    pub display: String,
}

pub fn projector_key(dimension: &str, pos: [i32; 3]) -> String {
    format!("{dimension}@{},{},{}", pos[0], pos[1], pos[2])
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectorStore {
    pub entries: BTreeMap<String, ProjectorConfig>,
    /// Projector bound to the player's Starlight Show Wand (`(dimension, pos)`).
    pub bound_projector: Option<(String, [i32; 3])>,
}

impl ProjectorStore {
    fn store_file(config_dir: &Path) -> PathBuf {
        config_dir.join("particle_puzzle").join("projectors.json")
    }

    pub fn load(config_dir: &Path) -> Self {
        let path = Self::store_file(config_dir);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let path = Self::store_file(config_dir);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(&path, json);
        }
    }

    pub fn get(&self, dimension: &str, pos: [i32; 3]) -> ProjectorConfig {
        self.entries
            .get(&projector_key(dimension, pos))
            .cloned()
            .unwrap_or_default()
    }

    pub fn set(&mut self, dimension: &str, pos: [i32; 3], cfg: ProjectorConfig, config_dir: &Path) {
        self.entries.insert(projector_key(dimension, pos), cfg);
        self.save(config_dir);
    }

    pub fn remove(&mut self, dimension: &str, pos: [i32; 3], config_dir: &Path) -> bool {
        let removed = self
            .entries
            .remove(&projector_key(dimension, pos))
            .is_some();
        let unbound = if self
            .bound_projector
            .as_ref()
            .is_some_and(|(d, p)| d == dimension && *p == pos)
        {
            self.bound_projector = None;
            true
        } else {
            false
        };
        if removed || unbound {
            self.save(config_dir);
        }
        removed || unbound
    }

    pub fn set_bound(&mut self, dimension: &str, pos: [i32; 3], config_dir: &Path) {
        self.bound_projector = Some((dimension.to_owned(), pos));
        self.save(config_dir);
    }

    pub fn projectors_with_theme_in(&self, dimension: &str) -> Vec<([i32; 3], u32)> {
        let prefix = format!("{dimension}@");
        let mut out = Vec::new();
        for (key, cfg) in &self.entries {
            let Some(rest) = key.strip_prefix(&prefix) else {
                continue;
            };
            let parts: Vec<i32> = rest.split(',').filter_map(|s| s.parse().ok()).collect();
            if parts.len() == 3 {
                out.push(([parts[0], parts[1], parts[2]], cfg.theme_rgb));
            }
        }
        out
    }

    #[allow(dead_code)]
    pub fn first_in(&self, dimension: &str) -> Option<[i32; 3]> {
        self.projectors_with_theme_in(dimension)
            .first()
            .map(|(p, _)| *p)
    }
}

pub fn puzzle_directories(config_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    #[cfg(target_os = "android")]
    {
        for shared in [
            "/sdcard/Starling/puzzles",
            "/storage/emulated/0/Starling/puzzles",
        ] {
            let p = PathBuf::from(shared);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    if let Some(game_dir) = config_dir.parent() {
        let p = game_dir.join("puzzles");
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    let fallback = config_dir.join("particle_puzzle").join("puzzles");
    if !dirs.contains(&fallback) {
        dirs.push(fallback);
    }
    dirs
}

pub fn music_directories(config_dir: &Path) -> Vec<PathBuf> {
    puzzle_directories(config_dir)
        .into_iter()
        .map(|d| d.join("music"))
        .collect()
}

pub fn primary_puzzle_dir_hint(config_dir: &Path) -> String {
    let dirs = puzzle_directories(config_dir);
    if let Some(first) = dirs.first() {
        let _ = std::fs::create_dir_all(first);
        let _ = std::fs::create_dir_all(first.join("music"));
        let s = first.to_string_lossy();
        if let Some(idx) = s.find("Starling/") {
            return s[idx..].to_owned();
        }
        return s.into_owned();
    }
    "Starling/puzzles".to_owned()
}

fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            )
        })
}

fn is_supported_music(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ogg" | "wav"))
}

pub fn scan_images(config_dir: &Path) -> Vec<ImageEntry> {
    let mut out = vec![ImageEntry {
        key: BUILTIN_IMAGE.to_owned(),
        display: "内置示例：星空皇冠狐".to_owned(),
        path: None,
    }];
    let mut seen = BTreeSet::new();
    let dirs = puzzle_directories(config_dir);
    if let Some(first) = dirs.first() {
        let _ = std::fs::create_dir_all(first);
    }
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_supported_image(p))
            .collect();
        files.sort();
        for file in files {
            let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if seen.insert(name.to_owned()) {
                out.push(ImageEntry {
                    key: name.to_owned(),
                    display: name.to_owned(),
                    path: Some(file),
                });
            }
        }
    }
    out
}

pub fn scan_music(config_dir: &Path) -> Vec<MusicEntry> {
    let mut out = crate::audio::builtin_music_entries();
    let mut seen = BTreeSet::new();
    let dirs = music_directories(config_dir);
    if let Some(first) = dirs.first() {
        let _ = std::fs::create_dir_all(first);
    }
    for dir in dirs {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_supported_music(p))
            .collect();
        files.sort();
        for file in files {
            let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if seen.insert(name.to_owned()) {
                out.push(MusicEntry {
                    key: format!("file:{name}"),
                    display: format!("本地音乐：{name}"),
                });
            }
        }
    }
    out
}

pub fn resolve_image_path(config_dir: &Path, image_name: &str) -> Option<PathBuf> {
    if image_name.is_empty() {
        return None;
    }
    for dir in puzzle_directories(config_dir) {
        let candidate = dir.join(image_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn resolve_music_path(config_dir: &Path, file_name: &str) -> Option<PathBuf> {
    if file_name.is_empty() {
        return None;
    }
    for dir in music_directories(config_dir) {
        let candidate = dir.join(file_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
