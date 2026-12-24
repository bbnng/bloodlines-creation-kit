//! Troika `.tth` / `.ttz` texture container + VTF 7.1 decoder for VTMB.
//!
//! A `.tth` file wraps the VTF 7.1 header (+ optional thumbnail), and its companion `.ttz`
//! file holds the zlib-compressed VTF mip payload. Concatenating the `.tth` VTF chunk and
//! the decompressed `.ttz` payload reconstructs a standard VTF 7.1 file.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TthError {
    #[error("TTH file too small ({0} bytes)")]
    TooSmall(usize),
    #[error("invalid TTH magic (expected `TTH\\0`)")]
    InvalidTthMagic,
    #[error("unsupported TTH version {0}.{1} (expected 1.0)")]
    UnsupportedTthVersion(u8, u8),
    #[error("invalid embedded VTF magic (expected `VTF\\0`)")]
    InvalidVtfMagic,
    #[error("TTZ payload too small (need {needed} bytes, got {actual})")]
    TruncatedTtz { needed: usize, actual: usize },
    #[error("zlib decompression failed: {0}")]
    Zlib(#[from] std::io::Error),
    #[error("unsupported VTF image format id {0}")]
    UnsupportedVtfFormat(i32),
}

/// Subset of Valve VTF image format IDs used in VTMB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VtfFormat {
    Rgba8888,
    Abgr8888,
    Rgb888,
    Bgr888,
    Bgra8888,
    Bgrx8888,
    Dxt1,
    Dxt3,
    Dxt5,
    Unknown(i32),
}

impl VtfFormat {
    pub fn from_id(id: i32) -> Self {
        match id {
            0 => Self::Rgba8888,
            1 => Self::Abgr8888,
            2 => Self::Rgb888,
            3 => Self::Bgr888,
            12 => Self::Bgra8888,
            13 => Self::Dxt1,
            14 => Self::Dxt3,
            15 => Self::Dxt5,
            16 => Self::Bgrx8888,
            other => Self::Unknown(other),
        }
    }

    pub fn id(self) -> i32 {
        match self {
            Self::Rgba8888 => 0,
            Self::Abgr8888 => 1,
            Self::Rgb888 => 2,
            Self::Bgr888 => 3,
            Self::Bgra8888 => 12,
            Self::Dxt1 => 13,
            Self::Dxt3 => 14,
            Self::Dxt5 => 15,
            Self::Bgrx8888 => 16,
            Self::Unknown(id) => id,
        }
    }

    /// Whether single pixels are kept as they are.
    pub fn is_exact(self) -> bool {
        !matches!(self, Self::Dxt1 | Self::Dxt3 | Self::Dxt5 | Self::Unknown(_))
    }

    pub fn name(&self) -> String {
        match self {
            Self::Rgba8888 => "RGBA8888".into(),
            Self::Abgr8888 => "ABGR8888".into(),
            Self::Rgb888 => "RGB888".into(),
            Self::Bgr888 => "BGR888".into(),
            Self::Bgra8888 => "BGRA8888".into(),
            Self::Bgrx8888 => "BGRX8888".into(),
            Self::Dxt1 => "DXT1".into(),
            Self::Dxt3 => "DXT3".into(),
            Self::Dxt5 => "DXT5".into(),
            Self::Unknown(id) => format!("Format({id})"),
        }
    }

    fn mip_byte_size(self, w: u32, h: u32) -> Option<usize> {
        let w = w.max(1) as usize;
        let h = h.max(1) as usize;
        match self {
            Self::Rgba8888 | Self::Abgr8888 | Self::Bgra8888 | Self::Bgrx8888 => Some(w * h * 4),
            Self::Rgb888 | Self::Bgr888 => Some(w * h * 3),
            Self::Dxt1 => Some(w.div_ceil(4) * h.div_ceil(4) * 8),
            Self::Dxt3 | Self::Dxt5 => Some(w.div_ceil(4) * h.div_ceil(4) * 16),
            Self::Unknown(_) => None,
        }
    }
}

/// Metadata parsed from a `.tth` header (fast, does not require decompressing `.ttz`).
#[derive(Debug, Clone)]
pub struct TthInfo {
    pub width: u16,
    pub height: u16,
    pub mip_count: u8,
    pub format: VtfFormat,
    pub vtf_chunk_size: u32,
    pub total_vtf_size: u32,
    pub ttz_compressed_size: u32,
}

/// Decoded RGBA8 image from a VTMB `.tth`/`.ttz` texture pair.
#[derive(Debug, Clone)]
pub struct DecodedTexture {
    pub width: u32,
    pub height: u32,
    pub format: VtfFormat,
    pub rgba: Vec<u8>,
}

/// Parses `.tth` header metadata without decompressing `.ttz`.
pub fn inspect_tth(tth: &[u8]) -> Result<TthInfo, TthError> {
    let (vtf_chunk_offset, mip_count, vtf_chunk_size, total_vtf_size, ttz_compressed_size) =
        parse_tth_envelope(tth)?;
    let vtf_hdr = &tth[vtf_chunk_offset..vtf_chunk_offset + vtf_chunk_size as usize];
    if vtf_hdr.len() < 56 || &vtf_hdr[0..4] != b"VTF\0" {
        return Err(TthError::InvalidVtfMagic);
    }
    let width = u16::from_le_bytes([vtf_hdr[16], vtf_hdr[17]]);
    let height = u16::from_le_bytes([vtf_hdr[18], vtf_hdr[19]]);
    let fmt_id = i32::from_le_bytes([vtf_hdr[52], vtf_hdr[53], vtf_hdr[54], vtf_hdr[55]]);
    Ok(TthInfo {
        width,
        height,
        mip_count,
        format: VtfFormat::from_id(fmt_id),
        vtf_chunk_size,
        total_vtf_size,
        ttz_compressed_size,
    })
}

/// More bytes than any texture has: 4096 x 4096 pixels with everything smaller, several times.
const LARGEST: usize = 256 << 20;

/// Reconstructs the full VTF 7.1 byte stream from `.tth` and optional `.ttz` bytes.
pub fn reconstruct_vtf(tth: &[u8], ttz: Option<&[u8]>) -> Result<Vec<u8>, TthError> {
    let (vtf_chunk_offset, _mip_count, vtf_chunk_size, total_vtf_size, ttz_compressed_size) =
        parse_tth_envelope(tth)?;

    // the numbers in a damaged file must not decide how much memory is taken
    let mut vtf = Vec::with_capacity((total_vtf_size as usize).min(LARGEST / 4));
    vtf.extend_from_slice(&tth[vtf_chunk_offset..vtf_chunk_offset + vtf_chunk_size as usize]);

    if ttz_compressed_size > 0 {
        let ttz_bytes = ttz.ok_or(TthError::TruncatedTtz {
            needed: ttz_compressed_size as usize,
            actual: 0,
        })?;
        if ttz_bytes.len() < ttz_compressed_size as usize {
            return Err(TthError::TruncatedTtz {
                needed: ttz_compressed_size as usize,
                actual: ttz_bytes.len(),
            });
        }
        let decoder = ZlibDecoder::new(&ttz_bytes[..ttz_compressed_size as usize]);
        decoder.take(LARGEST as u64).read_to_end(&mut vtf)?;
    }

    if vtf.len() < 64 || &vtf[0..4] != b"VTF\0" {
        return Err(TthError::InvalidVtfMagic);
    }
    Ok(vtf)
}

/// A compressed texture as the file has it, largest version first, down to one pixel.
#[derive(Debug, Clone)]
pub struct PackedTexture {
    pub width: u32,
    pub height: u32,
    pub format: VtfFormat,
    pub mips: Vec<Vec<u8>>,
}

/// Takes a compressed texture out of a VTF without unpacking it. `None` if it is of another kind
/// or lacks its smaller versions.
pub fn packed_mips(vtf: &[u8]) -> Option<PackedTexture> {
    const CUBE_MAP: u32 = 0x4000;
    if vtf.len() < 64 || &vtf[0..4] != b"VTF\0" {
        return None;
    }
    let short = |at: usize| u32::from(u16::from_le_bytes([vtf[at], vtf[at + 1]]));
    let long = |at: usize| u32::from_le_bytes([vtf[at], vtf[at + 1], vtf[at + 2], vtf[at + 3]]);
    let (width, height, flags, frames) = (short(16), short(18), long(20), short(24).max(1) as usize);
    let format = VtfFormat::from_id(long(52) as i32);
    let whole = |n: u32| n >= 4 && n % 4 == 0;
    let packed = matches!(format, VtfFormat::Dxt1 | VtfFormat::Dxt3 | VtfFormat::Dxt5);
    let levels = u32::BITS - width.max(height).leading_zeros();
    if !packed || !whole(width) || !whole(height) || flags & CUBE_MAP != 0 || u32::from(vtf[56]) != levels {
        return None;
    }
    // The largest version stands last; of a moving picture its last frame is taken.
    let mut end = vtf.len();
    let mut mips = Vec::with_capacity(levels as usize);
    for level in 0..levels {
        let size = format.mip_byte_size(width >> level, height >> level)?;
        mips.push(vtf.get(end.checked_sub(size)?..end)?.to_vec());
        end = end.checked_sub(size * frames)?;
    }
    Some(PackedTexture { width, height, format, mips })
}

/// Unpacks one version of a texture into RGBA8.
pub fn unpack(data: &[u8], width: u32, height: u32, format: VtfFormat) -> Option<Vec<u8>> {
    let enough = format.mip_byte_size(width, height).is_some_and(|n| data.len() >= n);
    enough.then(|| decode_pixels(data, width.max(1), height.max(1), format).ok()).flatten()
}

/// Decodes the highest-resolution mip of a `.tth`/`.ttz` texture pair into RGBA8.
pub fn decode_tth_ttz(tth: &[u8], ttz: Option<&[u8]>) -> Result<DecodedTexture, TthError> {
    let vtf = reconstruct_vtf(tth, ttz)?;
    decode_vtf(&vtf)
}

/// Decodes the highest-resolution mip of a standard VTF 7.x byte stream into RGBA8.
pub fn decode_vtf(vtf: &[u8]) -> Result<DecodedTexture, TthError> {
    if vtf.len() < 64 || &vtf[0..4] != b"VTF\0" {
        return Err(TthError::InvalidVtfMagic);
    }
    let width = u16::from_le_bytes([vtf[16], vtf[17]]) as u32;
    let height = u16::from_le_bytes([vtf[18], vtf[19]]) as u32;
    let fmt_id = i32::from_le_bytes([vtf[52], vtf[53], vtf[54], vtf[55]]);
    let format = VtfFormat::from_id(fmt_id);

    // Highest-resolution mip is stored LAST in VTF files (smallest -> largest).
    let Some(hi_size) = format.mip_byte_size(width, height) else {
        return Err(TthError::UnsupportedVtfFormat(fmt_id));
    };
    if vtf.len() < hi_size {
        return Err(TthError::TooSmall(vtf.len()));
    }
    let src = &vtf[vtf.len() - hi_size..];
    let rgba = decode_pixels(src, width, height, format)?;
    Ok(DecodedTexture {
        width,
        height,
        format,
        rgba,
    })
}

/// How a texture is kept and drawn, besides its pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextureKind {
    pub format: VtfFormat,
    pub flags: u32,
    /// How strong bumps are.
    pub bump: f32,
    /// More than one is a film.
    pub frames: u16,
    /// Only the full size, without smaller versions.
    pub single: bool,
}

impl TextureKind {
    const TRILINEAR: u32 = 0x2;
    const NORMAL_MAP: u32 = 0x80;
    const ONE_BIT_ALPHA: u32 = 0x1000;
    const EIGHT_BIT_ALPHA: u32 = 0x2000;
    const CUBE_MAP: u32 = 0x4000;

    /// As the game has most of them.
    pub fn new(alpha: bool) -> Self {
        Self { format: VtfFormat::Dxt1, flags: Self::TRILINEAR, bump: 1.0, frames: 1, single: false }.with_alpha(alpha)
    }

    /// How the texture in this VTF is kept.
    pub fn of(vtf: &[u8]) -> Option<Self> {
        if vtf.len() < 64 || &vtf[0..4] != b"VTF\0" {
            return None;
        }
        let long = |at: usize| u32::from_le_bytes([vtf[at], vtf[at + 1], vtf[at + 2], vtf[at + 3]]);
        let short = |at: usize| u16::from_le_bytes([vtf[at], vtf[at + 1]]);
        let single = vtf[56] <= 1 && short(16).max(short(18)) > 1;
        Some(Self { format: VtfFormat::from_id(long(52) as i32), flags: long(20), bump: f32::from_bits(long(48)), frames: short(24).max(1), single })
    }

    pub fn is_cube_map(&self) -> bool {
        self.flags & Self::CUBE_MAP != 0
    }

    pub fn is_normal_map(&self) -> bool {
        self.flags & Self::NORMAL_MAP != 0
    }

    /// The same for a picture that can be seen through, or for one that cannot.
    pub fn with_alpha(mut self, alpha: bool) -> Self {
        self.format = match (self.format.is_exact(), alpha) {
            (true, true) => VtfFormat::Bgra8888,
            (true, false) => VtfFormat::Bgr888,
            (false, true) => VtfFormat::Dxt5,
            (false, false) => VtfFormat::Dxt1,
        };
        self.flags &= !(Self::ONE_BIT_ALPHA | Self::EIGHT_BIT_ALPHA);
        if alpha {
            self.flags |= Self::EIGHT_BIT_ALPHA;
        }
        self
    }
}

/// The smallest versions of a texture stand in the `.tth` itself, so that something is there at once.
const AT_ONCE: usize = 3;

/// Writes a texture as the game has them: the `.tth`, and the `.ttz` with the larger versions packed.
/// `mips` begins with the largest and ends with one pixel, all in the format of `kind`.
/// `thumbnail` is 16 x 16 in DXT1.
pub fn pack_tth(width: u16, height: u16, kind: &TextureKind, mean: [f32; 3], thumbnail: &[u8], mips: &[Vec<u8>]) -> (Vec<u8>, Vec<u8>) {
    let mut vtf = Vec::new();
    vtf.extend(b"VTF\0");
    for n in [7u32, 1, 64] {
        vtf.extend(n.to_le_bytes());
    }
    vtf.extend(width.to_le_bytes());
    vtf.extend(height.to_le_bytes());
    vtf.extend(kind.flags.to_le_bytes());
    vtf.extend(1u16.to_le_bytes()); // one picture, not a film
    vtf.extend(0u16.to_le_bytes());
    vtf.extend([0; 4]);
    mean.iter().for_each(|c| vtf.extend(c.to_le_bytes()));
    vtf.extend([0; 4]);
    vtf.extend(kind.bump.to_le_bytes());
    vtf.extend(kind.format.id().to_le_bytes());
    vtf.push(mips.len() as u8);
    vtf.extend(13u32.to_le_bytes());
    vtf.extend([16, 16]);
    vtf.resize(64, 0);
    vtf.extend(thumbnail);

    let at_once = if mips.len() > AT_ONCE { AT_ONCE } else { 0 };
    let mut starts = Vec::new();
    let mut packed = ZlibEncoder::new(Vec::new(), Compression::default());
    let (mut at, mut larger) = (vtf.len(), 0);
    for (n, mip) in mips.iter().rev().enumerate() {
        starts.push(at);
        at += mip.len();
        if n < at_once {
            vtf.extend(mip);
        } else {
            larger += mip.len();
            packed.write_all(mip).expect("memory is always there to write to");
        }
    }
    let ttz = packed.finish().expect("memory is always there to write to");
    let mut tth = Vec::new();
    tth.extend(b"TTH\0");
    tth.extend([1, 0, mips.len() as u8, at_once as u8]);
    tth.extend((vtf.len() as u32).to_le_bytes());
    starts.iter().for_each(|s| tth.extend((*s as u64).to_le_bytes()));
    tth.extend(((vtf.len() + larger) as u32).to_le_bytes());
    tth.extend((ttz.len() as u32).to_le_bytes());
    tth.extend(vtf);
    (tth, ttz)
}

fn parse_tth_envelope(tth: &[u8]) -> Result<(usize, u8, u32, u32, u32), TthError> {
    if tth.len() < 20 {
        return Err(TthError::TooSmall(tth.len()));
    }
    if &tth[0..4] != b"TTH\0" {
        return Err(TthError::InvalidTthMagic);
    }
    let major = tth[4];
    let minor = tth[5];
    if major != 1 || minor != 0 {
        return Err(TthError::UnsupportedTthVersion(major, minor));
    }
    let mip_count = tth[6];
    let vtf_chunk_size = u32::from_le_bytes([tth[8], tth[9], tth[10], tth[11]]);
    let after_mips = 12 + (mip_count as usize) * 8;
    if tth.len() < after_mips + 8 {
        return Err(TthError::TooSmall(tth.len()));
    }
    let total_vtf_size = u32::from_le_bytes([
        tth[after_mips],
        tth[after_mips + 1],
        tth[after_mips + 2],
        tth[after_mips + 3],
    ]);
    let ttz_compressed_size = u32::from_le_bytes([
        tth[after_mips + 4],
        tth[after_mips + 5],
        tth[after_mips + 6],
        tth[after_mips + 7],
    ]);
    let vtf_chunk_offset = after_mips + 8;
    if tth.len() < vtf_chunk_offset + vtf_chunk_size as usize {
        return Err(TthError::TooSmall(tth.len()));
    }
    Ok((
        vtf_chunk_offset,
        mip_count,
        vtf_chunk_size,
        total_vtf_size,
        ttz_compressed_size,
    ))
}

fn decode_pixels(src: &[u8], w: u32, h: u32, fmt: VtfFormat) -> Result<Vec<u8>, TthError> {
    let pixels = (w as usize) * (h as usize);
    let mut out = vec![255u8; pixels * 4];
    match fmt {
        VtfFormat::Rgba8888 => out.copy_from_slice(&src[..pixels * 4]),
        VtfFormat::Abgr8888 => {
            for (dst, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                dst[0] = s[3];
                dst[1] = s[2];
                dst[2] = s[1];
                dst[3] = s[0];
            }
        }
        VtfFormat::Bgra8888 => {
            for (dst, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                dst[0] = s[2];
                dst[1] = s[1];
                dst[2] = s[0];
                dst[3] = s[3];
            }
        }
        VtfFormat::Bgrx8888 => {
            for (dst, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                dst[0] = s[2];
                dst[1] = s[1];
                dst[2] = s[0];
                dst[3] = 255;
            }
        }
        VtfFormat::Rgb888 => {
            for (dst, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(3)) {
                dst[0] = s[0];
                dst[1] = s[1];
                dst[2] = s[2];
                dst[3] = 255;
            }
        }
        VtfFormat::Bgr888 => {
            for (dst, s) in out.chunks_exact_mut(4).zip(src.chunks_exact(3)) {
                dst[0] = s[2];
                dst[1] = s[1];
                dst[2] = s[0];
                dst[3] = 255;
            }
        }
        VtfFormat::Dxt1 | VtfFormat::Dxt3 | VtfFormat::Dxt5 => decode_dxt(src, w as usize, h as usize, fmt, &mut out),
        VtfFormat::Unknown(id) => return Err(TthError::UnsupportedVtfFormat(id)),
    }
    Ok(out)
}

/// The 16 values of how much can be seen of a block's pixels.
fn block_alpha(block: &[u8], fmt: VtfFormat) -> [u8; 16] {
    let bits = block.iter().rev().fold(0u64, |n, b| n << 8 | u64::from(*b));
    if fmt == VtfFormat::Dxt3 {
        return std::array::from_fn(|i| (bits >> (i * 4) & 0xF) as u8 * 17);
    }
    let (a, b) = (u16::from(block[0]), u16::from(block[1]));
    let step = |n: u16| match n {
        0 => a,
        1 => b,
        n if a > b => ((8 - n) * a + (n - 1) * b) / 7,
        6 => 0,
        7 => 255,
        n => ((6 - n) * a + (n - 1) * b) / 5,
    };
    std::array::from_fn(|i| step((bits >> (16 + i * 3) & 0x7) as u16) as u8)
}

fn decode_dxt(src: &[u8], w: usize, h: usize, fmt: VtfFormat, out: &mut [u8]) {
    let has_alpha_block = fmt != VtfFormat::Dxt1;
    let block_bytes = if has_alpha_block { 16 } else { 8 };
    let bx_count = w.div_ceil(4);
    let by_count = h.div_ceil(4);
    for by in 0..by_count {
        for bx in 0..bx_count {
            let block_off = (by * bx_count + bx) * block_bytes;
            let color_off = if has_alpha_block { block_off + 8 } else { block_off };
            if color_off + 8 > src.len() {
                continue;
            }
            let alpha = has_alpha_block.then(|| block_alpha(&src[block_off..block_off + 8], fmt));
            let c0 = u16::from_le_bytes([src[color_off], src[color_off + 1]]);
            let c1 = u16::from_le_bytes([src[color_off + 2], src[color_off + 3]]);
            let bits = u32::from_le_bytes([
                src[color_off + 4],
                src[color_off + 5],
                src[color_off + 6],
                src[color_off + 7],
            ]);
            let rgb0 = rgb565_to_rgb8(c0);
            let rgb1 = rgb565_to_rgb8(c1);
            let palette = if c0 > c1 || has_alpha_block {
                [
                    [rgb0[0], rgb0[1], rgb0[2], 255],
                    [rgb1[0], rgb1[1], rgb1[2], 255],
                    [
                        ((2 * rgb0[0] as u16 + rgb1[0] as u16) / 3) as u8,
                        ((2 * rgb0[1] as u16 + rgb1[1] as u16) / 3) as u8,
                        ((2 * rgb0[2] as u16 + rgb1[2] as u16) / 3) as u8,
                        255,
                    ],
                    [
                        ((rgb0[0] as u16 + 2 * rgb1[0] as u16) / 3) as u8,
                        ((rgb0[1] as u16 + 2 * rgb1[1] as u16) / 3) as u8,
                        ((rgb0[2] as u16 + 2 * rgb1[2] as u16) / 3) as u8,
                        255,
                    ],
                ]
            } else {
                [
                    [rgb0[0], rgb0[1], rgb0[2], 255],
                    [rgb1[0], rgb1[1], rgb1[2], 255],
                    [
                        ((rgb0[0] as u16 + rgb1[0] as u16) / 2) as u8,
                        ((rgb0[1] as u16 + rgb1[1] as u16) / 2) as u8,
                        ((rgb0[2] as u16 + rgb1[2] as u16) / 2) as u8,
                        255,
                    ],
                    [0, 0, 0, 0],
                ]
            };

            for py in 0..4 {
                let y = by * 4 + py;
                if y >= h {
                    continue;
                }
                for px in 0..4 {
                    let x = bx * 4 + px;
                    if x >= w {
                        continue;
                    }
                    let idx = ((bits >> ((py * 4 + px) * 2)) & 0x3) as usize;
                    let dst = (y * w + x) * 4;
                    out[dst..dst + 4].copy_from_slice(&palette[idx]);
                    if let Some(alpha) = &alpha {
                        out[dst + 3] = alpha[py * 4 + px];
                    }
                }
            }
        }
    }
}

fn rgb565_to_rgb8(c: u16) -> [u8; 3] {
    let r = (((c >> 11) & 0x1F) * 255 / 31) as u8;
    let g = (((c >> 5) & 0x3F) * 255 / 63) as u8;
    let b = ((c & 0x1F) * 255 / 31) as u8;
    [r, g, b]
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn what_can_be_seen_through_is_read() {
        // 0 and 255 with the steps between them, once each way round
        let block = |a: u8, b: u8, steps: u64| -> [u8; 8] { (u64::from(a) | u64::from(b) << 8 | steps << 16).to_le_bytes() };
        let first = |b: &[u8], f| block_alpha(b, f)[..4].to_vec();
        let steps = 0 | 1 << 3 | 2 << 6 | 7 << 9;
        assert_eq!(first(&block(255, 0, steps), VtfFormat::Dxt5), [255, 0, 218, 36]);
        assert_eq!(first(&block(0, 250, steps), VtfFormat::Dxt5), [0, 250, 50, 255]);
        assert_eq!(first(&[0xF0, 0x08, 0, 0, 0, 0, 0, 0], VtfFormat::Dxt3), [0, 255, 136, 0]);
    }

    #[test]
    fn packed_textures_keep_their_smaller_versions() {
        let mut vtf = vec![0u8; 64];
        vtf[0..4].copy_from_slice(b"VTF\0");
        vtf[16] = 8;
        vtf[18] = 4;
        vtf[24] = 2; // frames
        vtf[52] = 13; // DXT1
        vtf[56] = 4; // 8x4, 4x2, 2x1, 1x1
        for (mip, blocks) in [(3u8, 1), (2, 1), (1, 1), (0, 2)] {
            for frame in 0..2u8 {
                vtf.extend(std::iter::repeat_n(mip * 16 + frame, blocks * 8));
            }
        }
        let t = packed_mips(&vtf).unwrap();
        assert_eq!(t.mips.iter().map(|m| (m[0], m.len())).collect::<Vec<_>>(), [(1, 16), (17, 8), (33, 8), (49, 8)]);
        assert_eq!(unpack(&t.mips[1], 4, 2, t.format).unwrap().len(), 4 * 2 * 4);
        vtf[56] = 1;
        assert!(packed_mips(&vtf).is_none());
    }

    #[test]
    fn decodes_synthetic_tth_ttz_rgba8() {
        // Minimal 64-byte VTF 7.1 header for a 2x2 RGBA8888 texture (1 mip = 16 bytes)
        let mut vtf_hdr = vec![0u8; 64];
        vtf_hdr[0..4].copy_from_slice(b"VTF\0");
        vtf_hdr[4..8].copy_from_slice(&7u32.to_le_bytes());
        vtf_hdr[8..12].copy_from_slice(&1u32.to_le_bytes());
        vtf_hdr[12..16].copy_from_slice(&64u32.to_le_bytes());
        vtf_hdr[16..18].copy_from_slice(&2u16.to_le_bytes()); // width
        vtf_hdr[18..20].copy_from_slice(&2u16.to_le_bytes()); // height
        vtf_hdr[52..56].copy_from_slice(&0i32.to_le_bytes()); // RGBA8888

        let pixels: [u8; 16] = [
            200, 30, 40, 255, 200, 30, 40, 255, 200, 30, 40, 255, 200, 30, 40, 255,
        ];
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&pixels).unwrap();
        let ttz = enc.finish().unwrap();

        let mut tth = Vec::new();
        tth.extend_from_slice(b"TTH\0");
        tth.push(1); // major
        tth.push(0); // minor
        tth.push(1); // mip_count
        tth.push(3); // aspect_ratio_type
        tth.extend_from_slice(&(vtf_hdr.len() as u32).to_le_bytes());
        tth.extend_from_slice(&0u64.to_le_bytes()); // 1 mip flag
        tth.extend_from_slice(&((vtf_hdr.len() + pixels.len()) as u32).to_le_bytes());
        tth.extend_from_slice(&(ttz.len() as u32).to_le_bytes());
        tth.extend_from_slice(&vtf_hdr);

        let info = inspect_tth(&tth).unwrap();
        assert_eq!((info.width, info.height), (2, 2));
        assert_eq!(info.format, VtfFormat::Rgba8888);

        let decoded = decode_tth_ttz(&tth, Some(&ttz)).unwrap();
        assert_eq!(decoded.rgba, pixels);
    }
}
