//! Ordinary pictures (PNG, JPG, TGA, BMP) as textures of the game, and the game's as pictures.

use std::path::Path;

use bck_formats::text::decode;
use bck_formats::tth::{TextureKind, VtfFormat, decode_vtf, inspect_tth, reconstruct_vtf};
use bck_formats::vmt::VmtMaterial;
use bck_project::assets::{Blend, shown_texture};
use bck_vfs::VirtualFs;
use image::imageops::{FilterType, replace, resize};
use image::{ImageFormat, RgbaImage};
use texpresso::Algorithm;

use crate::finer::{Restored, Walls, materials_showing, restored};
use crate::read::Picture;
use crate::texture::{fill_holes, has_holes, side, texture_as};

pub const ENDINGS: [&str; 5] = ["png", "jpg", "jpeg", "tga", "bmp"];
/// Only here the size of a texture says nothing. Walls, decals, sprites and the interface are
/// measured with its pixels: see `finer`.
const ANY_SIZE: &str = "models/";

/// Whether a file is a picture that can be read.
pub fn is_picture(file: &Path) -> bool {
    file.extension().and_then(|e| e.to_str()).is_some_and(|e| ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn open_picture(file: &Path) -> Result<RgbaImage, String> {
    Picture::File(file.to_owned()).open()
}

pub fn png(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// The texture that a file of the game is or shows, as its place below `materials/`.
pub fn texture_of(vfs: &VirtualFs, path: &str) -> Option<String> {
    let path = path.replace('\\', "/").to_ascii_lowercase();
    let (name, ending) = path.strip_prefix("materials/")?.rsplit_once('.')?;
    match ending {
        "tth" | "ttz" => Some(name.to_owned()),
        "vmt" => shown_texture(vfs, name).map(|t| t.0).filter(|t| vfs.get(&format!("materials/{t}.tth")).is_some()),
        _ => None,
    }
}

fn vtf(vfs: &VirtualFs, texture: &str) -> Result<Vec<u8>, String> {
    let tth = vfs.read(&format!("materials/{texture}.tth")).map_err(|_| format!("The game has no texture `{texture}`."))?;
    let ttz = vfs.read(&format!("materials/{texture}.ttz")).ok();
    reconstruct_vtf(&tth, ttz.as_deref()).map_err(|e| format!("The texture `{texture}` cannot be read: {e}"))
}

/// Whether the fourth channel of a texture says something else than what can be seen through: where
/// it shines or glows, or nothing at all.
fn is_mask(vfs: &VirtualFs, texture: &str) -> bool {
    // nearly always the material has the name of its texture
    if let Some((_, blend)) = shown_texture(vfs, texture).filter(|t| t.0 == texture && vfs.get(&format!("materials/{texture}.vmt")).is_some()) {
        return blend == Blend::Opaque;
    }
    let see_through = |(_, text): &(String, String)| {
        let m = VmtMaterial::parse(text);
        m.translucent || m.alpha_test || m.additive || m.decal
    };
    !materials_showing(vfs, texture).iter().any(see_through)
}

/// A texture of the game as a picture. What only says where it shines is left out: painting programs
/// would show it as holes.
pub fn texture_picture(vfs: &VirtualFs, texture: &str) -> Result<RgbaImage, String> {
    let t = decode_vtf(&vtf(vfs, texture)?).map_err(|e| format!("This texture cannot be shown: {e}"))?;
    let mut picture = RgbaImage::from_raw(t.width, t.height, t.rgba).ok_or("This texture is damaged.")?;
    if has_holes(&picture) && is_mask(vfs, texture) {
        picture.pixels_mut().for_each(|p| p.0[3] = 255);
    }
    Ok(picture)
}

/// A texture with another picture.
#[derive(Debug, Clone)]
pub struct Replaced {
    pub size: [u32; 2],
    /// Where in a mod, and what.
    pub files: Vec<(String, Vec<u8>)>,
    pub notes: Vec<String>,
}

/// Puts a picture in the place of a texture, kept in the same way as the old one.
pub fn replace_texture(vfs: &VirtualFs, texture: &str, picture: &RgbaImage) -> Result<Replaced, String> {
    let old = vtf(vfs, texture)?;
    let kind = TextureKind::of(&old).ok_or("The old texture is damaged.")?;
    if kind.is_cube_map() {
        return Err("This texture is a reflection of a whole room, seen in six directions: one picture cannot take its place.".into());
    }
    if kind.frames > 1 {
        return Err(format!("This texture is a film of {} pictures: one picture cannot take its place.", kind.frames));
    }
    if let VtfFormat::Unknown(_) = kind.format {
        return Err("This texture holds directions, not colors: a picture cannot take its place.".into());
    }
    let before = decode_vtf(&old).ok().and_then(|t| RgbaImage::from_raw(t.width, t.height, t.rgba)).ok_or("The old texture is damaged.")?;
    let mut notes = Vec::new();
    let free = texture.starts_with(ANY_SIZE);
    let (old_size, given) = ([before.width(), before.height()], [picture.width(), picture.height()]);
    let mut size = if free { given.map(side) } else { old_size };
    let mut files = Vec::new();
    if !free && let Some(walls) = Walls::of(vfs, texture) {
        let new = walls.size_for(old_size, given);
        if new != old_size && let Some(materials) = walls.files(new[0] as f32 / old_size[0] as f32) {
            (size, files) = (new, materials);
        }
    }
    if size != given {
        let why = if free || size != old_size { "" } else { ", like the old one: the game measures with it" };
        notes.push(format!("In the game it is {} x {} pixels large{why}.", size[0], size[1]));
    }
    if size[0] > old_size[0] && !free {
        notes.push(format!("That is {} times as fine as before, and as large on the walls.", size[0] / old_size[0]));
    }
    let mut new = picture.clone();
    if !has_holes(picture) && has_holes(&before) && is_mask(vfs, texture) {
        new = resize(&new, size[0], size[1], FilterType::Triangle);
        let mask = resize(&before, size[0], size[1], FilterType::Triangle);
        new.pixels_mut().zip(mask.pixels()).for_each(|(n, m)| n.0[3] = m.0[3]);
        notes.push("It shines in the same places as before.".into());
    }
    // where the picture can be seen through, not where a mask says something
    if has_holes(picture) {
        fill_holes(&mut new);
    }
    let kind = kind.with_alpha(has_holes(&new));
    let (tth, ttz) = texture_as(&new, &kind, size, Algorithm::ClusterFit);
    files.extend([(format!("materials/{texture}.tth"), tth), (format!("materials/{texture}.ttz"), ttz)]);
    Ok(Replaced { size, files, notes })
}

/// How to get the game's own picture back that a mod has replaced.
pub fn restore_texture(vfs: &VirtualFs, mod_dir: &Path, texture: &str) -> Restored {
    let path = format!("materials/{texture}.tth");
    let width = |bytes: Option<Vec<u8>>| bytes.and_then(|b| inspect_tth(&b).ok()).map_or(0, |i| i.width);
    let (now, before) = (width(vfs.read(&path).ok()), width(vfs.read_below(&path, mod_dir).ok()));
    restored(vfs, mod_dir, texture, now.max(1).into(), before.max(1).into())
}

/// A picture to hang on walls: a poster, a sign, graffiti.
#[derive(Debug, Clone, PartialEq)]
pub struct Poster {
    /// Its place below `materials/`.
    pub name: String,
    /// How wide it is on the wall, in units of the game.
    pub width: f32,
}

/// The files of a poster. Its texture has sides the game can use, so there is an empty edge around
/// it, and it keeps its proportions.
pub fn poster_files(picture: &RgbaImage, poster: &Poster) -> Vec<(String, Vec<u8>)> {
    const LONGEST: f32 = 512.0;
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let smaller = (LONGEST / w.max(h)).min(1.0);
    let part = [w, h].map(|s| ((s * smaller).round() as u32).max(1));
    let whole = part.map(|s| s.next_power_of_two().max(16));
    let mut canvas = RgbaImage::new(whole[0], whole[1]);
    let small = if part == [picture.width(), picture.height()] { picture.clone() } else { resize(picture, part[0], part[1], FilterType::Triangle) };
    replace(&mut canvas, &small, i64::from((whole[0] - part[0]) / 2), i64::from((whole[1] - part[1]) / 2));
    fill_holes(&mut canvas);
    let holes = has_holes(&canvas);
    let (tth, ttz) = texture_as(&canvas, &TextureKind::new(holes), whole, Algorithm::ClusterFit);
    let name = &poster.name;
    let see_through = if holes { "\t\"$translucent\" 1\r\n" } else { "" };
    let scale = poster.width / part[0] as f32;
    let vmt = format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{name}\"\r\n{see_through}\t\"$decal\" 1\r\n\t\"$decalscale\" {scale:.4}\r\n}}\r\n");
    vec![(format!("materials/{name}.vmt"), vmt.into_bytes()), (format!("materials/{name}.tth"), tth), (format!("materials/{name}.ttz"), ttz)]
}

/// How wide a poster is that is there already, if its picture has these proportions.
pub fn poster_width(vfs: &VirtualFs, name: &str, picture: &RgbaImage) -> Option<f32> {
    let vmt = VmtMaterial::parse(&decode(&vfs.read(&format!("materials/{name}.vmt")).ok()?));
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    Some(vmt.decal_scale? * (w * (512.0 / w.max(h)).min(1.0)).round())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_formats::tth::decode_tth_ttz;
    use image::Rgba;

    fn game(files: &[(&str, &[u8])]) -> (std::path::PathBuf, VirtualFs) {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!("bck-picture-{}-{}", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        for (path, bytes) in files {
            let path = root.join("Vampire").join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        (root, vfs)
    }

    #[test]
    fn a_picture_takes_the_place_of_a_texture() {
        // a wall that shines on its left half, and a frame of the interface
        let half = RgbaImage::from_fn(32, 32, |x, _| Rgba([90, 90, 90, if x < 16 { 0 } else { 255 }]));
        let (wall, wall_z) = texture_as(&half, &TextureKind { bump: 2.0, ..TextureKind::new(true) }, [32, 32], Algorithm::RangeFit);
        let single = TextureKind { flags: 0x30e, single: true, format: VtfFormat::Bgra8888, ..TextureKind::new(true) }.with_alpha(true);
        let (frame, frame_z) = texture_as(&half, &single, [32, 32], Algorithm::RangeFit);
        let (root, vfs) = game(&[
            ("materials/models/a/wall.tth", &wall),
            ("materials/models/a/wall.ttz", &wall_z),
            ("materials/models/a/wall.vmt", b"\"LightmappedGeneric\"\n{\n\"$basetexture\" \"Models/A/Wall\"\n\"$basealphaenvmapmask\" 1\n}\n"),
            ("materials/hud/frame.tth", &frame),
            ("materials/hud/frame.ttz", &frame_z),
            ("materials/hud/other.vmt", b"UnlitGeneric\n{\n\"$basetexture\" \"hud/frame\"\n\"$translucent\" 1\n}\n"),
        ]);
        assert_eq!(texture_of(&vfs, "materials/Models/A/wall.vmt").as_deref(), Some("models/a/wall"));
        assert_eq!(texture_of(&vfs, "materials/hud/other.vmt").as_deref(), Some("hud/frame"));
        assert_eq!(texture_of(&vfs, "models/a.mdl"), None);
        assert!(!has_holes(&texture_picture(&vfs, "models/a/wall").unwrap()) && has_holes(&texture_picture(&vfs, "hud/frame").unwrap()));

        let mut red = RgbaImage::from_pixel(100, 60, Rgba([200, 20, 20, 255]));
        let back = |r: &Replaced| {
            let t = decode_tth_ttz(&r.files[0].1, Some(&r.files[1].1)).unwrap();
            (TextureKind::of(&reconstruct_vtf(&r.files[0].1, Some(&r.files[1].1)).unwrap()).unwrap(), RgbaImage::from_raw(t.width, t.height, t.rgba).unwrap())
        };
        let new = replace_texture(&vfs, "models/a/wall", &red).unwrap();
        let (kind, picture) = back(&new);
        assert_eq!((new.size, new.notes.len(), kind.bump, kind.format), ([128, 64], 2, 2.0, VtfFormat::Dxt5));
        assert!(picture.get_pixel(5, 5).0[3] < 10 && picture.get_pixel(120, 5).0[3] > 245 && picture.get_pixel(60, 30).0[0] > 190);
        // where it does not shine the picture is as it was painted
        (0..60).for_each(|y| (0..20).for_each(|x| red.put_pixel(x, y, Rgba([20, 200, 20, 255]))));
        let green = back(&replace_texture(&vfs, "models/a/wall", &red).unwrap()).1.get_pixel(5, 5).0;
        assert!(green[1] > 190 && green[0] < 30, "{green:?}");
        // of the interface: as large as before, and nothing shines through a full picture
        let new = replace_texture(&vfs, "hud/frame", &red).unwrap();
        let (kind, picture) = back(&new);
        assert_eq!((new.size, kind.single, kind.format, kind.flags), ([32, 32], true, VtfFormat::Bgr888, 0x30e));
        assert_eq!(picture.get_pixel(20, 3).0, [200, 20, 20, 255]);
        let r = replace_texture(&vfs, "hud/frame", &red).unwrap();
        assert!(r.notes[0].contains("32 x 32"), "{:?}", r.notes);
        assert!(replace_texture(&vfs, "a/none", &red).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_wall_gets_a_finer_picture_and_loses_it_again() {
        let red = RgbaImage::from_pixel(32, 32, Rgba([200, 20, 20, 255]));
        let (tth, ttz) = texture_as(&red, &TextureKind::new(false), [32, 32], Algorithm::RangeFit);
        let vmt = b"\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"Brick\\Wall\"\r\n}\r\n";
        let copy = bck_formats::pak::map_with_files(&[("materials/maps/a/brick/shown_1_2_3.vmt", vmt)]);
        let files: Vec<(&str, &[u8])> = vec![("materials/brick/wall.tth", &tth), ("materials/brick/wall.ttz", &ttz), ("materials/brick/shown.vmt", vmt), ("materials/models/x.vmt", b"VertexLitGeneric\n{\n$basetexture brick/wall\n}\n")];
        let (root, _) = game(&files);
        let mods = bck_vfs::blse_mods_dir(&root);
        let folder = mods.join("m");
        std::fs::create_dir_all(&folder).unwrap();
        let mount = || {
            let mut vfs = VirtualFs::new();
            vfs.mount_game_dir(&root, None).unwrap();
            vfs
        };
        let fine = RgbaImage::from_pixel(130, 128, Rgba([20, 200, 20, 255]));
        let new = replace_texture(&mount(), "brick/wall", &fine).unwrap();
        assert_eq!((new.size, new.files.len()), ([128, 128], 3), "{:?}", new.notes);
        assert!(String::from_utf8_lossy(&new.files[0].1).contains("scale 4 4") && new.notes[1].contains("4 times"));
        bck_project::write_into_mod(&mount(), "m", &new.files).unwrap();
        // the same again changes nothing, a coarser one goes back
        assert_eq!(replace_texture(&mount(), "brick/wall", &fine).unwrap().files[0].0, "materials/brick/wall.tth");
        let coarse = replace_texture(&mount(), "brick/wall", &red).unwrap();
        assert!(coarse.size == [32, 32] && String::from_utf8_lossy(&coarse.files[0].1).contains("scale 1 1"));
        let back = restore_texture(&mount(), &folder, "brick/wall");
        assert_eq!((back.remove.len(), back.write.len()), (3, 0));
        // a material that was changed in the mod in other ways stays
        std::fs::write(folder.join("materials/brick/shown.vmt"), new.files[0].1.iter().copied().chain(*b"// mine\r\nx").collect::<Vec<_>>()).unwrap();
        let back = restore_texture(&mount(), &folder, "brick/wall");
        assert!(back.remove.len() == 2 && String::from_utf8_lossy(&back.write[0].1).contains("scale 1 1"));
        // a map that has the whole material itself would show it too large
        std::fs::remove_dir_all(&folder).unwrap();
        std::fs::create_dir_all(root.join("Vampire/maps")).unwrap();
        std::fs::write(root.join("Vampire/maps/a.bsp"), copy).unwrap();
        assert_eq!(replace_texture(&mount(), "brick/wall", &fine).unwrap().size, [32, 32]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// `BCK_GAME=... cargo test -p bck-import how_many -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the game"]
    fn how_many_walls_can_be_finer() {
        let mut vfs = VirtualFs::new();
        let root = std::path::PathBuf::from(std::env::var("BCK_GAME").unwrap());
        vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
        let folders = ["brick/", "concrete/", "plaster/", "wood/", "tile/", "metal/", "ground/", "decals/", "stone/", "carpet/", "sprites/", "hud/"];
        for folder in folders {
            let start = std::time::Instant::now();
            let all: Vec<&str> = vfs.entries().filter_map(|e| e.path.strip_prefix("materials/")?.strip_suffix(".tth")).filter(|t| t.starts_with(folder)).collect();
            let some: Vec<&&str> = all.iter().step_by((all.len() / 12).max(1)).collect();
            let not: Vec<&&&str> = some.iter().filter(|t| Walls::of(&vfs, t).is_none()).collect();
            println!("{folder}: {} of {} cannot, {:?} each: {not:?}", not.len(), some.len(), start.elapsed() / some.len().max(1) as u32);
        }
    }

    #[test]
    fn a_poster_keeps_its_proportions() {
        let red = RgbaImage::from_pixel(600, 800, Rgba([200, 20, 20, 255]));
        let poster = Poster { name: "decals/m/a".into(), width: 48.0 };
        let files = poster_files(&red, &poster);
        let t = decode_tth_ttz(&files[1].1, Some(&files[2].1)).unwrap();
        assert_eq!((t.width, t.height), (384u32.next_power_of_two(), 512));
        let at = |x: usize| &t.rgba[(256 * t.width as usize + x) * 4..][..4];
        assert_eq!((at(10)[3], at(256)[3]), (0, 255));
        let vmt = String::from_utf8(files[0].1.clone()).unwrap();
        assert!(vmt.contains("$translucent") && vmt.contains("\"$decalscale\" 0.1250"), "{vmt}");
        let (root, vfs) = game(&[("materials/decals/m/a.vmt", vmt.as_bytes())]);
        assert_eq!(poster_width(&vfs, "decals/m/a", &red), Some(48.0));
        std::fs::remove_dir_all(root).unwrap();
    }
}
