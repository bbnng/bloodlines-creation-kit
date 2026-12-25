//! A small picture of a model beside what it belongs to. Dragging turns it.

use std::sync::Arc;

use bck_project::assets::{Assets, VtfFormat};
use bck_project::{ProjectScene, load_mdl};
use bck_viewport::{ViewportCamera, ViewportState};
use bck_vfs::VirtualFs;
use rune::{Cursor, Drag, El, Phase, Pixels, SurfaceFit, Tx, col, el};
use rune_kit::Kit;

use crate::EditorState;
use crate::dialogs::Dialog;
use crate::docs::Doc;
use crate::import_dialog::HERE;
use crate::theme::muted;

/// Twice the size it is shown in, for screens with small pixels.
const SIZE: [u32; 2] = [592, 440];
/// The same for people.
const TALL: [u32; 2] = [592, 760];

pub struct Preview {
    path: String,
    vfs: Arc<VirtualFs>,
    scene: ProjectScene,
    camera: ViewportCamera,
    /// `None`: the model cannot be shown.
    pixels: Option<Pixels>,
    size: [u32; 2],
    /// Where the camera was when the drag began.
    from: (f32, f32),
}

impl EditorState {
    /// The model that a window or panel wants to show.
    fn wanted_preview(&self) -> Option<String> {
        if let Some(Dialog::Pick(pick)) = &self.dialog {
            return pick.model();
        }
        if let Some(Dialog::ImportModel(i)) = &self.dialog {
            return Some(format!("{HERE}{:p}", Arc::as_ptr(&i.source)));
        }
        if let Some(Dialog::NewLook(l)) = &self.dialog {
            return Some(format!("{HERE}{}", l.sign()));
        }
        if let Some(Dialog::NewBody(b)) = &self.dialog {
            return Some(format!("{HERE}{}", b.sign()));
        }
        match self.front_doc() {
            Some(Doc::Data(d)) => d.shown_model(),
            _ => None,
        }
    }

    /// Makes the picture when another model is wanted.
    pub fn refresh_preview(&mut self) -> bool {
        if let Some(Dialog::Pick(pick)) = &mut self.dialog
            && pick.refresh_picture(&self.vfs)
        {
            return true;
        }
        let wanted = self.wanted_preview();
        let have = self.preview.as_ref().filter(|p| Arc::ptr_eq(&p.vfs, &self.vfs)).map(|p| p.path.as_str());
        if wanted.as_deref() == have {
            return false;
        }
        let before = self.preview.take();
        self.preview = wanted.map(|path| {
            let mut scene = ProjectScene::default();
            let mut camera = ViewportCamera::from_front();
            // a file from another program is not in the game yet
            let there = match &self.dialog {
                Some(Dialog::ImportModel(i)) => {
                    scene = i.scene();
                    camera.target = scene.assets.meshes.first().map(|m| (m.min + m.max) * 0.5).unwrap_or_default();
                    true
                }
                Some(Dialog::NewLook(l)) => {
                    scene = l.scene();
                    // the old weapon is what the picture is about, so that a wrong size shows
                    let old = scene.assets.statics.last().map(|i| scene.assets.meshes[i.mesh].bounds(&i.transform));
                    camera.target = old.map(|(lo, hi)| (lo + hi) * 0.5).unwrap_or_default();
                    true
                }
                Some(Dialog::NewBody(b)) => {
                    scene = b.scene();
                    camera.target = scene.assets.meshes.first().map(|m| (m.min + m.max) * 0.5).unwrap_or_default();
                    true
                }
                _ => load_mdl(&self.vfs, &path).map(|model| camera.target = scene.load_standalone_mdl(path.clone(), &model, &self.vfs).0).is_some(),
            };
            if there {
                if let Some(size) = scene.assets.meshes.last().map(|m| m.max - m.min) {
                    let long = size.length();
                    camera.distance = (long * 1.05).max(long * 0.5 + 3.2); // nothing nearer than 3 is drawn
                    // the broad side of flat things, a little from above and beside
                    (camera.yaw, camera.pitch) = match size {
                        s if s.z < s.x.min(s.y) * 0.8 => (if s.x > s.y { -1.9 } else { camera.yaw + 0.3 }, 1.0),
                        s if s.y < s.x * 0.8 => (-std::f32::consts::FRAC_PI_2 - 0.3, 0.2),
                        _ => (camera.yaw + 0.3, camera.pitch),
                    };
                    if let Some(Dialog::NewLook(l)) = &self.dialog {
                        camera.distance = long * 1.1;
                        (camera.yaw, camera.pitch) = (if l.gun() { -std::f32::consts::FRAC_PI_2 } else { ViewportCamera::from_front().yaw } + 0.25, 0.25);
                    }
                }
            }
            // somebody alone, from head to foot
            let person = match (&self.dialog, self.front_doc()) {
                (Some(Dialog::NewBody(b)), _) => !b.for_hands(),
                (None, Some(Doc::Data(d))) => d.outfit().is_some_and(|o| o.0.armor < bck_project::outfits::HANDS),
                _ => false,
            };
            if person {
                camera.distance *= 1.12;
            }
            // the same thing changed a little: seen from where it was
            let of = |p: &str| p.split_once('|').map(|x| x.0.to_owned());
            if let Some(before) = before.filter(|b| of(&path).is_some() && of(&b.path) == of(&path)) {
                camera = before.camera;
            }
            let mut new = Preview { path, vfs: self.vfs.clone(), scene, camera, pixels: None, size: if person { TALL } else { SIZE }, from: (0.0, 0.0) };
            if there {
                new.draw(&self.viewport);
            }
            Box::new(new)
        });
        true
    }

    fn turn_preview(&mut self, d: &Drag) {
        let Some(p) = &mut self.preview else { return };
        if d.phase == Phase::Down {
            p.from = (p.camera.yaw, p.camera.pitch);
            return;
        }
        (p.camera.yaw, p.camera.pitch) = p.from;
        p.camera.orbit(d.dx, d.dy);
        p.draw(&self.viewport);
    }
}

impl Preview {
    fn draw(&mut self, like: &ViewportState) {
        let size = self.size;
        let rect = [0.0, 0.0, size[0] as f32, size[1] as f32];
        let view = ViewportState { camera: self.camera.clone(), painter: like.painter.clone(), show_grid: false, rect, ..ViewportState::default() };
        let rgba = like.painter.picture(&self.scene, &view, size, true);
        self.pixels = rgba.ok().map(|rgba| Pixels::from_rgba(size[0], size[1], rgba));
    }
}

/// The picture, as wide as there is room.
pub fn view(s: &EditorState, k: &Kit) -> El {
    let high = s.preview.as_ref().map_or(220.0, |p| p.size[1] as f32 * 0.5);
    let frame = el().key("preview").w_full().h(high).radius(k.radius.md).clip_soft(0.0).fill(k.c.bg_deep);
    let Some(p) = &s.preview else { return frame };
    let Some(pixels) = &p.pixels else {
        return frame.child(col().w_full().h_full().center().child(muted(k, "Model preview unavailable.")));
    };
    if p.path.starts_with(HERE) {
        let turn = |s: &mut EditorState, d: &mut Drag, _: &mut Tx| s.turn_preview(d);
        return frame.pixels_fit(pixels, SurfaceFit::Fill).cursor(Cursor::Move).help("Drag to rotate").on_drag(turn);
    }
    let path = p.path.clone();
    frame
        .pixels_fit(pixels, SurfaceFit::Fill)
        .cursor(Cursor::Move)
        .help(format!("{path}\nDrag to rotate, double-click to open full view"))
        .on_drag(|s: &mut EditorState, d: &mut Drag, _: &mut Tx| s.turn_preview(d))
        .on_double_press(move |s: &mut EditorState| {
            s.dialog = None;
            s.show_model(&path);
        })
}

/// A texture as a picture, by its name under `materials/`.
/// `size` is the part that counts.
pub fn texture(vfs: &VirtualFs, name: &str, size: Option<[u32; 2]>) -> Option<Pixels> {
    let mut assets = Assets::default();
    let material = assets.material(vfs, &name.replace('\\', "/").to_ascii_lowercase());
    let found = assets.textures.get(material.texture?)?;
    let flat = if found.format == VtfFormat::Rgba8888 { found.clone() } else { found.unpacked() };
    let whole = flat.mips.into_iter().next()?;
    let [w, h] = size.map_or([flat.width, flat.height], |[w, h]| [w.clamp(1, flat.width), h.clamp(1, flat.height)]);
    let row = |y: u32| whole.get((y * flat.width) as usize * 4..)?.get(..w as usize * 4);
    Some(Pixels::from_rgba(w, h, (0..h).filter_map(row).flatten().copied().collect()))
}
