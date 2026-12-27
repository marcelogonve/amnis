//! Checks what the window does when it is resized.
//!
//! The window itself belongs to the system and is not part of these tests.
//! They look at whether the application asks to be drawn again.

use std::time::Duration;

use amnis::Lifecycle;
use eframe::egui::{ViewportId, vec2};
use egui_kittest::Harness;

/// A window that starts at 960 by 640 points and draws nothing.
fn window(repaints_after_resize: bool) -> Harness<'static, Lifecycle> {
    Harness::builder()
        .with_size(vec2(960.0, 640.0))
        // A quarter of a second goes by between two frames.
        .with_step_dt(0.25)
        .build_ui_state(
            |ui, lifecycle: &mut Lifecycle| lifecycle.frame(ui.ctx()),
            Lifecycle::new(repaints_after_resize),
        )
}

/// Draws one frame and tells whether it asked for another one right away.
fn frame_asks_for_another(window: &mut Harness<'_, Lifecycle>) -> bool {
    window.step();
    window.output().viewport_output[&ViewportId::ROOT].repaint_delay == Duration::ZERO
}

/// From here on the window is covered: the application still runs, but no
/// frame is drawn, so the clock of the interface stops.
fn cover(window: &mut Harness<'_, Lifecycle>) {
    let now = window.ctx.input(|input| input.time);
    window.input_mut().time = Some(now);
}

#[test]
fn the_window_is_drawn_for_a_moment_after_its_size_changes() {
    let mut window = window(true);
    window.run_steps(4);
    assert!(!frame_asks_for_another(&mut window));

    window.set_size(vec2(1920.0, 1080.0));
    // For about a second: four frames, a quarter of a second apart.
    for _ in 0..4 {
        assert!(frame_asks_for_another(&mut window));
    }

    window.run_steps(4);
    assert!(!frame_asks_for_another(&mut window));
}

#[test]
fn a_resized_window_is_left_alone_where_the_system_shows_the_last_frame() {
    let mut window = window(false);
    window.run_steps(4);

    window.set_size(vec2(1920.0, 1080.0));
    // The frame that notices the new size, and the ones after it.
    window.step();
    for _ in 0..4 {
        assert!(!frame_asks_for_another(&mut window));
    }
}

#[test]
fn a_covered_window_is_not_kept_awake_by_a_resize() {
    let mut window = window(true);
    window.run_steps(4);

    window.set_size(vec2(1920.0, 1080.0));
    assert!(frame_asks_for_another(&mut window));

    cover(&mut window);
    window.step();
    for _ in 0..4 {
        assert!(!frame_asks_for_another(&mut window));
    }
}
