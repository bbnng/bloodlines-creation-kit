//! Characters. A new body takes over the bones of one of the game, and with them everything it does.
//! What the file still has of the old one stays the game's: a face goes on talking and eyes go on
//! looking, also when they were reshaped.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use bck_formats::mdl::MdlModel;
use bck_project::assets::{Assets, model_material, stance};
use bck_project::write_into_mod;
use bck_vfs::VirtualFs;
use glam::{Affine3A, IVec3, Mat3, Mat4, Vec2, Vec3};

use crate::blender::{Look, Parcel, parcel_of};
use crate::build::{Bones, Corner, Made, Shape, Workshop, complaint, files_of, material_names, model_path, name_problem};
use crate::fit::bounds;
use crate::flex::{Directions, Move, gathered, moves_of};
use crate::join::{Lend, Part, Point, Stay, Wear, join_mdl, join_vtx, parts, put_floats, same_bones, sorted, u32_at};
use crate::read::{NO_BONES, Shares, Source, SourceMaterial, Vertex, shares};
use crate::tie::{front_of, size_and_turn, tie};
use crate::weapon::{Hold, plain};

/// How far two corners' places in the texture may be from each other and still be one.
const SAME_UV: f32 = 2.0e-4;
/// Nearer than this, nobody moved it.
const STILL: f32 = 0.02;
/// The compiler and the graphics card like three better than four.
const MOST_BONES: usize = 3;

/// A character of the game.
#[derive(Debug, Clone)]
pub struct Body {
    pub path: String,
    pub model: MdlModel,
    mdl: Vec<u8>,
    /// The files with its triangles, by their endings.
    vtx: Vec<(&'static str, Vec<u8>)>,
    phy: Option<Vec<u8>>,
    parts: Vec<OldPart>,
    /// How it stands in the game.
    pose: Vec<Affine3A>,
    /// The turn from how it was made to the front.
    pub(crate) front: Mat3,
    pub(crate) low: Vec3,
    pub(crate) high: Vec3,
}

#[derive(Debug, Clone)]
struct OldPart {
    part: Part,
    /// Its material as the game finds it, and what it is called in Blender.
    material: String,
    short: String,
    points: Vec<Point>,
    held: Vec<Shares>,
}

/// A file in the space of a character.
struct Laid {
    parts: Vec<(usize, Vec<[Vertex; 3]>)>,
    own_bones: bool,
    moved: bool,
}

/// What a new body does with the face of the old one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The old one has no facial movements.
    None,
    /// It is still there and goes on talking.
    Stays,
    Reshaped,
    /// There is a new one, that takes over the movements.
    New,
    /// It is gone; what is there now does not move.
    Gone,
}

/// Where the bones' shares of the new parts come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hung {
    /// There are no new parts.
    Nothing,
    File,
    /// From the file, whose joints are at other places and went to those of the character.
    Moved,
    /// From the nearest places of the old body.
    Old,
}

/// A file laid over a character.
#[derive(Debug, Clone)]
pub struct Fitted {
    stays: Vec<Option<Stay>>,
    /// All triangles of the file with the bones of the character, by material.
    pub shown: Vec<(usize, Vec<[Vertex; 3]>)>,
    /// Those that no part of the old one is.
    new: Vec<(usize, Vec<[Vertex; 3]>)>,
    pub face: Face,
    pub hung: Hung,
    /// What of the old one stays as it was, and what is still there in another shape.
    pub same: Vec<String>,
    pub reshaped: Vec<String>,
    /// How many triangles are new.
    pub fresh: usize,
    /// Whether the game's eyes are in it; `None` if the old one has none.
    pub eyes: Option<bool>,
    lender: Option<Arc<Lender>>,
}

/// Finds points of a texture that lie nearly on each other.
#[derive(Default)]
struct Marks {
    cells: HashMap<(i32, i32), Vec<(Vec2, u32)>>,
    count: u32,
}

impl Marks {
    fn cell(uv: Vec2) -> (i32, i32) {
        let one = |v: f32| (v.clamp(-1.0e5, 1.0e5) * 512.0).floor() as i32;
        (one(uv.x), one(uv.y))
    }

    fn find(&self, uv: Vec2) -> Option<u32> {
        let (x, y) = Self::cell(uv);
        let near = (-1..=1).flat_map(|a| (-1..=1).map(move |b| (x + a, y + b))).filter_map(|c| self.cells.get(&c)).flatten();
        let best = near.map(|m| (m.0.distance(uv), m.1)).filter(|m| m.0 < SAME_UV);
        best.min_by(|a, b| a.0.total_cmp(&b.0)).map(|m| m.1)
    }

    fn mark(&mut self, uv: Vec2) -> u32 {
        self.find(uv).unwrap_or_else(|| {
            self.cells.entry(Self::cell(uv)).or_default().push((uv, self.count));
            self.count += 1;
            self.count - 1
        })
    }
}

/// The surface of a body, to ask what is nearest to a point.
#[derive(Debug)]
struct Skin {
    triangles: Vec<([Vec3; 3], [Shares; 3])>,
    /// Where each of them looks to. The order of the corners does not tell: the game has it the other
    /// way around than most programs.
    fronts: Vec<Vec3>,
    /// How wide a cell is, and the first and last one.
    cell: f32,
    low: IVec3,
    high: IVec3,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

const CELL: f32 = 3.0;

fn nearest_on(p: Vec3, [a, b, c]: [Vec3; 3]) -> (Vec3, [f32; 3]) {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3).max(1e-12);
        return (a + ab * v, [1.0 - v, v, 0.0]);
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6).max(1e-12);
        return (a + ac * w, [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)).max(1e-12);
        return (b + (c - b) * w, [0.0, 1.0 - w, w]);
    }
    let sum = (va + vb + vc).max(1e-12);
    let (v, w) = (vb / sum, vc / sum);
    (a + ab * v + ac * w, [1.0 - v - w, v, w])
}

impl Skin {
    fn new(all: impl Iterator<Item = [Vertex; 3]>) -> Self {
        let (mut triangles, mut fronts) = (Vec::new(), Vec::new());
        for t in all {
            let at = t.map(|v| v.at);
            let flat = (at[1] - at[0]).cross(at[2] - at[0]).normalize_or_zero();
            let light = t[0].normal + t[1].normal + t[2].normal;
            triangles.push((at, t.map(|v| v.bones)));
            fronts.push(if flat.dot(light) < 0.0 { -flat } else { flat });
        }
        // something far larger than a body gets larger cells, not millions of them
        let (low, high) = bounds(triangles.iter().flat_map(|t| t.0));
        let cell = CELL.max((high - low).max_element() / 40.0);
        let [low, high] = [low, high].map(|p| (p / cell).floor().as_ivec3());
        let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        for (i, (t, _)) in triangles.iter().enumerate() {
            let (lo, hi) = bounds(t.iter().copied());
            let [lo, hi] = [lo, hi].map(|p| (p / cell).floor().as_ivec3());
            for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        cells.entry([x, y, z]).or_default().push(i as u32);
                    }
                }
            }
        }
        Self { triangles, fronts, cell, low, high, cells }
    }

    /// The shares of the bones at the nearest place.
    fn at(&self, p: Vec3, normal: Vec3) -> Shares {
        let Some((_, i, parts)) = self.nearest(p, normal) else { return NO_BONES };
        let of = &self.triangles[i as usize].1;
        shares(of.iter().zip(parts).flat_map(|(s, part)| s.iter().map(move |(b, w)| (*b, w * part))))
    }

    /// The nearest triangle, how far it is, and the place in it. Surfaces that look the other way
    /// count as farther away: a sleeve hangs on the arm, not on the ribs beside it, and lips that
    /// touch are two.
    fn nearest(&self, p: Vec3, normal: Vec3) -> Option<(f32, u32, [f32; 3])> {
        if self.triangles.is_empty() {
            return None;
        }
        // from outside the search begins where the first cells are
        let near = p.clamp(self.low.as_vec3() * self.cell, (self.high.as_vec3() + 0.999) * self.cell);
        let away = near.distance(p);
        let middle = (near / self.cell).floor().as_ivec3();
        let (lo, hi) = (self.low - middle, self.high - middle);
        let mut best: Option<(f32, u32, [f32; 3])> = None;
        for ring in 0..=lo.abs().max(hi.abs()).max_element() {
            // nothing outside the ring is nearer
            if best.is_some_and(|b| b.0 <= away.hypot((ring - 1).max(0) as f32 * self.cell)) {
                break;
            }
            for x in (-ring).max(lo.x)..=ring.min(hi.x) {
                for y in (-ring).max(lo.y)..=ring.min(hi.y) {
                    let edge = x.abs() == ring || y.abs() == ring;
                    let step = if edge || ring == 0 { 1 } else { ring * 2 };
                    for z in (-ring..=ring).step_by(step as usize) {
                        for i in self.cells.get(&[middle.x + x, middle.y + y, middle.z + z]).into_iter().flatten() {
                            let t = &self.triangles[*i as usize].0;
                            let (at, parts) = nearest_on(p, *t);
                            let faces = self.fronts[*i as usize].dot(normal);
                            let far = at.distance(p) + (1.0 - faces) * 0.75;
                            if best.is_none_or(|b| far < b.0) {
                                best = Some((far, *i, parts));
                            }
                        }
                    }
                }
            }
        }
        best
    }
}

/// The face of a character, that lends its movements to a new one.
#[derive(Debug)]
struct Lender {
    /// From the new face to the old one.
    way: Affine3A,
    size: f32,
    skin: Skin,
    /// For each triangle of `skin`: its part and its corners.
    corners: Vec<(usize, [u16; 3])>,
    /// All movements, without points.
    heads: Vec<Move>,
    /// For each part: a movement by its number in `heads`, and its points.
    moves: Vec<Vec<(usize, Move)>>,
}

impl Lender {
    /// The movements of a point of the new face.
    fn lend(&self, p: Vec3, normal: Vec3) -> Vec<(usize, Vec3, Vec3)> {
        let there = self.way.transform_point3(p);
        let Some((far, i, parts)) = self.skin.nearest(there, normal) else { return Vec::new() };
        // hair and collars near the face stay where they are
        let near = 1.0 - ((far - 1.0) / 1.2).clamp(0.0, 1.0);
        let (part, corners) = self.corners[i as usize];
        let mut out = Vec::new();
        for (m, all) in self.moves[part].iter().filter(|_| near > 0.0) {
            let sum = corners.iter().zip(parts).filter_map(|(c, w)| all.points.get(c).map(|m| (m.0 * w, m.1 * w)));
            let (way, light) = sum.fold((Vec3::ZERO, Vec3::ZERO), |a, b| (a.0 + b.0, a.1 + b.1));
            if way.length() > 0.004 || light.length() > 0.01 {
                out.push((*m, way * (near / self.size), light * near));
            }
        }
        out
    }
}

/// Whether the file's texture is the one the game has.
fn same_picture(old: &Look, new: &SourceMaterial) -> bool {
    let Some(picture) = new.picture.as_ref() else { return true };
    let (Some(old), Ok(new)) = (&old.picture, picture.open()) else { return false };
    let near = |(a, b): (&u8, &u8)| a.abs_diff(*b) <= 3;
    old.dimensions() == new.dimensions() && old.pixels().zip(new.pixels()).all(|(a, b)| a.0[3] == 0 && b.0[3] == 0 || a.0[..3].iter().zip(&b.0[..3]).all(near))
}

impl Body {
    /// Whether a model can lend its bones to a new body.
    pub fn is_one(path: &str) -> bool {
        path.starts_with("models/character/") && !path.contains("/shared/") || Self::is_hands(path)
    }

    /// Whether a model is the hands that the player sees before them.
    pub fn is_hands(path: &str) -> bool {
        path.starts_with("models/hands/")
    }

    /// Reads a character. What a mod in the folder `own` put in its place does not count.
    pub fn read(vfs: &VirtualFs, path: &str, own: Option<&Path>) -> Result<Self, String> {
        let path = path.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase();
        let stem = path.strip_suffix(".mdl").ok_or("This is not a model.")?;
        let file = |ending: &str| {
            let path = format!("{stem}{ending}");
            own.map_or_else(|| vfs.read(&path), |own| vfs.read_below(&path, own)).ok()
        };
        let mdl = file(".mdl").ok_or_else(|| format!("There is no {path}."))?;
        let vtx: Vec<_> = [".dx80.vtx", ".dx7_2bone.vtx"].into_iter().filter_map(|e| Some((e, file(e)?))).collect();
        let odd = "This model is made in another way than the game's characters, so it cannot get a new body.";
        let model = MdlModel::parse(&mdl, &vtx.first().ok_or(odd)?.1).map_err(|e| e.to_string())?;
        if model.bones.len() < 2 || model.triangle_count() == 0 {
            return Err(odd.into());
        }
        let found = parts(&mdl, &vtx[0].1).ok_or(odd)?;
        let mut old = Vec::new();
        for part in found {
            let material = model_material(vfs, &model, part.material, 0);
            let short = material.rsplit('/').next().unwrap_or(&material).to_owned();
            let points = part.points(&mdl).ok_or(odd)?;
            let held = (0..points.len()).map(|i| part.held(&mdl, i).map(|h| shares(h.into_iter()))).collect::<Option<Vec<_>>>().ok_or(odd)?;
            if part.triangles.iter().flatten().any(|c| usize::from(*c) >= points.len()) {
                return Err(odd.into());
            }
            old.push(OldPart { part, material, short, points, held });
        }
        let pose = stance(vfs, &path, &model);
        let front = front_of(&model.bones);
        let (low, high) = bounds(model.submeshes.iter().flat_map(|s| &s.vertices).map(|v| front * v.pos_src));
        let phy = file(".phy");
        Ok(Self { path, model, mdl, vtx, phy, parts: old, pose, front, low, high })
    }

    /// The same with bones that sit elsewhere in the mesh: each goes from where it is in a new mesh
    /// to where it was, seen from the front. The mesh it had goes the way back with them.
    pub fn bones_in(&self, ways: &HashMap<usize, Affine3A>) -> Self {
        let mut out = self.clone();
        let (turn, back) = (Affine3A::from_mat3(self.front), Affine3A::from_mat3(self.front.transpose()));
        let ways: HashMap<usize, Affine3A> = ways.iter().map(|(b, way)| (*b, back * *way * turn)).collect();
        let table = u32_at(&self.mdl, 0xF4).unwrap_or(0);
        for (bone, way) in &ways {
            let Some(b) = out.model.bones.get_mut(*bone) else { continue };
            b.from_model *= *way;
            let m = Mat4::from(b.from_model).transpose().to_cols_array();
            if put_floats(&mut out.mdl, table + bone * 0xA0 + 0x58, &m[..12]).is_none() {
                return self.clone();
            }
            if let Some(p) = out.pose.get_mut(*bone) {
                *p *= *way;
            }
        }
        for part in &mut out.parts {
            for (q, held) in part.points.iter_mut().zip(&part.held) {
                let (mut at, mut normal) = (Vec3::ZERO, Vec3::ZERO);
                for (bone, share) in held.iter().filter(|b| b.1 > 0.0) {
                    let way = ways.get(&usize::from(*bone)).map_or(Affine3A::IDENTITY, Affine3A::inverse);
                    at += way.transform_point3(q.at) * *share;
                    normal += way.transform_vector3(q.normal) * *share;
                }
                (q.at, q.normal) = (at, normal.normalize_or(q.normal));
            }
        }
        out
    }

    /// The character for Blender, looking to the front there.
    pub fn parcel(&self, vfs: &VirtualFs) -> Parcel {
        let mut out = parcel_of(vfs, &self.model, &self.path);
        for v in out.objects.iter_mut().flat_map(|o| &mut o.parts).flat_map(|p| p.1.iter_mut().flatten()) {
            (v.at, v.normal) = (self.front * v.at, self.front * v.normal);
        }
        out.bones.iter_mut().for_each(|b| b.place = Affine3A::from_mat3(self.front) * b.place);
        out
    }

    /// Whether it can talk.
    pub fn talks(&self) -> bool {
        self.parts.iter().any(|p| p.part.flexes > 0)
    }

    pub fn height(&self) -> f32 {
        self.high.z - self.low.z
    }

    /// The triangles as they are, for a ghost.
    pub fn triangles(&self) -> impl Iterator<Item = [Vertex; 3]> + '_ {
        self.parts.iter().flat_map(|p| {
            p.part.triangles.iter().map(move |t| {
                t.map(|c| {
                    let (c, i) = (usize::from(c), 0);
                    Vertex { at: p.points[c].at, normal: p.points[c].normal, uv: p.points[c].uv, object: i, bones: p.held[c] }
                })
            })
        })
    }

    /// A corner as it is when the character stands in the game.
    pub fn standing(&self, v: &Vertex) -> (Vec3, Vec3) {
        if self.pose.is_empty() {
            return (v.at, v.normal);
        }
        let (mut at, mut normal) = (Vec3::ZERO, Vec3::ZERO);
        for (bone, share) in v.bones.iter().filter(|b| b.1 > 0.0) {
            if let Some(m) = self.pose.get(usize::from(*bone)) {
                at += m.transform_point3(v.at) * *share;
                normal += m.transform_vector3(v.normal) * *share;
            }
        }
        (at, normal.normalize_or_zero())
    }

    /// The file in the space the character was made in, on the character's bones. Tells too whether
    /// the bones are the file's own, and whether they had to go to other places.
    fn lay(&self, source: &Source, hold: &Hold) -> Laid {
        let place = Affine3A::from_mat3(self.front.transpose()) * hold.place();
        let laid = |v: &Vertex| Vertex { at: place.transform_point3(v.at), normal: place.transform_vector3(v.normal).normalize_or_zero(), ..*v };
        let mut parts: Vec<(usize, Vec<[Vertex; 3]>)> = source.parts.iter().map(|(m, all)| (*m, all.iter().map(|t| [laid(&t[0]), laid(&t[1]), laid(&t[2])]).collect())).collect();
        let tie = tie(&source.bones, &self.model.bones, &place);
        let known = |v: &Vertex| v.bones.iter().filter(|b| b.1 > 0.0 && tie.bones.get(usize::from(b.0)).is_some_and(Option::is_some)).map(|b| b.1).sum::<f32>() > 0.3;
        let (all, hung) = parts.iter().flat_map(|p| p.1.iter().flatten()).fold((0usize, 0usize), |(all, n), v| (all + 1, n + usize::from(known(v))));
        let own_bones = hung * 2 > all;
        if !own_bones {
            parts.iter_mut().flat_map(|p| p.1.iter_mut().flatten()).for_each(|v| v.bones = NO_BONES);
            return Laid { parts, own_bones, moved: false };
        }
        // a hat that hangs on nothing goes with the head below it
        if hung < all {
            let skin = Skin::new(parts.iter().flat_map(|p| &p.1).filter(|t| t.iter().all(known)).copied());
            parts.iter_mut().flat_map(|p| p.1.iter_mut().flatten()).filter(|v| !known(v)).for_each(|v| v.bones = skin.at(v.at, v.normal));
        }
        for v in parts.iter_mut().flat_map(|p| p.1.iter_mut().flatten()) {
            if !tie.ways.is_empty() {
                let (old_at, old_normal) = (v.at, v.normal);
                (v.at, v.normal) = (Vec3::ZERO, Vec3::ZERO);
                for (bone, share) in v.bones.iter().filter(|b| b.1 > 0.0) {
                    let way = &tie.ways[usize::from(*bone)];
                    v.at += way.transform_point3(old_at) * *share;
                    v.normal += way.transform_vector3(old_normal) * *share;
                }
                v.normal = v.normal.normalize_or(old_normal);
            }
            v.bones = shares(v.bones.iter().filter(|b| b.1 > 0.0).filter_map(|b| Some(((*tie.bones.get(usize::from(b.0))?)?, b.1))));
        }
        Laid { parts, own_bones, moved: !tie.ways.is_empty() }
    }

    /// How a file is laid over the character before anybody changes it: as it stands if it was made
    /// from it, or as high, looking the same way, and in the same place.
    pub fn best_hold(&self, source: &Source) -> Hold {
        let plain = Hold::default();
        if let Some((scale, turn)) = size_and_turn(&source.bones, &self.model.bones, self.front) {
            if scale == 1.0 && turn == Mat3::IDENTITY && !self.lay(source, &plain).moved {
                return plain;
            }
            return self.on_its_feet(source, Hold { scale, turn, ..plain });
        }
        // hands on the joints of these
        if !source.bones.is_empty() && matches!(self.lay(source, &plain), Laid { own_bones: true, moved: false, .. }) {
            return plain;
        }
        if self.matches(source, &self.lay(source, &plain).parts).0 * 20 > source.triangles() {
            return plain;
        }
        let (lo, hi) = source.bounds();
        // a thing that lies there flat is no tiny person
        let high = (hi.z - lo.z).max((hi - lo).max_element() * 0.25);
        let ratio = self.height() / high.max(1e-3);
        let scale = if (0.6..1.6).contains(&ratio) { 1.0 } else { ratio };
        self.on_its_feet(source, Hold { scale, ..plain })
    }

    /// Where the character stands: its feet on the same ground, its middle in the same place.
    pub fn on_its_feet(&self, source: &Source, hold: Hold) -> Hold {
        let hold = Hold { shift: Vec3::ZERO, ..hold };
        let place = hold.place();
        let (lo, hi) = bounds(source.parts.iter().flat_map(|p| p.1.iter().flatten()).map(|v| place.transform_point3(v.at)));
        let (middle, own) = ((lo + hi) * 0.5, (self.low + self.high) * 0.5);
        let shift = (own - middle).with_z(self.low.z - lo.z);
        // what stands nearly right stands right
        if hold.scale == 1.0 && hold.turn == Mat3::IDENTITY && shift.abs().max_element() < 3.0 { hold } else { Hold { shift, ..hold } }
    }

    /// Which triangle of the old body each one of the file is: how many, and by material and number.
    #[allow(clippy::type_complexity)]
    fn matches(&self, source: &Source, laid: &[(usize, Vec<[Vertex; 3]>)]) -> (usize, Vec<Vec<Option<(usize, usize)>>>) {
        let mut marks = Marks::default();
        let mut old: HashMap<[u32; 3], Vec<(usize, usize, Vec3, Vec3)>> = HashMap::new();
        let key = |mut k: [u32; 3]| {
            k.sort_unstable();
            k
        };
        for (p, part) in self.parts.iter().enumerate() {
            let own: Vec<u32> = part.points.iter().map(|q| marks.mark(q.uv)).collect();
            for (i, t) in part.part.triangles.iter().enumerate() {
                let at = t.map(|c| &part.points[usize::from(c)]);
                let middle = (at[0].at + at[1].at + at[2].at) / 3.0;
                let normal = (at[0].normal + at[1].normal + at[2].normal).normalize_or_zero();
                old.entry(key(t.map(|c| own[usize::from(c)]))).or_default().push((p, i, middle, normal));
            }
        }
        let mut taken: HashSet<(usize, usize)> = HashSet::new();
        let mut out = Vec::new();
        for (material, triangles) in laid {
            let name = plain(&source.materials[*material].name);
            let mut rows = Vec::with_capacity(triangles.len());
            for t in triangles {
                let found = (|| {
                    let k = key([marks.find(t[0].uv)?, marks.find(t[1].uv)?, marks.find(t[2].uv)?]);
                    let middle = (t[0].at + t[1].at + t[2].at) / 3.0;
                    let normal = (t[0].normal + t[1].normal + t[2].normal).normalize_or_zero();
                    let far = |c: &&(usize, usize, Vec3, Vec3)| {
                        let other = if self.parts[c.0].short == name { 0.0 } else { 6.0 };
                        c.2.distance(middle) + other + if c.3.dot(normal) < 0.0 { 1.0 } else { 0.0 }
                    };
                    let free = old.get(&k)?.iter().filter(|c| !taken.contains(&(c.0, c.1)));
                    // more than a foot away it is something else that uses the same texture
                    free.map(|c| (far(&c), (c.0, c.1))).filter(|c| c.0 < 14.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|c| c.1)
                })();
                if let Some(f) = found {
                    taken.insert(f);
                }
                rows.push(found);
            }
            out.push(rows);
        }
        (taken.len(), out)
    }

    /// Lays a file over the character: finds what of it is still there, and hangs the rest on the bones.
    pub fn fit(&self, vfs: &VirtualFs, source: &Source, hold: &Hold) -> Fitted {
        let Laid { parts: laid, own_bones, moved } = self.lay(source, hold);
        let (_, mut matches) = self.matches(source, &laid);

        // ---- which parts are still there
        let mut assets = Assets::default();
        let mut count = vec![0usize; self.parts.len()];
        matches.iter().flatten().flatten().for_each(|m| count[m.0] += 1);
        let mut stays: Vec<Option<Stay>> = Vec::new();
        for (p, part) in self.parts.iter().enumerate() {
            let whole = part.part.triangles.len();
            let special = part.part.eye || part.part.flexes > 0;
            let enough = if special { count[p] * 4 >= whole } else { count[p] == whole };
            if whole == 0 || count[p] == 0 || !enough {
                stays.push(None);
                continue;
            }
            // where its corners are now
            let mut sums = vec![(Vec3::ZERO, Vec3::ZERO, 0.0f32); part.points.len()];
            let mut there = HashSet::new();
            let mut material = None;
            let (mut other_bones, mut corners) = (0.0f32, 0.0f32);
            for ((m, triangles), rows) in laid.iter().zip(&matches) {
                for (t, found) in triangles.iter().zip(rows) {
                    let Some((_, i)) = found.filter(|f| f.0 == p) else { continue };
                    let old = part.part.triangles[i];
                    there.insert(i);
                    material.get_or_insert(*m);
                    let mut free = vec![0, 1, 2];
                    for v in t {
                        let far = |k: usize| {
                            let q = &part.points[usize::from(old[k])];
                            q.uv.distance(v.uv) * 1000.0 + q.at.distance(v.at) * 0.01
                        };
                        let Some(k) = free.iter().copied().min_by(|a, b| far(*a).total_cmp(&far(*b))) else { continue };
                        free.retain(|f| *f != k);
                        let c = usize::from(old[k]);
                        sums[c].0 += v.at;
                        sums[c].1 += v.normal;
                        sums[c].2 += 1.0;
                        let hung = v.bones;
                        if hung != NO_BONES {
                            let share = |of: &Shares, bone: u16| of.iter().filter(|b| b.0 == bone).map(|b| b.1).sum::<f32>();
                            let all = hung.iter().chain(&part.held[c]).map(|b| b.0).collect::<HashSet<_>>();
                            other_bones += all.into_iter().map(|b| (share(&hung, b) - share(&part.held[c], b)).abs()).sum::<f32>();
                            corners += 1.0;
                        }
                    }
                }
            }
            let now: Vec<Option<(Vec3, Vec3)>> = sums.iter().map(|s| (s.2 > 0.0).then(|| (s.0 / s.2, s.1.normalize_or(Vec3::Z)))).collect();
            let far = now.iter().zip(&part.points).filter_map(|(n, q)| Some(n.as_ref()?.0.distance(q.at))).fold(0f32, f32::max);
            let still = far < STILL;
            let mut stay = Stay::default();
            // a sleeve that moves in another way now is made anew
            if !special && (!still || other_bones > corners * 0.05) {
                stays.push(None);
                continue;
            }
            if !still {
                stay.moved = now.iter().enumerate().filter_map(|(i, n)| n.map(|n| (i, n.0, n.1))).collect();
                if part.part.eye {
                    let by = now.iter().zip(&part.points).filter_map(|(n, q)| Some(n.as_ref()?.0 - q.at));
                    let (sum, n) = by.fold((Vec3::ZERO, 0.0f32), |(s, n), d| (s + d, n + 1.0));
                    let bone = usize::from(part.held.first().map_or(0, |h| h[0].0));
                    stay.eye = self.model.bones.get(bone).map(|b| (Vec3::ZERO, b.from_model.transform_vector3(sum / n.max(1.0)), 1.0));
                }
            }
            let gone = part.part.triangles.iter().enumerate().filter(|t| !there.contains(&t.0));
            stay.gone = gone.map(|t| sorted(*t.1)).collect();
            if let Some(m) = material.filter(|_| !part.part.eye) {
                let old = Look::of(vfs, &mut assets, &part.material);
                stay.wears = (!same_picture(&old, &source.materials[m])).then_some(m);
            }
            stays.push(Some(stay));
        }

        self.put_eyes(source, &laid, &mut matches, &mut stays);

        // ---- the bones of the rest
        let is_new = |found: &Option<(usize, usize)>| found.is_none_or(|f| stays[f.0].is_none());
        let all = laid.iter().zip(&matches).flat_map(|(_, rows)| rows).filter(|f| is_new(f)).count();
        let skin = (all > 0 && !own_bones).then(|| Skin::new(self.triangles()));
        let mut known: HashMap<[u32; 6], Shares> = HashMap::new();
        let mut borne = |v: &Vertex| match &skin {
            Some(skin) => {
                let key = [v.at.x, v.at.y, v.at.z, v.normal.x, v.normal.y, v.normal.z].map(f32::to_bits);
                *known.entry(key).or_insert_with(|| skin.at(v.at, v.normal))
            }
            None => v.bones,
        };
        let (mut shown, mut new) = (Vec::new(), Vec::new());
        for ((material, triangles), rows) in laid.iter().zip(&matches) {
            let (mut every, mut fresh) = (Vec::with_capacity(triangles.len()), Vec::new());
            for (t, found) in triangles.iter().zip(rows) {
                let mut t = *t;
                match found.filter(|_| !is_new(found)) {
                    Some((p, i)) => {
                        let part = &self.parts[p];
                        for v in &mut t {
                            let near = part.part.triangles[i].iter().map(|c| usize::from(*c)).min_by(|a, b| part.points[*a].uv.distance(v.uv).total_cmp(&part.points[*b].uv.distance(v.uv)));
                            v.bones = near.map_or(NO_BONES, |c| part.held[c]);
                        }
                    }
                    None => {
                        t.iter_mut().for_each(|v| v.bones = borne(v));
                        fresh.push(t);
                    }
                }
                every.push(t);
            }
            shown.push((*material, every));
            if !fresh.is_empty() {
                new.push((*material, fresh));
            }
        }

        let lender = self.lender(&stays, &new);
        let special = || self.parts.iter().zip(&stays).filter(|p| p.0.part.flexes > 0);
        // teeth and tongue alone are no face
        let most = special().map(|p| p.0.points.len()).max();
        let face = special().find(|p| Some(p.0.points.len()) == most).map_or(Face::None, |p| match p.1 {
            Some(s) if s.moved.is_empty() && s.gone.is_empty() => Face::Stays,
            Some(_) => Face::Reshaped,
            None if lender.is_some() => Face::New,
            None => Face::Gone,
        });
        let names = |pick: fn(&Stay) -> bool| {
            let mut out: Vec<String> = self.parts.iter().zip(&stays).filter(|p| p.1.as_ref().is_some_and(pick)).map(|p| p.0.short.clone()).collect();
            out.dedup();
            out
        };
        Fitted {
            same: names(|s| s.moved.is_empty() && s.gone.is_empty()),
            reshaped: names(|s| !s.moved.is_empty() || !s.gone.is_empty()),
            face,
            hung: match all {
                0 => Hung::Nothing,
                _ if moved => Hung::Moved,
                _ if own_bones => Hung::File,
                _ => Hung::Old,
            },
            fresh: all,
            eyes: self.parts.iter().any(|p| p.part.eye).then(|| self.parts.iter().zip(&stays).any(|p| p.0.part.eye && p.1.is_some())),
            lender: lender.map(Arc::new),
            stays,
            shown,
            new,
        }
    }

    /// Only the game's own eyes look around, and have pupils. So they go to where the eyes of a new
    /// head are, if the file tells by a name.
    #[allow(clippy::type_complexity)]
    fn put_eyes(&self, source: &Source, laid: &[(usize, Vec<[Vertex; 3]>)], matches: &mut [Vec<Option<(usize, usize)>>], stays: &mut [Option<Stay>]) {
        let eyes: Vec<usize> = (0..self.parts.len()).filter(|p| self.parts[*p].part.eye && stays[*p].is_none()).collect();
        let is_eye = |name: &str| {
            let name = plain(name);
            name.contains("eye") && !["brow", "lash", "lid", "liner", "shadow", "glass", "occlusion", "wet"].iter().any(|w| name.contains(w))
        };
        // in the space where they look along X, so that Y is the side
        let mut found: Vec<(usize, usize, [Vec3; 3])> = Vec::new();
        for (part, (material, triangles)) in laid.iter().enumerate() {
            let by_material = is_eye(&source.materials[*material].name);
            for (i, t) in triangles.iter().enumerate() {
                if by_material || source.objects.get(usize::from(t[0].object)).is_some_and(|o| is_eye(o)) {
                    found.push((part, i, t.map(|v| self.front * v.at)));
                }
            }
        }
        if eyes.len() != 2 || found.len() < 8 {
            return;
        }
        let middle = |t: &[Vec3; 3]| (t[0].y + t[1].y + t[2].y) / 3.0;
        let (lo, hi) = bounds(found.iter().flat_map(|f| f.2));
        let nose = (lo.y + hi.y) * 0.5;
        let own: Vec<(Vec3, Vec3)> = eyes.iter().map(|p| bounds(self.parts[*p].points.iter().map(|q| self.front * q.at))).collect();
        let mut plan = Vec::new();
        for (n, (low, high)) in own.iter().enumerate() {
            let left = low.y + high.y > own[1 - n].0.y + own[1 - n].1.y;
            let (lo, hi) = bounds(found.iter().filter(|f| (middle(&f.2) > nose) == left).flat_map(|f| f.2));
            let (size, old) = (hi - lo, *high - *low);
            // the width: how high an eye is depends on the lids, and how deep on how it was made
            let larger = size.y / old.y.max(1e-3);
            let (from, to) = (Vec3::new(high.x, (low.y + high.y) * 0.5, (low.z + high.z) * 0.5), Vec3::new(hi.x, (lo.y + hi.y) * 0.5, (lo.z + hi.z) * 0.5));
            if !(0.3..3.0).contains(&size.y) || !(0.3..3.0).contains(&old.y) || size.y > size.z * 5.0 || from.distance(to) > 6.0 {
                return; // not two eyes, or not in a head
            }
            plan.push((left, from, to, larger.clamp(0.6, 1.6)));
        }
        let back = self.front.transpose();
        for (p, (left, from, to, larger)) in eyes.iter().zip(plan) {
            let part = &self.parts[*p];
            let there = |at: Vec3| back * (to + (self.front * at - from) * larger);
            let moved: Vec<_> = part.points.iter().enumerate().map(|(i, q)| (i, there(q.at), q.normal)).collect();
            let bone = usize::from(part.held.first().map_or(0, |h| h[0].0));
            let on_bone = |at: Vec3| self.model.bones.get(bone).map_or(at, |b| b.from_model.transform_point3(back * at));
            stays[*p] = Some(Stay { moved, eye: Some((on_bone(from), on_bone(to), larger)), ..Stay::default() });
            for (part, i, _) in found.iter().filter(|f| (middle(&f.2) > nose) == left) {
                matches[*part][*i] = Some((*p, 0));
            }
        }
    }

    /// The movements of the parts of the face that are gone, laid over the new face.
    fn lender(&self, stays: &[Option<Stay>], new: &[(usize, Vec<[Vertex; 3]>)]) -> Option<Lender> {
        let gone = |p: usize| stays[p].is_none() && self.parts[p].part.flexes > 0;
        if !(0..self.parts.len()).any(gone) {
            return None;
        }
        let directions = Directions::new();
        let per_part: Vec<Vec<Move>> = (0..self.parts.len()).map(|p| if gone(p) { moves_of(&self.mdl, &self.parts[p].part, &directions).map(gathered).unwrap_or_default() } else { Vec::new() }).collect();
        let mut heads: Vec<Move> = Vec::new();
        let mut moves = Vec::new();
        for all in per_part {
            let mut of_part = Vec::new();
            for m in all {
                let same = |h: &Move| h.what == m.what && h.ramp == m.ramp;
                let at = heads.iter().position(same).unwrap_or_else(|| {
                    heads.push(Move { points: HashMap::new(), ..m.clone() });
                    heads.len() - 1
                });
                of_part.push((at, m));
            }
            moves.push(of_part);
        }

        // ---- the places that move most say where the new face is: mouth, lids, brows
        let there = Skin::new(new.iter().flat_map(|p| &p.1).copied());
        let mut marks: Vec<(Vec3, Vec3)> = Vec::new();
        for (part, all) in self.parts.iter().zip(&moves) {
            let moved = |c: &u16| all.iter().any(|m| m.1.points.get(c).is_some_and(|p| p.0.length() > 0.12));
            marks.extend((0..part.points.len() as u16).filter(moved).map(|c| (part.points[usize::from(c)].at, part.points[usize::from(c)].normal)));
        }
        let marks: Vec<(Vec3, Vec3)> = marks.iter().step_by((marks.len() / 400).max(1)).copied().collect();
        if marks.len() < 20 {
            return None;
        }
        // from the old one to the new one, by size and place alone
        let (mut size, mut shift, mut off) = (1.0f32, Vec3::ZERO, f32::INFINITY);
        for _ in 0..20 {
            let mut pairs: Vec<(f32, Vec3, Vec3)> = Vec::new();
            for (at, normal) in &marks {
                let p = *at * size + shift;
                if let Some((far, i, parts)) = there.nearest(p, *normal) {
                    let t = there.triangles[i as usize].0;
                    pairs.push((far, *at, t[0] * parts[0] + t[1] * parts[1] + t[2] * parts[2]));
                }
            }
            pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
            pairs.truncate((pairs.len() * 4 / 5).max(1));
            let n = pairs.len() as f32;
            off = pairs.iter().map(|p| p.0).sum::<f32>() / n;
            let (a, b) = pairs.iter().fold((Vec3::ZERO, Vec3::ZERO), |s, p| (s.0 + p.1, s.1 + p.2));
            let (a, b) = (a / n, b / n);
            let (over, under) = pairs.iter().fold((0.0, 0.0), |s, p| (s.0 + (p.1 - a).dot(p.2 - b), s.1 + (p.1 - a).length_squared()));
            size = (over / f32::max(under, 1e-6)).clamp(0.7, 1.4);
            shift = b - a * size;
        }
        if off > 1.2 {
            return None;
        }
        let way = Affine3A::from_scale_rotation_translation(Vec3::splat(size), glam::Quat::IDENTITY, shift).inverse();
        let corners = self.parts.iter().enumerate().flat_map(|(p, part)| part.part.triangles.iter().map(move |t| (p, *t))).collect();
        Some(Lender { way, size: 1.0 / size, skin: Skin::new(self.triangles()), corners, heads, moves })
    }

    /// Makes the character's files. `into` is the model they belong to, `name` where the new
    /// materials go.
    fn files(&self, vfs: &VirtualFs, compiler: &Path, source: &Source, fitted: &Fitted, into: &str, name: &str, notes: &mut Vec<String>) -> Result<Vec<(String, Vec<u8>)>, String> {
        let stem = name.rsplit('/').next().unwrap_or(name);
        // the old folders are searched first, so the names must be new ones
        let start: String = stem.chars().take(28).collect();
        let names: Vec<String> = material_names(source).iter().map(|n| format!("{start}_{n}")).collect();
        let mut stays = fitted.stays.clone();
        let mut assets = Assets::default();
        let mut wears: Vec<Wear> = Vec::new();
        let mut order: Vec<usize> = Vec::new();
        for (m, _) in &fitted.new {
            // the same texture as before: then also the same shine, and the same skins
            let material = &source.materials[*m];
            let old = self.parts.iter().find(|p| p.short == plain(&material.name) && !p.part.eye).filter(|p| same_picture(&Look::of(vfs, &mut assets, &p.material), material));
            order.push(*m);
            wears.push(old.map_or_else(|| Wear::New(names[*m].clone()), |p| Wear::Old(p.part.material)));
        }
        for stay in stays.iter_mut().flatten() {
            if let Some(m) = stay.wears {
                let wanted = Wear::New(names[m].clone());
                let at = wears.iter().position(|w| *w == wanted).unwrap_or_else(|| {
                    order.push(m);
                    wears.push(wanted);
                    wears.len() - 1
                });
                stay.wears = Some(at);
            }
        }
        let mut files = files_of(source, |i| order.iter().zip(&wears).any(|(m, w)| *m == i && matches!(w, Wear::New(_))), &names, name, "flesh", notes);

        let made = if fitted.new.is_empty() {
            None
        } else {
            let corner = |v: &Vertex| {
                let strong = shares(v.bones.iter().copied().take(MOST_BONES));
                let bones = strong.iter().filter(|b| b.1 > 0.02).map(|b| (usize::from(b.0), b.1));
                Corner { at: v.at, normal: v.normal, uv: v.uv, bones: bones.collect() }
            };
            let parts = fitted.new.iter().map(|(m, all)| (*m, all.iter().map(|t| [corner(&t[0]), corner(&t[1]), corner(&t[2])]).collect()));
            let mut moving = Vec::new();
            if let Some(l) = &fitted.lender {
                let mut seen = HashSet::new();
                for v in fitted.new.iter().flat_map(|p| p.1.iter().flatten()) {
                    if seen.insert([v.at.x, v.at.y, v.at.z, v.normal.x, v.normal.y, v.normal.z].map(f32::to_bits)) && !l.lend(v.at, v.normal).is_empty() {
                        moving.push((v.at, v.normal));
                    }
                }
            }
            let shape = Shape { bones: Bones::of(&self.model.bones), parts: parts.collect(), moving };
            let made = Workshop::new()?.make(compiler, &shape, &names, name, name, "flesh", None)?;
            if !made.files.iter().any(|f| f.0.ends_with(".mdl")) {
                return Err(complaint(&made.log));
            }
            Some(made)
        };
        let find = |ending: &str| made.as_ref().and_then(|m| m.files.iter().find(|f| f.0.ends_with(ending))).map(|f| f.1.as_slice());
        let new = find(".mdl");
        if new.is_some_and(|n| !same_bones(&self.mdl, n)) {
            return Err("The model compiler changed the bones, so the new body does not fit the character.".into());
        }
        let odd = "The character has something in it that is not understood.";
        let own: Vec<Part> = self.parts.iter().map(|p| p.part.clone()).collect();
        let wears: Vec<(String, Wear)> = order.iter().map(|m| names[*m].clone()).zip(wears).collect();
        let lend = fitted.lender.as_ref().map(|l| move |p: Vec3, normal: Vec3| l.lend(p, normal));
        let lend = fitted.lender.as_ref().zip(lend.as_ref()).map(|(l, f)| (l.heads.as_slice(), f as &Lend));
        let mdl = join_mdl(&self.mdl, &own, &stays, new, &wears, &format!("models/{name}/"), lend).ok_or(odd)?;
        let stem = into.trim_end_matches(".mdl");
        let kept: usize = own.iter().zip(&stays).filter(|p| p.1.is_some()).map(|p| p.0.triangles.len()).sum();
        let mut expected = Some(kept + fitted.fresh);
        for (ending, old) in &self.vtx {
            let new = find(ending);
            if new.is_none() && made.is_some() {
                continue;
            }
            let vtx = join_vtx(old, &own, &stays, new).ok_or(odd)?;
            let check = MdlModel::parse(&mdl, &vtx).map_err(|e| format!("The character came out wrong: {e}"))?;
            if let Some(n) = expected.take() {
                if check.triangle_count() < n {
                    notes.push(format!("{} triangles were left out: they have no area, or lie exactly on others.", n - check.triangle_count()));
                }
            }
            files.push((format!("{stem}{ending}"), vtx));
        }
        files.push((format!("{stem}.mdl"), mdl));
        if let Some(phy) = &self.phy {
            files.push((format!("{stem}.phy"), phy.clone()));
        }
        Ok(files)
    }
}

/// Makes a character with a new body and saves it into the mod. `everywhere`: it takes the place of
/// the old one in the whole game.
pub fn import_body(vfs: &VirtualFs, compiler: &Path, source: &Source, body: &Body, hold: &Hold, name: &str, everywhere: bool, mod_folder: &str) -> Result<Made, String> {
    if let Some(problem) = name_problem(name) {
        return Err(problem);
    }
    let name = name.trim();
    let fitted = body.fit(vfs, source, hold);
    let mut notes = Vec::new();
    let path = if everywhere { body.path.clone() } else { model_path(name) };
    let files = body.files(vfs, compiler, source, &fitted, &path, name, &mut notes)?;
    let mut report = write_into_mod(vfs, mod_folder, &files)?;
    report.notes.splice(0..0, notes);
    Ok(Made { path, models: Vec::new(), picture: None, report })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{find_compiler, read, write_glb};

    #[test]
    fn marks_and_nearest() {
        let mut marks = Marks::default();
        let a = marks.mark(Vec2::new(0.25, 0.5));
        assert_eq!((marks.mark(Vec2::new(0.25004, 0.49996)), marks.mark(Vec2::new(0.251, 0.5))), (a, a + 1));
        assert_eq!(marks.find(Vec2::new(0.6, 0.5)), None);
        let t = [Vec3::ZERO, Vec3::X * 4.0, Vec3::Y * 4.0];
        let (at, parts) = nearest_on(Vec3::new(1.0, 1.0, 3.0), t);
        assert!((at - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-5 && (parts[1] - 0.25).abs() < 1e-5 && (parts[2] - 0.25).abs() < 1e-5);
        assert_eq!(nearest_on(Vec3::new(-1.0, -1.0, 0.0), t).0, Vec3::ZERO);
        let one = |b| [(b, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
        let flat = |t: [Vec3; 3], bone| t.map(|at| Vertex { at, normal: Vec3::Z, uv: Vec2::ZERO, object: 0, bones: one(bone) });
        let skin = Skin::new([flat(t, 3), flat(t.map(|p| p + Vec3::Z * 50.0), 7)].into_iter());
        assert_eq!((skin.at(Vec3::new(1.0, 1.0, 20.0), Vec3::Z)[0].0, skin.at(Vec3::new(1.0, 1.0, 40.0), Vec3::Z)[0].0), (3, 7));
        assert_eq!((crate::tie::bone_key("Bip01_L_Arm.001"), shares([(1, 2.0), (2, 1.0), (1, 1.0)].into_iter())[0]), ("bip01 l arm".into(), (1, 0.75)));
    }

    /// `BCK_GAME`: a game folder with its SDK whose `Bin` may be written to. Characters go out as
    /// files for Blender and come back: as they were, reshaped, and as if they were something new.
    #[test]
    #[ignore = "needs the game's SDK and writes into BCK_GAME"]
    fn characters_can_be_made_again() {
        let root = crate::playground();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let compiler = find_compiler(&root).unwrap();
        let mut all: Vec<String> = vfs.entries().map(|e| e.path.clone()).filter(|p| p.ends_with(".mdl") && Body::is_one(p) && !p.contains("bck_") && !p.contains("crowd")).collect();
        all.sort();
        let every: usize = std::env::var("BCK_EVERY").ok().and_then(|n| n.parse().ok()).unwrap_or(9);
        let only = std::env::var("BCK_ONLY").ok();
        let some: Vec<String> = all.into_iter().filter(|p| only.as_ref().is_none_or(|o| p.contains(o.as_str()))).step_by(every).collect();
        let (vfs, root, compiler) = (&vfs, &root, &compiler);
        let one = |path: &String| -> Vec<String> {
            let mut bad = Vec::new();
            let body = match Body::read(vfs, path, None) {
                Ok(b) => b,
                Err(e) => {
                    println!("{path}: {e}");
                    return bad;
                }
            };
            let stem = path.rsplit('/').next().unwrap().trim_end_matches(".mdl").to_owned();
            let glb = std::env::temp_dir().join(format!("bck-body-{}-{stem}.glb", std::process::id()));
            std::fs::write(&glb, write_glb(&body.parcel(vfs))).unwrap();
            let source = read(&glb).unwrap();
            let _ = std::fs::remove_file(&glb);
            let mut said = format!("{path}: {} triangles, {} high, talks {}", source.triangles(), body.height(), body.talks());
            if source.bones.len() != body.model.bones.len() || body.best_hold(&source) != Hold::default() {
                bad.push(format!("{path}: {} bones of {}, {:?}", source.bones.len(), body.model.bones.len(), body.best_hold(&source)));
            }
            let head = body.low.z + body.height() * 0.85;
            let changed = |what: &str| {
                let mut s = source.clone();
                for v in s.parts.iter_mut().flat_map(|p| p.1.iter_mut().flatten()) {
                    match what {
                        // a nose, about
                        "reshaped" if v.at.z > head => v.at.x += 0.3,
                        "bare" => (v.bones, v.uv) = (NO_BONES, v.uv + Vec2::splat(0.37)),
                        "hung" => v.uv += Vec2::splat(0.37),
                        _ => {}
                    }
                }
                s
            };
            for what in ["same", "reshaped", "hung", "bare"] {
                let s = changed(what);
                let fitted = body.fit(vfs, &s, &Hold::default());
                let name = format!("bck_test/{stem}_{what}");
                let made = match import_body(vfs, compiler, &s, &body, &Hold::default(), &name, false, "zz_bck_bodies") {
                    Ok(m) => m,
                    Err(e) => {
                        bad.push(format!("{path} {what}: {e}"));
                        continue;
                    }
                };
                let file = |p: &str| std::fs::read(root.join("Bin/loader/blse/mods/zz_bck_bodies").join(p)).unwrap();
                let new = MdlModel::parse(&file(&made.path), &file(&made.path.replace(".mdl", ".dx80.vtx"))).unwrap();
                let other = MdlModel::parse(&file(&made.path), &file(&made.path.replace(".mdl", ".dx7_2bone.vtx"))).unwrap();
                // each corner of the old one beside the same corner of the new one, both standing
                let posed = |v: &bck_formats::mdl::MdlVertex| if body.pose.is_empty() { v.pos_src } else { MdlModel::posed(v, &body.pose).0 };
                let corners = |m: &MdlModel| -> Vec<(Vec3, Vec3)> { m.submeshes.iter().flat_map(|s| &s.vertices).map(|v| (v.pos_src, posed(v))).collect() };
                let (old, now) = (corners(&body.model), corners(&new));
                let mut far: Vec<f32> = old
                    .iter()
                    .step_by((old.len() / 1200).max(1))
                    .map(|o| {
                        let near = now.iter().map(|n| n.0.distance(o.0)).fold(f32::INFINITY, f32::min);
                        now.iter().filter(|n| n.0.distance(o.0) < near + 0.01).map(|n| n.1.distance(o.1)).fold(f32::INFINITY, f32::min)
                    })
                    .collect();
                far.sort_by(f32::total_cmp);
                let (off, usual) = (far[far.len() * 95 / 100], far[far.len() - 1]);
                said += &format!("\n   {what}: {:?} {:?}, {} new, same {:?}, reshaped {:?}, {off:.2} off, {usual:.2} at most, {} and {} triangles, {:?}", fitted.face, fitted.hung, fitted.fresh, fitted.same.len(), fitted.reshaped, new.triangle_count(), other.triangle_count(), made.report.notes);
                let right = match what {
                    // one of the game has two triangles twice
                    "same" => fitted.fresh < 4 && (fitted.reshaped.is_empty() || fitted.fresh > 0) && fitted.face != Face::Gone,
                    "reshaped" => !body.talks() || fitted.face == Face::Reshaped,
                    "hung" => fitted.hung == Hung::File && (!body.talks() || fitted.face == Face::New),
                    _ => fitted.hung == Hung::Old,
                };
                // the movements of a face that was made anew, beside the old ones
                if what == "hung" && body.talks() {
                    let directions = Directions::new();
                    let bytes = file(&made.path);
                    let own = parts(&bytes, &file(&made.path.replace(".mdl", ".dx80.vtx"))).unwrap();
                    let mut new: HashMap<(usize, [u32; 4]), Vec<(Vec3, Vec3, Vec3)>> = HashMap::new();
                    for part in own.iter().skip(body.parts.len()).filter(|p| p.flexes > 0) {
                        let points = part.points(&bytes).unwrap();
                        for m in moves_of(&bytes, part, &directions).unwrap() {
                            new.entry((m.what, m.ramp.map(f32::to_bits))).or_default().extend(m.points.iter().map(|(i, w)| (points[usize::from(*i)].at, points[usize::from(*i)].normal, w.0)));
                        }
                    }
                    let mut wrong = Vec::new();
                    for part in body.parts.iter().filter(|p| p.part.flexes > 0) {
                        for m in moves_of(&body.mdl, &part.part, &directions).unwrap() {
                            let now = new.get(&(m.what, m.ramp.map(f32::to_bits)));
                            for (i, (way, _)) in m.points.iter().filter(|p| p.1.0.length() > 0.1).step_by(3) {
                                let q = &part.points[usize::from(*i)];
                                let same = now.into_iter().flatten().filter(|n| n.0.distance(q.at) < 0.02);
                                wrong.push(same.map(|n| n.2.distance(*way)).fold(way.length(), f32::min) / way.length());
                            }
                        }
                    }
                    wrong.sort_by(f32::total_cmp);
                    let [half, most] = [50, 90].map(|p| wrong.get(wrong.len() * p / 100).copied().unwrap_or(0.0));
                    said += &format!("\n      {} movements, wrong by {:.1}% in the middle, {:.0}% in the worst tenth", new.len(), half * 100.0, most * 100.0);
                    if half > 0.03 || most > 0.4 {
                        bad.push(format!("{path}: movements wrong by {:.0}% and {:.0}%", half * 100.0, most * 100.0));
                    }
                }
                if !right || off > if what == "reshaped" { 0.32 } else { 0.1 } {
                    bad.push(format!("{path} {what}: {off:.2} off, {:?} {:?} {}", fitted.face, fitted.hung, fitted.fresh));
                }
            }
            println!("{said}");
            bad
        };
        let bad: Vec<String> = bck_project::assets::parallel(&some, one).into_iter().flatten().collect();
        let _ = std::fs::remove_dir_all(root.join("Bin/loader/blse/mods/zz_bck_bodies"));
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
