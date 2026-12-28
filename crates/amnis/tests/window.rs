//! Checks what the window is asked to do when it is closed, resized or
//! asked for.
//!
//! The window itself belongs to the system and is not part of these tests.
//! They look at the commands that are sent to it, and at whether the
//! application asks to be drawn again.

use std::time::Duration;

use amnis::Lifecycle;
use eframe::egui::{
    self, Key, Modifiers, UserAttentionType, ViewportCommand, ViewportEvent, ViewportId,
    ViewportInfo, vec2,
};
use egui_kittest::Harness;

/// A window that starts at 960 by 640 points and draws nothing.
fn window(stays_open: bool, repaints_after_resize: bool) -> Harness<'static, Lifecycle> {
    window_with(Lifecycle::new(stays_open, repaints_after_resize))
}

fn window_with(lifecycle: Lifecycle) -> Harness<'static, Lifecycle> {
    Harness::builder()
        .with_size(vec2(960.0, 640.0))
        // A quarter of a second goes by between two frames.
        .with_step_dt(0.25)
        .build_ui_state(
            |ui, lifecycle: &mut Lifecycle| lifecycle.frame(ui.ctx()),
            lifecycle,
        )
}

/// A window on a system where it may not be allowed to come to the front.
fn window_that_asks_for_attention() -> Harness<'static, Lifecycle> {
    window_with(Lifecycle::new(false, false).asking_for_attention())
}

/// A window on a system where closing it leaves the application running.
fn window_that_stays_open() -> Harness<'static, Lifecycle> {
    window(true, false)
}

/// A window on a system where closing it quits.
fn window_that_quits() -> Harness<'static, Lifecycle> {
    window(false, false)
}

/// Draws one frame and returns what it asked of the window.
fn frame(window: &mut Harness<'_, Lifecycle>) -> Vec<ViewportCommand> {
    window.step();
    window.output().viewport_output[&ViewportId::ROOT]
        .commands
        .clone()
}

/// Draws one frame and tells whether it asked for another one right away.
fn frame_asks_for_another(window: &mut Harness<'_, Lifecycle>) -> bool {
    window.step();
    window.output().viewport_output[&ViewportId::ROOT].repaint_delay == Duration::ZERO
}

/// What the system reports about the window with the next frame.
fn state<'a>(window: &'a mut Harness<'_, Lifecycle>) -> &'a mut ViewportInfo {
    window
        .input_mut()
        .viewports
        .get_mut(&ViewportId::ROOT)
        .expect("the window")
}

fn press_close_button(window: &mut Harness<'_, Lifecycle>) {
    state(window).events.push(ViewportEvent::Close);
}

fn press_close_shortcut(window: &mut Harness<'_, Lifecycle>) {
    window.input_mut().events.push(egui::Event::Key {
        key: Key::W,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
}

/// Asks for the window, as a torrent opened from another program does. What
/// that asks of the window goes out with the next frame.
fn ask_for(window: &mut Harness<'_, Lifecycle>) {
    let ctx = window.ctx.clone();
    window.state_mut().show(&ctx);
}

/// From here on the window is covered: the application still runs, but no
/// frame is drawn, so the clock of the interface stops.
fn cover(window: &mut Harness<'_, Lifecycle>) {
    let now = window.ctx.input(|input| input.time);
    window.input_mut().time = Some(now);
}

#[test]
fn closing_hides_the_window_where_the_application_stays_open() {
    let mut window = window_that_stays_open();
    assert_eq!(frame(&mut window), []);

    press_close_button(&mut window);
    assert_eq!(
        frame(&mut window),
        [
            ViewportCommand::CancelClose,
            ViewportCommand::Visible(false)
        ],
    );

    // Once hidden, it is left alone.
    assert_eq!(frame(&mut window), []);
}

#[test]
fn closing_quits_where_nothing_would_bring_the_window_back() {
    let mut window = window_that_quits();

    press_close_button(&mut window);
    // The close goes ahead, and the window does not wait on screen for the
    // session to be saved.
    assert_eq!(frame(&mut window), [ViewportCommand::Visible(false)]);
}

#[test]
fn the_close_shortcut_hides_the_window_where_the_application_stays_open() {
    let mut window = window_that_stays_open();

    press_close_shortcut(&mut window);
    assert_eq!(frame(&mut window), [ViewportCommand::Visible(false)]);
    assert_eq!(frame(&mut window), []);
}

#[test]
fn the_close_shortcut_is_left_alone_where_closing_quits() {
    let mut window = window_that_quits();

    press_close_shortcut(&mut window);
    assert_eq!(frame(&mut window), []);
}

#[test]
fn a_window_closed_in_full_screen_leaves_full_screen_before_it_hides() {
    let mut window = window_that_stays_open();
    state(&mut window).fullscreen = Some(true);
    window.set_size(vec2(1920.0, 1080.0));
    window.run_steps(8);

    press_close_button(&mut window);
    assert_eq!(
        frame(&mut window),
        [
            ViewportCommand::CancelClose,
            ViewportCommand::Fullscreen(false)
        ],
    );

    // Leaving full screen is animated. Until it is over the window stays,
    // and the application keeps running to notice the end.
    for _ in 0..3 {
        assert_eq!(frame(&mut window), []);
        assert!(frame_asks_for_another(&mut window));
    }

    // The window is back to its size, and is given a moment to settle.
    state(&mut window).fullscreen = Some(false);
    window.set_size(vec2(960.0, 640.0));
    assert_eq!(frame(&mut window), []);

    let mut commands = Vec::new();
    for _ in 0..8 {
        commands.extend(frame(&mut window));
    }
    assert_eq!(commands, [ViewportCommand::Visible(false)]);
    assert!(!frame_asks_for_another(&mut window));
}

#[test]
fn a_window_closed_while_covered_is_hidden_all_the_same() {
    let mut window = window_that_stays_open();
    window.run_steps(2);
    cover(&mut window);
    window.run_steps(2);

    press_close_button(&mut window);
    assert_eq!(
        frame(&mut window),
        [
            ViewportCommand::CancelClose,
            ViewportCommand::Visible(false)
        ],
    );
}

#[test]
fn the_window_is_drawn_for_a_moment_after_its_size_changes() {
    let mut window = window(true, true);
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
    let mut window = window(true, false);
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
    let mut window = window(true, true);
    window.run_steps(4);

    window.set_size(vec2(1920.0, 1080.0));
    assert!(frame_asks_for_another(&mut window));

    cover(&mut window);
    window.step();
    for _ in 0..4 {
        assert!(!frame_asks_for_another(&mut window));
    }
}

#[test]
fn a_window_that_was_closed_comes_back_when_it_is_asked_for() {
    let mut window = window_that_stays_open();
    press_close_button(&mut window);
    window.step();

    ask_for(&mut window);
    assert_eq!(
        frame(&mut window),
        [ViewportCommand::Visible(true), ViewportCommand::Focus],
    );
    assert_eq!(frame(&mut window), []);
}

#[test]
fn a_minimized_window_is_restored_when_it_is_asked_for() {
    let mut window = window_that_quits();
    state(&mut window).minimized = Some(true);
    window.step();

    ask_for(&mut window);
    assert_eq!(
        frame(&mut window),
        [
            ViewportCommand::Visible(true),
            ViewportCommand::Minimized(false),
            ViewportCommand::Focus
        ],
    );
}

#[test]
fn a_covered_window_comes_to_the_front_when_it_is_asked_for() {
    let mut window = window_that_quits();
    window.run_steps(2);
    cover(&mut window);
    window.run_steps(2);

    ask_for(&mut window);
    assert_eq!(
        frame(&mut window),
        [ViewportCommand::Visible(true), ViewportCommand::Focus],
    );
}

#[test]
fn a_window_that_may_not_come_to_the_front_asks_for_attention() {
    let mut window = window_that_asks_for_attention();
    state(&mut window).focused = Some(false);
    window.step();

    ask_for(&mut window);
    assert_eq!(
        frame(&mut window),
        [
            ViewportCommand::Visible(true),
            ViewportCommand::Focus,
            ViewportCommand::RequestUserAttention(UserAttentionType::Informational)
        ],
    );
}

#[test]
fn a_window_that_has_the_focus_does_not_ask_for_attention() {
    let mut window = window_that_asks_for_attention();
    state(&mut window).focused = Some(true);
    window.step();

    ask_for(&mut window);
    assert_eq!(
        frame(&mut window),
        [ViewportCommand::Visible(true), ViewportCommand::Focus],
    );
}

#[test]
fn a_window_asked_for_while_it_leaves_full_screen_is_not_hidden_after_all() {
    let mut window = window_that_stays_open();
    state(&mut window).fullscreen = Some(true);
    window.set_size(vec2(1920.0, 1080.0));
    window.run_steps(8);

    press_close_button(&mut window);
    assert_eq!(
        frame(&mut window),
        [
            ViewportCommand::CancelClose,
            ViewportCommand::Fullscreen(false)
        ],
    );

    ask_for(&mut window);
    assert_eq!(
        frame(&mut window),
        [ViewportCommand::Visible(true), ViewportCommand::Focus],
    );

    // The window is back to its size, and nothing hides it any more.
    state(&mut window).fullscreen = Some(false);
    window.set_size(vec2(960.0, 640.0));
    for _ in 0..8 {
        assert_eq!(frame(&mut window), []);
    }
}
