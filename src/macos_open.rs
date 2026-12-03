//! macOS "Open With…", double-clicked files and Dock-icon drops.
//!
//! Finder delivers these as an Apple Event (`aevt`/`odoc`), not as command-line arguments, and
//! winit doesn't handle it. We register for `NSApplicationWillFinishLaunchingNotification`
//! (the point where AppKit expects custom handlers) and install our own `odoc` handler there.
//! Paths are queued here and picked up by the UI on its next frame.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{AnyThread, define_class, msg_send, sel};
use objc2_foundation::{NSData, NSNotificationCenter, NSString, NSURL};

static PENDING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Four-character Apple Event code, e.g. `b"odoc"`.
const fn fourcc(c: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*c)
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and we implement no Drop.
    #[unsafe(super(NSObject))]
    #[name = "SoundwaveOpenDocumentsHandler"]
    struct OpenHandler;

    impl OpenHandler {
        #[unsafe(method(willFinishLaunching:))]
        fn will_finish_launching(&self, _note: &AnyObject) {
            unsafe {
                let manager: Retained<AnyObject> =
                    msg_send![objc2::class!(NSAppleEventManager), sharedAppleEventManager];
                let _: () = msg_send![
                    &*manager,
                    setEventHandler: self,
                    andSelector: sel!(handleOpenDocuments:withReplyEvent:),
                    forEventClass: fourcc(b"aevt"),
                    andEventID: fourcc(b"odoc")
                ];
            }
        }

        #[unsafe(method(handleOpenDocuments:withReplyEvent:))]
        fn handle_open_documents(&self, event: &AnyObject, _reply: &AnyObject) {
            let paths = unsafe { file_paths(event) };
            if paths.is_empty() {
                return;
            }
            PENDING.lock().unwrap_or_else(|e| e.into_inner()).extend(paths);
            if let Some(wake) = WAKE.get() {
                wake();
            }
        }
    }
);

/// Extracts file paths from an `odoc` event's direct-object list.
unsafe fn file_paths(event: &AnyObject) -> Vec<PathBuf> {
    let mut out = Vec::new();
    unsafe {
        let list: Option<Retained<AnyObject>> =
            msg_send![event, paramDescriptorForKeyword: fourcc(b"----")];
        let Some(list) = list else { return out };
        let count: isize = msg_send![&*list, numberOfItems];
        // Apple Event lists are 1-based.
        for i in 1..=count {
            let item: Option<Retained<AnyObject>> = msg_send![&*list, descriptorAtIndex: i];
            let Some(item) = item else { continue };
            let url_desc: Option<Retained<AnyObject>> =
                msg_send![&*item, coerceToDescriptorType: fourcc(b"furl")];
            let Some(url_desc) = url_desc else { continue };
            let data: Retained<NSData> = msg_send![&*url_desc, data];
            let Ok(url_str) = String::from_utf8(data.to_vec()) else { continue };
            let url_str = url_str.trim_end_matches('\0');
            if let Some(path) = NSURL::URLWithString(&NSString::from_str(url_str)).and_then(|u| u.path()) {
                out.push(PathBuf::from(path.to_string()));
            }
        }
    }
    out
}

/// Installs the handler. Call on the main thread before the event loop starts.
pub fn install() {
    let handler: Retained<OpenHandler> = unsafe { msg_send![OpenHandler::alloc(), init] };
    let center = NSNotificationCenter::defaultCenter();
    let name = NSString::from_str("NSApplicationWillFinishLaunchingNotification");
    unsafe {
        center.addObserver_selector_name_object(&handler, sel!(willFinishLaunching:), Some(&name), None);
    }
    // The notification center doesn't retain observers; keep it alive for the app's lifetime.
    std::mem::forget(handler);
}

/// Sets how to wake the UI when files arrive (called once the egui context exists).
pub fn set_waker(f: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(f));
}

/// Files opened since the last call.
pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *PENDING.lock().unwrap_or_else(|e| e.into_inner()))
}
