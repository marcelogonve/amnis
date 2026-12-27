//! How the native window behaves around the interface: how it settles after
//! a change of size.

use eframe::egui::{Context, Vec2};

use crate::platform;

/// How long the window keeps being drawn after its size last changed, in
/// seconds. Long enough to outlast the animation of entering or leaving full
/// screen.
const SETTLE_SECONDS: f64 = 1.0;

/// Looks after the window while it is resized.
///
/// Call [`Lifecycle::frame`] every time the application runs, whether or not
/// it draws.
pub struct Lifecycle {
    /// Whether the window is drawn again for a moment after a resize.
    repaints_after_resize: bool,
    /// The time of the previous call, on the clock of the interface.
    last_time: Option<f64>,
    /// The size of the window the last time it was drawn.
    last_size: Option<Vec2>,
    /// The time until which the window is settling into a new size.
    settling_until: f64,
}

impl Lifecycle {
    /// The behaviour that suits the system Amnis is running on.
    pub fn for_platform() -> Self {
        Self::new(platform::REPAINTS_AFTER_RESIZE)
    }

    pub fn new(repaints_after_resize: bool) -> Self {
        Self {
            repaints_after_resize,
            last_time: None,
            last_size: None,
            settling_until: 0.0,
        }
    }

    pub fn frame(&mut self, ctx: &Context) {
        let (size, now) = ctx.input(|input| (input.content_rect().size(), input.time));

        // The clock of the interface only moves when a frame is drawn. While
        // the window is hidden or covered it stands still, and so does
        // everything else the interface knows except the state of the window.
        let drawing = self.last_time.replace(now) != Some(now);

        if drawing
            && self
                .last_size
                .replace(size)
                .is_some_and(|last| last != size)
        {
            self.settling_until = now + SETTLE_SECONDS;
        }
        let settling = drawing && now < self.settling_until;
        if settling && self.repaints_after_resize {
            ctx.request_repaint();
        }
    }
}
