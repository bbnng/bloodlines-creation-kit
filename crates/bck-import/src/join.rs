//! A model of the game and a new mesh on the same bones as one model: parts of the old one stay, with
//! their facial movements and eyes, others are hidden, and the new ones come beside them.

use std::collections::HashSet;

use crate::flex::{Directions, Move, written};

/// A row for a model, a part of it and so on in the `.mdl` file.
const MODEL: usize = 224;
const MESH: usize = 60;
const VERTEX: usize = 44;
const EYE: usize = 140;
const TEXTURE: usize = 20;

pub fn u32_at(d: &[u8], at: usize) -> Option<usize> {
    d.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

pub fn u16_at(d: &[u8], at: usize) -> Option<usize> {
    d.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

pub fn put(d: &mut [u8], at: usize, v: usize) -> Option<()> {
    d.get_mut(at..at + 4)?.copy_from_slice(&u32::try_from(v).ok()?.to_le_bytes());
    Some(())
}

/// A distance that may go backwards, as the files count from the row it stands in.
fn way(d: &mut [u8], row: usize, field: usize, to: usize) -> Option<()> {
    let by = i32::try_from(to as i64 - row as i64).ok()?;
    d.get_mut(row + field..row + field + 4)?.copy_from_slice(&by.to_le_bytes());
    Some(())
}

fn whither(d: &[u8], row: usize, field: usize) -> Option<usize> {
    let by = u32_at(d, row + field)? as u32 as i32;
    usize::try_from(row as i64 + i64::from(by)).ok()
}

fn floats<const N: usize>(d: &[u8], at: usize) -> Option<[f32; N]> {
    let b = d.get(at..at + N * 4)?;
    Some(std::array::from_fn(|i| f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])))
}

pub fn put_floats(d: &mut [u8], at: usize, v: &[f32]) -> Option<()> {
    for (i, f) in v.iter().enumerate() {
        d.get_mut(at + i * 4..at + i * 4 + 4)?.copy_from_slice(&f.to_le_bytes());
    }
    Some(())
}

/// A part of the old model with one material.
#[derive(Debug, Clone)]
pub struct Part {
    /// Its number in the file with the triangles: body part and mesh.
    at: (usize, usize),
    /// Where it stands in the `.mdl` file.
    row: usize,
    model: usize,
    pub material: usize,
    /// How many facial movements move it.
    pub flexes: usize,
    pub eye: bool,
    /// Its first vertex, from the start of the file, and how many there are.
    first: usize,
    count: usize,
    pub triangles: Vec<[u16; 3]>,
}

/// One vertex as the file has it.
#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub at: glam::Vec3,
    pub normal: glam::Vec3,
    pub uv: glam::Vec2,
}

impl Part {
    /// Where it stands in the `.mdl` file.
    pub fn row(&self) -> usize {
        self.row
    }

    #[cfg(test)]
    pub fn with_moves(row: usize, flexes: usize) -> Self {
        Self { at: (0, 0), row, model: 0, material: 0, flexes, eye: false, first: 0, count: 0, triangles: Vec::new() }
    }

    pub fn points(&self, mdl: &[u8]) -> Option<Vec<Point>> {
        let one = |i: usize| {
            let [x, y, z, a, b, c, u, v] = floats::<8>(mdl, self.first + i * VERTEX + 12)?;
            Some(Point { at: [x, y, z].into(), normal: [a, b, c].into(), uv: [u, v].into() })
        };
        (0..self.count).map(one).collect()
    }

    /// Three shares and four bones; the fourth share is what is left.
    pub fn held(&self, mdl: &[u8], i: usize) -> Option<Vec<(u16, f32)>> {
        let row = self.first + i * VERTEX;
        let count = usize::from(mdl.get(row + 3)? % 5).max(1);
        let mut left = 1.0f32;
        (0..count)
            .map(|n| {
                let share = if n + 1 == count { left } else { f32::from(*mdl.get(row + n)?) / 255.0 };
                left = (left - share).max(0.0);
                Some((u16_at(mdl, row + 4 + n * 2)? as u16, share))
            })
            .collect()
    }
}

/// Every triangle of the finest look: its part, its corners, and where these are in the file.
fn triangles(vtx: &[u8], mut each: impl FnMut((usize, usize), [u16; 3], [usize; 3])) -> Option<()> {
    let bodies = u32_at(vtx, 32)?;
    for body in 0..u32_at(vtx, 28)? {
        let row = bodies + body * 8;
        let model = whither(vtx, row, 4)?;
        let lod = whither(vtx, model, 4)?;
        let meshes = whither(vtx, lod, 4)?;
        for mesh in 0..u32_at(vtx, lod)? {
            let row = meshes + mesh * 8;
            let groups = whither(vtx, row, 4)?;
            for group in (0..u16_at(vtx, row)?).map(|g| groups + g * 20) {
                let fixed = vtx.get(group + 6)? & 0x10 != 0;
                let (vertices, order, strips) = (whither(vtx, group, 8)?, whither(vtx, group, 12)?, whither(vtx, group, 16)?);
                let vertex = |i: usize| u16_at(vtx, if fixed { vertices + i * 2 } else { vertices + i * 12 + 10 }).map(|v| v as u16);
                for strip in (0..u16_at(vtx, group + 4)?).map(|s| strips + s * 16) {
                    if vtx.get(strip + 9)? & 6 != 0 {
                        return None; // pieces with four corners: no character has them
                    }
                    let (count, start) = (u16_at(vtx, strip)?, u16_at(vtx, strip + 2)?);
                    for t in (start..start + count / 3 * 3).step_by(3) {
                        let slots = [0, 1, 2].map(|k| order + (t + k) * 2);
                        let [a, b, c] = slots.map(|s| u16_at(vtx, s).and_then(vertex));
                        each((body, mesh), [a?, b?, c?], slots);
                    }
                }
            }
        }
    }
    Some(())
}

/// The parts of a character. `None`: it is made in a way that is not understood.
pub fn parts(mdl: &[u8], vtx: &[u8]) -> Option<Vec<Part>> {
    let mut out = Vec::new();
    let bodies = u32_at(mdl, 324)?;
    for body in 0..u32_at(mdl, 320)? {
        let row = bodies + body * 16;
        let model = whither(mdl, row, 12)?;
        if u32_at(mdl, row + 4)? == 0 {
            continue;
        }
        if u32_at(mdl, model + 156)? != 0 {
            return None; // packed vertices know no bones
        }
        let (meshes, vertices) = (whither(mdl, model, 140)?, whither(mdl, model, 148)?);
        for mesh in 0..u32_at(mdl, model + 136)? {
            let row = meshes + mesh * MESH;
            out.push(Part {
                at: (body, mesh),
                row,
                model,
                material: u32_at(mdl, row)?,
                flexes: u32_at(mdl, row + 16)?,
                eye: u32_at(mdl, row + 24)? == 1,
                first: vertices + u32_at(mdl, row + 12)? * VERTEX,
                count: u32_at(mdl, row + 8)?,
                triangles: Vec::new(),
            });
        }
    }
    triangles(vtx, |at, corners, _| {
        if let Some(p) = out.iter_mut().find(|p| p.at == at) {
            p.triangles.push(corners);
        }
    })?;
    Some(out)
}

/// What becomes of a part of the old model.
#[derive(Debug, Clone, Default)]
pub struct Stay {
    /// Vertices that are somewhere else now, with their new directions.
    pub moved: Vec<(usize, glam::Vec3, glam::Vec3)>,
    /// Triangles that are not there any more, with their corners in order.
    pub gone: HashSet<[u16; 3]>,
    /// The new material it wears, by its number among the new ones.
    pub wears: Option<usize>,
    /// Where the front of an eye was and where it goes, in the space of its bone, and how much larger it is.
    pub eye: Option<(glam::Vec3, glam::Vec3, f32)>,
}

pub fn sorted(mut t: [u16; 3]) -> [u16; 3] {
    t.sort_unstable();
    t
}

/// Whether two models have the same bones in the same order.
pub fn same_bones(a: &[u8], b: &[u8]) -> bool {
    let bones = |d: &[u8]| -> Option<Vec<Vec<u8>>> {
        let table = u32_at(d, 0xF4)?;
        (0..u32_at(d, 0xF0)?).map(|i| Some(d.get(whither(d, table + i * 0xA0, 0)?..)?.split(|b| *b == 0).next()?.to_ascii_lowercase())).collect()
    };
    bones(a).is_some_and(|a| Some(a) == bones(b))
}

/// A material of the new parts.
#[derive(Debug, Clone, PartialEq)]
pub enum Wear {
    /// One the old model has, by its number there.
    Old(usize),
    /// A new one: its name.
    New(String),
}

/// The facial movements of a point, by its place and direction.
pub type Lend<'a> = dyn Fn(glam::Vec3, glam::Vec3) -> Vec<(usize, glam::Vec3, glam::Vec3)> + 'a;

/// Gives the new parts of a model at `base` the movements that `lend` knows for their points.
/// `heads` are the movements without points.
pub fn lend_moves(out: &mut Vec<u8>, base: usize, new: &[u8], heads: &[Move], lend: &Lend) -> Option<()> {
    let directions = Directions::new();
    let table = u32_at(new, 324)?;
    for model in (0..u32_at(new, 320)?).map(|i| table + i * 16) {
        let model = whither(new, model, 12)?;
        let (meshes, vertices) = (whither(new, model, 140)?, whither(new, model, 148)?);
        for row in (0..u32_at(new, model + 136)?).map(|m| meshes + m * MESH) {
            if u32_at(new, row + 16)? == 0 {
                continue;
            }
            let mut moves = heads.to_vec();
            let first = vertices + u32_at(new, row + 12)? * VERTEX;
            for i in 0..u32_at(new, row + 8)? {
                let [x, y, z, a, b, c] = floats(new, first + i * VERTEX + 12)?;
                for (m, way, light) in lend([x, y, z].into(), [a, b, c].into()) {
                    moves.get_mut(m)?.points.insert(u16::try_from(i).ok()?, (way, light));
                }
            }
            moves.retain(|m| !m.points.is_empty());
            out.resize(out.len().next_multiple_of(16), 0);
            let at = out.len();
            out.extend(written(&moves, &directions));
            put(out, base + row + 16, moves.len())?;
            way(out, base + row, 20, at)?;
        }
    }
    Some(())
}

/// The new `.mdl` file. `stays` has a row for each part, `None` for those that go; `wears` are the
/// materials of the new parts, each with the name the compiler knew it by.
pub fn join_mdl(old: &[u8], parts: &[Part], stays: &[Option<Stay>], new: Option<&[u8]>, wears: &[(String, Wear)], folder: &str, lend: Option<(&[Move], &Lend)>) -> Option<Vec<u8>> {
    let mut out = old.to_vec();
    for (part, stay) in parts.iter().zip(stays) {
        let Some(stay) = stay else { continue };
        for (i, at, normal) in &stay.moved {
            let row = part.first + i * VERTEX;
            put_floats(&mut out, row + 12, &at.to_array())?;
            put_floats(&mut out, row + 24, &normal.to_array())?;
        }
        if let Some((from, to, larger)) = stay.eye {
            let row = whither(old, part.model, 196)? + u32_at(old, part.row + 28)? * EYE;
            let middle = glam::Vec3::from(floats::<3>(old, row + 8)?);
            put_floats(&mut out, row + 8, &(to + (middle - from) * larger).to_array())?;
            let [radius] = floats(old, row + 24)?;
            put_floats(&mut out, row + 24, &[radius * larger])?;
            let [iris] = floats(old, row + 60)?; // one through its size
            put_floats(&mut out, row + 60, &[iris / larger])?;
        }
    }
    let align = |out: &mut Vec<u8>| out.resize(out.len().next_multiple_of(64), 0);
    align(&mut out);
    let base = out.len();
    if let Some(new) = new {
        out.extend_from_slice(new);
        align(&mut out);
    }

    // ---- materials: the old ones, then the new ones
    let (count, table) = (u32_at(old, 292)?, u32_at(old, 296)?);
    let fresh: Vec<&String> = wears.iter().filter_map(|w| if let Wear::New(n) = &w.1 { Some(n) } else { None }).collect();
    let textures = out.len();
    out.resize(textures + (count + fresh.len()) * TEXTURE, 0);
    for i in 0..count {
        let row = textures + i * TEXTURE;
        out.copy_within(table + i * TEXTURE..table + (i + 1) * TEXTURE, row);
        way(&mut out, row, 0, whither(old, table + i * TEXTURE, 0)?)?;
    }
    for (i, name) in fresh.iter().enumerate() {
        let row = textures + (count + i) * TEXTURE;
        let at = out.len();
        out.extend(name.bytes().chain([0]));
        way(&mut out, row, 0, at)?;
        put_floats(&mut out, row + 16, &[0.25])?;
    }
    align(&mut out);
    put(&mut out, 292, count + fresh.len())?;
    put(&mut out, 296, textures)?;

    // ---- their folders
    let (count_folders, table) = (u32_at(old, 300)?, u32_at(old, 304)?);
    let at = out.len();
    out.extend(folder.bytes().chain([0]));
    align(&mut out);
    let folders = out.len();
    for i in 0..count_folders {
        let to = u32_at(old, table + i * 4)?;
        out.extend((to as u32).to_le_bytes());
    }
    out.extend((at as u32).to_le_bytes());
    align(&mut out);
    put(&mut out, 300, count_folders + 1)?;
    put(&mut out, 304, folders)?;

    // ---- which material a part wears in each skin
    let (wide, skins, table) = (u32_at(old, 308)?, u32_at(old, 312)?.max(1), u32_at(old, 316)?);
    let place = out.len();
    let known = u32_at(old, 312)? > 0;
    for skin in 0..skins {
        let row = |i: usize| if known { u16_at(old, table + (skin * wide + i) * 2) } else { Some(i) };
        for i in 0..wide {
            out.extend((row(i)? as u16).to_le_bytes());
        }
        let mut next = count;
        for (_, wear) in wears {
            let texture = match wear {
                Wear::Old(i) => row(*i)?,
                Wear::New(_) => {
                    next += 1;
                    next - 1
                }
            };
            out.extend((texture as u16).to_le_bytes());
        }
    }
    align(&mut out);
    put(&mut out, 308, wide + wears.len())?;
    put(&mut out, 312, skins)?;
    put(&mut out, 316, place)?;
    for (part, stay) in parts.iter().zip(stays) {
        if let Some(wears) = stay.as_ref().and_then(|s| s.wears) {
            put(&mut out, part.row, wide + wears)?;
        }
    }

    // ---- the bodies side by side
    let bones = u32_at(old, 0xF0)?;
    let (count, table) = (u32_at(old, 320)?, u32_at(old, 324)?);
    let more = new.map_or(Some(0), |n| u32_at(n, 320))?;
    let bodies = out.len();
    out.resize(bodies + (count + more) * 16, 0);
    for i in 0..count {
        let from = table + i * 16;
        out.copy_within(from..from + 16, bodies + i * 16);
        way(&mut out, bodies + i * 16, 0, whither(old, from, 0)?)?;
        way(&mut out, bodies + i * 16, 12, whither(old, from, 12)?)?;
    }
    if let Some(new) = new {
        let mut used = vec![false; bones];
        let own: Vec<Option<usize>> = {
            // the compiler puts the materials into an order of its own
            let table = u32_at(new, 296)?;
            let skins = u32_at(new, 316)?;
            (0..u32_at(new, 308)?)
                .map(|i| {
                    let texture = u16_at(new, skins + i * 2)?;
                    let at = whither(new, table + texture * TEXTURE, 0)?;
                    let name = String::from_utf8_lossy(new.get(at..)?.split(|b| *b == 0).next()?).to_ascii_lowercase();
                    Some(wears.iter().position(|w| w.0 == name))
                })
                .collect::<Option<_>>()?
        };
        let table = u32_at(new, 324)?;
        for i in 0..more {
            let (from, row) = (table + i * 16, bodies + (count + i) * 16);
            out.copy_within(base + from..base + from + 16, row);
            way(&mut out, row, 0, base + whither(new, from, 0)?)?;
            let model = whither(new, from, 12)?;
            way(&mut out, row, 12, base + model)?;
            put(&mut out, row + 8, 1)?;
            for model in (0..u32_at(new, from + 4)?).map(|m| model + m * MODEL) {
                if u32_at(new, model + 156)? != 0 {
                    return None;
                }
                let meshes = whither(new, model, 140)?;
                for mesh in (0..u32_at(new, model + 136)?).map(|m| meshes + m * MESH) {
                    put(&mut out, base + mesh, wide + (*own.get(u32_at(new, mesh)?)?)?)?;
                }
                hung(new, model, &mut out[base..], &mut used)?;
            }
        }
        let table = u32_at(old, 0xF4)?;
        for i in used.iter().enumerate().filter(|u| *u.1).map(|u| u.0) {
            let flags = table + i * 0xA0 + 0x88;
            let with = u32_at(&out, flags)? | 0x10; // it moves vertices
            put(&mut out, flags, with)?;
        }
    }
    put(&mut out, 320, count + more)?;
    put(&mut out, 324, bodies)?;
    if let (Some(new), Some((heads, lend))) = (new, lend) {
        lend_moves(&mut out, base, new, heads, lend)?;
    }
    align(&mut out);
    let length = out.len();
    put(&mut out, 140, length)?;
    Some(out)
}

/// Lets the vertices of a new model tell how many bones they hang on, and notes which.
pub fn hung(new: &[u8], model: usize, out: &mut [u8], used: &mut [bool]) -> Option<()> {
    let vertices = whither(new, model, 148)?;
    for v in (0..u32_at(new, model + 144)?).map(|i| vertices + i * VERTEX) {
        let shares = new.get(v..v + 12)?;
        let fourth = 255 - shares[..3].iter().map(|s| usize::from(*s)).sum::<usize>().min(255);
        let count = shares[..3].iter().take_while(|s| **s > 0).count() + usize::from(fourth > 0);
        let count = count.clamp(1, 4);
        *out.get_mut(v + 3)? = 20 + count as u8;
        for n in 0..count {
            *used.get_mut(u16_at(shares, 4 + n * 2)?)? = true;
        }
    }
    Some(())
}

/// The triangle file for it.
pub fn join_vtx(old: &[u8], parts: &[Part], stays: &[Option<Stay>], new: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut out = old.to_vec();
    let mut other = false;
    triangles(old, |at, corners, slots| {
        let gone = parts.iter().zip(stays).find(|p| p.0.at == at).and_then(|p| p.1.as_ref()).is_some_and(|s| s.gone.contains(&sorted(corners)));
        if gone {
            // no area, so nothing is drawn
            let first = [out[slots[0]], out[slots[0] + 1]];
            slots.iter().for_each(|s| out[*s..*s + 2].copy_from_slice(&first));
            other = true;
        }
    })?;
    let (levels, bodies, count) = (u32_at(old, 20)?, u32_at(old, 32)?, u32_at(old, 28)?);
    for (part, stay) in parts.iter().zip(stays) {
        if stay.is_none() {
            let lod = whither(old, whither(old, bodies + part.at.0 * 8, 4)?, 4)?;
            let row = whither(old, lod, 4)? + part.at.1 * 8;
            out.get_mut(row..row + 2)?.fill(0);
        }
        other |= stay.as_ref().is_none_or(|s| !s.moved.is_empty());
    }
    let align = |out: &mut Vec<u8>| out.resize(out.len().next_multiple_of(16), 0);
    align(&mut out);
    let base = out.len();
    if let Some(new) = new {
        if u32_at(new, 0)? != 107 {
            return None;
        }
        out.extend_from_slice(new);
        align(&mut out);
        for at in [8, 10] {
            let most = u16_at(old, at)?.max(u16_at(new, at)?);
            out.get_mut(at..at + 2)?.copy_from_slice(&(most as u16).to_le_bytes());
        }
        put(&mut out, 12, u32_at(old, 12)?.max(u32_at(new, 12)?))?;
    }
    // looks from far away are made from the old shape: the finest one takes their place
    let same_from_afar = |out: &mut Vec<u8>, model: usize| {
        let near = whither(out, model, 4)?;
        let (meshes, table) = (u32_at(out, near)?, whither(out, near, 4)?);
        let old_model = whither(old, bodies, 4)?;
        let ways = whither(old, old_model, 4)?;
        let rows = out.len();
        for level in 0..levels {
            let from = u32_at(old, ways + level.min(u32_at(old, old_model)?.max(1) - 1) * 12 + 8)?;
            let row = out.len();
            out.resize(row + 12, 0);
            put(out, row, meshes)?;
            way(out, row, 4, table)?;
            put(out, row + 8, from)?;
        }
        put(out, model, levels)?;
        way(out, model, 4, rows)
    };
    if other {
        for body in 0..count {
            let model = whither(old, bodies + body * 8, 4)?;
            if u32_at(old, bodies + body * 8)? > 0 {
                same_from_afar(&mut out, model)?;
            }
        }
        let swaps = u32_at(old, 24)?;
        (0..levels).try_for_each(|l| put(&mut out, swaps + l * 8, 0))?;
    }
    if let Some(new) = new {
        let more = u32_at(new, 28)?;
        let table = u32_at(new, 32)?;
        for body in 0..more {
            let model = whither(new, table + body * 8, 4)?;
            same_from_afar(&mut out, base + model)?;
        }
        align(&mut out);
        let rows = out.len();
        for (i, (from, start)) in (0..count).map(|b| (bodies + b * 8, 0)).chain((0..more).map(|b| (table + b * 8, base))).enumerate() {
            let source = if start == 0 { old } else { new };
            out.resize(rows + (i + 1) * 8, 0);
            put(&mut out, rows + i * 8, u32_at(source, from)?)?;
            way(&mut out, rows + i * 8, 4, start + whither(source, from, 4)?)?;
        }
        put(&mut out, 28, count + more)?;
        put(&mut out, 32, rows)?;
    }
    Some(out)
}
