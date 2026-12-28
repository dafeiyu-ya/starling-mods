//! Audio & custom music engine for Particle Puzzle Projector (`v0.6.2`):
//! - Plays vanilla Minecraft music discs via `ClientHost::play_local_sound` (with graceful fade-out).
//! - Streams custom player `.ogg` (true on-the-fly streaming Ogg Vorbis via `symphonia` — zero
//!   UI freeze, near-zero RAM, seamless looping + silky fade-in & fade-out!) and `.wav` (8/16-bit PCM).
//! - Plays crisp synchronized show SFX (beam launch, amethyst piece snap chimes, fireworks, fanfare).

use crate::config::{MUSIC_NONE, MusicEntry, resolve_music_path};
use mod_api::{
    AudioStream, AudioStreamRef, ClientHost, SoundAttenuation, SoundEffects, SoundPlay, SoundRef,
    SoundSource, StreamSpec,
};
use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::{FormatOptions, FormatReader};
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
    WandDenied([f64; 3]),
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
                // Trigger silky 0.75s linear fade-out inside the audio stream (no abrupt click!).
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
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let fade_out = Arc::new(AtomicBool::new(false));
        match ext.as_str() {
            "ogg" => {
                // True on-the-fly streaming Vorbis decode: starts in <5ms with minimal RAM!
                let (channels, sample_rate, stream_box) =
                    OggClipStream::open(&path, gain, true, Arc::clone(&fade_out))?;
                let spec = StreamSpec::new(SoundSource::Music, channels, sample_rate);
                let handle = host
                    .open_audio_stream(&spec, Box::new(stream_box))
                    .map_err(|e| format!("无法打开音频流：{e:?}"))?;
                return Ok(Some(ActiveMusic::Stream {
                    _handle: handle,
                    fade_out,
                }));
            }
            "wav" => {
                let (channels, sample_rate, mut pcm) = decode_wav(&path)?;
                if gain < 0.99 {
                    for s in &mut pcm {
                        *s = (f32::from(*s) * gain)
                            .round()
                            .clamp(f32::from(i16::MIN), f32::from(i16::MAX))
                            as i16;
                    }
                }
                let spec = StreamSpec::new(SoundSource::Music, channels, sample_rate);
                let handle = host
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
                    _handle: handle,
                    fade_out,
                }));
            }
            _ => return Err("自定义音乐目前支持 .ogg 或 .wav 格式".to_owned()),
        }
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
        }
        AudioCue::PieceSnap { pos, progress } => {
            let mut chime = SoundPlay::at(
                "minecraft:block.amethyst_block.chime",
                SoundSource::Blocks,
                pos,
            );
            chime.volume = 0.85;
            chime.pitch = 0.82 + progress.clamp(0.0, 1.0) * 0.75;
            chime.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&chime, 0);

            let mut shimmer = SoundPlay::at(
                "minecraft:entity.experience_orb.pickup",
                SoundSource::Blocks,
                pos,
            );
            shimmer.volume = 0.25;
            shimmer.pitch = 1.0 + progress.clamp(0.0, 1.0) * 0.6;
            shimmer.attenuation = SoundAttenuation::None;
            let _ = host.play_local_sound(&shimmer, 0);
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
        AudioCue::WandDenied(pos) => {
            let mut deny =
                SoundPlay::at("minecraft:block.note_block.bass", SoundSource::Players, pos);
            deny.volume = 0.65;
            deny.pitch = 0.72;
            deny.attenuation = SoundAttenuation::None;
            deny.relative = true;
            let _ = host.play_local_sound(&deny, 0);
        }
    }
}

/// Curated vanilla music disc presets built right into Minecraft 26.3.
pub fn builtin_music_entries() -> Vec<MusicEntry> {
    vec![
        MusicEntry {
            key: MUSIC_NONE.to_owned(),
            display: "关闭背景音乐".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.otherside".to_owned(),
            display: "原版唱片：Otherside (空灵梦幻)".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.creator".to_owned(),
            display: "原版唱片：Creator (宏大音乐盒)".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.creator_music_box".to_owned(),
            display: "原版唱片：Creator 八音盒版".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.relic".to_owned(),
            display: "原版唱片：Relic (温暖怀旧)".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.pigstep".to_owned(),
            display: "原版唱片：Pigstep (动感节奏)".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.precipice".to_owned(),
            display: "原版唱片：Precipice (明快庆典)".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.cat".to_owned(),
            display: "原版唱片：Cat (轻松惬意)".to_owned(),
        },
        MusicEntry {
            key: "disc:minecraft:music_disc.wait".to_owned(),
            display: "原版唱片：Wait (温柔夜空)".to_owned(),
        },
    ]
}

/// On-the-fly streaming Ogg Vorbis decoder with seamless looping, silky fade-in & fade-out,
/// and minimal memory footprint (decodes one packet at a time on the audio mixer thread!).
struct OggClipStream {
    path: PathBuf,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track_id: u32,
    channels: usize,
    gain: f32,
    looping: bool,
    pending: VecDeque<i16>,
    played_frames: usize,
    fade_in_frames: usize,
    fade_out: Arc<AtomicBool>,
    fade_out_pos: Option<usize>,
    fade_out_frames: usize,
    eof: bool,
}

impl OggClipStream {
    fn open_reader(
        path: &Path,
    ) -> Result<(Box<dyn FormatReader>, Box<dyn Decoder>, u32, u8, u32), String> {
        let file = File::open(path).map_err(|e| format!("无法打开 OGG 文件：{e}"))?;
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
            .map_err(|e| format!("OGG 格式解析失败：{e}"))?;
        let format = probed.format;
        let track = format
            .default_track()
            .ok_or_else(|| "OGG 文件不包含音频轨".to_owned())?;
        let track_id = track.id;
        let sample_rate = track.codec_params.sample_rate.unwrap_or(44_100);
        let channels = track
            .codec_params
            .channels
            .map(|c| c.count().clamp(1, 2) as u8)
            .unwrap_or(2);
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| format!("OGG 解码器初始化失败（请确认是 Ogg Vorbis 编码）：{e}"))?;
        Ok((format, decoder, track_id, channels, sample_rate))
    }

    fn open(
        path: &Path,
        gain: f32,
        looping: bool,
        fade_out: Arc<AtomicBool>,
    ) -> Result<(u8, u32, Self), String> {
        let (format, decoder, track_id, channels, sample_rate) = Self::open_reader(path)?;
        let sr = sample_rate.max(8_000) as usize;
        let stream = Self {
            path: path.to_path_buf(),
            format,
            decoder,
            track_id,
            channels: usize::from(channels),
            gain,
            looping,
            pending: VecDeque::with_capacity(8192),
            played_frames: 0,
            fade_in_frames: (sr * 6) / 10,
            fade_out,
            fade_out_pos: None,
            fade_out_frames: (sr * 75) / 100,
            eof: false,
        };
        Ok((channels, sample_rate, stream))
    }

    fn refill_one_packet(&mut self) -> bool {
        for _ in 0..64 {
            match self.format.next_packet() {
                Ok(packet) => {
                    if packet.track_id() != self.track_id {
                        continue;
                    }
                    match self.decoder.decode(&packet) {
                        Ok(decoded) => {
                            let spec = *decoded.spec();
                            let src_ch = spec.channels.count().max(1);
                            let mut sbuf =
                                SampleBuffer::<i16>::new(decoded.capacity() as u64, spec);
                            sbuf.copy_interleaved_ref(decoded);
                            let samples = sbuf.samples();
                            if src_ch == self.channels {
                                self.pending.extend(samples.iter().copied());
                            } else if self.channels == 1 {
                                for frame in samples.chunks_exact(src_ch) {
                                    self.pending.push_back(frame[0]);
                                }
                            } else {
                                for frame in samples.chunks_exact(src_ch) {
                                    self.pending.push_back(frame[0]);
                                    self.pending.push_back(*frame.get(1).unwrap_or(&frame[0]));
                                }
                            }
                            if !self.pending.is_empty() {
                                return true;
                            }
                        }
                        Err(SymphoniaError::DecodeError(_)) => continue,
                        Err(SymphoniaError::ResetRequired) => {
                            if let Some(track) = self.format.default_track()
                                && let Ok(dec) = symphonia::default::get_codecs()
                                    .make(&track.codec_params, &DecoderOptions::default())
                            {
                                self.decoder = dec;
                                self.track_id = track.id;
                                continue;
                            }
                            break;
                        }
                        Err(_) => break,
                    }
                }
                Err(SymphoniaError::ResetRequired) => {
                    if let Some(track) = self.format.default_track()
                        && let Ok(dec) = symphonia::default::get_codecs()
                            .make(&track.codec_params, &DecoderOptions::default())
                    {
                        self.decoder = dec;
                        self.track_id = track.id;
                        continue;
                    }
                    self.eof = true;
                    return false;
                }
                Err(SymphoniaError::IoError(err))
                    if err.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    if self.looping && self.fade_out_pos.is_none() {
                        if let Ok((fmt, dec, tid, _, _)) = Self::open_reader(&self.path) {
                            self.format = fmt;
                            self.decoder = dec;
                            self.track_id = tid;
                            continue;
                        }
                    }
                    self.eof = true;
                    return false;
                }
                Err(_) => {
                    self.eof = true;
                    return false;
                }
            }
        }
        false
    }
}

impl AudioStream for OggClipStream {
    fn read(&mut self, pcm: &mut [i16]) -> usize {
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
            while self.pending.len() < self.channels && !self.eof {
                if !self.refill_one_packet() {
                    break;
                }
            }
            if self.pending.len() < self.channels {
                break;
            }
            let mut env = self.gain;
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
                let s = self.pending.pop_front().unwrap_or(0);
                pcm[dst_base + ch] = if (env - 1.0).abs() < 0.001 {
                    s
                } else {
                    (f32::from(s) * env)
                        .round()
                        .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16
                };
            }
            self.played_frames += 1;
            written += 1;
        }
        written
    }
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

/// Minimal zero-dependency PCM WAV decoder (supports standard 8-bit unsigned & 16-bit signed PCM).
fn decode_wav(path: &Path) -> Result<(u8, u32, Vec<i16>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("无法读取 WAV 文件：{e}"))?;
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("不是有效的 WAV 音频文件".to_owned());
    }
    let mut pos = 12usize;
    let mut audio_fmt = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let tag = &bytes[pos..pos + 4];
        let size =
            u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap_or([0; 4])) as usize;
        pos += 8;
        let end = (pos + size).min(bytes.len());
        if tag == b"fmt " && end - pos >= 16 {
            audio_fmt = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
            channels = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]);
            sample_rate = u32::from_le_bytes([
                bytes[pos + 4],
                bytes[pos + 5],
                bytes[pos + 6],
                bytes[pos + 7],
            ]);
            bits_per_sample = u16::from_le_bytes([bytes[pos + 14], bytes[pos + 15]]);
        } else if tag == b"data" {
            data_slice = Some(&bytes[pos..end]);
            break;
        }
        pos = end + (size & 1);
    }

    if audio_fmt != 1 {
        return Err("WAV 文件请保存为标准 PCM 编码（16-bit）".to_owned());
    }
    if !(1..=2).contains(&channels) || sample_rate < 8000 {
        return Err("WAV 声道数或采样率不受支持（需单/双声道）".to_owned());
    }
    let data = data_slice.ok_or_else(|| "WAV 文件缺少音频数据段".to_owned())?;
    let pcm: Vec<i16> = match bits_per_sample {
        16 => data
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect(),
        8 => data.iter().map(|&b| (i16::from(b) - 128) << 8).collect(),
        other => {
            return Err(format!(
                "暂不支持 {other}-bit WAV，请转为 16-bit PCM 或 .ogg"
            ));
        }
    };
    if pcm.is_empty() {
        return Err("WAV 音频数据为空".to_owned());
    }
    Ok((channels as u8, sample_rate, pcm))
}
