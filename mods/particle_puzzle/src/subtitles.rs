//! Glowing night-sky subtitle & LRC synchronized lyric engine.
//! Supports:
//! - Standard `.lrc` timestamped lyric files (`[mm:ss.xx] Line text`, multiple tags per line)
//! - Plain `.txt` line-by-line captions (auto-paced every 3.6 seconds)
//! - Built-in poetic fallback caption when subtitles are enabled and no custom file is present.

use crate::config::{music_directories, puzzle_directories};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct SubtitleCue {
    pub start_sec: f32,
    pub end_sec: f32,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct SubtitleTrack {
    cues: Vec<SubtitleCue>,
}

impl SubtitleTrack {
    /// Load matching `.lrc` or `.txt` for `(image_name, music_key)`, falling back to `lyrics.lrc` /
    /// `subtitles.txt` or a poetic default caption.
    pub fn load(config_dir: &Path, image_name: &str, music_key: &str) -> Self {
        if let Some(path) = find_subtitle_file(config_dir, image_name, music_key)
            && let Ok(content) = std::fs::read_to_string(&path)
        {
            let parsed = if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lrc"))
            {
                parse_lrc(&content)
            } else {
                parse_plain_txt(&content)
            };
            if !parsed.cues.is_empty() {
                return parsed;
            }
        }
        // Built-in starry caption so players immediately see the glowing sky text feature.
        Self {
            cues: vec![
                SubtitleCue {
                    start_sec: 0.6,
                    end_sec: 7.5,
                    text: "“星光升空，碎片正为你汇聚”".to_owned(),
                },
                SubtitleCue {
                    start_sec: 8.0,
                    end_sec: 16.5,
                    text: "“每一块微光，终将拼成完整画卷”".to_owned(),
                },
                SubtitleCue {
                    start_sec: 17.0,
                    end_sec: 120.0,
                    text: "“愿这一片夜空，为你常亮”".to_owned(),
                },
            ],
        }
    }

    /// Return the active `(line, fade_alpha)` at `elapsed` seconds.
    pub fn active_at(&self, elapsed: f32) -> Option<(&str, f32)> {
        let cue = self
            .cues
            .iter()
            .rev()
            .find(|c| elapsed >= c.start_sec && elapsed <= c.end_sec)?;
        let fade_in = ((elapsed - cue.start_sec) / 0.45).clamp(0.0, 1.0);
        let fade_out = ((cue.end_sec - elapsed) / 0.45).clamp(0.0, 1.0);
        let alpha = fade_in.min(fade_out);
        (alpha > 0.02).then_some((cue.text.as_str(), alpha))
    }
}

fn find_subtitle_file(config_dir: &Path, image_name: &str, music_key: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    let img_stem = Path::new(image_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty());
    let music_stem = music_key
        .strip_prefix("file:")
        .and_then(|f| Path::new(f).file_stem())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty());

    for dir in puzzle_directories(config_dir) {
        if let Some(stem) = img_stem {
            candidates.push(dir.join(format!("{stem}.lrc")));
            candidates.push(dir.join(format!("{stem}.txt")));
        }
    }
    for dir in music_directories(config_dir) {
        if let Some(stem) = music_stem {
            candidates.push(dir.join(format!("{stem}.lrc")));
            candidates.push(dir.join(format!("{stem}.txt")));
        }
    }
    for dir in puzzle_directories(config_dir) {
        candidates.push(dir.join("lyrics.lrc"));
        candidates.push(dir.join("subtitles.txt"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn parse_lrc(content: &str) -> SubtitleTrack {
    let mut stamped: Vec<(f32, String)> = Vec::new();
    for raw_line in content.lines() {
        let mut rest = raw_line.trim();
        let mut times = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(secs) = parse_lrc_timestamp(tag) {
                times.push(secs);
            }
            rest = rest[close + 1..].trim();
        }
        if !times.is_empty() && !rest.is_empty() {
            for t in times {
                stamped.push((t, rest.to_owned()));
            }
        }
    }
    stamped.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cues = Vec::with_capacity(stamped.len());
    for i in 0..stamped.len() {
        let start_sec = stamped[i].0;
        let end_sec = stamped
            .get(i + 1)
            .map(|next| (next.0 - 0.1).max(start_sec + 1.2))
            .unwrap_or(start_sec + 8.0);
        cues.push(SubtitleCue {
            start_sec,
            end_sec,
            text: stamped[i].1.clone(),
        });
    }
    SubtitleTrack { cues }
}

fn parse_lrc_timestamp(tag: &str) -> Option<f32> {
    let (min_s, sec_s) = tag.split_once(':')?;
    let mins: f32 = min_s.trim().parse().ok()?;
    let secs: f32 = sec_s.trim().parse().ok()?;
    if mins.is_finite() && secs.is_finite() && mins >= 0.0 && secs >= 0.0 {
        Some(mins * 60.0 + secs)
    } else {
        None
    }
}

fn parse_plain_txt(content: &str) -> SubtitleTrack {
    let lines: Vec<String> = content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    let mut cues = Vec::with_capacity(lines.len());
    let mut t = 0.8_f32;
    for (idx, text) in lines.into_iter().enumerate() {
        let dur = 3.8_f32;
        let end = if idx == cues.capacity().saturating_sub(1) {
            t + 25.0
        } else {
            t + dur
        };
        cues.push(SubtitleCue {
            start_sec: t,
            end_sec: end,
            text,
        });
        t += dur + 0.35;
    }
    SubtitleTrack { cues }
}
