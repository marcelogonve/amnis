//! How the native window behaves around the interface: what closing it does,
//! how it settles after a change of size, and how it comes back.

use eframe::egui::{Context, Key, Modifiers, UserAttentionType, Vec2, ViewportCommand};

use crate::platform;

/// How long the window keeps being drawn after its size last changed, in
/// seconds. Long enough to outlast the animation of entering or leaving full
/// screen.
const SETTLE_SECONDS: f64 = 1.0;

/// Decides what happens to the window when it is closed, resized or asked
/// for.
///
/// Call [`Lifecycle::frame`] every time the application runs, whether or not
/// it draws: a window can be closed while it is covered by another one.
pub struct Lifecycle {
    /// Whether closing the window hides it instead of quitting.
    stays_open: bool,
    /// Whether the window is drawn again for a moment after a resize.
    repaints_after_resize: bool,
    /// Whether a window that is asked for while another one has the focus
    /// asks for attention, because it may not be allowed to take the focus.
    asks_for_attention: bool,
    /// The time of the previous call, on the clock of the interface.
    last_time: Option<f64>,
    /// The size of the window the last time it was drawn.
    last_size: Option<Vec2>,
    /// The time until which the window is settling into a new size.
    settling_until: f64,
    /// Set when the window was closed in full screen. It leaves full screen
    /// first and is hidden once that is over, because a hidden window would
    /// leave its empty full screen space behind.
    hide_when_windowed: bool,
}

impl Lifecycle {
    /// The behaviour that suits the system Amnis is running on.
    pub fn for_platform() -> Self {
        Self {
            asks_for_attention: platform::ASKS_FOR_ATTENTION,
            ..Self::new(
                platform::STAYS_OPEN_WITHOUT_WINDOW,
                platform::REPAINTS_AFTER_RESIZE,
            )
        }
    }

    pub fn new(stays_open: bool, repaints_after_resize: bool) -> Self {
        Self {
            stays_open,
            repaints_after_resize,
            asks_for_attention: false,
            last_time: None,
            last_size: None,
            settling_until: 0.0,
            hide_when_windowed: false,
        }
    }

    /// Has the window ask for attention when it is asked for without having
    /// the focus, for systems where it may not be given the focus.
    pub fn asking_for_attention(mut self) -> Self {
        self.asks_for_attention = true;
        self
    }

    /// Brings the window back in front of the user, wherever it was put
    /// away: hidden, minimized or behind other windows.
    pub fn show(&mut self, ctx: &Context) {
        // A window that was about to be hidden stays.
        self.hide_when_windowed = false;
        let (minimized, focused) = ctx.input(|input| {
            let window = input.viewport();
            (
                window.minimized.unwrap_or(false),
                window.focused.unwrap_or(false),
            )
        });
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        if minimized {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        if self.asks_for_attention && !focused {
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                UserAttentionType::Informational,
            ));
        }
    }

    pub fn frame(&mut self, ctx: &Context) {
        let (close_requested, fullscreen, size, now) = ctx.input(|input| {
            (
                input.viewport().close_requested(),
                input.viewport().fullscreen.unwrap_or(false),
                input.content_rect().size(),
                input.time,
            )
        });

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

        // Where a closed window is only hidden, the shortcut that closes a
        // window does the same as its button.
        let shortcut = drawing
            && self.stays_open
            && ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::W));

        if close_requested && !self.stays_open {
            // The application quits, which takes a moment because the session
            // is saved first. The window has no reason to stay on screen for
            // it.
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        } else if close_requested || shortcut {
            if close_requested {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            if fullscreen {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                self.hide_when_windowed = true;
                self.settling_until = now + SETTLE_SECONDS;
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        } else if self.hide_when_windowed {
            if fullscreen || settling {
                // Nothing else asks the application to run while it waits.
                ctx.request_repaint();
            } else {
                self.hide_when_windowed = false;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
        }
    }
}
