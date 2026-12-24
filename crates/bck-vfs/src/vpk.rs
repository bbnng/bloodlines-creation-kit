//! Troika Games VTMB `.vpk` archive reader and writer (`pack000.vpk`–`pack999.vpk`).
//!
//! Layout (all integers little-endian):
//! - `[0 .. dir_offset]`: contiguous raw uncompressed file payloads
//! - `[dir_offset .. EOF - 9]`: `file_count` directory entries:
//!   - `name_len: u32`
//!   - `name: [u8; name_len]` (ASCII/CP1252 path)
//!   - `offset: u32`
//!   - `length: u32`
//! - `[EOF - 9 .. EOF]`: 9-byte footer:
//!   - `file_count: u32`
//!   - `dir_offset: u32`
//!   - `version: u8` (must be `0`)

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::{VfsError, normalize_path};

const FOOTER_SIZE: u64 = 9;

#[derive(Debug, Clone)]
pub struct VpkEntry {
    pub path: String,
    pub offset: u32,
    pub length: u32,
}

#[derive(Debug, Clone)]
pub struct VpkArchive {
    pub archive_index: u32,
    pub archive_name: String,
    pub file_path: PathBuf,
    pub entries: Vec<VpkEntry>,
}

impl VpkArchive {
    /// Parses a Troika VTMB `.vpk` archive's footer and directory table.
    ///
    /// Returns `Ok(None)` for Troika directory-only index packs (`pack_type == 1`, e.g. `pack010.vpk`),
    /// since individual `pack000.vpk`–`pack009.vpk` archives (`pack_type == 0`) already carry
    /// their own directories and payloads.
    pub fn open(path: impl AsRef<Path>, archive_index: u32) -> Result<Option<Self>, VfsError> {
        let file_path = path.as_ref().to_path_buf();
        let archive_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("pack.vpk")
            .to_owned();

        let file = File::open(&file_path)?;
        let file_len = file.metadata()?.len();
        if file_len < FOOTER_SIZE {
            return Err(VfsError::InvalidVpk {
                path: file_path,
                reason: "file is smaller than 9-byte Troika VPK footer".into(),
            });
        }

        let mut reader = BufReader::new(file);
        reader.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))?;

        let mut footer = [0u8; 9];
        reader.read_exact(&mut footer)?;
        let file_count = u32::from_le_bytes([footer[0], footer[1], footer[2], footer[3]]);
        let dir_offset = u32::from_le_bytes([footer[4], footer[5], footer[6], footer[7]]);
        let pack_type = footer[8];

        if pack_type == 1 {
            // Troika directory-only master index (e.g. pack010.vpk) — skip cleanly.
            return Ok(None);
        }
        if pack_type != 0 {
            return Err(VfsError::InvalidVpk {
                path: file_path,
                reason: format!("unsupported Troika VPK type {pack_type} (expected 0 or 1)"),
            });
        }
        if (dir_offset as u64) > file_len - FOOTER_SIZE {
            return Err(VfsError::InvalidVpk {
                path: file_path,
                reason: format!("directory offset {dir_offset} exceeds archive size {file_len}"),
            });
        }

        reader.seek(SeekFrom::Start(dir_offset as u64))?;
        let mut entries = Vec::with_capacity(file_count.min(65_536) as usize);
        let mut buf4 = [0u8; 4];

        for _ in 0..file_count {
            reader.read_exact(&mut buf4)?;
            let name_len = u32::from_le_bytes(buf4) as usize;
            if name_len > 4096 {
                return Err(VfsError::InvalidVpk {
                    path: file_path,
                    reason: format!("implausible VPK entry path length {name_len}"),
                });
            }
            let mut name_bytes = vec![0u8; name_len];
            reader.read_exact(&mut name_bytes)?;
            let raw_name = String::from_utf8_lossy(&name_bytes);
            let path = normalize_path(&raw_name);

            reader.read_exact(&mut buf4)?;
            let offset = u32::from_le_bytes(buf4);
            reader.read_exact(&mut buf4)?;
            let length = u32::from_le_bytes(buf4);

            entries.push(VpkEntry {
                path,
                offset,
                length,
            });
        }

        Ok(Some(Self {
            archive_index,
            archive_name,
            file_path,
            entries,
        }))
    }

    /// Reads raw payload bytes from a Troika VPK file at `offset..offset+length`.
    pub fn read_slice(path: &Path, offset: u32, length: u32) -> Result<Vec<u8>, VfsError> {
        let mut file = File::open(path)?;
        if u64::from(offset) + u64::from(length) > file.metadata()?.len() {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        file.seek(SeekFrom::Start(offset as u64))?;
        let mut data = vec![0u8; length as usize];
        file.read_exact(&mut data)?;
        Ok(data)
    }

    /// Writes a Troika VTMB `.vpk` archive from `(relative_path, payload_bytes)` pairs.
    pub fn write(path: impl AsRef<Path>, files: &[(&str, &[u8])]) -> Result<(), VfsError> {
        let file = File::create(path.as_ref())?;
        let mut writer = BufWriter::new(file);

        let mut dir = Vec::with_capacity(files.len());
        let mut cursor: u32 = 0;

        for (rel_path, bytes) in files {
            writer.write_all(bytes)?;
            let len = u32::try_from(bytes.len()).map_err(|_| VfsError::InvalidVpk {
                path: path.as_ref().to_path_buf(),
                reason: "entry exceeds u32 length".into(),
            })?;
            dir.push((*rel_path, cursor, len));
            cursor = cursor.checked_add(len).ok_or_else(|| VfsError::InvalidVpk {
                path: path.as_ref().to_path_buf(),
                reason: "archive exceeds 4 GiB Troika VPK limit".into(),
            })?;
        }

        let dir_offset = cursor;
        for (rel_path, offset, length) in &dir {
            let path_bytes = rel_path.as_bytes();
            writer.write_all(&(path_bytes.len() as u32).to_le_bytes())?;
            writer.write_all(path_bytes)?;
            writer.write_all(&offset.to_le_bytes())?;
            writer.write_all(&length.to_le_bytes())?;
        }

        // 9-byte Troika footer: file_count, dir_offset, version(0)
        writer.write_all(&(dir.len() as u32).to_le_bytes())?;
        writer.write_all(&dir_offset.to_le_bytes())?;
        writer.write_all(&[0u8])?;
        writer.flush()?;
        Ok(())
    }
}

/// Parses `packNNN.vpk` archive numbers (case-insensitive), returning `Some(NNN)`.
pub fn parse_pack_index(file_name: &str) -> Option<u32> {
    let lower = file_name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".vpk")?;
    let digits = stem.strip_prefix("pack")?;
    if digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit()) {
        digits.parse::<u32>().ok()
    } else {
        None
    }
}
