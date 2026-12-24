//! Writing a picture as a texture of the game: a `.tth` with the smallest versions, and a `.ttz`
//! with the rest, packed.

use std::borrow::Cow;

use bck_formats::tth::{TextureKind, VtfFormat, pack_tth};
use image::imageops::{FilterType, resize};
use image::{Rgba, RgbaImage};
use texpresso::{Algorithm, Format, Params};

/// Larger ones are made smaller: the game's own are 512 at most, and memory is short.
const LARGEST: u32 = 1024;
const SMALLEST: u32 = 16;

/// Whether anything of the picture can be seen through.
pub fn has_holes(image: &RgbaImage) -> bool {
    image.pixels().any(|p| p.0[3] < 250)
}

pub fn plain(color: [f32; 4]) -> RgbaImage {
    // colors in these files are linear, textures are not
    let shown = |c: f32| (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
    RgbaImage::from_pixel(SMALLEST, SMALLEST, Rgba([shown(color[0]), shown(color[1]), shown(color[2]), 255]))
}

/// The nearest size the game can use.
pub fn side(n: u32) -> u32 {
    let below = 1 << n.max(1).ilog2();
    let near = if n - below > below / 2 { below * 2 } else { below };
    near.clamp(SMALLEST, LARGEST)
}

/// The `.tth` and the `.ttz` of a picture.
pub fn texture(image: &RgbaImage, holes: bool) -> (Vec<u8>, Vec<u8>) {
    let mut image = Cow::Borrowed(image);
    if holes {
        fill_holes(image.to_mut());
    }
    texture_as(&image, &TextureKind::new(holes), [side(image.width()), side(image.height())], Algorithm::RangeFit)
}

/// The same with everything said: how it is kept, its size, and with how much care it is packed.
pub fn texture_as(image: &RgbaImage, kind: &TextureKind, [width, height]: [u32; 2], care: Algorithm) -> (Vec<u8>, Vec<u8>) {
    let mut now = if (width, height) == image.dimensions() { image.clone() } else { resize(image, width, height, FilterType::Triangle) };
    let pack = |image: &RgbaImage| {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let format = match kind.format {
            VtfFormat::Bgra8888 => return image.pixels().flat_map(|p| [p.0[2], p.0[1], p.0[0], p.0[3]]).collect(),
            VtfFormat::Bgr888 => return image.pixels().flat_map(|p| [p.0[2], p.0[1], p.0[0]]).collect(),
            VtfFormat::Dxt5 => Format::Bc3,
            _ => Format::Bc1,
        };
        let mut out = vec![0; format.compressed_size(w, h)];
        format.compress(image.as_raw(), w, h, Params { algorithm: care, ..Default::default() }, &mut out);
        out
    };
    let small = resize(&now, 16, 16, FilterType::Triangle);
    let mut mips = Vec::new();
    loop {
        mips.push(pack(&now));
        let (w, h) = now.dimensions();
        if kind.single || w == 1 && h == 1 {
            break;
        }
        now = resize(&now, (w / 2).max(1), (h / 2).max(1), FilterType::Triangle);
    }
    let mut thumbnail = vec![0; Format::Bc1.compressed_size(16, 16)];
    Format::Bc1.compress(small.as_raw(), 16, 16, Params::default(), &mut thumbnail);
    let total = (small.width() * small.height()) as f32;
    let mean = [0, 1, 2].map(|c| small.pixels().map(|p| (f32::from(p.0[c]) / 255.0).powf(2.2)).sum::<f32>() / total);
    pack_tth(width as u16, height as u16, kind, mean, &thumbnail, &mips)
}

/// Gives pixels nobody sees the color of what is near them. Painting programs leave them black or
/// white, and seen from afar that would be a line around everything.
pub fn fill_holes(image: &mut RgbaImage) {
    if !image.pixels().any(|p| p.0[3] == 0) {
        return;
    }
    // each version half as large, a color counting as much as it can be seen
    let mut levels: Vec<(u32, u32, Vec<[f32; 4]>)> = Vec::new();
    let first = image.pixels().map(|p| {
        let a = f32::from(p.0[3]);
        [f32::from(p.0[0]) * a, f32::from(p.0[1]) * a, f32::from(p.0[2]) * a, a]
    });
    levels.push((image.width(), image.height(), first.collect()));
    while let Some((w, h, all)) = levels.last().filter(|l| l.0 > 1 || l.1 > 1) {
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let mut next = vec![[0.0f32; 4]; (nw * nh) as usize];
        for (i, p) in all.iter().enumerate() {
            let (x, y) = (i as u32 % w / 2, i as u32 / w / 2);
            (0..4).for_each(|c| next[(y * nw + x) as usize][c] += p[c]);
        }
        levels.push((nw, nh, next));
    }
    for (x, y, p) in image.enumerate_pixels_mut().filter(|(.., p)| p.0[3] == 0) {
        let near = levels.iter().enumerate().skip(1).map(|(n, (w, _, all))| all[((y >> n) * w + (x >> n)) as usize]).find(|p| p[3] > 0.0);
        if let Some(near) = near {
            (0..3).for_each(|c| p.0[c] = (near[c] / near[3]).round() as u8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_formats::tth::{decode_tth_ttz, inspect_tth, packed_mips, reconstruct_vtf};

    #[test]
    fn a_picture_comes_back() {
        assert_eq!([1, 100, 512, 700, 900, 5000].map(side), [16, 128, 512, 512, 1024, 1024]);
        let mut image = RgbaImage::from_fn(64, 32, |x, _| if x < 32 { Rgba([200, 30, 30, 255]) } else { Rgba([20, 40, 180, 255]) });
        for holes in [false, true] {
            if holes {
                image.put_pixel(0, 0, Rgba([0, 0, 0, 0]));
            }
            assert_eq!(has_holes(&image), holes);
            let (tth, ttz) = texture(&image, holes);
            let info = inspect_tth(&tth).unwrap();
            assert_eq!((info.width, info.height, info.mip_count), (64, 32, 7));
            assert_eq!(packed_mips(&reconstruct_vtf(&tth, Some(&ttz)).unwrap()).unwrap().mips.len(), 7);
            let back = decode_tth_ttz(&tth, Some(&ttz)).unwrap();
            let at = |x: usize, y: usize| &back.rgba[(y * 64 + x) * 4..][..3];
            let close = |a: &[u8], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12);
            assert!(close(at(10, 20), [200, 30, 30]) && close(at(50, 5), [20, 40, 180]), "{:?} {:?}", at(10, 20), at(50, 5));
        }
        // pixel for pixel, in one size, as the inventory has them
        let kind = TextureKind { flags: 0x30e, single: true, format: VtfFormat::Bgra8888, ..TextureKind::new(true) }.with_alpha(true);
        fill_holes(&mut image);
        let (tth, ttz) = texture_as(&image, &kind, [64, 32], Algorithm::RangeFit);
        let vtf = reconstruct_vtf(&tth, Some(&ttz)).unwrap();
        assert_eq!(TextureKind::of(&vtf), Some(TextureKind { flags: 0x230e, ..kind }));
        let back = decode_tth_ttz(&tth, Some(&ttz)).unwrap();
        // what cannot be seen has the color of what is beside it
        assert_eq!((&back.rgba[..4], &back.rgba[4..8]), (&[200, 30, 30, 0][..], &[200, 30, 30, 255][..]));
        let plain = plain([1.0, 0.2, 0.0, 1.0]);
        assert_eq!(plain.get_pixel(3, 3).0, [255, 123, 0, 255]);
    }
}
