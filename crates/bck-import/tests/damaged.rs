//! Damaged files of every kind: whatever is in them, the editor may say no, but it must not crash, hang
//! or ask for all the memory there is.
//!
//! `BCK_GAME=<game folder> cargo test -p bck-import --test damaged -- --ignored`; `BCK_TRIES` for more.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use bck_formats::anim::AnimFile;
use bck_formats::blse_patch::BlseMapPatch;
use bck_formats::bsp::{BspMap, read_entities};
use bck_formats::dlg::DlgFile;
use bck_formats::fgd::Definitions;
use bck_formats::lip::LipFile;
use bck_formats::mdl::MdlModel;
use bck_formats::vmt::VmtMaterial;
use bck_formats::{keyvalues, pak, python, script, text, tth};
use bck_project::ProjectScene;
use bck_vfs::VirtualFs;
use bck_vfs::vpk::VpkArchive;

/// Remembers the largest piece of memory anybody asked for.
struct Watch;
static LARGEST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: hands everything on to the system's allocator.
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        LARGEST.fetch_max(layout.size(), Ordering::Relaxed);
        if layout.size() > TOO_MUCH {
            // Really giving it would blow up Windows' page file. This ends the test; `BCK_KEEP` has the file.
            return std::ptr::null_mut();
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static MEMORY: Watch = Watch;

const TOO_MUCH: usize = 700 << 20;
const TOO_LONG: f32 = 6.0;

struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Damage as it happens, and damage that is meant: ends early, wrong numbers, parts lost or doubled.
fn damage(d: &mut Dice, good: &[u8]) -> Vec<u8> {
    let mut b = good.to_vec();
    if b.is_empty() {
        return b;
    }
    for _ in 0..1 + d.below(3) {
        let len = b.len();
        if len < 8 {
            break;
        }
        // half of it where the tables stand
        let within = if d.below(2) == 0 { len.min(1200) } else { len };
        let at = d.below(within);
        match d.below(8) {
            0 => b.truncate(at),
            1 | 2 => {
                let numbers = [0, 1, u32::MAX, 0x7FFF_FFFF, 0x8000_0000, len as u32, len as u32 - 1, 0xFFFF, d.next() as u32, 0x7FC0_0000, 0x7F80_0000];
                let n = numbers[d.below(numbers.len())];
                let at = (at & !3).min(len - 4);
                b[at..at + 4].copy_from_slice(&n.to_le_bytes());
            }
            3 => (0..1 + d.below(12)).for_each(|_| {
                let i = d.below(within);
                b[i] = d.next() as u8;
            }),
            4 => {
                let to = (at + d.below(400)).min(len);
                b[at..to].fill(0);
            }
            5 => {
                let to = (at + d.below(200)).min(len);
                b.drain(at..to);
            }
            6 => {
                let part = b[at..(at + d.below(200)).min(len)].to_vec();
                let to = d.below(len);
                b.splice(to..to, part);
            }
            _ => {
                let signs: [&[u8]; 12] = [b"\"", b"{", b"}", b"\\", b"\n", b"\t", b"(", b")", b"\xEF\xBB\xBF", b"\xFF\xFE", b"//", b"'''"];
                let sign = signs[d.below(signs.len())];
                b.splice(at..at, sign.iter().copied());
            }
        }
    }
    b
}

struct Kind {
    name: &'static str,
    tries: usize,
    good: Vec<(String, Vec<u8>)>,
    look: Box<dyn Fn(&str, &[u8])>,
}

fn all_kinds(vfs: &VirtualFs) -> Vec<Kind> {
    let some = |end: &str, count: usize, largest: usize| -> Vec<(String, Vec<u8>)> {
        let all: Vec<_> = vfs.entries().filter(|e| e.path.to_ascii_lowercase().ends_with(end) && e.source.size_bytes() < largest as u64 && e.source.size_bytes() > 40).collect();
        let step = (all.len() / count).max(1);
        all.iter().step_by(step).take(count).filter_map(|e| Some((e.path.clone(), vfs.read(&e.path).ok()?))).collect()
    };
    // the other halves of files that belong together
    let partners = |of: &[(String, Vec<u8>)], end: &str, other: &str| -> HashMap<String, Vec<u8>> {
        of.iter().filter_map(|(p, _)| Some((p.clone(), vfs.read(&format!("{}{other}", &p[..p.len() - end.len()])).ok()?))).collect()
    };
    let (mdls, vtxs, tths, ttzs) = (some(".mdl", 14, 1 << 20), some(".dx80.vtx", 10, 1 << 20), some(".tth", 16, 1 << 20), some(".ttz", 10, 1 << 20));
    let (vtx, mdl_of_vtx) = (partners(&mdls, ".mdl", ".dx80.vtx"), partners(&vtxs, ".dx80.vtx", ".mdl"));
    let (ttz, tth_of_ttz) = (partners(&tths, ".tth", ".ttz"), partners(&ttzs, ".ttz", ".tth"));
    assert!(vtx.len() > 7 && mdl_of_vtx.len() > 7 && ttz.len() > 7 && tth_of_ttz.len() > 7);
    let work = std::env::temp_dir().join(format!("bck-damaged-{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();
    let as_file = |end: &'static str, look: fn(&std::path::Path)| -> Box<dyn Fn(&str, &[u8])> {
        let file = work.join(format!("damaged{end}"));
        Box::new(move |_, b| {
            std::fs::write(&file, b).unwrap();
            look(&file);
        })
    };
    let picture = |end: &str| {
        let format = image::ImageFormat::from_extension(end).unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        let small = image::RgbaImage::from_fn(33, 20, |x, y| image::Rgba([x as u8 * 7, y as u8 * 12, 90, 255]));
        image::DynamicImage::from(small).to_rgb8().write_to(&mut out, format).unwrap();
        vec![(format!("small.{end}"), out.into_inner())]
    };
    let person = bck_import::Body::read(vfs, "models/character/npc/unique/santa_monica/heather/heather.mdl", None).unwrap();
    let glb = bck_import::write_glb(&person.parcel(vfs));
    let model = |path: &std::path::Path| {
        if let Ok(s) = bck_import::read(path) {
            assert!(s.parts.iter().all(|p| p.0 < s.materials.len().max(1)));
        }
    };
    let obj = b"mtllib a.mtl\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvn 0 0 1\nusemtl a\nf 1/1/1 2/2/1 3/3/1 4/1/1\ng b\nf 1 2 3\n".to_vec();
    let fbx = include_bytes!("data/box.fbx").to_vec();
    let texts = |end: &str, n: usize| some(end, n, 200_000);
    let plain = |f: fn(&str)| -> Box<dyn Fn(&str, &[u8])> { Box::new(move |_, b| f(&text::decode(b))) };
    vec![
        Kind { name: "maps", tries: 40, good: some(".bsp", 4, 9 << 20), look: Box::new(|_, b| {
            let _ = read_entities(&mut std::io::Cursor::new(b));
            let _ = pak::files_in_map(&mut std::io::Cursor::new(b), |_| true);
            if let Ok(bsp) = BspMap::parse(b) {
                ProjectScene::default().load_bsp("maps/x.bsp".into(), bsp, None);
            }
        }) },
        Kind { name: "models", tries: 220, good: mdls, look: Box::new(move |p, b| {
            let _ = MdlModel::inspect(b);
            if let Some(vtx) = vtx.get(p) && let Ok(m) = MdlModel::parse(b, vtx) {
                let _ = (m.triangle_count(), m.material_for_skin(0, 3));
            }
            if let Ok(a) = AnimFile::parse(b.to_vec()) {
                (0..a.names().count().min(6)).for_each(|i| drop(a.pose(i, &a.bones)));
            }
        }) },
        Kind { name: "triangles of models", tries: 220, good: vtxs, look: Box::new(move |p, b| {
            if let Some(mdl) = mdl_of_vtx.get(p) {
                let _ = MdlModel::parse(mdl, b).map(|m| m.triangle_count());
            }
        }) },
        Kind { name: "textures", tries: 300, good: tths, look: Box::new(move |p, b| {
            let _ = (tth::inspect_tth(b), tth::decode_vtf(b), tth::decode_tth_ttz(b, None), tth::decode_tth_ttz(b, ttz.get(p).map(|z| &z[..])));
        }) },
        Kind { name: "packed textures", tries: 100, good: ttzs, look: Box::new(move |p, b| {
            if let Some(tth) = tth_of_ttz.get(p) {
                let _ = tth::decode_tth_ttz(tth, Some(b));
            }
        }) },
        Kind { name: "conversations", tries: 100, good: texts(".dlg", 14), look: plain(|t| {
            let d = DlgFile::parse(t);
            d.rows.iter().for_each(|r| drop(r.to_dlg_line()));
        }) },
        Kind { name: "data files", tries: 60, good: texts(".txt", 40), look: plain(|t| {
            fn writable(n: &keyvalues::Node) -> bool {
                keyvalues::is_writable(&n.key) && n.as_text().is_none_or(keyvalues::is_writable) && n.children().iter().all(writable)
            }
            if let Ok(nodes) = keyvalues::parse(t)
                && nodes.iter().all(writable)
            {
                assert!(keyvalues::parse(&keyvalues::to_text(&nodes)).is_ok(), "what was read cannot be read again");
            }
            let _ = BlseMapPatch::parse(t).map(|p| p.to_text());
        }) },
        Kind { name: "materials", tries: 60, good: texts(".vmt", 30), look: plain(|t| {
            let _ = VmtMaterial::parse(t).base_texture_tth_path();
            let _ = bck_formats::vmt::with_value(t, "$basetexture", Some("a/b"));
        }) },
        Kind { name: "scripts", tries: 80, good: texts(".py", 25), look: plain(|t| {
            for form in [python::Form::File, python::Form::Line, python::Form::Condition] {
                let _ = python::read(t, form);
            }
            use script::List::*;
            for list in [Actions, Conditions, EventActions, EventConditions, QuestActions] {
                t.lines().take(20).for_each(|l| drop(script::write_list(list, &script::read_list(list, l))));
            }
        }) },
        Kind { name: "lips", tries: 60, good: some(".lip", 20, 1 << 20), look: Box::new(|_, b| drop(LipFile::parse(b).map(|l| l.write()))) },
        Kind { name: "definitions", tries: 60, good: vec![("fgd".into(), std::fs::read(vfs.mounted_root.as_ref().unwrap().join("SDKBinaries/vampire-base.fgd")).unwrap())], look: plain(|t| Definitions::default().read(t, &|_| None)) },
        Kind { name: "packs", tries: 300, good: vec![("pack".into(), a_pack(&work))], look: as_file(".vpk", |f| {
            if let Ok(Some(p)) = VpkArchive::open(f, 1) {
                p.entries.iter().take(50).for_each(|e| drop(VpkArchive::read_slice(f, e.offset, e.length)));
            }
        }) },
        Kind { name: "glTF", tries: 60, good: vec![("a.glb".into(), glb)], look: as_file(".glb", model) },
        Kind { name: "OBJ", tries: 400, good: vec![("a.obj".into(), obj)], look: as_file(".obj", model) },
        Kind { name: "FBX", tries: 400, good: vec![("a.fbx".into(), fbx)], look: as_file(".fbx", model) },
        Kind { name: "PNG", tries: 200, good: picture("png"), look: as_file(".png", |f| drop(bck_import::open_picture(f))) },
        Kind { name: "JPG", tries: 200, good: picture("jpg"), look: as_file(".jpg", |f| drop(bck_import::open_picture(f))) },
        Kind { name: "TGA", tries: 200, good: picture("tga"), look: as_file(".tga", |f| drop(bck_import::open_picture(f))) },
        Kind { name: "BMP", tries: 200, good: picture("bmp"), look: as_file(".bmp", |f| drop(bck_import::open_picture(f))) },
        Kind { name: "MP3", tries: 40, good: some(".mp3", 5, 60_000), look: Box::new(|_, b| drop(bck_voice::audio::Sound::read(b.to_vec(), "mp3"))) },
        Kind { name: "WAV", tries: 100, good: some(".wav", 6, 200_000), look: Box::new(|_, b| drop(bck_voice::audio::Sound::read(b.to_vec(), "wav"))) },
    ]
}

fn a_pack(work: &std::path::Path) -> Vec<u8> {
    let file = work.join("good.vpk");
    VpkArchive::write(&file, &[("materials\\a.vmt", b"one"), ("dlg\\b.dlg", b"two two"), ("c.txt", b"")]).unwrap();
    std::fs::read(file).unwrap()
}

#[test]
#[ignore = "needs the game"]
fn damaged_files_are_refused_and_no_more() {
    let root = PathBuf::from(std::env::var("BCK_GAME").unwrap());
    let mut vfs = VirtualFs::new();
    vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
    let more: usize = std::env::var("BCK_TRIES").ok().and_then(|t| t.parse().ok()).unwrap_or(1);
    let only = std::env::var("BCK_KIND").unwrap_or_default();
    let seed: u64 = std::env::var("BCK_SEED").ok().and_then(|t| t.parse().ok()).unwrap_or(1);
    let keep = std::env::var_os("BCK_KEEP").map(PathBuf::from);
    let mut wrong: std::collections::BTreeMap<String, (usize, String)> = Default::default();
    let said = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let ear = said.clone();
    std::panic::set_hook(Box::new(move |p| {
        let place = p.location().map(|l| format!("{}:{}", l.file().replace('\\', "/").rsplit("crates/").next().unwrap_or_default(), l.line())).unwrap_or_default();
        *ear.lock().unwrap() = format!("{place}: {}", p.payload().downcast_ref::<String>().cloned().or(p.payload().downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default());
    }));
    for kind in all_kinds(&vfs).into_iter().filter(|k| only.is_empty() || k.name == only) {
        assert!(!kind.good.is_empty(), "nothing to damage for {}", kind.name);
        let (start, mut d, mut runs) = (Instant::now(), Dice(0x9E37_79B9_7F4A_7C15 ^ seed), 0);
        for (path, good) in &kind.good {
            for n in 0..=kind.tries * more {
                let bytes = if n == 0 { good.clone() } else { damage(&mut d, good) };
                if let Some(folder) = keep.as_ref().filter(|_| !only.is_empty()) {
                    std::fs::write(folder.join(format!("now_{}.bin", kind.name)), &bytes).unwrap(); // when it ends everything
                    std::fs::write(folder.join(format!("now_{}.txt", kind.name)), path).unwrap();
                }
                LARGEST.store(0, Ordering::Relaxed);
                let begin = Instant::now();
                let ended = catch_unwind(AssertUnwindSafe(|| (kind.look)(path, &bytes)));
                runs += 1;
                let (time, memory) = (begin.elapsed().as_secs_f32(), LARGEST.load(Ordering::Relaxed));
                let what = match ended {
                    Err(_) => said.lock().unwrap().clone(),
                    Ok(()) if memory > TOO_MUCH => format!("asks for {} MB at once", memory >> 20),
                    Ok(()) if time > TOO_LONG => format!("takes {time:.0} s"),
                    Ok(()) => continue,
                };
                let what: String = what.chars().take(150).collect();
                let key = format!("{}: {}", kind.name, what.split(": ").next().unwrap_or(&what));
                if let Some(folder) = keep.as_ref().filter(|_| !wrong.contains_key(&key)) {
                    std::fs::create_dir_all(folder).unwrap();
                    std::fs::write(folder.join(format!("{}_{}.bin", kind.name, wrong.len())), &bytes).unwrap();
                }
                wrong.entry(key).or_insert((0, format!("{what} ({path}, try {n})"))).0 += 1;
            }
        }
        println!("{:22} {runs:5} files, {:.1} s", kind.name, start.elapsed().as_secs_f32());
    }
    let _ = std::panic::take_hook();
    wrong.values().for_each(|(times, what)| println!("WRONG {times:4} x {what}"));
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("bck-damaged-{}", std::process::id())));
    assert!(wrong.is_empty(), "{} kinds of crashes", wrong.len());
}

/// The limits that keep damaged files from going on for ever must not touch a good one.
#[test]
#[ignore = "needs the game"]
fn good_files_are_within_the_limits() {
    let root = PathBuf::from(std::env::var("BCK_GAME").unwrap());
    let mut vfs = VirtualFs::new();
    vfs.mount_game_dir(&root, Some(&root.join("Unofficial_Patch"))).unwrap();
    let paths = |end: &str| vfs.entries().map(|e| e.path.clone()).filter(|p| p.to_ascii_lowercase().ends_with(end)).collect::<Vec<_>>();
    let (mut models, mut refused) = (0, Vec::new());
    for path in paths(".mdl") {
        let stem = &path[..path.len() - 4];
        let Some(vtx) = [".dx80.vtx", ".dx7_2bone.vtx", ".sw.vtx"].iter().find_map(|e| vfs.read(&format!("{stem}{e}")).ok()) else { continue };
        models += 1;
        refused.extend(MdlModel::parse(&vfs.read(&path).unwrap(), &vtx).err().map(|e| format!("{path}: {e}")));
    }
    let maps = paths(".bsp");
    for path in &maps {
        let map = BspMap::parse(&vfs.read(path).unwrap()).unwrap();
        let edges: usize = map.faces.iter().map(|f| f.numedges.max(0) as usize).sum();
        assert!(edges <= map.surfedges.len(), "{path}: {edges} of {}", map.surfedges.len());
    }
    println!("{models} models, {} maps", maps.len());
    assert!(refused.is_empty(), "{refused:#?}");
}
