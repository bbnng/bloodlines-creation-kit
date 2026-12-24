//! A new mesh in a model of the game: its bones, animations and everything else stay as they are.

use crate::join::{hung, put, same_bones, u32_at};

const BONE: usize = 0xA0;
const BONE_FLAGS: usize = 0x88;
/// A bone that moves vertices.
const MOVES_MESH: u32 = 0x10;
const TEXTURE_PATHS: usize = 300;
const MODEL: usize = 224;

/// Puts the mesh and the materials of `new` into `old`. Both are `.mdl` files with the same bones
/// in the same order; the triangle files beside `new` belong to the result.
pub fn graft(old: &[u8], new: &[u8]) -> Result<Vec<u8>, String> {
    if !same_bones(old, new) {
        return Err("The model compiler changed the bones, so the mesh does not fit the game's model.".into());
    }
    joined(old, new).ok_or_else(|| "The game's model has something in it that is not understood.".into())
}

fn joined(old: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    let mut out = old.to_vec();
    out.resize(out.len().next_multiple_of(64), 0);
    let at = out.len();
    out.extend_from_slice(new);

    // materials, their folders, the table of skins, the mesh: counts stay, places move
    for count in [292, 300, 320] {
        put(&mut out, count, u32_at(new, count)?)?;
    }
    put(&mut out, 308, u32_at(new, 308)?)?;
    put(&mut out, 312, u32_at(new, 312)?)?;
    for place in [296, 304, 316, 324] {
        put(&mut out, place, u32_at(new, place)? + at)?;
    }
    // the folders are the one list that counts from the start of the file
    let folders = u32_at(new, TEXTURE_PATHS + 4)?;
    for i in 0..u32_at(new, TEXTURE_PATHS)? {
        put(&mut out, at + folders + i * 4, u32_at(new, folders + i * 4)? + at)?;
    }

    // vertices tell how many bones they hang on
    let mut used = vec![false; u32_at(old, 0xF0)?];
    let parts = u32_at(new, 324)?;
    for part in (0..u32_at(new, 320)?).map(|i| parts + i * 16) {
        let models = part + u32_at(new, part + 12)?;
        for model in (0..u32_at(new, part + 4)?).map(|i| models + i * MODEL) {
            if u32_at(new, model + 156)? != 0 {
                return None; // packed vertices know no bones
            }
            hung(new, model, &mut out[at..], &mut used)?;
        }
    }
    let table = u32_at(old, 0xF4)?;
    for i in used.iter().enumerate().filter(|u| *u.1).map(|u| u.0) {
        let flags = table + i * BONE + BONE_FLAGS;
        let with = u32_at(&out, flags)? | MOVES_MESH as usize;
        put(&mut out, flags, with)?;
    }
    // the triangle files name the model they belong to by this number
    out[8..12].copy_from_slice(new.get(8..12)?);
    let length = out.len();
    put(&mut out, 140, length)?;
    Some(out)
}
