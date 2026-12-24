//! The mouse in the 3D view, and moving things with it (Blender's controls).

use bck_project::{SceneEntityId, TransformDrag};
use bck_viewport::{GizmoAxis, GizmoMode, axis_offset, pick_gizmo, ring_angle};
use glam::{Quat, Vec2, Vec3};
use rune::{Drag, Key, KeyEvent, Mods, Phase, PointerButton, PointerEvent, Tx};

use crate::EditorState;
use crate::state::LeftTab;

/// Turning snaps to this many degrees.
const TURN_STEP: f32 = 15.0;

/// A move or rotation in progress.
pub struct Transform {
    pub mode: GizmoMode,
    pub axis: Option<GizmoAxis>,
    /// Digits typed instead of using the mouse.
    pub typed: String,
    drag: TransformDrag,
    /// Where the mouse was when it started (or when the axis changed).
    from: Option<Vec2>,
    at: Vec2,
    /// Started on a handle: ends when the button is released.
    by_handle: bool,
    /// People move over the floor, not along the picture, where they would sink into it.
    on_floor: bool,
    snap: bool,
    pub offset: Vec3,
    pub angle: f32,
}

#[derive(Default)]
pub struct Mouse {
    pub transform: Option<Transform>,
    /// The right button is held: the keyboard flies instead of giving commands.
    pub flying: bool,
    /// Corners of the selection box being drawn.
    pub select_box: Option<(Vec2, Vec2)>,
    last: Vec2,
    shift: bool,
    /// What the last click found, to go through things behind each other.
    last_pick: Vec<SceneEntityId>,
    /// The button that is down has only ended a move: it does nothing else until it is up.
    ended_move: bool,
}

/// Where a ray from above meets the level `z`; `None` toward the horizon.
fn on_level((from, dir): (Vec3, Vec3), z: f32) -> Option<Vec3> {
    let along = (z - from.z) / dir.z;
    (dir.z < -0.02 && along > 0.0).then(|| from + dir * along)
}

impl EditorState {
    // ------------------------------------------------------------------- moving and turning

    /// Starts a move or rotation that follows the mouse until it is confirmed.
    pub fn start_transform(&mut self, mode: GizmoMode, axis: Option<GizmoAxis>, by_handle: bool) -> bool {
        if !self.editing_map() || self.mouse.transform.is_some() {
            return false;
        }
        self.commit_property();
        let Some(drag) = self.scene.begin_transform() else { return false };
        let on_floor = self.scene.selected().and_then(|id| self.scene.get(id)).is_some_and(crate::character::is_character);
        self.mouse.transform = Some(Transform {
            mode,
            on_floor,
            axis,
            typed: String::new(),
            drag,
            from: None,
            at: Vec2::ZERO,
            by_handle,
            snap: self.viewport.snap,
            offset: Vec3::ZERO,
            angle: 0.0,
        });
        self.show_axis();
        true
    }

    fn show_axis(&mut self) {
        let Some(t) = &self.mouse.transform else {
            self.viewport.active_axis = None;
            self.viewport.guide = None;
            return;
        };
        self.viewport.active_axis = t.axis;
        self.viewport.guide = t.axis.map(|a| (t.drag.pivot, a));
    }

    fn move_transform(&mut self, at: Vec2, ctrl: bool) {
        let Some(mut t) = self.mouse.transform.take() else { return };
        t.at = at;
        t.from.get_or_insert(at);
        t.snap = self.viewport.snap != ctrl; // Ctrl turns snapping around, as in Blender
        self.apply_transform(t);
    }

    fn apply_transform(&mut self, mut t: Transform) {
        let view = &self.viewport;
        let from = t.from.unwrap_or(t.at);
        let ray = |p: Vec2| view.ray(p.x, p.y);
        let typed: Option<f32> = t.typed.parse().ok();
        let pivot = t.drag.pivot;
        let round = |v: f32, step: f32| if t.snap { (v / step).round() * step } else { v };
        match t.mode {
            GizmoMode::Move => {
                t.offset = match (t.axis, typed) {
                    (axis, Some(units)) => axis.unwrap_or(GizmoAxis::X).dir() * units,
                    (Some(axis), None) => {
                        let along = |p: Vec2| axis_offset(ray(p), pivot, axis);
                        let moved = along(t.at).zip(along(from)).map_or(0.0, |(a, b)| a - b);
                        axis.dir() * round(moved, view.grid)
                    }
                    (None, None) if t.on_floor => {
                        let under = |p: Vec2| on_level(ray(p), pivot.z);
                        match under(t.at).zip(under(from)) {
                            Some((a, b)) => Vec3::from((a - b).to_array().map(|v| round(v, view.grid))),
                            None => t.offset, // above the horizon there is no floor
                        }
                    }
                    (None, None) => {
                        let cam = &view.camera;
                        let scale = cam.units_per_pixel(cam.eye().distance(pivot), view.size().y);
                        let d = (t.at - from) * scale;
                        let free = cam.right() * d.x - cam.up() * d.y;
                        Vec3::from(free.to_array().map(|v| round(v, view.grid)))
                    }
                };
            }
            GizmoMode::Rotate => {
                // without an axis things turn around the vertical one: that is what levels need
                let axis = t.axis.unwrap_or(GizmoAxis::Z);
                let turned = typed.map(f32::to_radians).unwrap_or_else(|| {
                    let angle = |p: Vec2| ring_angle(ray(p), pivot, axis);
                    let by = angle(t.at).zip(angle(from)).map_or((t.at.x - from.x) * 0.01, |(a, b)| a - b);
                    round(by, TURN_STEP.to_radians())
                });
                t.angle = (turned + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            }
        }
        let turn = match t.mode {
            GizmoMode::Move => Quat::IDENTITY,
            GizmoMode::Rotate => Quat::from_axis_angle(t.axis.unwrap_or(GizmoAxis::Z).dir(), t.angle),
        };
        self.scene.update_transform(&t.drag, t.offset, turn);
        self.mouse.transform = Some(t);
        self.show_axis();
    }

    pub fn confirm_transform(&mut self) -> bool {
        let Some(t) = self.mouse.transform.take() else { return false };
        let label = if t.mode == GizmoMode::Move { "Move" } else { "Rotate" };
        self.scene.finish_transform(t.drag, label);
        self.show_axis();
        true
    }

    pub fn cancel_transform(&mut self) -> bool {
        let Some(t) = self.mouse.transform.take() else { return false };
        self.scene.cancel_transform(t.drag);
        self.show_axis();
        true
    }

    /// Keys while something moves: axis, number, confirm, cancel. Everything else waits.
    pub fn transform_key(&mut self, ev: &KeyEvent) -> bool {
        let Some(t) = self.mouse.transform.as_mut() else { return false };
        match &ev.key {
            Key::Escape => return self.cancel_transform(),
            Key::Enter => return self.confirm_transform(),
            Key::Backspace => {
                t.typed.pop();
            }
            Key::Text(key) => match key.to_ascii_lowercase().as_str() {
                key @ ("x" | "y" | "z") => {
                    let axis = match key {
                        "x" => GizmoAxis::X,
                        "y" => GizmoAxis::Y,
                        _ => GizmoAxis::Z,
                    };
                    t.axis = (t.axis != Some(axis)).then_some(axis);
                }
                "-" => {
                    t.typed = match t.typed.strip_prefix('-') {
                        Some(rest) => rest.to_owned(),
                        None => format!("-{}", t.typed),
                    }
                }
                "." | "," if !t.typed.contains('.') => t.typed.push('.'),
                key if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() => t.typed.push_str(key),
                _ => {}
            },
            _ => {}
        }
        if let Some(t) = self.mouse.transform.take() {
            self.apply_transform(t);
        }
        true
    }

    /// What the running move does, for the line at the bottom of the view.
    pub fn transform_text(&self) -> Option<String> {
        let t = self.mouse.transform.as_ref()?;
        let axis = t.axis.map(|a| format!(" along {}", a.name())).unwrap_or_default();
        Some(match t.mode {
            GizmoMode::Move => {
                let o = t.offset;
                let by = match t.axis {
                    Some(a) => format!("{:.1}", o.dot(a.dir())),
                    None => format!("{:.0}, {:.0}, {:.0}", o.x, o.y, o.z),
                };
                format!("Move{axis}: {by}")
            }
            GizmoMode::Rotate => {
                let axis = t.axis.unwrap_or(GizmoAxis::Z).name();
                format!("Rotate around {axis}: {:.0}°", t.angle.to_degrees())
            }
        })
    }

    // ---------------------------------------------------------------------------- the mouse

    pub fn mouse_moved(&mut self, p: PointerEvent, tx: &mut Tx) {
        match &self.mouse.transform {
            Some(t) if !t.by_handle => self.move_transform(Vec2::new(p.x, p.y), tx.mods().ctrl),
            _ => tx.live_only(),
        }
    }

    pub fn mouse_dragged(&mut self, d: &mut Drag, tx: &mut Tx) {
        let at = Vec2::new(d.x, d.y);
        let travel = Vec2::new(d.dx, d.dy);
        match (d.phase, tx.button()) {
            (Phase::Down, button) => {
                self.mouse.last = Vec2::ZERO;
                if self.mouse.transform.is_some() {
                    match button {
                        PointerButton::Primary => self.confirm_transform(),
                        PointerButton::Secondary => self.cancel_transform(),
                        _ => false,
                    };
                    self.mouse.last_pick.clear();
                    self.mouse.ended_move = true;
                    return;
                }
                if button == PointerButton::Primary {
                    self.press_handle(at);
                }
                self.mouse.flying = button == PointerButton::Secondary;
            }
            (Phase::Move, _) if self.mouse.ended_move => {}
            (Phase::Move, button) => {
                let step = travel - self.mouse.last;
                self.mouse.last = travel;
                let view_height = self.viewport.size().y;
                let cam = &mut self.viewport.camera;
                match button {
                    PointerButton::Middle if self.mouse.shift => cam.pan(step.x, step.y, view_height),
                    PointerButton::Middle => cam.orbit(step.x, step.y),
                    PointerButton::Secondary => cam.free_look(step.x, step.y),
                    PointerButton::Primary if self.mouse.transform.is_some() => self.move_transform(at, tx.mods().ctrl),
                    PointerButton::Primary if travel.length() > 6.0 || self.mouse.select_box.is_some() => {
                        self.mouse.select_box = Some((at - travel, at));
                    }
                    _ => {}
                }
            }
            (Phase::Up, _) if std::mem::take(&mut self.mouse.ended_move) => {} // that click only ended a move
            (Phase::Up, button) => {
                self.mouse.flying = false;
                if self.mouse.transform.as_ref().is_some_and(|t| t.by_handle) {
                    self.confirm_transform();
                } else if let Some((a, b)) = self.mouse.select_box.take() {
                    self.select_in_box(a.min(b), a.max(b), tx.mods());
                } else if button == PointerButton::Primary && travel.length() <= 5.0 {
                    self.click(at, tx.mods());
                }
            }
        }
    }

    /// Takes hold of an arrow or ring if one is under the mouse.
    fn press_handle(&mut self, at: Vec2) {
        let active = self.scene.selected().and_then(|id| self.scene.get(id)).map(|e| self.scene.pivot(e));
        let Some(pivot) = active.filter(|_| self.editing_map()) else { return };
        let ray = self.viewport.ray(at.x, at.y);
        if let Some(axis) = pick_gizmo(&self.viewport.camera, self.viewport.gizmo, ray, pivot) {
            self.start_transform(self.viewport.gizmo, Some(axis), true);
            self.move_transform(at, false);
        }
    }

    fn click(&mut self, at: Vec2, mods: Mods) {
        if self.model_shown().is_some() {
            return;
        }
        let (from, dir) = self.viewport.ray(at.x, at.y);
        let hits = self.scene.pick(from, dir, &self.viewport.show, self.viewport.through_walls);
        let adding = mods.shift || mods.ctrl;
        // the same spot again: the next thing behind it
        let next = match self.scene.selected().and_then(|id| hits.iter().position(|h| *h == id)) {
            Some(i) if hits == self.mouse.last_pick && !adding => hits.get((i + 1) % hits.len()),
            _ => hits.first(),
        }
        .copied();
        self.mouse.last_pick = hits;
        match next {
            Some(id) if adding => {
                self.commit_property();
                self.scene.toggle_selected(id);
                self.selection_changed();
            }
            Some(id) => self.select([id]),
            None if !adding => self.select([]),
            None => {}
        }
        self.left_tab = LeftTab::Map;
    }

    fn select_in_box(&mut self, lo: Vec2, hi: Vec2, mods: Mods) {
        if self.model_shown().is_some() {
            return;
        }
        let mut ids: Vec<SceneEntityId> = if mods.shift || mods.ctrl { self.scene.selection().to_vec() } else { Vec::new() };
        for (id, ent) in self.scene.active_entities() {
            let inside = || {
                let p = self.viewport.to_pixels(self.scene.pivot(ent))?;
                Some(p.cmpge(lo).all() && p.cmple(hi).all())
            };
            if self.scene.is_shown(ent, &self.viewport.show, false) && inside() == Some(true) && !ids.contains(&id) {
                ids.push(id);
            }
        }
        self.select(ids);
    }

    // ------------------------------------------------------------------------------- flying

    pub fn is_flying(&self) -> bool {
        self.mouse.flying
    }


    /// Sets a flying key. Returns whether the key is one.
    pub fn fly_key(&mut self, key: &Key, down: bool) -> bool {
        let keys = &mut self.viewport.fly_keys;
        let held = match key {
            Key::Text(t) => match t.to_ascii_lowercase().as_str() {
                "w" => &mut keys.forward,
                "s" => &mut keys.backward,
                "a" => &mut keys.left,
                "d" => &mut keys.right,
                "e" => &mut keys.up,
                "q" => &mut keys.down,
                _ => return false,
            },
            Key::Up => &mut keys.forward,
            Key::Down => &mut keys.backward,
            Key::Left => &mut keys.left,
            Key::Right => &mut keys.right,
            _ => return false,
        };
        *held = down;
        true
    }

    pub fn modifiers(&mut self, mods: Mods) {
        self.mouse.shift = mods.shift;
        self.viewport.fly_keys.fast = mods.shift;
    }

    /// The window lost the keyboard: keys released elsewhere must not stay held.
    pub fn let_go(&mut self) {
        self.mouse.shift = false;
        self.mouse.flying = false;
        self.viewport.fly_keys.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_are_moved_over_the_floor() {
        let eye = Vec3::new(0.0, 0.0, 64.0);
        let hit = on_level((eye, Vec3::new(1.0, 0.0, -1.0)), 4.0).unwrap();
        assert_eq!(hit, Vec3::new(60.0, 0.0, 4.0));
        assert_eq!(on_level((eye, Vec3::X), 4.0), None);
        assert_eq!(on_level((eye, Vec3::new(1.0, 0.0, 0.5)), 4.0), None);
        assert_eq!(on_level((eye, Vec3::NEG_Z), 100.0), None); // the level is above the eye
    }
}
