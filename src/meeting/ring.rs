//! Ringing the person for an incoming call through the operating system's own call screen, which reaches them
//! while the app is in the background or the phone is locked.
//!
//! The call screen depends only on this seam. A platform that has a system call screen (iOS: CallKit) installs a
//! [`Ringer`] global at startup; without one, the call screen offers no ringing.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{Global, SharedString};

/// What the person did with a call announced through [`IncomingCalls::ring`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallOutcome {
    Answered,
    #[cfg_attr(
        not(target_os = "ios"),
        expect(
            dead_code,
            reason = "only a platform ringer reports it, and desktop has none yet"
        )
    )]
    Declined,
    /// The system refused to show the call, for example while Do Not Disturb blocks it.
    Failed,
}

/// A platform's system call screen.
pub trait IncomingCalls {
    /// Announces an incoming video call from `caller` after `delay`, and reports what the person did with it.
    ///
    /// The delay leaves time to lock the phone: the platform keeps the app running in the background until the
    /// call rings.
    fn ring(&self, caller: SharedString, delay: Duration) -> async_channel::Receiver<CallOutcome>;
}

#[derive(Clone)]
pub struct Ringer(pub Rc<dyn IncomingCalls>);

impl Global for Ringer {}
