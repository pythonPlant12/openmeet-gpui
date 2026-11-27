//! A remote participant's tile.

use std::time::Duration;

use gpui_kit::base::transition;
use gpui_kit::base::{StyledExt as _, v_flex};
use gpui_kit::component::avatar::Avatar;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::motion;
use crate::theme::ActiveHarbor as _;

use super::participant::Participant;
use crate::camera::CameraFeed;

use super::tile::{LoadingRipple, NameTag, TileFrame, camera_video};

/// How long a simulated participant takes to "connect" before their picture shows.
const CONNECT_DELAY: Duration = Duration::from_millis(1400);

/// A simulated participant's tile. Until signaling lands, a participant whose camera is on shows the local camera,
/// so every tile carries real video. Like the local tile, it re-renders on every camera frame.
pub struct RemoteTile {
    participant: Participant,
    feed: Entity<CameraFeed>,
    connecting: bool,
    _connect: Task<()>,
    _feed_changed: Subscription,
}

impl RemoteTile {
    pub fn new(participant: Participant, feed: Entity<CameraFeed>, cx: &mut Context<Self>) -> Self {
        let connect = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CONNECT_DELAY).await;
            let _ = this.update(cx, |tile, cx| {
                tile.connecting = false;
                cx.notify();
            });
        });
        let feed_changed = cx.observe(&feed, |_, _, cx| cx.notify());
        Self {
            participant,
            feed,
            connecting: true,
            _connect: connect,
            _feed_changed: feed_changed,
        }
    }

    pub fn participant(&self) -> &Participant {
        &self.participant
    }

    pub fn set_speaking(&mut self, speaking: bool, cx: &mut Context<Self>) {
        if self.participant.speaking != speaking {
            self.participant.speaking = speaking;
            cx.notify();
        }
    }

    pub fn toggle_muted(&mut self, cx: &mut Context<Self>) {
        self.participant.muted = !self.participant.muted;
        if self.participant.muted {
            self.participant.speaking = false;
        }
        cx.notify();
    }
}

impl Render for RemoteTile {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let harbor = *cx.harbor();
        let person = &self.participant;
        let video = person
            .camera
            .then(|| self.feed.read(cx).live_frame().map(camera_video))
            .flatten();
        let veil = transition(
            (("tile", person.id), "connecting-veil"),
            if self.connecting { 1.0_f32 } else { 0.0 },
            motion::fade(),
            window,
            cx,
        );

        TileFrame::new(person.id, person.speaking)
            .map(|frame| match video {
                Some(video) => frame.child(video),
                None => frame.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Avatar::new().name(person.name.clone()).size(rems(7.))),
                ),
            })
            .when(veil > 0.001, |frame| {
                frame.child(
                    v_flex()
                        .absolute()
                        .inset_0()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .bg(harbor.tile)
                        .opacity(veil)
                        .child(LoadingRipple::new(person.id))
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .text_color(harbor.muted_foreground)
                                .child("Connecting…"),
                        ),
                )
            })
            .child(NameTag::new(
                person.name.clone(),
                person.muted,
                person.speaking,
            ))
    }
}
