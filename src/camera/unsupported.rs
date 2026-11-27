//! Platforms without a capture backend yet. The call screen still runs and shows the camera as unavailable.

use std::future::{Future, ready};

use super::FrameSlot;

#[derive(Clone)]
pub struct VideoFrame;

impl VideoFrame {
    pub fn release(self, _cx: &mut gpui_kit::App) {}
}

pub fn request_access() -> impl Future<Output = bool> {
    ready(true)
}

pub struct Capture;

impl Capture {
    pub fn start(_slot: FrameSlot, _wake: async_channel::Sender<()>) -> anyhow::Result<Self> {
        Err(anyhow::anyhow!(
            "Camera capture is available on macOS only for now"
        ))
    }
}
