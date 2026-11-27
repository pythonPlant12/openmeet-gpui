//! The local participant's tile: the camera preview.

use gpui_kit::base::transition;
use gpui_kit::base::{StyledExt as _, v_flex};
use gpui_kit::component::avatar::Avatar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::camera::{CameraFeed, CameraState};
use crate::motion;
use crate::theme::ActiveHarbor as _;

use super::participant::LOCAL_ID;
use super::tile::{LoadingRipple, NameTag, TileFrame};

/// This view re-renders on every camera frame, so it is the one view the stage does not cache: a cache entry
/// that misses every frame is pure overhead. Its render is kept small for the same reason.
pub struct LocalTile {
    feed: Entity<CameraFeed>,
    name: SharedString,
    muted: bool,
    _feed_changed: Subscription,
}

impl LocalTile {
    pub fn new(feed: Entity<CameraFeed>, name: SharedString, cx: &mut Context<Self>) -> Self {
        let feed_changed = cx.observe(&feed, |_, _, cx| cx.notify());
        Self {
            feed,
            name,
            muted: false,
            _feed_changed: feed_changed,
        }
    }

    pub fn set_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        if self.muted != muted {
            self.muted = muted;
            cx.notify();
        }
    }
}

impl Render for LocalTile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let harbor = *cx.harbor();
        let feed = self.feed.read(cx);
        let state = feed.state().clone();
        let video = match state {
            CameraState::Live => feed.frame().map(video_element),
            _ => None,
        };
        // `surface()` ignores element opacity, so the picture fades in from under a curtain in the tile color.
        let curtain = transition(
            "camera-curtain",
            if video.is_some() { 0.0_f32 } else { 1.0 },
            motion::fade(),
            window,
            cx,
        );

        TileFrame::new(LOCAL_ID, false)
            .children(video)
            .when(curtain > 0.001, |frame| {
                frame.child(div().absolute().inset_0().bg(harbor.tile).opacity(curtain))
            })
            .when(state != CameraState::Live, |frame| {
                frame.child(
                    v_flex()
                        .absolute()
                        .inset_0()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .px_6()
                        .map(|placeholder| match &state {
                            CameraState::Starting => {
                                placeholder.child(LoadingRipple::new(LOCAL_ID))
                            }
                            _ => placeholder
                                .child(Avatar::new().name(self.name.clone()).size(rems(7.))),
                        })
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_center()
                                .text_color(harbor.muted_foreground)
                                .child(caption(&state)),
                        ),
                )
            })
            .child(NameTag::new(self.name.clone(), self.muted, false))
    }
}

fn caption(state: &CameraState) -> SharedString {
    match state {
        CameraState::Off => "Your camera is off".into(),
        CameraState::Starting => "Starting camera…".into(),
        CameraState::Live => SharedString::default(),
        CameraState::Denied => {
            "Camera access is off. Allow it in System Settings › Privacy & Security › Camera."
                .into()
        }
        CameraState::Failed(reason) => reason.clone(),
    }
}

#[cfg(target_os = "macos")]
fn video_element(frame: &crate::camera::VideoFrame) -> AnyElement {
    surface(frame.pixel_buffer())
        .object_fit(ObjectFit::Cover)
        .size_full()
        .into_any_element()
}

#[cfg(target_os = "ios")]
fn video_element(frame: &crate::camera::VideoFrame) -> AnyElement {
    img(frame.image())
        .object_fit(ObjectFit::Cover)
        .size_full()
        .into_any_element()
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn video_element(_frame: &crate::camera::VideoFrame) -> AnyElement {
    gpui_kit::Empty.into_any_element()
}
