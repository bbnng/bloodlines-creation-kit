//! The files a map carries inside itself: a `.zip` without packing at its end.

use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};

const LUMP: u64 = 40;

fn read(file: &mut impl Read, length: usize) -> Result<Vec<u8>> {
    let mut out = vec![0; length];
    file.read_exact(&mut out)?;
    Ok(out)
}

fn u16_at(b: &[u8], at: usize) -> usize {
    usize::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn u32_at(b: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))
}

/// The files of a map whose name `wanted` takes: name and content.
pub fn files_in_map(file: &mut (impl Read + Seek), wanted: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
    let damaged = || Error::from(ErrorKind::InvalidData);
    file.seek(SeekFrom::Start(8 + LUMP * 16))?;
    let head = read(file, 8)?;
    let (start, length) = (u32_at(&head, 0), u32_at(&head, 4));
    const END: u64 = 22;
    if length < END {
        return Ok(Vec::new());
    }
    // the list is at the end; a comment may follow
    let tail = length.min(END + 1024);
    file.seek(SeekFrom::Start(start + length - tail))?;
    let end = read(file, tail as usize)?;
    let at = (0..=end.len() - END as usize).rev().find(|i| end[*i..].starts_with(b"PK\x05\x06")).ok_or_else(damaged)?;
    let (size, list) = (u32_at(&end, at + 12), u32_at(&end, at + 16));
    if list + size > length {
        return Err(damaged());
    }
    file.seek(SeekFrom::Start(start + list))?;
    let list = read(file, size as usize)?;
    let mut out = Vec::new();
    let mut rest = &list[..];
    while rest.len() >= 46 && rest.starts_with(b"PK\x01\x02") {
        let (name, more) = (u16_at(rest, 28), u16_at(rest, 30) + u16_at(rest, 32));
        let whole = 46 + name + more;
        if rest.len() < whole {
            return Err(damaged());
        }
        let name = String::from_utf8_lossy(&rest[46..46 + name]).into_owned();
        if u16_at(rest, 10) == 0 && wanted(&name) {
            let (length_of_it, place) = (u32_at(rest, 24), start + u32_at(rest, 42));
            file.seek(SeekFrom::Start(place))?;
            let head = read(file, 30)?;
            if length_of_it > length {
                return Err(damaged());
            }
            file.seek(SeekFrom::Current((u16_at(&head, 26) + u16_at(&head, 28)) as i64))?;
            out.push((name, read(file, length_of_it as usize)?));
        }
        rest = &rest[whole..];
    }
    Ok(out)
}

/// A map file with nothing but these files in it, for tests.
pub fn map_with_files(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut body, mut list) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let place = body.len() as u32;
        let mut sizes = vec![0; 4];
        sizes.extend([bytes.len() as u32; 2].iter().flat_map(|n| n.to_le_bytes()));
        sizes.extend((name.len() as u16).to_le_bytes());
        sizes.extend([0, 0]);
        body.extend(b"PK\x03\x04\x0a\0\0\0\0\0\0\0\0\0");
        body.extend(&sizes);
        body.extend(name.bytes().chain(bytes.iter().copied()));
        list.extend(b"PK\x01\x02\x0a\0\x0a\0\0\0\0\0\0\0\0\0");
        list.extend(&sizes);
        list.extend([0; 10]);
        list.extend(place.to_le_bytes());
        list.extend(name.bytes());
    }
    let (at, size) = (body.len() as u32, list.len() as u32);
    body.extend(list);
    body.extend(b"PK\x05\x06\0\0\0\0");
    body.extend([files.len() as u16; 2].iter().flat_map(|n| n.to_le_bytes()));
    body.extend(size.to_le_bytes().into_iter().chain(at.to_le_bytes()).chain([0, 0]));
    let mut map = vec![0; 1036];
    map[..8].copy_from_slice(b"VBSP\x11\0\0\0");
    let lump = 8 + LUMP as usize * 16;
    map[lump..lump + 4].copy_from_slice(&1036u32.to_le_bytes());
    map[lump + 4..lump + 8].copy_from_slice(&(body.len() as u32).to_le_bytes());
    map.extend(body);
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_map_gives_out_its_files() {
        let map = map_with_files(&[("materials/a.vmt", b"one"), ("materials/b.vmt", b"three")]);
        let all = files_in_map(&mut Cursor::new(&map), |_| true).unwrap();
        assert_eq!(all, [("materials/a.vmt".to_owned(), b"one".to_vec()), ("materials/b.vmt".to_owned(), b"three".to_vec())]);
        assert_eq!(files_in_map(&mut Cursor::new(&map), |n| n.contains("b.")).unwrap().len(), 1);
        assert!(files_in_map(&mut Cursor::new(vec![0; 1036]), |_| true).unwrap().is_empty());
        for cut in 1040..map.len() {
            let _ = files_in_map(&mut Cursor::new(&map[..cut]), |_| true);
        }
    }
}
