//! The parts of Amnis that have to talk to macOS directly.
//!
//! macOS tells an application some things only through its Objective-C
//! interfaces: that its Dock icon was clicked, for one. Reaching them takes
//! `unsafe`, which the rest of the workspace forbids. This crate is the one
//! place where it is allowed, so that it stays small and easy to review.
//! Every function here is safe to call, and every `unsafe` block says why it
//! is sound.
//!
//! On other systems the crate is empty.

#![cfg(target_os = "macos")]

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::AnyObject, sel,
};
use objc2_app_kit::NSApplication;
use objc2_foundation::{
    NSActivityOptions, NSAppleEventDescriptor, NSAppleEventManager, NSObject,
    NSObjectNSThreadPerformAdditions as _, NSObjectProtocol, NSProcessInfo, NSString,
};
use objc2_quartz_core::CATransaction;
use tracing::warn;

/// The class of the events the system itself sends: `kCoreEventClass`.
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");

/// An application that is already running was opened again:
/// `kAEReopenApplication`.
const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");

define_class!(
    /// Receives the Apple events Amnis asks for.
    // SAFETY:
    // - `NSObject` has no requirements for its subclasses.
    // - `AppleEventHandler` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "AmnisAppleEventHandler"]
    struct AppleEventHandler;

    impl AppleEventHandler {
        /// The application was opened while it was already running: its Dock
        /// icon was clicked, or it was started again from Finder.
        // SAFETY: the Apple event manager calls a handler with the event and
        // the reply to it, both descriptors, and expects nothing back. That
        // is this signature.
        #[unsafe(method(handleReopen:withReplyEvent:))]
        fn handle_reopen(&self, _event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
            show_windows(self.mtm());
        }
    }

    // SAFETY: the protocol asks for nothing beyond what `NSObject` provides.
    unsafe impl NSObjectProtocol for AppleEventHandler {}
);

impl AppleEventHandler {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` of `NSObject` takes no arguments and returns the
        // object it was sent to, initialised.
        unsafe { msg_send![super(this), init] }
    }
}

/// Brings the window back when the application is opened while it is already
/// running, which is what a click on its Dock icon does.
///
/// The window of a running application may be hidden, because closing it
/// does not quit, or sitting in the Dock. AppKit only knows what to do about
/// the second. This takes over the event and handles both.
///
/// Call it on the main thread once the application has finished launching:
/// AppKit installs its own handler at that point and would replace this one.
/// Further calls do nothing.
pub fn show_window_on_reopen() {
    static INSTALLED: AtomicBool = AtomicBool::new(false);

    let Some(mtm) = MainThreadMarker::new() else {
        warn!("not on the main thread, so the Dock icon will not bring the window back");
        return;
    };
    if INSTALLED.swap(true, Ordering::Relaxed) {
        return;
    }

    let handler = AppleEventHandler::new(mtm);
    let manager = NSAppleEventManager::sharedAppleEventManager();
    // SAFETY: `setEventHandler:andSelector:forEventClass:andEventID:` takes
    // an object, a selector that object responds to with the signature
    // described on `handle_reopen`, and two four-character codes, which are
    // 32-bit integers. It returns nothing.
    unsafe {
        let _: () = msg_send![
            &*manager,
            setEventHandler: &*handler,
            andSelector: sel!(handleReopen:withReplyEvent:),
            forEventClass: CORE_EVENT_CLASS,
            andEventID: REOPEN_APPLICATION,
        ];
    }
    // The manager does not keep its handlers alive, and this one is needed
    // for as long as the application runs.
    std::mem::forget(handler);
}

/// Puts back on screen every window that was hidden or sent to the Dock.
fn show_windows(mtm: MainThreadMarker) {
    let windows = NSApplication::sharedApplication(mtm).windows();
    // Panels, such as a file chooser, are left to whoever opened them.
    for window in windows.iter().filter(|window| window.canBecomeMainWindow()) {
        if window.isMiniaturized() {
            window.deminiaturize(None);
        } else if !window.isVisible() {
            window.makeKeyAndOrderFront(None);
        }
    }
}

/// Takes every window off the screen right away.
///
/// Meant for the moment the application quits. Saving the session takes a
/// second, and a window that stays on screen that long looks stuck.
pub fn hide_windows() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    for window in NSApplication::sharedApplication(mtm).windows().iter() {
        window.orderOut(None);
    }
    // The system learns that the windows are gone when the application next
    // goes round its event loop, which it is not going to do while it saves
    // the session. This tells it now.
    CATransaction::flush();
}

/// Zooms the main window, or restores it, the way its green button does with
/// the Option key held.
///
/// The zoom starts once the event being handled is done. AppKit animates the
/// change of size and has the window drawn again at every step, which it
/// cannot do while the application is still busy with the click that asked
/// for the zoom: the window would show its old contents, stretched, until
/// the animation ended.
pub fn zoom_main_window() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let application = NSApplication::sharedApplication(mtm);
    // There is no main window while another application is in front.
    let window = application.mainWindow().or_else(|| {
        application
            .windows()
            .iter()
            .find(|window| window.canBecomeMainWindow() && window.isVisible())
    });
    let Some(window) = window else {
        return;
    };
    // SAFETY: `zoom:` is an action of `NSWindow`. It takes the object that
    // sent it, which may be nil, and returns nothing. The run loop keeps the
    // window alive until the action has run.
    unsafe {
        window.performSelectorOnMainThread_withObject_waitUntilDone(
            sel!(zoom:),
            None::<&AnyObject>,
            false,
        );
    }
}

/// Tells macOS that Amnis has work to do while nobody is looking at it.
///
/// macOS slows down applications that have no window on screen, which it
/// calls App Nap: their timers fire late and their use of the network and
/// the disk gets the lowest priority. That suits an application that is
/// idle, but a torrent client is busy precisely then.
///
/// This does not keep the computer awake. It lasts until the process ends.
pub fn keep_working_while_hidden() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let reason = NSString::from_str("Transferring torrents");
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &reason,
    );
    // The activity ends when its token is released, so the token is kept
    // until the process ends.
    std::mem::forget(activity);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests run on threads of their own, where AppKit must not be touched.
    #[test]
    fn windows_are_left_alone_away_from_the_main_thread() {
        if MainThreadMarker::new().is_some() {
            // Some ways of running the tests use the main thread, which has
            // no application to act on here.
            return;
        }
        show_window_on_reopen();
        hide_windows();
        zoom_main_window();
    }

    #[test]
    fn asking_to_keep_working_twice_is_harmless() {
        keep_working_while_hidden();
        keep_working_while_hidden();
    }
}
