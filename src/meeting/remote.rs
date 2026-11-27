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
use super::tile::{Aurora, LoadingRipple, NameTag, TileFrame};

/// How long a simulated participant takes to "connect" before their picture shows.
const CONNECT_DELAY: Duration = Duration::from_millis(1400);

/// A retained view, so the call stage can render it through `cached()`: while the local camera redraws the stage
/// every frame, this tile replays its last paint unless its own state changed.
pub struct RemoteTile {
    participant: Participant,
    connecting: bool,
    _connect: Task<()>,
}

impl RemoteTile {
    pub fn new(participant: Participant, cx: &mut Context<Self>) -> Self {
        let connect = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CONNECT_DELAY).await;
            let _ = this.update(cx, |tile, cx| {
                tile.connecting = false;
                cx.notify();
            });
        });
        Self {
            participant,
            connecting: true,
            _connect: connect,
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
        let veil = transition(
            (("tile", person.id), "connecting-veil"),
            if self.connecting { 1.0_f32 } else { 0.0 },
            motion::fade(),
            window,
            cx,
        );

        TileFrame::new(person.id, person.speaking)
            .map(|frame| {
                if person.camera {
                    frame.child(Aurora::new(person.id))
                } else {
                    frame.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Avatar::new().name(person.name.clone()).size(rems(7.))),
                    )
                }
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
