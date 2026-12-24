//! Weapons in the hand. The game has up to five models of each: lying around, in a man's and in a
//! woman's hand, through the player's eyes, and in the inventory. Nearly always they are one shape,
//! put into each model in another place. So one new shape can take the place of all five, and the
//! hands go on moving as before.

use std::collections::HashMap;
use std::path::Path;

use bck_formats::anim::{AnimFile, Bone};
use bck_formats::mdl::MdlModel;
use bck_project::assets::{Assets, load_mdl, model_material};
use bck_project::write_into_mod;
use bck_vfs::VirtualFs;
use glam::{Affine3A, Mat3, Vec2, Vec3};

use crate::blender::{Look, Object, Parcel, facing};
use crate::build::{Bones, Corner, Made, Shape, Workshop, complaint, material_files, material_names, model_path, name_problem};
use crate::fit::{apart, bounds, lay_over, outline, sample, slanted};
use crate::graft::graft;
use crate::icon::{icon, icon_files};
use crate::read::{NO_BONES, Source, Vertex};

/// Which of a weapon's models one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Ground,
    Man,
    Woman,
    Eyes,
    Inventory,
}

impl Role {
    pub const ALL: [Self; 5] = [Self::Man, Self::Woman, Self::Ground, Self::Eyes, Self::Inventory];

    /// The entry of the item's file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Ground => "playermodel",
            Self::Man => "wieldmodel_m",
            Self::Woman => "wieldmodel_f",
            Self::Eyes => "viewmodel",
            Self::Inventory => "infomodel",
        }
    }

    pub fn of(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key().eq_ignore_ascii_case(key))
    }

    /// What its file is called after the weapon's name.
    fn ending(self) -> &'static str {
        match self {
            Self::Ground => "",
            Self::Man => "_m",
            Self::Woman => "_f",
            Self::Eyes => "_eyes",
            Self::Inventory => "_info",
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Ground => "lying around",
            Self::Man => "in a man's hand",
            Self::Woman => "in a woman's hand",
            Self::Eyes => "through the player's eyes",
            Self::Inventory => "in the inventory",
        }
    }
}

/// One of the weapon's models and where the shape goes in it.
#[derive(Debug)]
struct Place {
    role: Role,
    bones: Vec<Bone>,
    mdl: Vec<u8>,
    /// For each part: the bone it hangs on here and the way from the weapon's own space.
    parts: Vec<(usize, Affine3A)>,
}

/// A weapon of the game, taken out of the hand: standing with its tip up, or a gun with its muzzle
/// to the front, held at the middle of the space.
#[derive(Debug)]
pub struct Weapon {
    pub gun: bool,
    /// The names of its moving parts; the first is the one that is held.
    pub parts: Vec<String>,
    /// Its own shape: a part and a material for each group of triangles.
    pub shape: Vec<(usize, String, Vec<[Vertex; 3]>)>,
    places: Vec<Place>,
    /// Models that cannot be made anew, and stay as they are.
    pub left: Vec<Role>,
    points: Vec<Vec3>,
}

/// How a new shape is laid into the hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hold {
    pub scale: f32,
    pub turn: Mat3,
    pub shift: Vec3,
}

impl Default for Hold {
    fn default() -> Self {
        Self { scale: 1.0, turn: Mat3::IDENTITY, shift: Vec3::ZERO }
    }
}

impl Hold {
    /// Another size; what is in the hand stays there.
    pub fn sized(&self, scale: f32) -> Self {
        let held = self.place().inverse().transform_point3(Vec3::ZERO);
        Self { scale, shift: self.turn * held * -scale, ..*self }
    }

    pub fn place(&self) -> Affine3A {
        Affine3A::from_mat3_translation(self.turn * self.scale, self.shift)
    }

    /// A quarter turn around an axis of the space, around the middle of the shape.
    pub fn turned(&self, axis: Vec3, middle: Vec3) -> Self {
        let quarter = Mat3::from_axis_angle(axis, std::f32::consts::FRAC_PI_2);
        let snapped = Mat3::from_cols_array(&(quarter * self.turn).to_cols_array().map(f32::round));
        let old = self.place().transform_point3(middle);
        let shift = old - snapped * (middle * self.scale);
        Self { turn: snapped, shift, ..*self }
    }
}

pub fn plain(name: &str) -> String {
    let name = name.trim().to_ascii_lowercase();
    // Blender numbers names that are there twice: `slide.001`
    let stem = name.rsplit_once('.').filter(|(_, n)| n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit())).map(|p| p.0.to_owned());
    stem.unwrap_or(name)
}

/// The bone each corner hangs on, with the corner.
fn corners(model: &MdlModel) -> impl Iterator<Item = (usize, usize, Vec2, Vec3, Vec3)> + '_ {
    model.submeshes.iter().flat_map(|s| s.vertices.iter().map(move |v| (usize::from(v.bones[0].0), s.material_index, v.uv, v.pos_src, v.normal_src)))
}

/// The bone that carries most of a model.
fn main_bone(model: &MdlModel) -> usize {
    let mut count = vec![0usize; model.bones.len().max(1)];
    corners(model).for_each(|c| {
        if let Some(n) = count.get_mut(c.0) {
            *n += 1;
        }
    });
    count.iter().enumerate().max_by_key(|c| (*c.1, std::cmp::Reverse(c.0))).map_or(0, |c| c.0)
}

/// Corners with their place in the texture, which is the same in all models of a weapon.
type Marks = HashMap<(i32, i32), Vec<(usize, Vec3)>>;

fn marks(all: impl Iterator<Item = (usize, Vec2, Vec3)>) -> Marks {
    let mut out = Marks::new();
    for (part, uv, at) in all {
        out.entry(((uv.x * 1000.0).round() as i32, (uv.y * 1000.0).round() as i32)).or_default().push((part, at));
    }
    // several places with one mark tell nothing
    out.retain(|_, v| v.iter().all(|p| p.1.distance(v[0].1) < 0.05));
    out
}

/// Where the parts of a weapon are in another of its models, if the textures show it.
fn by_marks(own: &Marks, parts: usize, length: f32, model: &MdlModel) -> Option<Vec<(usize, Affine3A)>> {
    let there = marks(corners(model).map(|c| (c.0, c.2, c.3)));
    let mut pairs: Vec<(usize, usize, Vec3, Vec3)> = own.iter().filter_map(|(k, a)| there.get(k).map(|b| (a[0].0, b[0].0, a[0].1, b[0].1))).collect();
    pairs.sort_by(|a, b| a.2.to_array().iter().zip(b.2.to_array()).map(|(a, b)| a.total_cmp(&b)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal));
    let lay = |pairs: &[&(usize, usize, Vec3, Vec3)]| {
        let (from, to): (Vec<Vec3>, Vec<Vec3>) = pairs.iter().map(|p| (p.2, p.3)).unzip();
        lay_over(&from, &to).filter(|(place, off)| *off < length * 0.004 * place.matrix3.x_axis.length())
    };
    if pairs.len() < 12 {
        return None;
    }
    let all: Vec<_> = pairs.iter().collect();
    let whole = lay(&all)?.0;
    let mut out: Vec<(usize, Affine3A)> = Vec::new();
    for part in 0..parts {
        let of_part: Vec<_> = pairs.iter().filter(|p| p.0 == part).collect();
        let mut votes: HashMap<usize, usize> = HashMap::new();
        of_part.iter().for_each(|p| *votes.entry(p.1).or_default() += 1);
        let bone = votes.into_iter().max_by_key(|v| (v.1, std::cmp::Reverse(v.0))).map(|v| v.0);
        let place = Some(&of_part).filter(|p| p.len() >= 12).and_then(|p| lay(p)).map(|p| p.0);
        // a part must be as large as the rest, or its few points misled
        let size = |p: &Affine3A| p.matrix3.x_axis.length();
        let place = place.filter(|p| (size(p) / size(&whole) - 1.0).abs() < 0.03).unwrap_or(whole);
        out.push((bone.unwrap_or_else(|| out.first().map_or_else(|| main_bone(model), |p| p.0)), place));
    }
    Some(out)
}

fn read_model(vfs: &VirtualFs, path: &str) -> Option<(MdlModel, Vec<u8>)> {
    let path = path.trim().replace('\\', "/").to_ascii_lowercase();
    let model = load_mdl(vfs, &path).filter(|m| m.triangle_count() > 0)?;
    Some((model, vfs.read(&path).ok()?))
}

/// The unit axis nearest to a direction.
fn axis(v: Vec3) -> Vec3 {
    let a = v.abs();
    let i = if a.x >= a.y && a.x >= a.z { 0 } else if a.y >= a.z { 1 } else { 2 };
    let mut out = Vec3::ZERO;
    out[i] = if v[i] < 0.0 { -1.0 } else { 1.0 };
    out
}

/// The turn from the held bone's space to the weapon's own: a blade stands with its tip up and its
/// broad side to the front.
fn standing(points: &[Vec3]) -> Mat3 {
    let (lo, hi) = bounds(points.iter().copied());
    let mut by_length = [0, 1, 2];
    by_length.sort_by(|a, b| (hi - lo)[*b].total_cmp(&(hi - lo)[*a]));
    // the hand is at the middle of the space, so the longer way leads to the tip
    let far = |i: usize| {
        let mut v = Vec3::ZERO;
        v[i] = if hi[i] >= -lo[i] { 1.0 } else { -1.0 };
        v
    };
    let (up, side) = (far(by_length[0]), far(by_length[1]));
    // rows: X is the front, Y the left side, Z up
    Mat3::from_cols(side.cross(up), side, up).transpose()
}

/// The turn for a gun: its muzzle to the front, its top up, as the player's eyes see it when idle.
fn aiming(vfs: &VirtualFs, path: &str, model: &MdlModel, held: (usize, Affine3A)) -> Option<Mat3> {
    let file = AnimFile::parse(vfs.read(path).ok()?).ok()?;
    let idle = ["idle01", "idle", "ACT_VM_IDLE"].iter().find_map(|n| file.find(n))?;
    let pose = file.pose(idle, &model.bones);
    let seen = pose.get(held.0)?.matrix3 * held.1.matrix3;
    let back = seen.transpose();
    let front = axis((back * Vec3::X).normalize());
    let up = back * Vec3::Z;
    let up = axis(up - front * up.dot(front));
    Some(Mat3::from_cols(front, up.cross(front), up).transpose())
}

impl Weapon {
    /// Takes a weapon apart. `models` are the paths its item names.
    pub fn read(vfs: &VirtualFs, models: &[(Role, String)]) -> Result<Self, String> {
        let path = |role: Role| models.iter().find(|m| m.0 == role).map(|m| m.1.replace('\\', "/").to_ascii_lowercase());
        // what nobody holds lies around at least
        let hand = [Role::Man, Role::Woman, Role::Ground].into_iter().find_map(|r| Some((r, read_model(vfs, &path(r)?)?)));
        let (hand, (model, _)) = hand.ok_or("This item has no model to take the place of.")?;
        let held = main_bone(&model);
        let to_bone = model.bones.get(held).map_or(Affine3A::IDENTITY, |b| b.from_model);
        let mut bones = vec![held];
        for c in corners(&model) {
            if !bones.contains(&c.0) {
                bones.push(c.0);
            }
        }
        let part_of = |bone: usize| bones.iter().position(|b| *b == bone).unwrap_or(0);
        let own = |at: Vec3| to_bone.transform_point3(at);
        let points: Vec<Vec3> = corners(&model).map(|c| own(c.3)).collect();
        let (lo, hi) = bounds(points.iter().copied());
        let length = (hi - lo).max_element();
        let own_marks = marks(corners(&model).map(|c| (part_of(c.0), c.2, own(c.3))));
        let own_points = sample(points.chunks_exact(3).map(|t| [t[0], t[1], t[2]]), 300);

        let mut places = Vec::new();
        let mut left = Vec::new();
        let mut turn = None;
        for role in Role::ALL {
            let Some(path) = path(role).filter(|p| !p.is_empty() && !p.ends_with("w_null.mdl")) else { continue };
            let Some((other, mdl)) = read_model(vfs, &path) else {
                left.push(role);
                continue;
            };
            let there = || {
                let all: Vec<Vec3> = corners(&other).map(|c| c.3).collect();
                sample(all.chunks_exact(3).map(|t| [t[0], t[1], t[2]]), 300)
            };
            let named = || {
                // bones of the same name, with the shape in the same place on them
                let place = |name: &str| other.bones.iter().position(|b| plain(&b.name) == plain(name));
                let main = main_bone(&other);
                let all = bones.iter().map(|b| match place(&model.bones[*b].name) {
                    Some(there) => (there, other.bones[there].from_model.inverse() * model.bones[*b].from_model * to_bone.inverse()),
                    None => (main, other.bones[main].from_model.inverse()),
                });
                all.collect::<Vec<_>>()
            };
            let parts = by_marks(&own_marks, bones.len(), length, &other).or_else(|| match role {
                _ if role == hand => Some(named()),
                Role::Man | Role::Woman => Some(named()),
                Role::Ground | Role::Inventory => slanted(&own_points, &there(), None).map(|p| vec![(main_bone(&other), p); bones.len()]),
                Role::Eyes => None,
            });
            let Some(parts) = parts else {
                left.push(role);
                continue;
            };
            if role == Role::Eyes {
                turn = aiming(vfs, &path, &other, parts[0]);
            }
            places.push(Place { role, bones: other.bones, mdl, parts });
        }
        let gun = turn.is_some();
        let turn = turn.unwrap_or_else(|| if hand == Role::Ground { Mat3::IDENTITY } else { standing(&points) });
        let back = Affine3A::from_mat3(turn.transpose());
        places.iter_mut().flat_map(|p| &mut p.parts).for_each(|p| p.1 *= back);

        let mut shape: Vec<(usize, String, Vec<[Vertex; 3]>)> = Vec::new();
        for sub in &model.submeshes {
            let material = model_material(vfs, &model, sub.material_index, 0);
            for t in sub.vertices.chunks_exact(3) {
                let part = part_of(usize::from(t[0].bones[0].0));
                let corner = |v: &bck_formats::mdl::MdlVertex| Vertex {
                    at: turn * own(v.pos_src),
                    normal: (turn * Vec3::from(to_bone.matrix3 * v.normal_src)).normalize_or_zero(),
                    uv: v.uv,
                    object: part as u16,
                    bones: NO_BONES,
                };
                let t = facing([corner(&t[0]), corner(&t[1]), corner(&t[2])]);
                match shape.iter_mut().find(|s| s.0 == part && s.1 == material) {
                    Some(s) => s.2.push(t),
                    None => shape.push((part, material.clone(), vec![t])),
                }
            }
        }
        let points = own_points.iter().map(|p| turn * *p).collect();
        let parts = bones.iter().map(|b| model.bones.get(*b).map_or_else(|| "weapon".into(), |b| b.name.clone())).collect();
        Ok(Self { gun, parts, shape, places, left, points })
    }

    /// How a shape fits best into the hand: as it stands in its file if that is good, or laid over
    /// the old weapon.
    pub fn best_hold(&self, source: &Source) -> Hold {
        let all = source.parts.iter().flat_map(|p| p.1.iter()).map(|t| [t[0].at, t[1].at, t[2].at]);
        let points = sample(all, 300);
        let Some(over) = outline(&points, &self.points) else { return Hold::default() };
        let laid: Vec<Vec3> = points.iter().map(|p| over.transform_point3(*p)).collect();
        let (lo, hi) = bounds(self.points.iter().copied());
        if apart(&points, &self.points) <= (apart(&laid, &self.points) * 1.6).max((hi - lo).max_element() * 0.05) {
            return Hold::default();
        }
        let scale = over.matrix3.x_axis.length();
        Hold { scale, turn: Mat3::from(over.matrix3 * (1.0 / scale)), shift: over.translation.into() }
    }

    /// The directions along the weapon and through it, for turning a new shape: up for a blade, to
    /// the front for a gun.
    pub fn axes(&self) -> (Vec3, Vec3) {
        if self.gun { (Vec3::X, Vec3::Y) } else { (Vec3::Z, Vec3::X) }
    }

    /// The models that a new shape goes into.
    pub fn roles(&self) -> impl Iterator<Item = Role> + '_ {
        self.places.iter().map(|p| p.role)
    }

    /// The parts as objects for Blender.
    pub fn parcel(&self, vfs: &VirtualFs) -> Parcel {
        let mut assets = Assets::default();
        let mut looks: Vec<Look> = Vec::new();
        let mut objects: Vec<Object> = self.parts.iter().map(|p| Object { name: p.clone(), parts: Vec::new() }).collect();
        for (part, material, triangles) in &self.shape {
            let at = looks.iter().position(|l| l.name == *material).unwrap_or_else(|| {
                looks.push(Look::of(vfs, &mut assets, material));
                looks.len() - 1
            });
            objects[*part].parts.push((at, triangles.clone()));
        }
        Parcel { objects, looks, bones: Vec::new() }
    }
}

/// Makes all models of a weapon from one shape and saves them into the mod.
pub fn import_weapon(vfs: &VirtualFs, compiler: &Path, source: &Source, weapon: &Weapon, hold: &Hold, name: &str, surface: &str, mod_folder: &str) -> Result<Made, String> {
    if let Some(problem) = name_problem(name) {
        return Err(problem);
    }
    let name = name.trim();
    let mut notes = Vec::new();
    let names = material_names(source);
    let mut files = material_files(source, &names, name, surface, &mut notes);
    // an object with the name of a moving part moves like it
    let part_of: Vec<usize> = source.objects.iter().map(|o| weapon.parts.iter().position(|p| plain(p) == plain(o)).unwrap_or(0)).collect();
    let laid = hold.place();
    let mut models = Vec::new();
    for place in &weapon.places {
        let bones = Bones::of(&place.bones);
        let parts = source.parts.iter().map(|(material, triangles)| {
            let corner = |v: &Vertex| {
                let (bone, way) = place.parts[part_of.get(usize::from(v.object)).copied().unwrap_or(0)];
                let way = way * laid;
                Corner { at: way.transform_point3(v.at), normal: way.transform_vector3(v.normal).normalize_or_zero(), uv: v.uv, bones: vec![(bone, 1.0)] }
            };
            (*material, triangles.iter().map(|t| [corner(&t[0]), corner(&t[1]), corner(&t[2])]).collect())
        });
        let shape = Shape { bones, parts: parts.collect(), moving: Vec::new() };
        let whole = format!("{name}{}", place.role.ending());
        let work = Workshop::new()?;
        // what lies around needs a solid shape of its own; the rest hangs on the game's bones
        let solid = place.role == Role::Ground;
        let made = work.make(compiler, &shape, &names, &whole, name, surface, solid.then_some(false))?;
        let find = |ending: &str| made.files.iter().position(|f| f.0.ends_with(ending));
        let Some(at) = find(".mdl") else { return Err(complaint(&made.log)) };
        let mut new = made.files;
        if !solid {
            new[at].1 = graft(&place.mdl, &new[at].1)?;
        } else if !new.iter().any(|f| f.0.ends_with(".phy")) {
            notes.push("On the ground it has no solid shape, so it may fall through the floor.".into());
        }
        let vtx = new.iter().find(|f| f.0.ends_with(".dx80.vtx")).map(|f| f.1.clone()).unwrap_or_default();
        MdlModel::parse(&new[at].1, &vtx).map_err(|e| format!("The model {} came out wrong: {e}", place.role.words()))?;
        files.extend(new);
        models.push((place.role, model_path(&whole)));
    }
    for role in &weapon.left {
        notes.push(format!("The model {} stays as it was: it is too different from the others.", role.words()));
    }
    let (picture, new) = icon_files(&icon(vfs, source, weapon, hold), name);
    files.extend(new);
    let mut report = write_into_mod(vfs, mod_folder, &files)?;
    report.notes.splice(0..0, notes);
    Ok(Made { path: model_path(name), models, picture: Some(picture), report })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{find_compiler, read, write_glb};
    use std::collections::BTreeMap;

    /// `BCK_GAME`: a game folder with its SDK whose `Bin` may be written to. Every weapon goes out as
    /// a file for Blender, comes back, and has to be in all hands where it was.
    #[test]
    #[ignore = "needs the game's SDK and writes into BCK_GAME"]
    fn every_weapon_can_be_made_again() {
        let root = crate::playground();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let compiler = find_compiler(&root).unwrap();
        let mut weapons: BTreeMap<Vec<(usize, String)>, String> = BTreeMap::new();
        for path in vfs.entries().map(|e| e.path.clone()).filter(|p| p.starts_with("vdata/items/item_w_")) {
            let text = bck_formats::text::decode(&vfs.read(&path).unwrap());
            let value = |role: Role| {
                let line = text.lines().map(str::trim).find(|l| l.to_ascii_lowercase().starts_with(&format!("\"{}\"", role.key())))?;
                line.split('"').nth(3).map(|v| v.replace('\\', "/").to_ascii_lowercase())
            };
            let models = Role::ALL.iter().enumerate().filter_map(|(i, r)| Some((i, value(*r).filter(|v| v.ends_with(".mdl"))?))).collect();
            weapons.insert(models, path.rsplit('/').next().unwrap().replace(".txt", ""));
        }
        let weapons: Vec<_> = weapons.into_iter().collect();
        let (vfs, root, compiler) = (&vfs, &root, &compiler);
        let work = |(n, some): (usize, &[(Vec<(usize, String)>, String)])| {
            let own = format!("zz_bck_weapons_{n}");
            let glb = std::env::temp_dir().join(format!("bck-weapon-{}-{n}.glb", std::process::id()));
            let mut bad = Vec::new();
            for (models, item) in some {
                let models: Vec<(Role, String)> = models.iter().map(|(i, p)| (Role::ALL[*i], p.clone())).collect();
                let weapon = match Weapon::read(vfs, &models) {
                    Ok(w) => w,
                    Err(e) => {
                        println!("{item}: {e}");
                        continue;
                    }
                };
                let parcel = weapon.parcel(vfs);
                let looks = &parcel.looks;
                std::fs::write(&glb, write_glb(&parcel)).unwrap();
                let source = read(&glb).unwrap();
                let (lo, hi) = source.bounds();
                println!("{item}: gun {} parts {:?} left {:?} from {lo:.1} to {hi:.1}, textures {}/{}", weapon.gun, weapon.parts, weapon.left, looks.iter().filter(|l| l.picture.is_some()).count(), looks.len());
                let hold = weapon.best_hold(&source);
                if hold != Hold::default() {
                    bad.push(format!("{item}: its own shape is not good as it stands: {hold:?}"));
                }
                let made = import_weapon(vfs, compiler, &source, &weapon, &Hold::default(), &format!("bck_test/{item}"), "metal", &own).unwrap();
                if let Ok(folder) = std::env::var("BCK_PICTURES") {
                    icon(vfs, &source, &weapon, &Hold::default()).save(std::path::Path::new(&folder).join(format!("{item}.png"))).unwrap();
                }
                for (role, path) in &made.models {
                    let (_, old) = models.iter().find(|m| m.0 == *role).unwrap();
                    let (old_model, old_bytes) = read_model(vfs, old).unwrap();
                    let file = |p: &str| std::fs::read(root.join("Bin/loader/blse/mods").join(&own).join(p)).unwrap();
                    let bytes = file(path);
                    let new_model = MdlModel::parse(&bytes, &file(&path.replace(".mdl", ".dx80.vtx"))).unwrap();
                    // as it stands in the first moment of its first animation
                    let posed = |m: &MdlModel, bytes: &[u8]| {
                        let anim = AnimFile::parse(bytes.to_vec()).unwrap();
                        let pose = anim.pose(0, &m.bones);
                        let all: Vec<Vec3> = m.submeshes.iter().flat_map(|s| &s.vertices).map(|v| if pose.is_empty() { v.pos_src } else { MdlModel::posed(v, &pose).0 }).collect();
                        sample(all.chunks_exact(3).map(|t| [t[0], t[1], t[2]]), 1500)
                    };
                    let (a, b) = (posed(&old_model, &old_bytes), posed(&new_model, &bytes));
                    let (lo, hi) = bounds(a.iter().copied());
                    let off = apart(&a, &b) / (hi - lo).max_element();
                    println!("   {role:?}: {:.2}% off, {} and {} triangles", off * 100.0, old_model.triangle_count(), new_model.triangle_count());
                    if off > 0.06 {
                        bad.push(format!("{item} {role:?}: {:.1}% off", off * 100.0));
                    }
                }
            }
            let _ = std::fs::remove_file(&glb);
            bad
        };
        let mut bad: Vec<String> = std::thread::scope(|s| {
            let all: Vec<_> = weapons.chunks(weapons.len().div_ceil(6)).enumerate().map(|c| s.spawn(move || work(c))).collect();
            all.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        // these have more in one model than in the others: hands, spare rounds, another pistol
        let known = ["item_w_chang", "item_w_colt_anaconda Eyes", "item_w_thirtyeight Eyes", "item_w_deserteagle Woman", "item_w_glock_17c Woman"];
        bad.retain(|b| !known.iter().any(|k| b.starts_with(k)));
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
