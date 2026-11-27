//! The iOS entry point. The call screen's modules are the desktop crate's own source files, mounted here by path,
//! so both platforms run the same UI; the few platform differences are `cfg(target_os = "ios")` branches in that
//! source.
//!
//! The Swift host in `app/` starts GPUI through gpui-mobile and calls [`gpui_ios_register_app`] first, which tells
//! GPUI what to open.

// Keep gpui-mobile's FFI symbols (`gpui_ios_*`) in the static library.
extern crate gpui_mobile;

#[path = "../../src/assets.rs"]
mod assets;
#[path = "../../src/camera/mod.rs"]
mod camera;
mod incoming_call;
#[path = "../../src/meeting/mod.rs"]
mod meeting;
#[path = "../../src/motion.rs"]
mod motion;
#[path = "../../src/theme.rs"]
mod theme;

use gpui_kit::*;

use std::rc::Rc;

use crate::incoming_call::CallKit;
use crate::meeting::MeetingView;
use crate::meeting::ring::Ringer;

/// Registers the call screen as the root of GPUI's embedded iOS view. Call it on the main thread, before
/// `gpui_ios_run_demo()`.
#[unsafe(no_mangle)]
pub extern "C" fn gpui_ios_register_app() {
    let _ = log::set_logger(&NsLogLogger).map(|()| log::set_max_level(log::LevelFilter::Info));
    std::panic::set_hook(Box::new(|info| {
        nslog(&format!("OpenMeet GPUI panic: {info}"))
    }));

    gpui_mobile::ios::ffi::set_app_callback(Box::new(|cx: &mut App| {
        gpui_kit::init(cx);
        theme::install(cx);
        cx.set_global(Ringer(Rc::new(CallKit::new())));
        let opened = cx.open_window(WindowOptions::default(), |window, cx| {
            let view = cx.new(|cx| MeetingView::new(window, cx));
            cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
        });
        if let Err(error) = opened {
            log::error!("could not open the call screen: {error:#}");
        }
        cx.activate(true);
    }));
}

/// Routes `log` records to NSLog, so they appear in the device console (`xcrun devicectl ... --console`).
struct NsLogLogger;

impl log::Log for NsLogLogger {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        nslog(&format!(
            "[{}] {}: {}",
            record.level(),
            record.target(),
            record.args()
        ));
    }

    fn flush(&self) {}
}

fn nslog(message: &str) {
    use objc2_foundation::NSString;
    unsafe extern "C" {
        fn NSLog(format: &NSString, ...);
    }
    let format = NSString::from_str("%@");
    let message = NSString::from_str(message);
    unsafe { NSLog(&format, &*message) };
}
