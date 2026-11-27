//! The call screen: the stage of participant tiles, the top bar, and the call controls.

mod controls;
mod layout;
mod local;
mod participant;
mod remote;
pub mod ring;
mod tile;

use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::base::{Presence, transition};
use gpui_kit::base::{StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::camera::CameraFeed;
use crate::motion;
use crate::theme::ActiveHarbor as _;

use controls::{CallButton, Tone, tray};
use local::LocalTile;
use participant::{LOCAL_ID, MAX_SIMULATED, ParticipantId};
use remote::RemoteTile;
use ring::{CallOutcome, Ringer};

const ROOM_NAME: &str = "Design sync";
/// Simulated participants who are already in the room when you join, arriving one after another.
const INITIAL_GUESTS: usize = 3;
const GUEST_ARRIVAL: Duration = Duration::from_millis(700);
/// How often the simulated active speaker changes.
const SPEAKER_TURN: Duration = Duration::from_millis(2800);
/// How long "Ring me" waits before the call rings: time to lock the phone and see the call wake it.
const RING_DELAY: Duration = Duration::from_secs(6);

/// The call stage. It owns the roster and the call controls' state.
///
/// Every camera frame dirties this view too, because GPUI redraws a notifying view's ancestors. So this render
/// stays thin: positions and chrome. The tiles all show video and change every frame, so none of them is a cached
/// view; a cache that misses every frame only adds bookkeeping.
pub struct MeetingView {
    feed: Entity<CameraFeed>,
    local: Entity<LocalTile>,
    remotes: Vec<Entity<RemoteTile>>,
    joined: usize,
    mic_muted: bool,
    /// The person on stage in the speaker layout; `None` shows the grid. Pressing a tile pins it, pressing the
    /// pinned tile returns to the grid, as on the web (`layoutAfterTileClick`).
    pinned: Option<ParticipantId>,
    /// The tile under a pointer press, which shrinks slightly so the press visibly lands.
    pressed: Option<ParticipantId>,
    started_at: Instant,
    controls_visible: bool,
    last_activity: Instant,
    hide_scheduled: bool,
    /// An incoming call is scheduled or ringing through the system call screen.
    ringing: bool,
    _ring: Option<Task<()>>,
    _hide_controls: Option<Task<()>>,
    _simulation: Vec<Task<()>>,
}

impl MeetingView {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let feed = cx.new(|_| CameraFeed::new());
        feed.update(cx, |feed, cx| feed.start(cx));
        let local = cx.new(|cx| LocalTile::new(feed.clone(), "You".into(), cx));

        let mut view = Self {
            feed,
            local,
            remotes: Vec::new(),
            joined: 0,
            mic_muted: false,
            pinned: None,
            pressed: None,
            started_at: Instant::now(),
            controls_visible: true,
            last_activity: Instant::now(),
            hide_scheduled: false,
            ringing: false,
            _ring: None,
            _hide_controls: None,
            _simulation: Vec::new(),
        };
        view._simulation = vec![
            view.spawn_arrivals(cx),
            view.spawn_speaker_turns(cx),
            view.spawn_clock(cx),
        ];
        // Touch has no hover to bring hidden controls back, so they stay on phones.
        if !gpui_kit::is_mobile() {
            view.schedule_hide(cx);
        }
        view
    }

    /// Asks the system call screen to ring for the next guest. Answering it brings that guest into the call.
    fn ring_me(&mut self, cx: &mut Context<Self>) {
        let Some(Ringer(ringer)) = cx.try_global::<Ringer>().cloned() else {
            return;
        };
        if self.ringing || self.joined >= MAX_SIMULATED {
            return;
        }
        self.ringing = true;
        cx.notify();

        let outcome = ringer.ring(participant::simulated(self.joined).name, RING_DELAY);
        self._ring = Some(cx.spawn(async move |this, cx| {
            let outcome = outcome.recv().await.unwrap_or(CallOutcome::Failed);
            let _ = this.update(cx, |view, cx| {
                view.ringing = false;
                if outcome == CallOutcome::Answered {
                    view.add_guest(cx);
                }
                cx.notify();
            });
        }));
    }

    fn add_guest(&mut self, cx: &mut Context<Self>) {
        if self.joined >= MAX_SIMULATED {
            return;
        }
        let person = participant::simulated(self.joined);
        self.joined += 1;
        let feed = self.feed.clone();
        self.remotes
            .push(cx.new(|cx| RemoteTile::new(person, feed, cx)));
        cx.notify();
    }

    fn toggle_pin(&mut self, id: ParticipantId, cx: &mut Context<Self>) {
        self.pinned = if self.pinned == Some(id) {
            None
        } else {
            Some(id)
        };
        cx.notify();
    }

    fn set_pressed(&mut self, pressed: Option<ParticipantId>, cx: &mut Context<Self>) {
        if self.pressed != pressed {
            self.pressed = pressed;
            cx.notify();
        }
    }

    fn toggle_mic(&mut self, cx: &mut Context<Self>) {
        self.mic_muted = !self.mic_muted;
        let muted = self.mic_muted;
        self.local.update(cx, |tile, cx| tile.set_muted(muted, cx));
        cx.notify();
    }

    fn toggle_camera(&mut self, cx: &mut Context<Self>) {
        self.feed.update(cx, |feed, cx| {
            if feed.is_on() {
                feed.stop(cx);
            } else {
                feed.start(cx);
            }
        });
        cx.notify();
    }

    /// Shows the controls after pointer movement, and hides them again after a quiet spell, like the web call's
    /// full screen mode. One task sleeps until the deadline and re-arms itself if the pointer moved meanwhile.
    fn note_activity(&mut self, cx: &mut Context<Self>) {
        self.last_activity = Instant::now();
        if !self.controls_visible {
            self.controls_visible = true;
            cx.notify();
        }
        if !self.hide_scheduled && !gpui_kit::is_mobile() {
            self.schedule_hide(cx);
        }
    }

    fn schedule_hide(&mut self, cx: &mut Context<Self>) {
        self.hide_scheduled = true;
        self._hide_controls = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(wait) = this.read_with(cx, |view, _| {
                    motion::CONTROLS_IDLE.saturating_sub(view.last_activity.elapsed())
                }) else {
                    return;
                };
                if wait.is_zero() {
                    let _ = this.update(cx, |view, cx| {
                        view.hide_scheduled = false;
                        view.controls_visible = false;
                        cx.notify();
                    });
                    return;
                }
                cx.background_executor().timer(wait).await;
            }
        }));
    }

    fn spawn_arrivals(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            for _ in 0..INITIAL_GUESTS {
                cx.background_executor().timer(GUEST_ARRIVAL).await;
                if this.update(cx, |view, cx| view.add_guest(cx)).is_err() {
                    return;
                }
            }
        })
    }

    /// Hands the floor to the next unmuted guest in turn. Every fourth turn someone also toggles their mic, so
    /// muted name tags come and go.
    fn spawn_speaker_turns(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut turn = 0_usize;
            loop {
                cx.background_executor().timer(SPEAKER_TURN).await;
                turn += 1;
                let result = this.update(cx, |view, cx| {
                    let count = view.remotes.len();
                    if count == 0 {
                        return;
                    }
                    if turn.is_multiple_of(4) {
                        view.remotes[turn / 4 % count].update(cx, |tile, cx| tile.toggle_muted(cx));
                    }
                    let speaker = (0..count)
                        .map(|step| (turn + step) % count)
                        .find(|&ix| !view.remotes[ix].read(cx).participant().muted);
                    for (ix, tile) in view.remotes.iter().enumerate() {
                        tile.update(cx, |tile, cx| tile.set_speaking(Some(ix) == speaker, cx));
                    }
                });
                if result.is_err() {
                    return;
                }
            }
        })
    }

    fn spawn_clock(&self, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        })
    }

    fn render_stage(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let viewport = window.viewport_size();
        // The stage keeps room for the top bar and the controls even while they are hidden, so tiles never reflow
        // when the controls come and go.
        let area = Bounds::from_corners(
            point(rem * 1.25, rem * 5.0),
            point(viewport.width - rem * 1.25, viewport.height - rem * 6.5),
        );

        let mut tiles: Vec<(ParticipantId, AnyElement)> =
            vec![(LOCAL_ID, self.local.clone().into_any_element())];
        tiles.extend(self.remotes.iter().map(|tile| {
            let id = tile.read(cx).participant().id;
            (id, tile.clone().into_any_element())
        }));
        let gap = rem * 0.75;
        let main_ix = self
            .pinned
            .and_then(|pinned| tiles.iter().position(|(id, _)| *id == pinned));
        let cells = match main_ix {
            Some(main_ix) => layout::speaker(area, tiles.len(), main_ix, gap, rem * 7.5),
            // A tall stage, such as a phone held upright, fills its cells instead of keeping 16:9 tiles.
            None if area.size.height > area.size.width => layout::portrait(area, tiles.len(), gap),
            None => layout::grid(area, tiles.len(), gap),
        };

        let mut stage = div().absolute().inset_0();
        for ((id, tile), cell) in tiles.into_iter().zip(cells) {
            // Tiles glide to their new cell when the grid changes, and fade and grow in when they first appear.
            let bounds = transition((("tile", id), "bounds"), cell, motion::layout(), window, cx);
            let entering = Presence::new((("tile", id), "presence"), true)
                .transition(motion::fade())
                .sample(window, cx)
                .progress;
            let press = transition(
                (("tile", id), "press"),
                if self.pressed == Some(id) {
                    1.0_f32
                } else {
                    0.0
                },
                motion::press(),
                window,
                cx,
            );
            let scale = (0.94 + 0.06 * entering) * (1.0 - 0.03 * press);
            let bounds = scale_about_center(bounds, scale);
            stage = stage.child(
                div()
                    .id(("tile-press", id))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| this.set_pressed(Some(id), cx)),
                    )
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.set_pressed(None, cx)),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.set_pressed(None, cx)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_pin(id, cx)))
                    .absolute()
                    .left(bounds.origin.x)
                    .top(bounds.origin.y)
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .opacity(entering)
                    .child(tile),
            );
        }
        stage
    }

    fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let harbor = *cx.harbor();
        let chip = || {
            h_flex()
                .h_12()
                .px_4()
                .gap_2()
                .rounded(rems(1.2))
                .bg(harbor.control)
                .text_color(harbor.control_foreground)
                .text_sm()
                .font_semibold()
        };
        let people = self.remotes.len() + 1;

        h_flex()
            .id("top-bar")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(rems(5.0))
            // Leave room for the window's traffic lights.
            .pl(if gpui_kit::is_mobile() {
                rems(1.25)
            } else {
                rems(5.5)
            })
            .pr_5()
            .justify_between()
            .window_control_area(WindowControlArea::Drag)
            .child(
                h_flex().gap_2().child(chip().child(ROOM_NAME)).child(
                    chip()
                        .text_color(harbor.muted_foreground)
                        .child(elapsed(self.started_at.elapsed())),
                ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .when(cx.has_global::<Ringer>(), |row| {
                        row.child(
                            CallButton::new(
                                "ring-me",
                                IconName::PhoneIncoming,
                                if self.ringing {
                                    "Lock your phone"
                                } else {
                                    "Ring me"
                                },
                            )
                            .labeled()
                            .disabled(self.ringing)
                            .on_click(cx.listener(|this, _, _, cx| this.ring_me(cx))),
                        )
                    })
                    .child(
                        chip()
                            .child(crate::assets::icon(IconName::Users).size_4())
                            .child(people.to_string()),
                    ),
            )
    }

    /// `None` once the controls have finished hiding. The bar is returned without a wrapper because an absolutely
    /// positioned element is placed against its direct parent, and the bar must be placed against the stage.
    fn render_controls(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let shown = Presence::new("call-controls", self.controls_visible)
            .transition(motion::controls())
            .sample(window, cx);
        let camera_on = self.feed.read(cx).is_on();
        let fullscreen = window.is_fullscreen();
        let can_invite = self.joined < MAX_SIMULATED;
        let slide = rems(motion::CONTROLS_DISTANCE_REMS * (1.0 - shown.progress));

        shown.should_render().then(|| {
            h_flex()
                .absolute()
                .left_0()
                .right_0()
                .bottom(rems(1.25) - slide)
                .h(rems(4.0))
                .px_6()
                .justify_center()
                .gap_3()
                .opacity(shown.progress)
                .child(
                    tray(cx)
                        .child(
                            CallButton::new(
                                "toggle-mic",
                                if self.mic_muted {
                                    IconName::MicOff
                                } else {
                                    IconName::Mic
                                },
                                if self.mic_muted { "Unmute" } else { "Mute" },
                            )
                            .tone(if self.mic_muted {
                                Tone::Off
                            } else {
                                Tone::Control
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_mic(cx))),
                        )
                        .child(
                            CallButton::new(
                                "toggle-camera",
                                if camera_on {
                                    IconName::Video
                                } else {
                                    IconName::VideoOff
                                },
                                if camera_on {
                                    "Turn camera off"
                                } else {
                                    "Turn camera on"
                                },
                            )
                            .tone(if camera_on { Tone::Control } else { Tone::Off })
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_camera(cx))),
                        ),
                )
                .child(
                    CallButton::new("leave", IconName::PhoneOff, "Leave call")
                        .tone(Tone::Leave)
                        .on_click(|_, _, cx| cx.quit()),
                )
                .child(div().absolute().left_6().when(can_invite, |slot| {
                    slot.child(
                        tray(cx).child(
                            CallButton::new("invite", IconName::UserRoundPlus, "Add a participant")
                                .on_click(cx.listener(|this, _, _, cx| this.add_guest(cx))),
                        ),
                    )
                }))
                // A phone app is always full screen.
                .when(!gpui_kit::is_mobile(), |bar| {
                    bar.child(
                        div().absolute().right_6().child(
                            tray(cx).child(
                                CallButton::new(
                                    "fullscreen",
                                    if fullscreen {
                                        IconName::Minimize
                                    } else {
                                        IconName::Maximize
                                    },
                                    if fullscreen {
                                        "Exit full screen"
                                    } else {
                                        "Full screen"
                                    },
                                )
                                .on_click(|_, window, _| window.toggle_fullscreen()),
                            ),
                        ),
                    )
                })
        })
    }
}

impl Render for MeetingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("meeting")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(cx.harbor().stage)
            .on_mouse_move(cx.listener(|this, _, _, cx| this.note_activity(cx)))
            .child(self.render_stage(window, cx))
            .child(self.render_top_bar(cx))
            .children(self.render_controls(window, cx))
    }
}

fn scale_about_center(bounds: Bounds<Pixels>, scale: f32) -> Bounds<Pixels> {
    let scaled = size(bounds.size.width * scale, bounds.size.height * scale);
    Bounds::new(
        point(
            bounds.origin.x + (bounds.size.width - scaled.width) / 2.,
            bounds.origin.y + (bounds.size.height - scaled.height) / 2.,
        ),
        scaled,
    )
}

/// The call's running time as `m:ss`, or `h:mm:ss` from the first hour.
fn elapsed(duration: Duration) -> SharedString {
    let seconds = duration.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}").into()
    } else {
        format!("{minutes}:{seconds:02}").into()
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that glob brings in GPUI's `test` attribute, which shadows the built-in one.
    use super::{elapsed, scale_about_center};
    use gpui_kit::{Bounds, point, px, size};
    use std::time::Duration;

    #[test]
    fn elapsed_time_reads_like_a_call_clock() {
        assert_eq!(elapsed(Duration::from_secs(0)), "0:00");
        assert_eq!(elapsed(Duration::from_secs(75)), "1:15");
        assert_eq!(elapsed(Duration::from_secs(3600 + 62)), "1:01:02");
    }

    #[test]
    fn scaling_keeps_the_center() {
        let bounds = Bounds::new(point(px(10.), px(20.)), size(px(100.), px(50.)));
        let scaled = scale_about_center(bounds, 0.5);
        assert_eq!(scaled.center(), bounds.center());
        assert_eq!(scaled.size, size(px(50.), px(25.)));
    }
}
