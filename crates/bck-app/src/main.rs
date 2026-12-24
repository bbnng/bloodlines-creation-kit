//! Bloodlines Creation Kit desktop application entrypoint.

// Without a console window behind the editor; a debug build keeps it for messages.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bck_ui::EditorState;
use bck_viewport::ViewportCompositor;
use rune::{App, AppSpec};

fn main() {
    if std::env::args().any(|a| a == "--mcp") {
        return bck_ui::serve(); // an AI assistant started this; see docs/MCP.md
    }
    #[cfg(windows)]
    rune::set_app_icon_resource(1); // see build.rs
    App::new(AppSpec {
        min_size: Some((1280.0, 720.0)),
        setup: Some(bck_ui::setup),
        poll: Some(bck_ui::poll),
        on_key: Some(bck_ui::on_key),
        ..AppSpec::new("Bloodlines Creation Kit", (1440.0, 900.0), EditorState::start, bck_ui::view)
    })
    .on_key_capture(bck_ui::on_key_first)
    .on_key_up_capture(bck_ui::on_key_up)
    .on_modifiers(bck_ui::on_modifiers)
    .on_focus(bck_ui::on_focus)
    .on_quit_request(bck_ui::on_quit)
    .compositor(ViewportCompositor::default())
    .run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bck_project::ProjectScene;
    use bck_viewport::VIEWPORT_KEY;
    use rune::compose::{Compositor, Frame};
    use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
    use rune::{Env, Runtime};

    fn render_frame(
        comp: &mut ViewportCompositor,
        rt: &mut Runtime<EditorState>,
        gpu: &Gpu,
        ui: &mut Renderer,
        off: &Offscreen,
        dt: f64,
    ) -> Vec<u8> {
        rt.frame(dt);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let mut f = Frame {
            device: &gpu.device,
            queue: &gpu.queue,
            encoder: &mut encoder,
            target: &off.view,
            format: OFFSCREEN_FORMAT,
            size: (off.width, off.height),
            dt,
            update_ms: 0.0,
            rt,
            ui,
        };
        comp.render(&mut f);
        off.copy(&mut encoder);
        ui.submit(&gpu.queue, encoder);
        off.read(&gpu.device)
    }

    #[test]
    fn headless_viewport_renders_and_orbits() {
        let Ok(gpu) = Gpu::try_with_features(
            Gpu::instance(),
            None,
            <ViewportCompositor as Compositor<EditorState>>::features(&ViewportCompositor::default()),
        ) else {
            return;
        };
        let (w, h) = (960u32, 600u32);
        let mut state = EditorState::default();
        state.scene = ProjectScene::demo();
        let mut rt = Runtime::new(
            state,
            bck_ui::view,
            (w as f32, h as f32),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        let mut ui = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        ui.attach_text(&mut rt.text.atlas);
        let off = Offscreen::new(&gpu.device, w, h);
        let mut comp = ViewportCompositor::default();

        // First frame lays out the slot; second frame renders with exact slot pixel dimensions.
        let _ = render_frame(&mut comp, &mut rt, &gpu, &mut ui, &off, 0.0);
        let first = render_frame(&mut comp, &mut rt, &gpu, &mut ui, &off, 1.0 / 60.0);

        let rect = rt
            .presented(VIEWPORT_KEY)
            .expect("viewport slot is laid out")
            .0;
        assert!(rect[2] > 200.0 && rect[3] > 200.0, "viewport slot has real area: {rect:?}");

        let inside = |px: &[u8]| -> Vec<u8> {
            let [x, y, width, height] = rect.map(|v| v as usize);
            (y..y + height).flat_map(|row| px[(row * w as usize + x) * 4..][..width * 4].to_vec()).collect()
        };

        // Orbit the camera and verify the rendered viewport changes.
        rt.state.viewport.camera.orbit(180.0, 40.0);
        let orbited = render_frame(&mut comp, &mut rt, &gpu, &mut ui, &off, 1.0 / 60.0);
        assert_ne!(
            inside(&first),
            inside(&orbited),
            "orbiting the camera updates the 3D viewport pixels"
        );
    }

    /// Folding a panel moves the edge of the 3D view a little on every frame, and dragging the
    /// edge moves it at once.
    #[test]
    fn panels_fold_smoothly() {
        let env = Env { system_dark: true, scale: 1.0 };
        let mut state = EditorState::default();
        state.scene = ProjectScene::demo();
        let mut rt = Runtime::new(state, bck_ui::view, (1440.0, 900.0), env);
        let edges = |rt: &mut Runtime<EditorState>| {
            rt.frame(1.0 / 60.0);
            let [x, _, w, _] = rt.presented(VIEWPORT_KEY).expect("the 3D view is there").0;
            [x, x + w]
        };
        for _ in 0..3 {
            edges(&mut rt);
        }
        let open = edges(&mut rt);
        assert!(open[0] > 200.0 && open[1] < 1240.0, "both panels are open: {open:?}");
        rt.update(|s, _| {
            s.left.toggle();
            s.right.toggle();
        });
        let mut last = open;
        let mut steps = 0;
        for _ in 0..60 {
            let now = edges(&mut rt);
            assert!(now[0] <= last[0] + 0.5 && now[1] >= last[1] - 0.5, "no way back: {last:?} {now:?}");
            assert!((last[0] - now[0]).max(now[1] - last[1]) < 80.0, "a jump: {last:?} {now:?}");
            steps += usize::from(now != last);
            last = now;
        }
        assert!(steps > 8, "only {steps} steps");
        assert_eq!(last, [0.0, 1440.0]);
    }
}
