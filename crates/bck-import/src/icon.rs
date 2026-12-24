//! The small picture of an item in the inventory and at merchants, drawn like the game's own: the
//! thing at a slant on a red ground.

use bck_project::assets::Assets;
use bck_vfs::VirtualFs;
use glam::{Mat3, Vec2, Vec3};
use image::imageops::{FilterType, crop_imm, replace, resize};
use image::{Rgba, RgbaImage};

use crate::blender::Look;
use crate::read::Source;
use crate::texture::{fill_holes, has_holes, plain, texture};
use crate::weapon::{Hold, Weapon};

/// The part of the texture that is shown.
const SIZE: [u32; 2] = [100, 64];
/// Drawn so much larger first, for smooth edges.
const FINE: u32 = 4;
/// Kept free on each side.
const MARGIN: f32 = 6.0;
const FOLDER: &str = "hud/inventory_images";

/// What the pictures of the game's weapons have in common: their ground.
fn ground(vfs: &VirtualFs) -> RgbaImage {
    let mut names: Vec<String> = vfs
        .entries()
        .filter_map(|e| Some(e.path.strip_prefix("materials/")?.strip_suffix("_sel.vmt")?.to_owned()))
        .filter(|n| n.starts_with(&format!("{FOLDER}/weapons_")))
        .collect();
    names.sort();
    let mut assets = Assets::default();
    let looks = names.iter().take(40).filter_map(|n| Look::of(vfs, &mut assets, n).picture);
    // the ones on red
    let all: Vec<RgbaImage> = looks.filter(|p| p.dimensions() == (128, 64) && p.get_pixel(2, 2).0[0] > 150 && p.get_pixel(2, 2).0[1] < 30).collect();
    RgbaImage::from_fn(SIZE[0], SIZE[1], |x, y| {
        if all.len() < 5 {
            return Rgba([70, 0, 0, 255]);
        }
        let middle = |c: usize| {
            let mut values: Vec<u8> = all.iter().map(|p| p.get_pixel(x, y).0[c]).collect();
            values.sort_unstable();
            values[values.len() / 2]
        };
        Rgba([middle(0), middle(1), middle(2), 255])
    })
}

struct Corner {
    /// To the right and down in pixels, and towards the viewer.
    at: Vec3,
    light: f32,
    uv: Vec2,
}

/// The thing alone, on nothing.
fn draw(source: &Source, view: impl Fn(Vec3) -> Vec3, turn: Mat3) -> RgbaImage {
    let (width, height) = (SIZE[0] * FINE, SIZE[1] * FINE);
    let all = || source.parts.iter().flat_map(|p| p.1.iter().flatten()).map(|v| view(v.at));
    let (lo, hi) = crate::fit::bounds(all());
    let room = Vec2::new(SIZE[0] as f32 - 2.0 * MARGIN, SIZE[1] as f32 - 2.0 * MARGIN) * FINE as f32;
    let scale = (room.x / (hi.x - lo.x).max(1e-4)).min(room.y / (hi.y - lo.y).max(1e-4));
    let middle = (lo + hi) * 0.5;
    let sun = Vec3::new(-0.45, 0.65, 0.6).normalize();
    let mut out = RgbaImage::new(width, height);
    let mut depth = vec![f32::NEG_INFINITY; (width * height) as usize];
    for (material, triangles) in &source.parts {
        let m = &source.materials[*material];
        let picture = m.picture.as_ref().and_then(|p| p.open().ok()).unwrap_or_else(|| plain(m.color));
        let holes = m.see_through && has_holes(&picture);
        // about as fine as it is drawn, so that it does not flicker from pixel to pixel
        let picture = if picture.width().max(picture.height()) > 256 { resize(&picture, picture.width().min(256), picture.height().min(256), FilterType::Triangle) } else { picture };
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        for t in triangles {
            let [a, b, c] = [&t[0], &t[1], &t[2]].map(|v| {
                let p = (view(v.at) - middle) * scale;
                let n = turn * v.normal;
                let n = if n.z < 0.0 { -n } else { n };
                let shine = (n.dot((sun + Vec3::Z).normalize())).max(0.0).powi(24) * 0.5;
                Corner { at: Vec3::new(p.x + width as f32 * 0.5, height as f32 * 0.5 - p.y, p.z), light: 0.8 + 0.7 * n.dot(sun).max(0.0) + shine, uv: v.uv }
            });
            let area = (b.at - a.at).truncate().perp_dot((c.at - a.at).truncate());
            if area.abs() < 1e-6 {
                continue;
            }
            let from = a.at.min(b.at).min(c.at).floor().max(Vec3::ZERO);
            let to = a.at.max(b.at).max(c.at).ceil();
            for y in from.y as u32..(to.y.max(0.0) as u32).min(height) {
                for x in from.x as u32..(to.x.max(0.0) as u32).min(width) {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let share = |q: &Corner, r: &Corner| (q.at.truncate() - p).perp_dot(r.at.truncate() - p) / area;
                    let (u, v, w0) = (share(&b, &c), share(&c, &a), share(&a, &b));
                    if u < 0.0 || v < 0.0 || w0 < 0.0 {
                        continue;
                    }
                    let mix = |f: fn(&Corner) -> f32| f(&a) * u + f(&b) * v + f(&c) * w0;
                    let (z, place) = (mix(|c| c.at.z), (y * width + x) as usize);
                    if z <= depth[place] {
                        continue;
                    }
                    let (tu, tv) = (mix(|c| c.uv.x).rem_euclid(1.0), mix(|c| c.uv.y).rem_euclid(1.0));
                    let color = picture.get_pixel(((tu * w) as u32).min(picture.width() - 1), ((tv * h) as u32).min(picture.height() - 1)).0;
                    if holes && color[3] < 128 {
                        continue;
                    }
                    depth[place] = z;
                    let light = mix(|c| c.light);
                    let lit = |c: u8| (f32::from(c) * light).min(255.0) as u8;
                    out.put_pixel(x, y, Rgba([lit(color[0]), lit(color[1]), lit(color[2]), 255]));
                }
            }
        }
    }
    out
}

/// The thing on the game's ground, as a texture of 128 by 64.
pub fn icon(vfs: &VirtualFs, source: &Source, weapon: &Weapon, hold: &Hold) -> RgbaImage {
    let (along, through) = weapon.axes();
    // its length to the right, its broad side to the viewer
    let up = if weapon.gun { Vec3::Z } else { through.cross(along) };
    let flat = Mat3::from_cols(along, up, along.cross(up)).transpose();
    let (lo, hi) = crate::fit::bounds(source.parts.iter().flat_map(|p| p.1.iter().flatten()).map(|v| flat * hold.turn * v.at));
    let long = (hi.x - lo.x) / (hi.y - lo.y).max(1e-4);
    // long things go from corner to corner, short ones nearly level
    let slant = (8.0 + (long - 1.2).clamp(0.0, 3.0) * 7.0).to_radians();
    let turn = Mat3::from_rotation_z(slant) * Mat3::from_rotation_y(-0.3) * Mat3::from_rotation_x(0.2) * flat * hold.turn;
    on_ground(vfs, &draw(source, |v| turn * v, turn))
}

/// A picture from a painting program as an item's small one. What stands free gets the game's
/// ground; a full picture is cut to the right proportions.
pub fn own_icon(vfs: &VirtualFs, picture: &RgbaImage) -> RgbaImage {
    let (w, h) = (SIZE[0] * FINE, SIZE[1] * FINE);
    let seen = || picture.enumerate_pixels().filter(|p| p.2.0[3] > 8);
    let (x0, y0) = seen().fold((u32::MAX, u32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let (x1, y1) = seen().fold((0, 0), |a, p| (a.0.max(p.0 + 1), a.1.max(p.1 + 1)));
    if has_holes(picture) && x1 > x0 {
        let mut thing = crop_imm(picture, x0, y0, x1 - x0, y1 - y0).to_image();
        fill_holes(&mut thing);
        let room = [w, h].map(|s| s as f32 - 2.0 * MARGIN * 0.5 * FINE as f32);
        let scale = (room[0] / thing.width() as f32).min(room[1] / thing.height() as f32);
        let size = [thing.width(), thing.height()].map(|s| ((s as f32 * scale).round() as u32).max(1));
        let thing = resize(&thing, size[0], size[1], FilterType::Triangle);
        let mut whole = RgbaImage::new(w, h);
        replace(&mut whole, &thing, i64::from((w - size[0]) / 2), i64::from((h - size[1]) / 2));
        return on_ground(vfs, &whole);
    }
    let (pw, ph) = picture.dimensions();
    let part = [pw.min(ph * SIZE[0] / SIZE[1]).max(1), ph.min(pw * SIZE[1] / SIZE[0]).max(1)];
    let part = crop_imm(picture, (pw - part[0]) / 2, (ph - part[1]) / 2, part[0], part[1]).to_image();
    let mut out = RgbaImage::from_pixel(128, 64, Rgba([0, 0, 0, 255]));
    replace(&mut out, &resize(&part, SIZE[0], SIZE[1], FilterType::Triangle), 0, 0);
    out
}

/// A thing that stands free, on the ground of the game's pictures, as a texture of 128 by 64.
fn on_ground(vfs: &VirtualFs, thing: &RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::from_pixel(128, 64, Rgba([0, 0, 0, 255]));
    let under = ground(vfs);
    let cover: Vec<f32> = (0..SIZE[0] * SIZE[1])
        .map(|i| {
            let (x, y) = (i % SIZE[0] * FINE, i / SIZE[0] * FINE);
            let all = (0..FINE * FINE).map(|n| f32::from(thing.get_pixel(x + n % FINE, y + n / FINE).0[3]));
            all.sum::<f32>() / (255 * FINE * FINE) as f32
        })
        .collect();
    let covered = |x: i32, y: i32| if x < 0 || y < 0 || x >= SIZE[0] as i32 || y >= SIZE[1] as i32 { 0.0 } else { cover[(y as u32 * SIZE[0] + x as u32) as usize] };
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            // a soft shadow sets it off from the ground
            let near = (-2..=2).flat_map(|dy| (-2..=2).map(move |dx| (dx, dy))).map(|(dx, dy)| covered(x as i32 + dx, y as i32 + dy)).sum::<f32>() / 25.0;
            let cover = covered(x as i32, y as i32);
            let ground = under.get_pixel(x, y).0;
            let mut color = [0.0; 3];
            for n in 0..FINE * FINE {
                let p = thing.get_pixel(x * FINE + n % FINE, y * FINE + n / FINE).0;
                (0..3).for_each(|c| color[c] += f32::from(p[c]) * f32::from(p[3]) / (255 * FINE * FINE) as f32);
            }
            let mixed = [0, 1, 2].map(|c| (color[c] + f32::from(ground[c]) * (1.0 - cover) * (1.0 - near * 0.8)).min(255.0) as u8);
            out.put_pixel(x, y, Rgba([mixed[0], mixed[1], mixed[2], 255]));
        }
    }
    out
}

/// The picture's name for the item's file, and its files: one for the list, one for the chosen place.
pub fn icon_files(picture: &RgbaImage, name: &str) -> (String, Vec<(String, Vec<u8>)>) {
    let (tth, ttz) = texture(picture, false);
    let base = format!("{FOLDER}/{name}");
    let vmt = |clear: u8| format!("\"UnlitGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{base}\"\r\n\t\"$translucent\" {clear}\r\n\t\"$additive\" 0\r\n\t\"$vertexcolor\" 1\r\n\t\"$ignorez\" 1\r\n}}\r\n").into_bytes();
    let files = vec![
        (format!("materials/{base}.vmt"), vmt(1)),
        (format!("materials/{base}_sel.vmt"), vmt(0)),
        (format!("materials/{base}.tth"), tth),
        (format!("materials/{base}.ttz"), ttz),
    ];
    (base, files)
}
