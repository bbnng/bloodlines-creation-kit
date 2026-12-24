//! Making the game's files of a model: the compiler of the SDK reads a text form of the triangles.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use bck_formats::anim::Bone;
use bck_formats::mdl::MdlModel;
use bck_project::{ExportReport, write_into_mod};
use bck_vfs::VirtualFs;
use glam::{Affine3A, Vec2, Vec3};

use crate::fit::bounds;
use crate::read::{Source, Vertex};
use crate::weapon::Role;
use crate::texture::{has_holes, plain, texture};

/// What things and people bump into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solid {
    /// One simple shape around it all.
    Simple,
    /// One around each separate piece: for a table that things roll under.
    Pieces,
    Nothing,
}

#[derive(Debug, Clone)]
pub struct Options {
    /// Folder and name below `models/`, without the ending.
    pub name: String,
    pub scale: f32,
    pub solid: Solid,
    /// What it sounds like when hit, as the game calls it: `wood`, `metal`.
    pub surface: String,
}

#[derive(Debug)]
pub struct Made {
    /// The model as a map names it.
    pub path: String,
    /// All models of an item, as its file names them.
    pub models: Vec<(Role, String)>,
    /// The item's new picture, as its file names it.
    pub picture: Option<String>,
    pub report: ExportReport,
}

pub fn model_path(name: &str) -> String {
    format!("models/{}.mdl", name.trim())
}

/// Why a model cannot have this name, if so.
pub fn name_problem(name: &str) -> Option<String> {
    let name = name.trim();
    let part = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b));
    if name.is_empty() || name.len() > 60 || !name.split('/').all(part) {
        return Some("Up to 60 of a-z, 0-9, _ and -, with / between folders.".into());
    }
    (!name.contains('/')).then(|| "A folder of your own first, like my_mod/lamp.".into())
}

/// Where the SDK of the Unofficial Patch may be: beside the game's program, or where older versions put it.
pub fn sdk_folders(game: &Path) -> Vec<PathBuf> {
    let folders = [Some(game), game.parent()].into_iter().flatten();
    folders.flat_map(|f| [f.join("SDKBinaries"), f.join("Patch_Extras/Developer Tools/Bloodlines SDK/SDKBinaries")]).collect()
}

/// The model compiler that comes with the SDK of the Unofficial Patch.
pub fn find_compiler(game: &Path) -> Option<PathBuf> {
    sdk_folders(game).into_iter().map(|f| f.join("studiomdl.exe")).find(|p| p.is_file())
}

/// Names for the materials' files: short, plain, each its own.
pub fn material_names(source: &Source) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in &source.materials {
        let plain: String = m.name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(32).collect();
        let base = Some(plain.trim_matches('_')).filter(|n| !n.is_empty()).unwrap_or("material").to_owned();
        let free = |n: &String| !out.contains(n);
        let name = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}_{n}") }).find(free).unwrap_or_default();
        out.push(name);
    }
    out
}

/// A corner of a triangle with the bones that carry it and their shares.
#[derive(Debug, Clone)]
pub struct Corner {
    pub at: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub bones: Vec<(usize, f32)>,
}

/// Names, parents and places of bones, as the mesh was made on them.
#[derive(Debug, Clone)]
pub struct Bones(Vec<(String, Option<usize>, Affine3A)>);

impl Bones {
    /// Things have a single one.
    fn single() -> Self {
        Self(vec![("root".into(), None, Affine3A::IDENTITY)])
    }

    pub fn of(bones: &[Bone]) -> Self {
        Self(bones.iter().map(|b| (b.name.clone(), b.parent, b.from_model.inverse())).collect())
    }
}

/// Triangles in a model's space, by material.
#[derive(Debug, Clone)]
pub struct Shape {
    pub bones: Bones,
    pub parts: Vec<(usize, Vec<[Corner; 3]>)>,
    /// Points that facial movements will move, with their directions.
    pub moving: Vec<(Vec3, Vec3)>,
}

fn nodes(shape: &Shape) -> String {
    let mut out = String::from("nodes\n");
    for (i, (name, parent, _)) in shape.bones.0.iter().enumerate() {
        let _ = writeln!(out, "{i} \"{name}\" {}", parent.map_or(-1, |p| p as i32));
    }
    out + "end\n"
}

/// Tells the compiler which points move, so that it keeps them apart for the game. The movements
/// themselves are written later.
fn vta(shape: &Shape) -> String {
    let mut out = format!("version 1\n{}skeleton\ntime 0\ntime 1\nend\nvertexanimation\n", nodes(shape)); // without the bones it crashes
    for time in 0..2 {
        let _ = writeln!(out, "time {time}");
        for (i, (p, n)) in shape.moving.iter().enumerate() {
            let _ = writeln!(out, "{i} {:.5} {:.5} {:.5} {:.5} {:.5} {:.5}", p.x + time as f32, p.y, p.z, n.x, n.y, n.z);
        }
    }
    out.push_str("end\n");
    out
}

/// Triangles by their material.
type Parts = Vec<(usize, Vec<[Corner; 3]>)>;

/// The compiler needs four times as long for twice the triangles, and gives up at some 25,000 in one
/// file. So a larger mesh becomes several bodies of one model. What moves in a face stays in the first.
fn bodies(shape: &Shape) -> Vec<Parts> {
    const ENOUGH: usize = 3000;
    /// The compiler takes 32, and a character may have some of its own.
    const MOST: usize = 24;
    let all: usize = shape.parts.iter().map(|p| p.1.len()).sum();
    if all <= ENOUGH {
        return vec![shape.parts.clone()];
    }
    let bits = |v: Vec3| v.to_array().map(f32::to_bits);
    let moving: HashSet<_> = shape.moving.iter().map(|m| bits(m.0)).collect();
    let room = ENOUGH.max(all.div_ceil(MOST));
    let mut out: Vec<Parts> = vec![Vec::new()];
    let add = |to: &mut Parts, material: usize, t: &[Corner; 3]| match to.last_mut().filter(|p| p.0 == material) {
        Some(part) => part.1.push(t.clone()),
        None => to.push((material, vec![t.clone()])),
    };
    let mut rest = Vec::new();
    for (material, triangles) in &shape.parts {
        for t in triangles {
            if t.iter().any(|c| moving.contains(&bits(c.at))) { add(&mut out[0], *material, t) } else { rest.push((*material, t)) }
        }
    }
    let mut count = if out[0].is_empty() { 0 } else { room }; // a face is a body for itself
    for (material, t) in rest {
        if count >= room {
            out.push(Vec::new());
            count = 0;
        }
        count += 1;
        if let Some(last) = out.last_mut() {
            add(last, material, t);
        }
    }
    out
}

/// The outermost points of a large mesh, as triangles: one solid shape around them is as good as one
/// around all, and the game has less to calculate.
fn outline(shape: &Shape) -> Parts {
    const WAYS: usize = 160;
    let corners: Vec<&Corner> = shape.parts.iter().flat_map(|p| p.1.iter().flatten()).collect();
    let mut found: Vec<&Corner> = Vec::new();
    for i in 0..WAYS {
        // evenly around a ball
        let z = 1.0 - (i as f32 + 0.5) * 2.0 / WAYS as f32;
        let (side, turn) = ((1.0 - z * z).sqrt(), i as f32 * 2.399_963);
        let way = Vec3::new(side * turn.cos(), side * turn.sin(), z);
        if let Some(c) = corners.iter().max_by(|a, b| a.at.dot(way).total_cmp(&b.at.dot(way)))
            && found.iter().all(|f| f.at != c.at)
        {
            found.push(c);
        }
    }
    let Some(first) = found.first().copied() else { return Vec::new() };
    let material = shape.parts.first().map_or(0, |p| p.0);
    let triangles = found[1..].windows(2).map(|w| [first.clone(), w[0].clone(), w[1].clone()]).collect();
    vec![(material, triangles)]
}

/// The triangles as the compiler reads them.
fn smd(shape: &Shape, parts: &Parts, names: &[String]) -> String {
    let bones = &shape.bones.0;
    let mut out = format!("version 1\n{}skeleton\ntime 0\n", nodes(shape));
    for (i, (_, parent, place)) in bones.iter().enumerate() {
        let local = parent.and_then(|p| bones.get(p)).map_or(*place, |p| p.2.inverse() * *place);
        let (z, y, x) = glam::Mat3::from(local.matrix3).to_euler(glam::EulerRot::ZYX);
        let p = local.translation;
        let _ = writeln!(out, "{i} {:.6} {:.6} {:.6} {x:.6} {y:.6} {z:.6}", p.x, p.y, p.z);
    }
    out.push_str("end\ntriangles\n");
    for (material, triangles) in parts {
        for t in triangles {
            let _ = writeln!(out, "{}", names[*material]);
            for v in t {
                let (p, n) = (v.at, v.normal);
                let first = v.bones.first().map_or(0, |b| b.0);
                let _ = write!(out, "{first} {:.5} {:.5} {:.5} {:.5} {:.5} {:.5} {:.6} {:.6}", p.x, p.y, p.z, n.x, n.y, n.z, v.uv.x, 1.0 - v.uv.y);
                if v.bones.len() > 1 {
                    let _ = write!(out, " {}", v.bones.len());
                    for (bone, share) in &v.bones {
                        let _ = write!(out, " {bone} {share:.4}");
                    }
                }
                out.push('\n');
            }
        }
    }
    out.push_str("end\n");
    out
}

/// What the compiler is told. `solid`: with a solid shape, and whether each piece has its own.
fn qc(shape: &Shape, model: &str, materials: &str, surface: &str, solid: Option<bool>, bodies: usize) -> String {
    let mut out = format!("$modelname \"{model}.mdl\"\n$cdmaterials \"models/{materials}/\"\n$surfaceprop \"{surface}\"\n{}$sequence \"idle\" \"ref.smd\" fps 30\n", if shape.moving.is_empty() { "$body \"body\" \"ref.smd\"\n" } else { "$model \"body\" \"ref.smd\" {\n\tflexfile \"face.vta\" {\n\t\tdefaultflex frame 0\n\t\tflex \"moves\" frame 1\n\t}\n}\n" });
    for i in 1..bodies {
        let _ = writeln!(out, "$body \"body{i}\" \"ref{i}.smd\"");
    }
    if shape.bones.0.len() > 1 {
        // it leaves out bones that nothing hangs on
        for (i, (name, ..)) in shape.bones.0.iter().enumerate() {
            let _ = writeln!(out, "$attachment \"keep{i}\" \"{name}\" 0 0 0");
        }
    }
    if let Some(pieces) = solid {
        // about as heavy as a wooden crate of its size
        let (lo, hi) = bounds(shape.parts.iter().flat_map(|p| p.1.iter().flatten()).map(|c| c.at));
        let size = hi - lo;
        let litres = size.x * size.y * size.z * 0.0164;
        let file = if bodies > 1 { "solid.smd" } else { "ref.smd" };
        let mass = (litres * 0.15).clamp(1.0, 500.0);
        let _ = write!(out, "$collisionmodel \"{file}\"\n{{\n\t$mass {mass:.0}\n{}}}\n", if pieces { "\t$concave\n" } else { "" });
    }
    out
}

/// More would take minutes to make, and the game would crawl.
const MOST_TRIANGLES: usize = 100_000;
const MOST_MATERIALS: usize = 32;
const TOO_MUCH: &str = "That is too much for the game: its own characters have about 5000. Make it simpler in your program first; in Blender: Add Modifier > Decimate.";

/// What the compiler made: files with their paths in the game, and what it said.
pub struct Compiled {
    pub files: Vec<(String, Vec<u8>)>,
    pub log: String,
}

/// A folder of its own that goes away with it.
pub struct Workshop(PathBuf);

impl Workshop {
    pub fn new() -> Result<Self, String> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!("bck-model-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(folder.join("game")).map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(Self(folder))
    }

    /// Runs the compiler on a shape. Without a model among the files it failed.
    pub fn make(&self, compiler: &Path, shape: &Shape, names: &[String], model: &str, materials: &str, surface: &str, solid: Option<bool>) -> Result<Compiled, String> {
        let put = |file: &str, text: &str| std::fs::write(self.0.join(file), text).map_err(|e| e.to_string());
        let count: usize = shape.parts.iter().map(|p| p.1.len()).sum();
        if count > MOST_TRIANGLES {
            return Err(format!("It has {count} triangles. {TOO_MUCH}"));
        }
        let used = shape.parts.iter().filter(|p| !p.1.is_empty()).map(|p| p.0).collect::<HashSet<_>>().len();
        if used > MOST_MATERIALS {
            return Err(format!("It uses {used} materials, and a model of the game can have {MOST_MATERIALS}. Join some of them in your program, or make several models of it."));
        }
        let bodies = bodies(shape);
        for (i, parts) in bodies.iter().enumerate() {
            put(&if i == 0 { "ref.smd".to_owned() } else { format!("ref{i}.smd") }, &smd(shape, parts, names))?;
        }
        if let Some(pieces) = solid.filter(|_| bodies.len() > 1) {
            put("solid.smd", &if pieces { smd(shape, &shape.parts, names) } else { smd(shape, &outline(shape), names) })?;
        }
        if !shape.moving.is_empty() {
            put("face.vta", &vta(shape))?;
        }
        put("model.qc", &qc(shape, model, materials, surface, solid, bodies.len()))?;
        let log = compile(compiler, &self.0)?;
        let path = model_path(model);
        let (folder, stem) = path.trim_end_matches(".mdl").rsplit_once('/').unwrap_or(("models", model));
        let mine = |n: &str| n.strip_prefix(stem).is_some_and(|rest| rest.starts_with('.'));
        let mut files = Vec::new();
        for file in std::fs::read_dir(self.0.join("game").join(folder)).into_iter().flatten().flatten() {
            if let (Some(n), Ok(bytes)) = (file.file_name().to_str().filter(|n| mine(n)), std::fs::read(file.path())) {
                files.push((format!("{folder}/{n}"), bytes));
            }
        }
        Ok(Compiled { files, log })
    }
}

impl Drop for Workshop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the compiler and returns what it said.
fn compile(compiler: &Path, work: &Path) -> Result<String, String> {
    let log = work.join("log.txt");
    let file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let same = file.try_clone().map_err(|e| e.to_string())?;
    let mut command = Command::new(compiler);
    command.arg("-vtmb").arg("-game").arg(work.join("game")).arg(work.join("model.qc"));
    command.current_dir(compiler.parent().unwrap_or(work)).stdin(Stdio::null()).stdout(file).stderr(same);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|e| format!("The model compiler does not start: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() < Duration::from_secs(300) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The model compiler does not finish. The model may have too many triangles.".into());
            }
        }
    }
    Ok(String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned())
}

/// What is wrong, by the compiler's log.
pub fn complaint(log: &str) -> String {
    // It has room for 52,428 corners and simply ends when there are more.
    let corners = |l: &str| l.strip_prefix("vertices")?.split_once('(')?.1.split_whitespace().next()?.parse::<usize>().ok();
    if log.lines().filter_map(corners).sum::<usize>() > 45_000 {
        return format!("It has too many triangles, or too many hard edges between them. {TOO_MUCH}");
    }
    let bad = log.lines().map(str::trim).filter(|l| ["error", "too many", "abort", "unable", "can't"].iter().any(|w| l.to_ascii_lowercase().contains(w)));
    let said: Vec<&str> = bad.take(4).collect();
    if said.is_empty() { "The model compiler made no model and did not say why.".into() } else { format!("The model compiler says: {}", said.join(" ")) }
}

/// The files of a source's materials below `models/<folder>/`.
pub fn material_files(source: &Source, names: &[String], folder: &str, surface: &str, notes: &mut Vec<String>) -> Vec<(String, Vec<u8>)> {
    files_of(source, |i| source.parts.iter().any(|p| p.0 == i), names, folder, surface, notes)
}

/// The same for some of its materials.
pub fn files_of(source: &Source, some: impl Fn(usize) -> bool, names: &[String], folder: &str, surface: &str, notes: &mut Vec<String>) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (at, material) in source.materials.iter().enumerate().filter(|(i, _)| some(*i)) {
        let picture = material.picture.as_ref().map(|p| p.open()).transpose();
        let picture = picture.unwrap_or_else(|e| {
            notes.push(e);
            None
        });
        if let Some(missing) = &material.missing {
            notes.push(format!("The texture {missing} was not found, so its surface has one plain color. Put it beside the model's file and import it again."));
        }
        let picture = picture.unwrap_or_else(|| plain(material.color));
        let holes = material.see_through && has_holes(&picture);
        let (tth, ttz) = texture(&picture, holes);
        let base = format!("models/{folder}/{}", names[at]);
        let mut vmt = format!("\"VertexLitGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{base}\"\r\n\t\"$surfaceprop\" \"{surface}\"\r\n");
        if holes {
            vmt.push_str("\t\"$alphatest\" \"1\"\r\n");
        }
        if material.two_sided {
            vmt.push_str("\t\"$nocull\" \"1\"\r\n");
        }
        vmt.push_str("}\r\n");
        files.extend([(format!("materials/{base}.vmt"), vmt.into_bytes()), (format!("materials/{base}.tth"), tth), (format!("materials/{base}.ttz"), ttz)]);
    }
    files
}

/// Makes the model with its textures and saves it into the mod.
pub fn import(vfs: &VirtualFs, compiler: &Path, source: &Source, options: &Options, mod_folder: &str) -> Result<Made, String> {
    if let Some(problem) = name_problem(&options.name) {
        return Err(problem);
    }
    let name = options.name.trim();
    let (lo, hi) = source.bounds();
    let size = (hi - lo) * options.scale;
    if !(size.max_element() > 0.05 && size.max_element() < 16_000.0) {
        let how = if size.max_element() > 1.0 { "larger than a whole map" } else { "too small to be seen" };
        return Err(format!("With this size it is {how}. Change its size first."));
    }
    let names = material_names(source);
    let mut notes = Vec::new();
    let mut files = material_files(source, &names, name, &options.surface, &mut notes);

    let corner = |v: &Vertex| Corner { at: v.at * options.scale, normal: v.normal, uv: v.uv, bones: vec![(0, 1.0)] };
    let parts = source.parts.iter().map(|(m, all)| (*m, all.iter().map(|t| [corner(&t[0]), corner(&t[1]), corner(&t[2])]).collect()));
    let shape = Shape { bones: Bones::single(), parts: parts.collect(), moving: Vec::new() };
    let solid = (options.solid != Solid::Nothing).then_some(options.solid == Solid::Pieces);
    let made = Workshop::new()?.make(compiler, &shape, &names, name, name, &options.surface, solid)?;
    let find = |ending: &str| made.files.iter().find(|f| f.0.ends_with(ending)).map(|f| f.1.as_slice());
    let (Some(mdl), Some(vtx)) = (find(".mdl"), find(".dx80.vtx")) else { return Err(complaint(&made.log)) };
    let check = MdlModel::parse(mdl, vtx).map_err(|e| format!("The model compiler made something the game cannot read ({e}). {}", complaint(&made.log)))?;
    if check.triangle_count() == 0 {
        return Err(complaint(&made.log));
    }
    if solid.is_some() && find(".phy").is_none() {
        notes.push("It got no solid shape: everybody walks through it.".into());
    }
    files.extend(made.files);
    let mut report = write_into_mod(vfs, mod_folder, &files)?;
    report.notes.splice(0..0, notes);
    Ok(Made { path: model_path(name), models: Vec::new(), picture: None, report })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::read;

    #[test]
    fn names() {
        assert!(name_problem("my_mod/lamp").is_none() && name_problem("lamp").is_some() && name_problem("a//b").is_some() && name_problem("A/b").is_some());
        let m = |name: &str| crate::read::SourceMaterial { name: name.into(), picture: None, missing: None, color: [1.0; 4], two_sided: false, see_through: false };
        let source = Source { materials: ["Wood.001", "wood 001", "é"].map(m).to_vec(), ..Source::default() };
        assert_eq!(material_names(&source), ["wood_001", "wood_001_2", "material"]);
        assert!(complaint("ok\nERROR: too many verts\n").contains("too many verts"));
    }

    /// `BCK_GAME`: the game with its SDK. Nothing is written there.
    #[test]
    #[ignore = "needs the game's SDK"]
    fn a_box_goes_through_the_compiler() {
        let game = PathBuf::from(std::env::var("BCK_GAME").unwrap());
        let compiler = find_compiler(&game).expect("the SDK");
        let root = std::env::temp_dir().join(format!("bck-import-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Vampire")).unwrap();
        std::fs::create_dir_all(root.join("Bin/loader/blse/mods")).unwrap();
        std::fs::write(root.join("box.obj"), crate::read::tests::box_obj()).unwrap();
        std::fs::write(root.join("box.mtl"), "newmtl wood\nKd 0.5 0.25 0\nmap_Kd wood.png\n").unwrap();
        image::RgbaImage::from_fn(64, 64, |x, y| image::Rgba([(x * 4) as u8, (y * 4) as u8, 0, 255])).save(root.join("wood.png")).unwrap();
        let mut vfs = VirtualFs::new();
        vfs.mount_game_dir(&root, None).unwrap();
        let source = read(&root.join("box.obj")).unwrap();
        let options = |name: &str, solid| Options { name: name.into(), scale: 0.5, solid, surface: "wood".into() };
        let made = import(&vfs, &compiler, &source, &options("my_mod/box", Solid::Simple), "m").unwrap();
        println!("{made:?}");
        assert!(made.report.notes.is_empty(), "{:?}", made.report.notes);
        let own = root.join("Bin/loader/blse/mods/m");
        let read_own = |p: &str| std::fs::read(own.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
        let model = MdlModel::parse(&read_own("models/my_mod/box.mdl"), &read_own("models/my_mod/box.dx80.vtx")).unwrap();
        assert_eq!(model.triangle_count(), 12);
        read_own("models/my_mod/box.phy");
        // every corner is where the source has it, with the same normal and place in the texture
        for t in source.parts[0].1.iter().flatten() {
            let all = || model.submeshes.iter().flat_map(|m| &m.vertices);
            let twin = all().any(|v| (v.pos_src - t.at * 0.5).length() < 0.02 && v.normal_src.dot(t.normal) > 0.98 && (v.uv - t.uv).length() < 0.002);
            assert!(twin, "{t:?} is not among {:?}", all().take(8).collect::<Vec<_>>());
        }
        let nothing = import(&vfs, &compiler, &source, &options("my_mod/ghost", Solid::Nothing), "m").unwrap();
        assert!(!own.join("models/my_mod/ghost.phy").exists() && nothing.path == "models/my_mod/ghost.mdl");
        // a dense one goes there in several bodies and comes back whole
        let corner = |x: usize, y: usize| Vertex { at: Vec3::new(x as f32, y as f32, (x as f32 * 0.3).sin() * 4.0), normal: Vec3::Z, uv: Vec2::new(x as f32, y as f32) / 60.0, ..source.parts[0].1[0][0] };
        let square = |i: usize| (i % 60, i / 60);
        let sheet = (0..3600).map(square).flat_map(|(x, y)| [[corner(x, y), corner(x + 1, y), corner(x + 1, y + 1)], [corner(x, y), corner(x + 1, y + 1), corner(x, y + 1)]]);
        let dense = Source { parts: vec![(source.parts[0].0, sheet.collect())], ..source.clone() };
        import(&vfs, &compiler, &dense, &options("my_mod/sheet", Solid::Simple), "m").unwrap();
        let model = MdlModel::parse(&read_own("models/my_mod/sheet.mdl"), &read_own("models/my_mod/sheet.dx80.vtx")).unwrap();
        assert_eq!(model.triangle_count(), 7200);
        read_own("models/my_mod/sheet.phy");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// `BCK_MODELS`: a folder with one model in all the formats Blender writes.
    #[test]
    #[ignore = "needs exported models"]
    fn all_formats_give_the_same() {
        let folder = PathBuf::from(std::env::var("BCK_MODELS").unwrap());
        let mut first: Option<(Vec3, Vec3, usize)> = None;
        for file in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|p| crate::is_source(p)) {
            let s = read(&file).unwrap();
            let (lo, hi) = s.bounds();
            let about: Vec<_> = s.materials.iter().map(|m| (m.name.as_str(), m.picture.as_ref().map(|p| p.open().map(|i| i.dimensions())), m.missing.as_deref(), m.color)).collect();
            println!("{:?}: {} triangles, {lo:.2} to {hi:.2}, {about:?}", file.file_name().unwrap(), s.triangles());
            let outside = s.parts.iter().flat_map(|p| &p.1).filter(|t| (t[1].at - t[0].at).cross(t[2].at - t[0].at).dot(t[0].normal + t[1].normal + t[2].normal) > 0.0).count();
            assert!(outside * 100 > s.triangles() * 97, "{outside}");
            let (a, b, n) = *first.get_or_insert((lo, hi, s.triangles()));
            assert!((a - lo).length() < 0.05 && (b - hi).length() < 0.05 && n == s.triangles());
        }
        assert!(first.is_some());
    }
}
