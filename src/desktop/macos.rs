//! Files and links that the system gives to the program. They come as Apple events: never on the command line,
//! and also to a program that already runs.
//!
//! The window library has its own delegate of the application, which cannot be replaced. These events have no
//! need of it: the application listens to them itself, from the moment that Apple says, when it is about to
//! have started.

use std::ffi::OsString;
use std::sync::{Mutex, OnceLock, PoisonError};

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{AllocAnyThread, define_class, msg_send, sel};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSString,
};

/// `kCoreEventClass` and `kAEOpenDocuments`.
const FILES: (u32, u32) = (code(b"aevt"), code(b"odoc"));
/// `kInternetEventClass` and `kAEGetURL`.
const LINK: (u32, u32) = (code(b"GURL"), code(b"GURL"));
/// `keyDirectObject`: what the event is about.
const OBJECT: u32 = code(b"----");
/// `typeFileURL`.
const FILE_ADDRESS: u32 = code(b"furl");

static OPENED: Mutex<Vec<OsString>> = Mutex::new(Vec::new());
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

const fn code(name: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*name)
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this one has no `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "PowerLlamaOpener"]
    struct Opener;

    impl Opener {
        #[unsafe(method(willLaunch:))]
        fn will_launch(&self, _: &NSNotification) {
            let manager = NSAppleEventManager::sharedAppleEventManager();
            for (class, event) in [FILES, LINK] {
                // SAFETY: this method takes the two descriptors of an event, and `self` is never freed.
                unsafe {
                    let _: () = msg_send![
                        &manager,
                        setEventHandler: self,
                        andSelector: sel!(opened:reply:),
                        forEventClass: class,
                        andEventID: event,
                    ];
                }
            }
        }

        #[unsafe(method(opened:reply:))]
        fn opened(&self, event: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            // SAFETY: these methods take a code of four letters, or a place from 1 on, and may give nothing.
            let found: Vec<OsString> = unsafe {
                let object: Option<Retained<NSAppleEventDescriptor>> =
                    msg_send![event, paramDescriptorForKeyword: OBJECT];
                let Some(object) = object else {
                    return;
                };
                let count: isize = msg_send![&object, numberOfItems];
                if count == 0 {
                    text(&object).into_iter().collect()
                } else {
                    let item = |i: isize| -> Option<Retained<NSAppleEventDescriptor>> {
                        msg_send![&object, descriptorAtIndex: i]
                    };
                    (1..=count).filter_map(|i| text(&*item(i)?)).collect()
                }
            };
            let mut opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner);
            opened.extend(found);
            drop(opened);
            if let Some(wake) = WAKE.get() {
                wake();
            }
        }
    }
);

/// The address of a file, or a link.
fn text(item: &NSAppleEventDescriptor) -> Option<OsString> {
    // SAFETY: it takes a code of four letters, and gives nothing for what is not a file.
    let file: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![item, coerceToDescriptorType: FILE_ADDRESS] };
    let bytes = file.map(|file| file.data().to_vec());
    let text = bytes.and_then(|bytes| String::from_utf8(bytes).ok());
    let text = text.or_else(|| Some(item.stringValue()?.to_string()));
    text.map(OsString::from)
}

/// Before the event loop starts.
pub fn listen() {
    // SAFETY: a plain object, that is never freed: the center does not keep it.
    unsafe {
        let opener: Retained<Opener> = msg_send![super(Opener::alloc().set_ivars(())), init];
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            &opener,
            sel!(willLaunch:),
            Some(&NSString::from_str(
                "NSApplicationWillFinishLaunchingNotification",
            )),
            None,
        );
        std::mem::forget(opener);
    }
}

/// Called after each event.
pub fn on_open(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

/// What came since the last call.
pub fn take_opened() -> Vec<OsString> {
    std::mem::take(&mut OPENED.lock().unwrap_or_else(PoisonError::into_inner))
}
