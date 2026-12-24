//! Pictures of the map, of models and of textures: how an assistant sees.

use bck_mcp::{Nature, Reply, Tool};
use bck_project::assets::{VtfFormat, parallel};
use bck_project::{ProjectScene, SceneEntityId, load_mdl};
use bck_viewport::{ViewportCamera, ViewportState};
use glam::Vec3;
use serde_json::{Value, json};

use super::args::{Args, boolean, integer, list_of, number, object, point, short, string, xyz};
use super::map_tools::{brief, ids};
use super::tools::{Run, need_game, tool};
use super::{Outcome, Step};
use crate::EditorState;

pub fn tools() -> Vec<(Tool, Run)> {
    vec![tool(
        "take_picture",
        "Take a picture",
        Nature::Read,
        "A picture of the open map as the editor draws it, from wherever you like, with a list of the objects in it and where they are. Without arguments: what the user sees now. Also shows a single model or texture. The user's view stays as it is. Look before and after you place things.",
        object(
            &[],
            json!({
                "objects": list_of(json!({ "type": "integer" }), "Look at these objects, from a side where nothing is in the way"),
                "at": xyz("Or look at this point"),
                "from": xyz("From here (usual: a free place near it)"),
                "distance": number("Or from so far away"),
                "volumes": boolean("Also show triggers and invisible walls"),
                "markers": boolean("Show boxes for lights, sounds and logic (usual: yes)"),
                "mark": boolean("Draw a line around `objects` (usual: yes)"),
                "model": string("Instead: this model, like models/scenery/furniture/chair/chair.mdl"),
                "texture": string("Instead: this texture or material, like materials/brick/wall01.vmt"),
                "width": integer("Pixels (usual: 960)"),
                "height": integer("Pixels (usual: 600)"),
            }),
        ),
        take,
    )]
}

fn png(rgba: &[u8], [w, h]: [u32; 2]) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = Vec::new();
    let mut file = png::Encoder::new(&mut out, w, h);
    file.set_color(png::ColorType::Rgb);
    file.set_depth(png::BitDepth::Eight);
    file.write_header().and_then(|mut f| f.write_image_data(&rgb)).map_err(|e| e.to_string())?;
    Ok(out)
}

fn picture_of(facts: Value, rgba: &[u8], size: [u32; 2]) -> Outcome {
    Ok(Step::Done(Reply::data(&facts).with_png(&png(rgba, size)?)))
}

fn take(s: &mut EditorState, a: &Args) -> Outcome {
    need_game(s)?;
    let size = [a.limit("width", 960, 2048), a.limit("height", 600, 2048)].map(|v| v.max(64) as u32);
    let view = ViewportState { show_grid: false, lines: Vec::new(), guide: None, active_axis: None, rect: [0.0, 0.0, size[0] as f32, size[1] as f32], ..s.viewport.clone() };
    if let Some(path) = a.text("model") {
        return model(s, path, view, size);
    }
    if let Some(name) = a.text("texture") {
        return texture(s, name);
    }
    map(s, a, view, size)
}

fn model(s: &EditorState, path: &str, mut view: ViewportState, size: [u32; 2]) -> Outcome {
    let model = load_mdl(&s.vfs, path).ok_or_else(|| super::file_tools::not_there(s, path))?;
    let mut scene = ProjectScene::default();
    let (at, distance) = scene.load_standalone_mdl(path.to_owned(), &model, &s.vfs);
    view.camera = ViewportCamera::from_front();
    view.camera.focus_on(at, distance);
    let pixels = view.painter.picture(&scene, &view, size, true)?;
    let extent = scene.assets.meshes.first().map(|m| m.max - m.min).unwrap_or_default();
    picture_of(json!({ "model": path, "size": point(extent), "looking_along_yaw": short(view.camera.yaw.to_degrees()) }), &pixels, size)
}

fn texture(s: &EditorState, name: &str) -> Outcome {
    let mut assets = bck_project::assets::Assets::default();
    let lower = name.to_ascii_lowercase();
    let plain = [".tth", ".ttz", ".vmt"].iter().find_map(|e| lower.strip_suffix(e)).unwrap_or(&lower);
    let material = assets.material(&s.vfs, plain);
    let found = material.texture.and_then(|t| assets.textures.get(t)).ok_or_else(|| super::file_tools::not_there(s, name))?;
    let flat = if found.format == VtfFormat::Rgba8888 { found.clone() } else { found.unpacked() };
    // the largest version that is not huge
    let level = (0..flat.mips.len()).find(|i| (flat.width.max(flat.height) >> i) <= 1024).unwrap_or(0);
    let size = [flat.width, flat.height].map(|v| (v >> level).max(1));
    picture_of(json!({ "texture": name, "width": flat.width, "height": flat.height }), &flat.mips[level], size)
}

fn map(s: &mut EditorState, a: &Args, mut view: ViewportState, size: [u32; 2]) -> Outcome {
    if s.map().is_none() {
        return Err("No map is open. Use open_map.".into());
    }
    s.refresh();
    // What is in the window can be drawn from what the graphics card has already.
    let other = s.model_shown().is_some();
    let vfs = s.vfs.clone();
    if other {
        view.camera = s.map_camera().clone();
        s.map_scene_mut().refresh_shapes(Some(&vfs));
    }
    let list = ids(s.map_scene(), a.list("objects"))?;
    let mark = !list.is_empty() && a.0.get("mark") != Some(&json!(false));
    if let Some(on) = a.0.get("markers").and_then(Value::as_bool) {
        view.show.markers = on;
    }
    if let Some(on) = a.0.get("volumes").and_then(Value::as_bool) {
        view.show.volumes = on;
    }

    let scene = s.map_scene();
    let boxes: Vec<(Vec3, Vec3)> = list.iter().filter_map(|id| scene.get(*id)).map(|e| scene.bounds(e)).collect();
    let whole = boxes.into_iter().reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    let at = a.point("at").or(whole.map(|(lo, hi)| (lo + hi) * 0.5));
    let cam = &mut view.camera;
    match (a.point("from"), at) {
        (Some(from), at) => {
            let to = at.unwrap_or(from + cam.forward() * 100.0) - from;
            let distance = to.length().max(1.0);
            (cam.yaw, cam.pitch, cam.distance) = (to.y.atan2(to.x), (-to.z / distance).asin().clamp(-1.55, 1.55), distance);
            cam.target = from + to;
            cam.flat = false;
        }
        (None, Some(at)) => {
            let usual = whole.map_or(220.0, |(lo, hi)| ((hi - lo).length() * 1.8).clamp(110.0, 6000.0));
            let distance = a.number("distance").unwrap_or(usual).max(8.0);
            (cam.yaw, cam.pitch, cam.distance) = scene.clear_view(at, distance, cam.yaw, 0.3, &list);
            cam.target = at;
            cam.flat = false;
        }
        (None, None) => {}
    }

    let seen = in_view(scene, &view);
    let selected = scene.selection().to_vec();
    if mark || !list.is_empty() {
        s.map_scene_mut().select(if mark { list } else { Vec::new() });
    }
    let taken = view.painter.picture(s.map_scene(), &view, size, other);
    s.map_scene_mut().select(selected);
    let cam = &view.camera;
    picture_of(json!({ "from": point(cam.eye()), "at": point(cam.target), "yaw": short(cam.yaw.to_degrees()), "in_view": seen }), &taken?, size)
}

/// The objects in the picture, nearest first, with a place in it where they show.
fn in_view(scene: &ProjectScene, view: &ViewportState) -> Value {
    const ACROSS: usize = 32;
    const DOWN: usize = 20;
    let size = view.size();
    let places: Vec<(f32, f32)> = (0..ACROSS * DOWN).map(|i| (((i % ACROSS) as f32 + 0.5) / ACROSS as f32 * size.x, ((i / ACROSS) as f32 + 0.5) / DOWN as f32 * size.y)).collect();
    let hits = parallel(&places, |(x, y)| {
        let (from, dir) = view.ray(*x, *y);
        let first = scene.ray_hits(from, dir, &view.show, &[]).into_iter().find(|h| !h.see_through)?;
        Some((first.entity?, first.distance))
    });
    let mut seen: Vec<(SceneEntityId, f32, usize)> = Vec::new();
    for (i, (id, distance)) in hits.into_iter().enumerate().filter_map(|(i, h)| Some((i, h?))) {
        match seen.iter_mut().find(|s| s.0 == id) {
            Some(s) if distance < s.1 => (s.1, s.2) = (distance, i),
            Some(_) => {}
            None => seen.push((id, distance, i)),
        }
    }
    seen.sort_by(|a, b| a.1.total_cmp(&b.1));
    let one = |(id, distance, i): &(SceneEntityId, f32, usize)| {
        let mut out = brief(scene, *id)?;
        out["distance"] = short(distance.round());
        out["pixel"] = json!([places[*i].0.round() as i64, places[*i].1.round() as i64]);
        Some(out)
    };
    seen.iter().take(40).filter_map(one).collect()
}
