//! Audio & custom music engine for Particle Puzzle Projector:
//! - Plays vanilla Minecraft music discs via `ClientHost::play_local_sound` (with graceful fade-out).
//! - Streams custom player `.ogg` (Ogg Vorbis via `symphonia`) and `.wav` (8/16-bit PCM) music
//!   files placed in `Starling/puzzles/music/` via `ClientHost::open_audio_stream`.
//! - Plays crisp synchronized show SFX (beam launch, amethyst piece snap chimes, fireworks, fanfare).

use crate::config::{MUSIC_NONE, MusicEntry, resolve_music_path};
use mod_api::{
    AudioStream, AudioStreamRef, ClientHost, SoundAttenuation, SoundEffects, SoundPlay, SoundRef,
    SoundSource, StreamSpec,
};
use std::fs::File;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Synchronized audio cue emitted by `animation.rs` and played safely outside `SHARED`.
#[derive(Clone, Copy, Debug)]
pub enum AudioCue {
    LaunchBeam([f64; 3]),
    PieceSnap { pos: [f64; 3], progress: f32 },
    FireworkLaunch([f64; 3]),
    FireworkBlast([f64; 3]),
    ShowComplete([f64; 3]),
    WandChime([f64; 3]),
}

/// Active music handle (vanilla disc `SoundRef` or custom `AudioStreamRef` with silky fade-out).
pub enum ActiveMusic {
    Vanilla(SoundRef),
    Stream {
        _handle: AudioStreamRef,
        fade_out: Arc<AtomicBool>,
    },
}

impl ActiveMusic {
    pub fn stop(self, host: &dyn ClientHost) {
        match self {
            Self::Vanilla(sound) => {
                // Smooth 1-second fade out when stopping vanilla music discs.
                if !sound.fade(host, 0.0, 20) {
                    let _ = sound.stop(host);
                }
            }
            Self::Stream { fade_out, .. } => {
                // Trigger silky 0.75s linear fade-out inside `PcmClipStream::read` (no click!).
                fade_out.store(true, Ordering::Relaxed);
            }
        }
    }
}

/// Start the selected music track (vanilla disc or local `.ogg`/`.wav` file) at `volume_percent`.
pub fn start_music(
    host: &dyn ClientHost,
    config_dir: &Path,
    music_key: &str,
    volume_percent: u8,
) -> Result<Option<ActiveMusic>, String> {
    if music_key.is_empty() || music_key == MUSIC_NONE || volume_percent == 0 {
        return Ok(None);
    }
    let gain = (f32::from(volume_percent.clamp(10, 100)) / 100.0).clamp(0.1, 1.0);
    if let Some(sound_id) = music_key.strip_prefix("disc:") {
        let mut play = SoundPlay::ui(sound_id);
        play.source = SoundSource::Records;
        play.volume = gain;
        play.attenuation = SoundAttenuation::None;
        play.relative = true;
        play.effects = SoundEffects::NONE;
        return Ok(host.play_local_sound(&play, 0).map(ActiveMusic::Vanilla));
    }
    if let Some(file_name) = music_key.strip_prefix("file:") {
        let Some(path) = resolve_music_path(config_dir, file_name) else {
            return Err(format!("找不到音乐文件：{file_name}"));
        };
        let (channels, sample_rate, mut pcm) = decode_audio_file(&path)?;
        if gain < 0.99 {
            for s in &mut pcm {
                *s = (f32::from(*s) * gain)
                    .round()
                    .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
            }
        }
        let fade_out = Arc::new(AtomicBool::new(false));
        let spec = StreamSpec::new(SoundSource::Music, channels, sample_rate);
        let stream = host
            .open_audio_stream(
                &spec,
                Box::new(PcmClipStream::new(
                    pcm,
                    usize::from(channels),
                    sample_rate,
                    true,
                    Arc::clone(&fade_out),
                )),
            )
            .map_err(|e| format!("无法打开音频流：{e:?}"))?;
        return Ok(Some(ActiveMusic::Stream {
            _handle: stream,
            fade_out,
        }));
    }
    Ok(None)
}

/// Play one show sound effect cue when `sound_effects` is enabled.
pub fn play_cue(host: &dyn ClientHost, cue: AudioCue) {
    match cue {
        AudioCue::LaunchBeam(pos) => {
            let mut beacon =
                SoundPlay::at("minecraft:block.beacon.activate", SoundSource::Blocks, pos);
            beacon.volume = 0.75;
            beacon.pitch = 1.25;
            beacon.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&beacon, 0);

            let mut launch = SoundPlay::at(
                "minecraft:entity.firework_rocket.launch",
                SoundSource::Ambient,
                pos,
            );
            launch.volume = 0.55;
            launch.pitch = 1.15;
            launch.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&launch, 2);
        }
        AudioCue::PieceSnap { pos, progress } => {
            let mut chime = SoundPlay::at(
                "minecraft:block.amethyst_block.chime",
                SoundSource::Blocks,
                pos,
            );
            chime.volume = 0.85;
            chime.pitch = (0.78 + progress.clamp(0.0, 1.0) * 0.70).clamp(0.5, 2.0);
            chime.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&chime, 0);
        }
        AudioCue::FireworkLaunch(pos) => {
            let mut s = SoundPlay::at(
                "minecraft:entity.firework_rocket.launch",
                SoundSource::Ambient,
                pos,
            );
            s.volume = 0.40;
            s.pitch = 1.05;
            s.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&s, 0);
        }
        AudioCue::FireworkBlast(pos) => {
            let mut blast = SoundPlay::at(
                "minecraft:entity.firework_rocket.large_blast",
                SoundSource::Ambient,
                pos,
            );
            blast.volume = 0.60;
            blast.pitch = 0.95;
            blast.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&blast, 0);

            let mut twinkle = SoundPlay::at(
                "minecraft:entity.firework_rocket.twinkle",
                SoundSource::Ambient,
                pos,
            );
            twinkle.volume = 0.45;
            twinkle.pitch = 1.1;
            twinkle.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&twinkle, 6);
        }
        AudioCue::ShowComplete(pos) => {
            let mut chime = SoundPlay::at(
                "minecraft:ui.toast.challenge_complete",
                SoundSource::Ui,
                pos,
            );
            chime.volume = 0.70;
            chime.pitch = 1.0;
            chime.attenuation = SoundAttenuation::None;
            chime.relative = true;
            let _ = host.play_local_sound(&chime, 0);
        }
        AudioCue::WandChime(pos) => {
            let mut chime = SoundPlay::at(
                "minecraft:block.amethyst_block.chime",
                SoundSource::Players,
                pos,
            );
            chime.volume = 0.85;
            chime.pitch = 1.45;
            chime.attenuation = SoundAttenuation::None;
            chime.relative = true;
            let _ = host.play_local_sound(&chime, 0);
        }
    }
}

/// Built-in vanilla music disc choices always available in the UI.
pub fn builtin_music_entries() -> Vec<MusicEntry> {
    vec![
        MusicEntry {
            key: MUSIC_NONE.to_owned(),
            display: "关闭背景音乐".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.otherside".to_owned(),
            display: "原版唱片：Otherside".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.creator".to_owned(),
            display: "原版唱片：Creator".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.pigstep".to_owned(),
            display: "原版唱片：Pigstep".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.cat".to_owned(),
            display: "原版唱片：Cat".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.mellohi".to_owned(),
            display: "原版唱片：Mellohi".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.wait".to_owned(),
            display: "原版唱片：Wait".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.mall".to_owned(),
            display: "原版唱片：Mall".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.precipice".to_owned(),
            display: "原版唱片：Precipice".to_owned(),
        },
    ]
}

struct PcmClipStream {
    samples: Vec<i16>,
    cursor: usize,
    channels: usize,
    looping: bool,
    played_frames: usize,
    fade_in_frames: usize,
    fade_out: Arc<AtomicBool>,
    fade_out_pos: Option<usize>,
    fade_out_frames: usize,
}

impl PcmClipStream {
    fn new(
        samples: Vec<i16>,
        channels: usize,
        sample_rate: u32,
        looping: bool,
        fade_out: Arc<AtomicBool>,
    ) -> Self {
        let sr = sample_rate.max(8_000) as usize;
        Self {
            samples,
            cursor: 0,
            channels: channels.max(1),
            looping,
            played_frames: 0,
            fade_in_frames: (sr * 6) / 10,
            fade_out,
            fade_out_pos: None,
            fade_out_frames: (sr * 75) / 100,
        }
    }
}

impl AudioStream for PcmClipStream {
    fn read(&mut self, pcm: &mut [i16]) -> usize {
        if self.samples.is_empty() {
            return 0;
        }
        if self.fade_out_pos.is_none() && self.fade_out.load(Ordering::Relaxed) {
            self.fade_out_pos = Some(0);
        }
        if let Some(pos) = self.fade_out_pos
            && pos >= self.fade_out_frames
        {
            return 0;
        }
        let max_frames = pcm.len() / self.channels;
        let mut written = 0usize;
        while written < max_frames {
            if self.cursor + self.channels > self.samples.len() {
                if self.looping && self.fade_out_pos.is_none() {
                    self.cursor = 0;
                } else {
                    break;
                }
            }
            let mut env = 1.0_f32;
            if self.played_frames < self.fade_in_frames {
                env *= self.played_frames as f32 / self.fade_in_frames.max(1) as f32;
            }
            if let Some(pos) = &mut self.fade_out_pos {
                if *pos >= self.fade_out_frames {
                    break;
                }
                env *= 1.0 - (*pos as f32 / self.fade_out_frames.max(1) as f32);
                *pos += 1;
            }
            let dst_base = written * self.channels;
            for ch in 0..self.channels {
                let s = self.samples[self.cursor + ch];
                pcm[dst_base + ch] = if env >= 0.999 {
                    s
                } else {
                    (f32::from(s) * env)
                        .round()
                        .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
                };
            }
            self.cursor += self.channels;
            self.played_frames += 1;
            written += 1;
        }
        written
    }
}

/// Decode a local `.wav` or `.ogg` music file into `(channels, sample_rate, interleaved_i16)`.
fn decode_audio_file(path: &Path) -> Result<(u8, u32, Vec<i16>), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "wav" => decode_wav(path),
        "ogg" => decode_ogg(path),
        _ => Err("自定义音乐目前支持 .ogg 或 .wav 格式".to_owned()),
    }
}

fn decode_ogg(path: &Path) -> Result<(u8, u32, Vec<i16>), String> {
    let file = File::open(path).map_err(|e| format!("无法打开音乐文件：{e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("ogg");
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("无法解析 OGG 音频：{e}"))?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "OGG 文件中未找到音轨".to_owned())?;
    let track_id = track.id;
    let sample_rate = track
        .codec_params
        .sample_rate
        .unwrap_or(44_100)
        .clamp(8_000, 48_000);
    let src_channels = track
        .codec_params
        .channels
        .map(|c| c.count())
        .unwrap_or(2)
        .max(1);
    let out_channels = if src_channels >= 2 { 2u8 } else { 1u8 };

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("不支持的 OGG 编码：{e}"))?;

    // Cap decoded PCM at ~3 minutes stereo 48kHz (~34 MB) to keep phone RAM safe.
    const MAX_SAMPLES: usize = 48_000 * 2 * 180;
    let mut out = Vec::new();
    let mut sample_buf: Option<SampleBuffer<i16>> = None;

    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let buf = sample_buf.get_or_insert_with(|| {
                    SampleBuffer::<i16>::new(decoded.capacity() as u64, *decoded.spec())
                });
                buf.copy_interleaved_ref(decoded);
                let src = buf.samples();
                if src_channels == usize::from(out_channels) {
                    out.extend_from_slice(src);
                } else {
                    for frame in src.chunks(src_channels) {
                        out.push(frame[0]);
                        if out_channels == 2 {
                            out.push(*frame.get(1).unwrap_or(&frame[0]));
                        }
                    }
                }
                if out.len() >= MAX_SAMPLES {
                    break;
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if out.is_empty() {
        return Err("OGG 音频内容为空".to_owned());
    }
    Ok((out_channels, sample_rate, out))
}

fn decode_wav(path: &Path) -> Result<(u8, u32, Vec<i16>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("无法读取 WAV 文件：{e}"))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("无效的 WAV 文件头".to_owned());
    }
    let mut pos = 12usize;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size =
            u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap_or([0; 4])) as usize;
        pos += 8;
        if pos + size > bytes.len() {
            break;
        }
        if id == b"fmt " && size >= 16 {
            audio_format = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
            channels = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]);
            sample_rate = u32::from_le_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]);
            bits_per_sample = u16::from_le_bytes([bytes[pos + 14], bytes[pos + 15]]);
        } else if id == b"data" {
            data_slice = Some(&bytes[pos..pos + size]);
        }
        pos += size + (size & 1);
    }

    let Some(data) = data_slice else {
        return Err("WAV 缺少音频数据块".to_owned());
    };
    if audio_format != 1 || !(1..=2).contains(&channels) || !(8_000..=48_000).contains(&sample_rate)
    {
        return Err("WAV 需为 8k–48kHz 的单声道或双声道 PCM 格式".to_owned());
    }
    let samples: Vec<i16> = match bits_per_sample {
        16 => data
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect(),
        8 => data.iter().map(|&b| (i16::from(b) - 128) << 8).collect(),
        _ => return Err("WAV 目前支持 8-bit 或 16-bit PCM".to_owned()),
    };
    if samples.is_empty() {
        return Err("WAV 音频为空".to_owned());
    }
    Ok((channels as u8, sample_rate, samples))
}
