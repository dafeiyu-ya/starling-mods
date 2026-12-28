//! Glowing night-sky subtitle & LRC synchronized lyric engine (`v0.5.0`):
//! Priority order:
//! 1. In-UI `custom_text` typed directly by the player (supports multi-line rotation via `|` or `｜`)
//! 2. Matching `.lrc` timestamped lyrics or `.txt` captions in `Starling/puzzles/` or `music/`
//! 3. Clean empty track (no forced hardcoded text when player leaves it blank!)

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
    /// True when built from multi-line custom text that should loop smoothly during long showcases.
    loop_duration: Option<f32>,
}

impl SubtitleTrack {
    /// Load subtitle cues from explicit `custom_text` first, then matching `.lrc`/`.txt` files.
    /// Returns an empty track (no forced hardcoded text) when neither is set.
    pub fn load(config_dir: &Path, custom_text: &str, image_name: &str, music_key: &str) -> Self {
        let custom = parse_custom_text(custom_text);
        if !custom.cues.is_empty() {
            return custom;
        }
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
        Self::default()
    }

    pub fn from_custom_text(custom_text: &str) -> Self {
        parse_custom_text(custom_text)
    }

    /// Return the active `(line, fade_alpha)` at `elapsed` seconds.
    pub fn active_at(&self, elapsed: f32) -> Option<(&str, f32)> {
        if self.cues.is_empty() {
            return None;
        }
        let t = match self.loop_duration {
            Some(period) if period > 0.1 && elapsed >= 0.4 => 0.4 + ((elapsed - 0.4) % period),
            _ => elapsed,
        };
        let cue = self
            .cues
            .iter()
            .rev()
            .find(|c| t >= c.start_sec && t <= c.end_sec)?;
        let fade_in = ((t - cue.start_sec) / 0.45).clamp(0.0, 1.0);
        let fade_out = ((cue.end_sec - t) / 0.45).clamp(0.0, 1.0);
        let alpha = fade_in.min(fade_out);
        (alpha > 0.02).then_some((cue.text.as_str(), alpha))
    }
}

fn parse_custom_text(raw: &str) -> SubtitleTrack {
    let lines: Vec<String> = raw
        .split(['|', '｜', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    if lines.is_empty() {
        return SubtitleTrack::default();
    }
    if lines.len() == 1 {
        return SubtitleTrack {
            cues: vec![SubtitleCue {
                start_sec: 0.4,
                end_sec: 86_400.0,
                text: lines[0].clone(),
            }],
            loop_duration: None,
        };
    }
    let mut cues = Vec::with_capacity(lines.len());
    let mut t = 0.4_f32;
    for text in lines {
        let dur = 4.2_f32;
        cues.push(SubtitleCue {
            start_sec: t,
            end_sec: t + dur,
            text,
        });
        t += dur + 0.3;
    }
    SubtitleTrack {
        cues,
        loop_duration: Some((t - 0.4).max(1.0)),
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
    SubtitleTrack {
        cues,
        loop_duration: None,
    }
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
    if lines.is_empty() {
        return SubtitleTrack::default();
    }
    if lines.len() == 1 {
        return SubtitleTrack {
            cues: vec![SubtitleCue {
                start_sec: 0.5,
                end_sec: 86_400.0,
                text: lines[0].clone(),
            }],
            loop_duration: None,
        };
    }
    let mut cues = Vec::with_capacity(lines.len());
    let mut t = 0.6_f32;
    for text in lines {
        let dur = 4.0_f32;
        cues.push(SubtitleCue {
            start_sec: t,
            end_sec: t + dur,
            text,
        });
        t += dur + 0.35;
    }
    SubtitleTrack {
        cues,
        loop_duration: Some((t - 0.6).max(1.0)),
    }
}
