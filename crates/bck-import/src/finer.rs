//! Finer pictures on walls. The game measures a wall with the pixels of its texture: twice as many
//! would be drawn twice as large. So the materials that show the texture say how much finer it is.

use std::fs::File;
use std::path::Path;

use bck_formats::pak::files_in_map;
use bck_formats::text::{decode, encode};
use bck_formats::vmt::{VmtMaterial, value, with_value};
use bck_project::assets::{material_key, parallel, strip_cubemap_prefix, texture_key};
use bck_vfs::{VfsSource, VirtualFs};

/// Larger ones cost more memory than the game has to spare.
const LARGEST: u32 = 2048;
const PLACE: &str = "$basetexturetransform";
const BUMP_PLACE: &str = "$bumptransform";
/// The second texture of ground that goes from one into another; it is measured with the first.
const SECOND_PLACE: &str = "$basetexturetransform2";
const DECAL: &str = "$decalscale";
/// What is drawn here is no wall: the size of its texture is its own.
const NO_WALLS: [&str; 9] = ["hud/", "interface/", "vgui/", "console/", "sprites/", "effects/", "particle/", "engine/", "debug/"];

fn all_materials(vfs: &VirtualFs) -> Vec<&str> {
    vfs.entries().map(|e| e.path.as_str()).filter(|p| p.len() > 4 && p[p.len() - 4..].eq_ignore_ascii_case(".vmt")).collect()
}

/// The materials that say themselves that they show a texture: path and text.
pub fn materials_showing(vfs: &VirtualFs, texture: &str) -> Vec<(String, String)> {
    let last = texture.rsplit('/').next().unwrap_or(texture);
    let found = parallel(&all_materials(vfs), |path| {
        let text = decode(&vfs.read(path).ok()?);
        if !text.to_ascii_lowercase().contains(last) {
            return None;
        }
        let shows = VmtMaterial::parse(&text).base_texture.is_some_and(|t| texture_key(&t) == texture);
        shows.then(|| ((*path).to_owned(), text))
    });
    found.into_iter().flatten().collect()
}

/// How a picture lies on a wall: how often it repeats, and how far it is moved.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lie {
    scale: [f32; 2],
    shift: [f32; 2],
}

impl Lie {
    fn of(text: &str, key: &str) -> Option<Self> {
        let Some(line) = value(text, key) else { return Some(Self { scale: [1.0; 2], shift: [0.0; 2] }) };
        let line = line.to_ascii_lowercase();
        let words: Vec<&str> = line.split_whitespace().collect();
        let ["center", cx, cy, "scale", sx, sy, "rotate", turn, "translate", tx, ty] = words[..] else { return None };
        let n = |s: &str| s.parse::<f32>().ok();
        let (center, scale, shift) = ([n(cx)?, n(cy)?], [n(sx)?, n(sy)?], [n(tx)?, n(ty)?]);
        // turned around a center it would have to be moved as well
        (n(turn)? == 0.0 && scale.iter().all(|s| *s > 0.0)).then(|| Self { scale, shift: [0, 1].map(|i| center[i] + shift[i] - scale[i] * center[i]) })
    }

    fn finer(self, times: f32) -> String {
        let [a, b] = self.scale.map(|s| s * times);
        format!("center 0 0 scale {a} {b} rotate 0 translate {} {}", self.shift[0], self.shift[1])
    }
}

/// Another way to write a material, for a texture that is so many `times` finer. `None` if it moves
/// its texture in a way of its own.
fn finer(text: &str, times: f32) -> Option<String> {
    let m = VmtMaterial::parse(text);
    if is_decal(&m) {
        let scale = m.decal_scale.unwrap_or(1.0) / times;
        return Some(with_value(text, DECAL, Some(&scale.to_string())));
    }
    let mut places = match m.shader.to_ascii_lowercase().as_str() {
        "lightmappedgeneric" | "unlitgeneric" => vec![PLACE],
        "worldvertextransition" if !m.properties.iter().any(|p| p.0.starts_with("$detail") || p.0.starts_with("$micro")) => vec![PLACE, SECOND_PLACE],
        _ => return None,
    };
    if m.bump_map.is_some() {
        places.push(BUMP_PLACE);
    }
    places.iter().try_fold(text.to_owned(), |out, key| {
        // named once more: something moves it while the game runs
        let named = text.split(|c: char| c.is_whitespace() || c == '"').filter(|w| w.eq_ignore_ascii_case(key)).count();
        if named > usize::from(value(text, key).is_some()) {
            return None;
        }
        Some(with_value(&out, key, Some(&Lie::of(text, key)?.finer(times))))
    })
}

fn is_decal(m: &VmtMaterial) -> bool {
    m.decal || m.decal_scale.is_some() || m.shader.eq_ignore_ascii_case("DecalModulate")
}

/// Whether two materials are the same but for how fine their texture is.
fn same(a: &str, b: &str) -> bool {
    let plain = |t: &str| {
        let t = [PLACE, SECOND_PLACE, BUMP_PLACE, DECAL].iter().fold(t.to_owned(), |t, key| with_value(&t, key, None));
        t.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    plain(a) == plain(b)
}

/// How a texture is used where its size counts.
pub struct Walls {
    materials: Vec<(String, String)>,
    /// How much finer it is already than what the walls are measured with.
    already: f32,
}

impl Walls {
    /// `None` if the texture has to stay as large as it is: it is drawn in other ways too, or a map
    /// has a material of its own that shows it.
    pub fn of(vfs: &VirtualFs, texture: &str) -> Option<Self> {
        let mut materials = materials_showing(vfs, texture);
        // on models the size does not count
        materials.retain(|(path, _)| !path.to_ascii_lowercase().starts_with("materials/models/"));
        let (_, first) = materials.first()?;
        if materials.iter().any(|(path, _)| NO_WALLS.iter().any(|n| material_key(path).starts_with(n))) {
            return None;
        }
        let already = match is_decal(&VmtMaterial::parse(first)) {
            true => 1.0,
            false => Lie::of(first, PLACE)?.scale[0].max(1.0),
        };
        let already = if already.log2().fract() == 0.0 { already } else { 1.0 };
        materials.iter().all(|(_, text)| finer(text, 1.0).is_some()).then_some(())?;
        (!in_a_map(vfs, texture, &materials)).then_some(Self { materials, already })
    }

    /// The size for a picture, in the proportions of the old one.
    pub fn size_for(&self, old: [u32; 2], picture: [u32; 2]) -> [u32; 2] {
        let already = self.already as u32;
        let mut size = if old.iter().all(|s| s % already == 0 && s / already >= 16) { old.map(|s| s / already) } else { old };
        // three quarters of the way to the next size are worth it
        while (0..2).any(|i| picture[i] * 2 > size[i] * 3) && size.iter().all(|s| s * 2 <= LARGEST) {
            size = size.map(|s| s * 2);
        }
        size
    }

    /// The files of the materials, for a texture that is so many `times` finer than now.
    pub fn files(&self, times: f32) -> Option<Vec<(String, Vec<u8>)>> {
        self.materials.iter().map(|(path, text)| Some((path.clone(), encode(&finer(text, times)?).ok()?))).collect()
    }
}

/// Whether a map brings a whole material along that shows the texture. Nearly all of them only name
/// the game's and add a reflection.
fn in_a_map(vfs: &VirtualFs, texture: &str, materials: &[(String, String)]) -> bool {
    let names: Vec<String> = materials.iter().map(|m| material_key(&m.0)).collect();
    let maps: Vec<&VfsSource> = vfs.entries().filter(|e| e.path.len() > 4 && e.path[e.path.len() - 4..].eq_ignore_ascii_case(".bsp")).map(|e| &e.source).collect();
    let found = parallel(&maps, |map| {
        let VfsSource::Loose { disk_path, .. } = map else { return false };
        let wanted = |name: &str| name.to_ascii_lowercase().ends_with(".vmt") && names.contains(&strip_cubemap_prefix(&material_key(name)));
        let files = File::open(disk_path).and_then(|mut f| files_in_map(&mut f, wanted)).unwrap_or_default();
        files.iter().any(|(_, bytes)| VmtMaterial::parse(&decode(bytes)).base_texture.is_some_and(|t| texture_key(&t) == texture))
    });
    found.contains(&true)
}

/// What brings the game's picture back: files of the mod to take away, and files to write.
#[derive(Debug, Default, PartialEq)]
pub struct Restored {
    pub remove: Vec<String>,
    pub write: Vec<(String, Vec<u8>)>,
}

/// `now` and `before` are the widths of the texture with and without the mod.
pub fn restored(vfs: &VirtualFs, mod_dir: &Path, texture: &str, now: u32, before: u32) -> Restored {
    let mut out = Restored { remove: ["tth", "ttz"].map(|e| format!("materials/{texture}.{e}")).into(), write: Vec::new() };
    if now == before {
        return out;
    }
    for (path, text) in materials_showing(vfs, texture) {
        if !vfs.get(&path).is_some_and(|e| e.source.disk_path().starts_with(mod_dir)) || path.to_ascii_lowercase().starts_with("materials/models/") {
            continue;
        }
        let game = vfs.has_below(&path, mod_dir).then(|| vfs.read_below(&path, mod_dir).ok()).flatten().map(|b| decode(&b));
        if game.is_some_and(|g| same(&g, &text)) {
            out.remove.push(path);
        } else if let Some(bytes) = finer(&text, before as f32 / now as f32).and_then(|t| encode(&t).ok()) {
            out.write.push((path, bytes));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_material_says_how_fine_its_texture_is() {
        let wall = "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"a/b\"\n\t\"$bumpmap\" \"a/b_n\"\n}\n";
        let twice = finer(wall, 2.0).unwrap();
        assert_eq!(value(&twice, PLACE).unwrap(), "center 0 0 scale 2 2 rotate 0 translate 0 0");
        assert_eq!(value(&twice, PLACE), value(&twice, BUMP_PLACE));
        assert!(same(wall, &twice) && same(&finer(&twice, 0.5).unwrap(), wall));
        assert_eq!(finer(&twice, 2.0).unwrap().matches("scale 4 4").count(), 2);
        // around its middle, and moved: every point shows the same as before
        let odd = Lie::of(&with_value(wall, PLACE, Some("center .5 .5 scale 2 3 rotate 0 translate .25 0")), PLACE).unwrap();
        let at = |l: Lie, u: f32| [0, 1].map(|i| l.scale[i] * u + l.shift[i]);
        assert_eq!(at(odd, 0.7), [0.5 + (0.7 - 0.5) * 2.0 + 0.25, 0.5 + (0.7 - 0.5) * 3.0]);
        let new = Lie::of(&with_value(wall, PLACE, Some(&odd.finer(4.0))), PLACE).unwrap();
        assert!(at(new, 0.7 / 4.0).iter().zip(at(odd, 0.7)).all(|(a, b)| (a - b).abs() < 1e-5));
        // what moves by itself, is turned or is painted in another way stays
        let moves = wall.replace("}\n", "\tProxies\n\t{\n\tTextureScroll\n\t{\n\t\"texturescrollvar\" \"$basetexturetransform\"\n\t}\n\t}\n}\n");
        assert!(finer(&moves, 2.0).is_none());
        assert!(finer(&with_value(wall, PLACE, Some("center 0 0 scale 1 1 rotate 90 translate 0 0")), 2.0).is_none());
        assert!(finer(&wall.replace("Lightmapped", "VertexLit"), 2.0).is_none());
        let ground = finer(&wall.replace("LightmappedGeneric", "WorldVertexTransition"), 2.0).unwrap();
        assert_eq!((ground.matches("scale 2 2").count(), value(&ground, SECOND_PLACE)), (3, value(&ground, PLACE)));
        let decal = finer("DecalModulate\n{\n\"$basetexture\" \"a/b\"\n\"$decal\" 1\n\"$decalscale\" .5\n}\n", 2.0).unwrap();
        assert_eq!(value(&decal, DECAL).as_deref(), Some("0.25"));
    }

    #[test]
    fn walls_get_as_fine_as_their_picture() {
        let walls = |already| Walls { materials: Vec::new(), already };
        assert_eq!(walls(1.0).size_for([256, 128], [1024, 512]), [1024, 512]);
        assert_eq!(walls(1.0).size_for([256, 128], [100, 100]), [256, 128]);
        assert_eq!(walls(1.0).size_for([512, 512], [9000, 9000]), [2048, 2048]);
        // finer already: another small picture makes it small again
        assert_eq!(walls(4.0).size_for([1024, 512], [256, 128]), [256, 128]);
        assert_eq!(walls(2.0).size_for([1024, 512], [1100, 128]), [1024, 512]);
    }
}
