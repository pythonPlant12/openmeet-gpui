//! The local camera as a GPUI model.
//!
//! [`CameraFeed`] owns the capture session and the newest frame. Capture runs on a platform thread that never
//! touches GPUI: it stores the newest frame in a shared slot and wakes the feed through a channel that holds at most
//! one wake-up, so a slow UI drops stale frames instead of queueing them. The feed notifies once per delivered
//! frame. Only views that show video observe it.

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use apple as platform;

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod unsupported;
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
use unsupported as platform;

use std::sync::{Arc, Mutex};

use gpui_kit::*;

pub use platform::VideoFrame;

/// Where the newest frame waits for the UI. The capture thread replaces it; the UI takes it.
pub(crate) type FrameSlot = Arc<Mutex<Option<VideoFrame>>>;

#[derive(Clone, Debug, PartialEq)]
pub enum CameraState {
    Off,
    /// Waiting for permission or for the first frame.
    Starting,
    Live,
    Denied,
    Failed(SharedString),
}

pub struct CameraFeed {
    state: CameraState,
    frame: Option<VideoFrame>,
    /// Bumped on every start and stop, so a permission answer or frame pump from an earlier start is ignored.
    generation: u64,
    capture: Option<platform::Capture>,
    _pump: Option<Task<()>>,
}

impl CameraFeed {
    pub fn new() -> Self {
        Self {
            state: CameraState::Off,
            frame: None,
            generation: 0,
            capture: None,
            _pump: None,
        }
    }

    pub fn state(&self) -> &CameraState {
        &self.state
    }

    /// The newest frame, while the camera is live.
    pub fn live_frame(&self) -> Option<&VideoFrame> {
        match self.state {
            CameraState::Live => self.frame.as_ref(),
            _ => None,
        }
    }

    pub fn is_on(&self) -> bool {
        matches!(self.state, CameraState::Starting | CameraState::Live)
    }

    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.is_on() {
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        self.set_state(CameraState::Starting, cx);

        let access = platform::request_access();
        self._pump = Some(cx.spawn(async move |this, cx| {
            let granted = access.await;
            let _ = this.update(cx, |feed, cx| {
                if feed.generation != generation {
                    return;
                }
                if granted {
                    feed.open(cx);
                } else {
                    feed.set_state(CameraState::Denied, cx);
                }
            });
        }));
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        // Dropping the capture stops the session; dropping the task ends the frame pump.
        self.capture = None;
        self._pump = None;
        if let Some(frame) = self.frame.take() {
            frame.release(cx);
        }
        self.set_state(CameraState::Off, cx);
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        let slot: FrameSlot = Arc::default();
        let (wake, woken) = async_channel::bounded(1);
        match platform::Capture::start(slot.clone(), wake) {
            Ok(capture) => self.capture = Some(capture),
            Err(error) => {
                self.set_state(CameraState::Failed(error.to_string().into()), cx);
                return;
            }
        }

        self._pump = Some(cx.spawn(async move |this, cx| {
            while woken.recv().await.is_ok() {
                let Some(frame) = slot
                    .lock()
                    .expect("the frame slot is never poisoned")
                    .take()
                else {
                    continue;
                };
                if this
                    .update(cx, |feed, cx| {
                        if let Some(shown) = feed.frame.replace(frame) {
                            shown.release(cx);
                        }
                        feed.state = CameraState::Live;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn set_state(&mut self, state: CameraState, cx: &mut Context<Self>) {
        if self.state != state {
            self.state = state;
            cx.notify();
        }
    }
}
