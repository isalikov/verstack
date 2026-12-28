//! Quit in the Dock menu, a log out and a shut down send the Apple event "quit". AppKit answers it with
//! `terminate:`, and GPUI then gives Verstack 200 ms without a question. Verstack answers it as ⌘Q instead: with the
//! questions about unsaved text and the ends of the servers. A log out then waits for Verstack, or macOS says that
//! Verstack stopped it.
#![expect(
    unsafe_code,
    reason = "AppKit has no safe interface for the handler of an Apple event"
)]

use std::{mem, sync::OnceLock};

use futures::{StreamExt as _, channel::mpsc};
use gpui_kit::App;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};

/// `kCoreEventClass` and `kAEQuitApplication`.
const CORE_EVENTS: u32 = u32::from_be_bytes(*b"aevt");
const QUIT_EVENT: u32 = u32::from_be_bytes(*b"quit");

/// The handler only sends a message: it runs inside AppKit, maybe while GPUI holds its state.
static QUITS: OnceLock<mpsc::UnboundedSender<()>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and the class does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VerstackQuitHandler"]
    struct QuitHandler;

    impl QuitHandler {
        // SAFETY: this is the signature of a handler of NSAppleEventManager: the event and the reply, two
        // NSAppleEventDescriptor objects, and no result.
        #[unsafe(method(handleQuit:withReplyEvent:))]
        fn handle_quit(&self, _event: *mut AnyObject, _reply: *mut AnyObject) {
            if let Some(quits) = QUITS.get() {
                let _ = quits.unbounded_send(());
            }
        }
    }
);

/// Replaces the handler of AppKit for the Apple event "quit" with `quit`. Call it after the start of the
/// application, when AppKit has installed its own handler.
pub fn take_quit_event(quit: fn(&mut App), cx: &mut App) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let (sender, mut quits) = mpsc::unbounded();
    if QUITS.set(sender).is_err() {
        return;
    }
    // SAFETY: `init` of NSObject takes no arguments and gives the object.
    let handler: Retained<QuitHandler> = unsafe { msg_send![QuitHandler::alloc(main), init] };
    // SAFETY: the arguments have the types of
    // `-[NSAppleEventManager setEventHandler:andSelector:forEventClass:andEventID:]`: an object, a selector with the
    // signature of `handle_quit`, and two FourCharCode numbers. The manager does not retain the handler, so the
    // handler lives until the end of the program.
    unsafe {
        let manager: *mut AnyObject =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let _: () = msg_send![
            manager,
            setEventHandler: &*handler,
            andSelector: sel!(handleQuit:withReplyEvent:),
            forEventClass: CORE_EVENTS,
            andEventID: QUIT_EVENT,
        ];
    }
    mem::forget(handler);
    cx.spawn(async move |cx| {
        while quits.next().await.is_some() {
            cx.update(quit);
        }
    })
    .detach();
}
