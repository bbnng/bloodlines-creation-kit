//! The 3D view: drawing, camera and gizmo. It knows nothing about the panels around it.

mod camera;
mod gizmo;
mod marks;
mod renderer;

use bck_project::{ProjectScene, Visibility};
use glam::{Vec2, Vec3};

pub use camera::{FlyKeys, ViewportCamera};
pub use gizmo::{GizmoAxis, GizmoMode, axis_offset, gizmo_scale, pick_gizmo, ring_angle};
pub use renderer::{Painter, ViewportCompositor};

/// The effect slot in the interface the 3D view is copied into.
pub const VIEWPORT_SLOT: u32 = 1;
/// Key of that element, to find its place in the window.
pub const VIEWPORT_KEY: &str = "bck-viewport-slot";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub from: Vec3,
    pub to: Vec3,
    pub color: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct ViewportState {
    pub camera: ViewportCamera,
    pub fly_keys: FlyKeys,
    /// Where the picture comes from while it glides to the camera's new place, and how far it is.
    pub glide: Option<(ViewportCamera, f32)>,
    pub show: Visibility,
    pub show_grid: bool,
    pub show_textures: bool,
    pub show_baked_light: bool,
    /// Spacing for moves, in units; also the distance between grid lines.
    pub grid: f32,
    pub snap: bool,
    /// Select through walls.
    pub through_walls: bool,
    pub gizmo: GizmoMode,
    /// The axis being dragged (drawn bright).
    pub active_axis: Option<GizmoAxis>,
    /// The line a locked move follows.
    pub guide: Option<(Vec3, GizmoAxis)>,
    /// Lines the editor wants on top: links between entities, light cones, measurements.
    pub lines: Vec<Line>,
    /// Place of the view in the window: x, y, width, height.
    pub rect: [f32; 4],
    /// Draws this view; also gives pictures of it.
    pub painter: Painter,
}

impl Default for ViewportState {
    fn default() -> Self {
        Self {
            camera: ViewportCamera::default(),
            fly_keys: FlyKeys::default(),
            glide: None,
            show: Visibility::default(),
            show_grid: true,
            show_textures: true,
            show_baked_light: true,
            grid: 16.0,
            snap: false,
            through_walls: false,
            gizmo: GizmoMode::Move,
            active_axis: None,
            guide: None,
            lines: Vec::new(),
            rect: [0.0, 0.0, 800.0, 600.0],
            painter: Painter::default(),
        }
    }
}

impl ViewportState {
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.rect[2].max(16.0), self.rect[3].max(16.0))
    }

    pub fn aspect(&self) -> f32 {
        self.size().x / self.size().y
    }

    /// A point inside the view in pixels -> `-1..1`, y up.
    pub fn ndc(&self, x: f32, y: f32) -> Vec2 {
        let size = self.size();
        Vec2::new(x / size.x * 2.0 - 1.0, 1.0 - y / size.y * 2.0)
    }

    pub fn ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        self.camera.screen_ray(self.ndc(x, y), self.aspect())
    }

    /// Where a point of the world is in the view, in pixels.
    pub fn to_pixels(&self, point: Vec3) -> Option<Vec2> {
        let p = self.camera.project(point, self.aspect())?;
        Some(Vec2::new(p.x + 1.0, 1.0 - p.y) * 0.5 * self.size())
    }
}

/// What the renderer needs from the application.
pub trait HasViewportState {
    fn viewport(&self) -> &ViewportState;
    fn viewport_mut(&mut self) -> &mut ViewportState;
    fn scene(&self) -> &ProjectScene;
}
