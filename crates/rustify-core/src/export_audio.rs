//! Pure-Rust audio export converter supporting Ogg (lossless stream copy),
//! FLAC (lossless pure-Rust encoder with `VORBIS_COMMENT` + `PICTURE`), and
//! WAV (16/24-bit PCM with RIFF `LIST INFO` and embedded ID3v2.3 tags + cover).

use crate::ogg_tag::{build_comment_packet, build_flac_picture_block, CoverArt, ExportMetadata};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    #[default]
    Ogg,
    Flac,
    Wav,
}

impl ExportFormat {
    pub const ALL: [Self; 3] = [Self::Ogg, Self::Flac, Self::Wav];

    pub fn index(self) -> usize {
        match self {
            Self::Ogg => 0,
            Self::Flac => 1,
            Self::Wav => 2,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Flac,
            2 => Self::Wav,
            _ => Self::Ogg,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ogg => "Ogg Vorbis (Original)",
            Self::Flac => "FLAC (Lossless)",
            Self::Wav => "WAV (Uncompressed PCM)",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Ogg => "Keeps the original Spotify stream with full tags and cover art.",
            Self::Flac => "Lossless pure-Rust FLAC with full tags and cover art.",
            Self::Wav => "Uncompressed PCM WAV with RIFF INFO and ID3v2.3 tags + cover art.",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Ogg => "ogg",
            Self::Flac => "flac",
            Self::Wav => "wav",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportSampleRate {
    #[default]
    Original,
    Hz44100,
    Hz48000,
    Hz96000,
}

impl ExportSampleRate {
    pub const ALL: [Self; 4] = [Self::Original, Self::Hz44100, Self::Hz48000, Self::Hz96000];

    pub fn index(self) -> usize {
        match self {
            Self::Original => 0,
            Self::Hz44100 => 1,
            Self::Hz48000 => 2,
            Self::Hz96000 => 3,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Hz44100,
            2 => Self::Hz48000,
            3 => Self::Hz96000,
            _ => Self::Original,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Hz44100 => "44.1 kHz",
            Self::Hz48000 => "48 kHz",
            Self::Hz96000 => "96 kHz",
        }
    }

    pub fn hz(self) -> Option<u32> {
        match self {
            Self::Original => None,
            Self::Hz44100 => Some(44_100),
            Self::Hz48000 => Some(48_000),
            Self::Hz96000 => Some(96_000),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportBitDepth {
    #[default]
    Bit16,
    Bit24,
}

impl ExportBitDepth {
    pub const ALL: [Self; 2] = [Self::Bit16, Self::Bit24];

    pub fn index(self) -> usize {
        match self {
            Self::Bit16 => 0,
            Self::Bit24 => 1,
        }
    }

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Bit24,
            _ => Self::Bit16,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bit16 => "16-bit",
            Self::Bit24 => "24-bit",
        }
    }

    pub fn bits(self) -> u16 {
        match self {
            Self::Bit16 => 16,
            Self::Bit24 => 24,
        }
    }
}

/// Converts a playable Spotify audio stream to the requested export format with
/// complete metadata and embedded cover art.
pub fn convert_for_export(
    source: &[u8],
    meta: &ExportMetadata,
    format: ExportFormat,
    sample_rate: ExportSampleRate,
    bit_depth: ExportBitDepth,
) -> Result<Vec<u8>, String> {
    if format == ExportFormat::Ogg {
        return Ok(crate::ogg_tag::tag_ogg_vorbis(source, meta));
    }
    let decoded = rustify_audio::decode_audio(source)?;
    let channels = decoded.channels.max(1) as usize;
    let src_rate = decoded.sample_rate.max(1);
    let target_rate = sample_rate.hz().unwrap_or(src_rate);
    let samples = if target_rate != src_rate {
        resample_cubic(&decoded.samples, channels, src_rate, target_rate)
    } else {
        decoded.samples
    };
    let bits = bit_depth.bits();
    match format {
        ExportFormat::Ogg => unreachable!(),
        ExportFormat::Flac => encode_flac(&samples, target_rate, channels as u8, bits, meta),
        ExportFormat::Wav => Ok(encode_wav(&samples, target_rate, channels as u16, bits, meta)),
    }
}

/// Cubic Catmull-Rom resampler for interleaved `f32` PCM.
fn resample_cubic(input: &[f32], channels: usize, src_rate: u32, dst_rate: u32) -> Vec<f32> {
    let src_frames = input.len() / channels;
    if src_frames == 0 || src_rate == dst_rate {
        return input.to_vec();
    }
    let ratio = dst_rate as f64 / src_rate as f64;
    let dst_frames = ((src_frames as f64 * ratio).round() as usize).max(1);
    let mut out = Vec::with_capacity(dst_frames * channels);
    let get = |frame: isize, ch: usize| -> f32 {
        let f = frame.clamp(0, src_frames as isize - 1) as usize;
        input[f * channels + ch]
    };
    for i in 0..dst_frames {
        let pos = i as f64 / ratio;
        let base = pos.floor() as isize;
        let t = (pos - base as f64) as f32;
        let t2 = t * t;
        let t3 = t2 * t;
        for ch in 0..channels {
            let p0 = get(base - 1, ch);
            let p1 = get(base, ch);
            let p2 = get(base + 1, ch);
            let p3 = get(base + 2, ch);
            let v = 0.5
                * ((2.0 * p1)
                    + (-p0 + p2) * t
                    + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                    + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
            out.push(v.clamp(-1.0, 1.0));
        }
    }
    out
}

fn float_to_pcm_i32(sample: f32, bits: u16) -> i32 {
    let s = sample.clamp(-1.0, 1.0) as f64;
    if bits == 24 {
        let max = 8_388_607.0;
        (s * max).round().clamp(-8_388_608.0, max) as i32
    } else {
        let max = 32_767.0;
        (s * max).round().clamp(-32_768.0, max) as i32
    }
}

// ---------------------------------------------------------------------------
// FLAC encoder (valid STREAMINFO + VORBIS_COMMENT + PICTURE + VERBATIM/CONSTANT frames)

fn encode_flac(
    samples: &[f32],
    sample_rate: u32,
    channels: u8,
    bits: u16,
    meta: &ExportMetadata,
) -> Result<Vec<u8>, String> {
    if channels == 0 || channels > 8 {
        return Err("unsupported channel count for FLAC".into());
    }
    const BLOCK_SIZE: usize = 4096;
    let total_frames = (samples.len() / channels as usize) as u64;
    let min_block = (total_frames.min(BLOCK_SIZE as u64)) as u16;
    let max_block = min_block.max(BLOCK_SIZE.min(total_frames.max(1) as usize) as u16);

    let mut out = Vec::with_capacity(samples.len() * (bits as usize / 8) + 4096);
    out.extend_from_slice(b"fLaC");

    // Metadata block 0: STREAMINFO (34 bytes).
    let mut streaminfo = [0u8; 34];
    streaminfo[0..2].copy_from_slice(&min_block.to_be_bytes());
    streaminfo[2..4].copy_from_slice(&max_block.to_be_bytes());
    // min/max frame size left 0 (unknown)
    let sr_ch_bps_ts: u64 = ((sample_rate as u64 & 0xFFFFF) << 44)
        | (((channels as u64 - 1) & 0x7) << 41)
        | (((bits as u64 - 1) & 0x1F) << 36)
        | (total_frames & 0x000F_FFFF_FFFF);
    streaminfo[10..18].copy_from_slice(&sr_ch_bps_ts.to_be_bytes());
    // MD5 left 0 (optional per FLAC spec)

    // Metadata block 4: VORBIS_COMMENT (strip 7-byte "vorbis" packet header and trailing framing bit).
    let full_comment = build_comment_packet("rustify", meta);
    let vorbis_comment = &full_comment[7..full_comment.len() - 1];

    // Metadata block 6: PICTURE (optional).
    let picture = meta
        .cover
        .as_ref()
        .filter(|c| !c.data.is_empty())
        .map(build_flac_picture_block);

    write_flac_metadata_block(&mut out, 0, false, &streaminfo);
    write_flac_metadata_block(&mut out, 4, picture.is_none(), vorbis_comment);
    if let Some(ref pic) = picture {
        write_flac_metadata_block(&mut out, 6, true, pic);
    }

    // Encode audio frames.
    let ch_count = channels as usize;
    let mut frame_num = 0u64;
    let mut pos = 0usize;
    let total_usize = samples.len() / ch_count;
    while pos < total_usize {
        let count = (total_usize - pos).min(BLOCK_SIZE);
        encode_flac_frame(
            &mut out,
            &samples[pos * ch_count..(pos + count) * ch_count],
            count,
            sample_rate,
            channels,
            bits,
            frame_num,
        );
        pos += count;
        frame_num += 1;
    }

    Ok(out)
}

fn write_flac_metadata_block(out: &mut Vec<u8>, kind: u8, is_last: bool, payload: &[u8]) {
    let header = kind | if is_last { 0x80 } else { 0x00 };
    out.push(header);
    let len = payload.len() as u32;
    out.push(((len >> 16) & 0xFF) as u8);
    out.push(((len >> 8) & 0xFF) as u8);
    out.push((len & 0xFF) as u8);
    out.extend_from_slice(payload);
}

fn encode_flac_frame(
    out: &mut Vec<u8>,
    interleaved: &[f32],
    block_size: usize,
    sample_rate: u32,
    channels: u8,
    bits: u16,
    frame_num: u64,
) {
    let frame_start = out.len();
    let mut bw = BitWriter::new();
    // Sync code (14 bits: 0x3FFE), reserved (1 bit: 0), blocking strategy (1 bit: 0 = fixed).
    bw.write_bits(0x3FFE, 14);
    bw.write_bits(0, 1);
    bw.write_bits(0, 1);

    let (bs_code, bs_extra) = match block_size {
        192 => (1, None),
        576 => (2, None),
        1152 => (3, None),
        2304 => (4, None),
        4608 => (5, None),
        256 => (8, None),
        512 => (9, None),
        1024 => (10, None),
        2048 => (11, None),
        4096 => (12, None),
        8192 => (13, None),
        16384 => (14, None),
        32768 => (15, None),
        n if n <= 256 => (6, Some((n - 1, 8))),
        n => (7, Some((n - 1, 16))),
    };
    bw.write_bits(bs_code, 4);

    let (sr_code, sr_extra) = match sample_rate {
        88_200 => (1, None),
        176_400 => (2, None),
        192_000 => (3, None),
        8_000 => (4, None),
        16_000 => (5, None),
        22_050 => (6, None),
        24_000 => (7, None),
        32_000 => (8, None),
        44_100 => (9, None),
        48_000 => (10, None),
        96_000 => (11, None),
        sr if sr % 1000 == 0 && sr / 1000 <= 255 => (12, Some((sr / 1000, 8))),
        sr if sr <= 65_535 => (13, Some((sr, 16))),
        sr if sr % 10 == 0 && sr / 10 <= 65_535 => (14, Some((sr / 10, 16))),
        _ => (0, None), // get from STREAMINFO
    };
    bw.write_bits(sr_code, 4);
    bw.write_bits((channels - 1) as u64, 4);
    let bps_code = match bits {
        8 => 1,
        12 => 2,
        16 => 4,
        20 => 5,
        24 => 6,
        _ => 0,
    };
    bw.write_bits(bps_code, 3);
    bw.write_bits(0, 1); // reserved

    // UTF-8 coded frame number.
    write_utf8_u64(&mut bw, frame_num);

    if let Some((val, nbits)) = bs_extra {
        bw.write_bits(val as u64, nbits);
    }
    if let Some((val, nbits)) = sr_extra {
        bw.write_bits(val as u64, nbits);
    }

    // CRC-8 over header bytes so far.
    let header_bytes = bw.bytes.clone();
    let crc8 = flac_crc8(&header_bytes);
    bw.write_bits(crc8 as u64, 8);

    // Subframes (CONSTANT when all samples identical, otherwise VERBATIM).
    let ch_count = channels as usize;
    for ch in 0..ch_count {
        let first = float_to_pcm_i32(interleaved[ch], bits);
        let constant = (1..block_size).all(|i| float_to_pcm_i32(interleaved[i * ch_count + ch], bits) == first);
        if constant {
            bw.write_bits(0, 1); // zero padding
            bw.write_bits(0, 6); // CONSTANT subframe
            bw.write_bits(0, 1); // no wasted bits
            bw.write_signed(first, bits);
        } else {
            bw.write_bits(0, 1); // zero padding
            bw.write_bits(1, 6); // VERBATIM subframe
            bw.write_bits(0, 1); // no wasted bits
            for i in 0..block_size {
                let s = float_to_pcm_i32(interleaved[i * ch_count + ch], bits);
                bw.write_signed(s, bits);
            }
        }
    }

    bw.align_byte();
    out.extend_from_slice(&bw.bytes);

    // CRC-16 footer over entire frame.
    let crc16 = flac_crc16(&out[frame_start..]);
    out.extend_from_slice(&crc16.to_be_bytes());
}

fn write_utf8_u64(bw: &mut BitWriter, v: u64) {
    if v < 0x80 {
        bw.write_bits(v, 8);
    } else if v < 0x800 {
        bw.write_bits(0xC0 | (v >> 6), 8);
        bw.write_bits(0x80 | (v & 0x3F), 8);
    } else if v < 0x10000 {
        bw.write_bits(0xE0 | (v >> 12), 8);
        bw.write_bits(0x80 | ((v >> 6) & 0x3F), 8);
        bw.write_bits(0x80 | (v & 0x3F), 8);
    } else if v < 0x200000 {
        bw.write_bits(0xF0 | (v >> 18), 8);
        bw.write_bits(0x80 | ((v >> 12) & 0x3F), 8);
        bw.write_bits(0x80 | ((v >> 6) & 0x3F), 8);
        bw.write_bits(0x80 | (v & 0x3F), 8);
    } else {
        bw.write_bits(0xF8 | (v >> 24), 8);
        bw.write_bits(0x80 | ((v >> 18) & 0x3F), 8);
        bw.write_bits(0x80 | ((v >> 12) & 0x3F), 8);
        bw.write_bits(0x80 | ((v >> 6) & 0x3F), 8);
        bw.write_bits(0x80 | (v & 0x3F), 8);
    }
}

struct BitWriter {
    bytes: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            acc: 0,
            bits: 0,
        }
    }

    fn write_bits(&mut self, value: u64, count: u32) {
        let mask = if count == 64 { u64::MAX } else { (1u64 << count) - 1 };
        self.acc = (self.acc << count) | (value & mask);
        self.bits += count;
        while self.bits >= 8 {
            self.bits -= 8;
            self.bytes.push((self.acc >> self.bits) as u8);
        }
    }

    fn write_signed(&mut self, value: i32, bits: u16) {
        let mask = (1u64 << bits) - 1;
        self.write_bits((value as i64 as u64) & mask, bits as u32);
    }

    fn align_byte(&mut self) {
        if self.bits > 0 {
            let pad = 8 - self.bits;
            self.write_bits(0, pad);
        }
    }
}

fn flac_crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            if (crc & 0x80) != 0 {
                crc = (crc << 1) ^ 0x07;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

fn flac_crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x8005;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

// ---------------------------------------------------------------------------
// WAV encoder (PCM + RIFF LIST INFO + embedded ID3v2.3 chunk with cover art)

fn encode_wav(
    samples: &[f32],
    sample_rate: u32,
    channels: u16,
    bits: u16,
    meta: &ExportMetadata,
) -> Vec<u8> {
    let bytes_per_sample = (bits / 8) as u32;
    let block_align = channels as u16 * (bits / 8);
    let byte_rate = sample_rate * block_align as u32;
    let data_len = (samples.len() as u32).saturating_mul(bytes_per_sample);

    let list_info = build_riff_list_info(meta);
    let id3 = build_id3v23(meta);

    let mut out = Vec::with_capacity(44 + data_len as usize + list_info.len() + id3.len() + 32);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&0u32.to_le_bytes()); // size placeholder
    out.extend_from_slice(b"WAVE");

    // fmt chunk (PCM = 1)
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());

    // data chunk
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    if bits == 24 {
        for &s in samples {
            let v = float_to_pcm_i32(s, 24).to_le_bytes();
            out.extend_from_slice(&v[..3]);
        }
    } else {
        for &s in samples {
            let v = float_to_pcm_i32(s, 16) as i16;
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    if data_len % 2 == 1 {
        out.push(0);
    }

    if !list_info.is_empty() {
        out.extend_from_slice(&list_info);
    }
    if !id3.is_empty() {
        out.extend_from_slice(b"id3 ");
        out.extend_from_slice(&(id3.len() as u32).to_le_bytes());
        out.extend_from_slice(&id3);
        if id3.len() % 2 == 1 {
            out.push(0);
        }
    }

    let riff_size = (out.len() - 8) as u32;
    out[4..8].copy_from_slice(&riff_size.to_le_bytes());
    out
}

fn build_riff_list_info(meta: &ExportMetadata) -> Vec<u8> {
    let mut inner = Vec::new();
    let mut push = |tag: &[u8; 4], val: &str| {
        let v = val.trim();
        if v.is_empty() {
            return;
        }
        let mut bytes = v.as_bytes().to_vec();
        bytes.push(0);
        inner.extend_from_slice(tag);
        inner.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        inner.extend_from_slice(&bytes);
        if bytes.len() % 2 == 1 {
            inner.push(0);
        }
    };
    let artist = if !meta.artist_names.trim().is_empty() {
        meta.artist_names.clone()
    } else {
        meta.artists.join(", ")
    };
    push(b"INAM", &meta.title);
    push(b"IART", &artist);
    push(b"IPRD", &meta.album);
    push(b"ICRD", &meta.date);
    if meta.track_number > 0 {
        push(b"ITRK", &meta.track_number.to_string());
    }
    push(b"ICOP", &meta.copyright);

    if inner.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(12 + inner.len());
    out.extend_from_slice(b"LIST");
    out.extend_from_slice(&((4 + inner.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"INFO");
    out.extend_from_slice(&inner);
    out
}

fn build_id3v23(meta: &ExportMetadata) -> Vec<u8> {
    let mut frames = Vec::new();
    let mut push_text = |id: &[u8; 4], val: &str| {
        let v = val.trim();
        if v.is_empty() {
            return;
        }
        // UTF-16LE with BOM (encoding byte 0x01) for full Unicode support in ID3v2.3.
        let mut payload = vec![0x01, 0xFF, 0xFE];
        for unit in v.encode_utf16() {
            payload.extend_from_slice(&unit.to_le_bytes());
        }
        frames.extend_from_slice(id);
        frames.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        frames.extend_from_slice(&[0, 0]);
        frames.extend_from_slice(&payload);
    };

    let artist = if !meta.artist_names.trim().is_empty() {
        meta.artist_names.clone()
    } else {
        meta.artists.join(", ")
    };
    push_text(b"TIT2", &meta.title);
    push_text(b"TPE1", &artist);
    push_text(b"TALB", &meta.album);
    push_text(b"TPE2", &meta.album_artist);
    if meta.track_number > 0 {
        let trck = if meta.track_total > 0 {
            format!("{}/{}", meta.track_number, meta.track_total)
        } else {
            meta.track_number.to_string()
        };
        push_text(b"TRCK", &trck);
    }
    if meta.disc_number > 0 {
        let tpos = if meta.disc_total > 0 {
            format!("{}/{}", meta.disc_number, meta.disc_total)
        } else {
            meta.disc_number.to_string()
        };
        push_text(b"TPOS", &tpos);
    }
    if meta.date.len() >= 4 && meta.date.as_bytes()[..4].iter().all(|b| b.is_ascii_digit()) {
        push_text(b"TYER", &meta.date[..4]);
    }
    push_text(b"TPUB", &meta.label);
    push_text(b"TCOP", &meta.copyright);

    if let Some(cover) = meta.cover.as_ref().filter(|c| !c.data.is_empty()) {
        push_id3_apic(&mut frames, cover);
    }

    if frames.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(10 + frames.len());
    out.extend_from_slice(b"ID3");
    out.extend_from_slice(&[3, 0, 0]); // ID3v2.3, no flags
    out.extend_from_slice(&synchsafe(frames.len() as u32));
    out.extend_from_slice(&frames);
    out
}

fn push_id3_apic(out: &mut Vec<u8>, cover: &CoverArt) {
    let mut payload = Vec::with_capacity(cover.mime.len() + cover.data.len() + 4);
    payload.push(0x00); // ISO-8859-1 for MIME + empty description
    payload.extend_from_slice(cover.mime.as_bytes());
    payload.push(0x00);
    payload.push(0x03); // Front Cover
    payload.push(0x00); // empty description
    payload.extend_from_slice(&cover.data);
    out.extend_from_slice(b"APIC");
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(&payload);
}

fn synchsafe(v: u32) -> [u8; 4] {
    [
        ((v >> 21) & 0x7F) as u8,
        ((v >> 14) & 0x7F) as u8,
        ((v >> 7) & 0x7F) as u8,
        (v & 0x7F) as u8,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_meta() -> ExportMetadata {
        ExportMetadata {
            title: "Nightcall".into(),
            artists: vec!["Kavinsky".into()],
            artist_names: "Kavinsky".into(),
            album: "OutRun".into(),
            album_artist: "Kavinsky".into(),
            track_number: 3,
            track_total: 13,
            disc_number: 1,
            disc_total: 1,
            date: "2013".into(),
            label: "Record Makers".into(),
            copyright: "2013 Record Makers".into(),
            cover: Some(CoverArt {
                mime: "image/jpeg".into(),
                data: vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4],
                width: 640,
                height: 640,
            }),
        }
    }

    #[test]
    fn flac_roundtrips_through_decoder_with_metadata() {
        let samples: Vec<f32> = (0..5000)
            .flat_map(|i| {
                let s = ((i as f32 * 0.05).sin()) * 0.5;
                [s, -s]
            })
            .collect();
        let encoded = encode_flac(&samples, 44_100, 2, 16, &test_meta()).unwrap();
        assert!(encoded.starts_with(b"fLaC"));
        let decoded = rustify_audio::decode_flac(&encoded).unwrap();
        assert_eq!(decoded.sample_rate, 44_100);
        assert_eq!(decoded.channels, 2);
        assert_eq!(decoded.samples.len(), samples.len());
    }

    #[test]
    fn wav_contains_riff_info_and_id3_cover() {
        let samples = vec![0.0f32, 0.25, -0.25, 0.5, -0.5, 0.0];
        let wav = encode_wav(&samples, 48_000, 2, 24, &test_meta());
        assert!(wav.starts_with(b"RIFF"));
        assert_eq!(&wav[8..12], b"WAVE");
        assert!(wav.windows(4).any(|w| w == b"LIST"));
        assert!(wav.windows(4).any(|w| w == b"id3 "));
        assert!(wav.windows(4).any(|w| w == b"APIC"));
    }

    #[test]
    fn cubic_resampler_scales_length() {
        let input = vec![0.0f32; 4410 * 2];
        let out = resample_cubic(&input, 2, 44_100, 48_000);
        assert_eq!(out.len(), 4800 * 2);
    }
}
