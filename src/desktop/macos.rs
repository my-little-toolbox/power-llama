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
            let files = (FILES, sel!(openedFiles:reply:));
            let link = (LINK, sel!(openedLink:reply:));
            for ((class, event), method) in [files, link] {
                // SAFETY: this method takes the two descriptors of an event, and `self` is never freed.
                unsafe {
                    let _: () = msg_send![
                        &manager,
                        setEventHandler: self,
                        andSelector: method,
                        forEventClass: class,
                        andEventID: event,
                    ];
                }
            }
        }

        #[unsafe(method(openedFiles:reply:))]
        fn opened_files(&self, event: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            let Some(object) = object(event) else {
                return;
            };
            // SAFETY: it takes nothing, and gives a number.
            let count: isize = unsafe { msg_send![&object, numberOfItems] };
            if count == 0 {
                give(file(&object));
                return;
            }
            // SAFETY: it takes a place from 1 on, and may give nothing.
            let item = |i: isize| -> Option<Retained<NSAppleEventDescriptor>> {
                unsafe { msg_send![&object, descriptorAtIndex: i] }
            };
            give((1..=count).filter_map(|i| file(&*item(i)?)));
        }

        /// Never read as a file: any text can be one for the system.
        #[unsafe(method(openedLink:reply:))]
        fn opened_link(&self, event: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            let link = object(event).and_then(|object| object.stringValue());
            give(link.map(|link| link.to_string().into()));
        }
    }
);

fn object(event: &NSAppleEventDescriptor) -> Option<Retained<NSAppleEventDescriptor>> {
    // SAFETY: it takes a code of four letters, and may give nothing.
    unsafe { msg_send![event, paramDescriptorForKeyword: OBJECT] }
}

/// The address of a file.
fn file(item: &NSAppleEventDescriptor) -> Option<OsString> {
    // SAFETY: it takes a code of four letters, and gives nothing for what is not a file.
    let file: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![item, coerceToDescriptorType: FILE_ADDRESS] };
    let address = String::from_utf8(file?.data().to_vec()).ok()?;
    Some(address.into())
}

fn give(found: impl IntoIterator<Item = OsString>) {
    let mut opened = OPENED.lock().unwrap_or_else(PoisonError::into_inner);
    opened.extend(found);
    drop(opened);
    if let Some(wake) = WAKE.get() {
        wake();
    }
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
