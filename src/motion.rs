//! Motion policy shared with the web call screen. The values come from `VideoGrid.vue`, `MeetingPage.vue`,
//! `ParticipantTile.vue`, and `LoadingRipple.vue`, so both clients move the same way.

use std::time::Duration;

use gpui_kit::base::{Easing, Transition};

/// Tiles glide to their new grid cell when someone joins or leaves (`.meeting-grid-tile`).
pub const LAYOUT: Duration = Duration::from_millis(320);
/// Tiles fade in when they first appear (`.meeting-layout-enter-active`).
pub const FADE: Duration = Duration::from_millis(200);
/// The speaking border and ring change color (`transition-[border-color,box-shadow] duration-300`).
pub const SPEAKING: Duration = Duration::from_millis(300);
/// A pressed tile shrinks to 97% and springs back (`scale-[0.97] duration-100` in `ParticipantTile.vue`).
pub const PRESS: Duration = Duration::from_millis(100);
/// The call controls slide towards their edge while they hide (`.meeting-controls-enter-active`).
pub const CONTROLS: Duration = Duration::from_millis(260);
/// The controls slide this far, in rems, while they hide.
pub const CONTROLS_DISTANCE_REMS: f32 = 1.25;
/// One ring of the connecting ripple, and the gap between ring starts (`LoadingRipple.vue`).
pub const RIPPLE: Duration = Duration::from_millis(1600);
pub const RIPPLE_STAGGER: Duration = Duration::from_millis(350);
/// How long the controls stay after the pointer stops moving.
pub const CONTROLS_IDLE: Duration = Duration::from_secs(3);

/// `cubic-bezier(0.22, 1, 0.36, 1)`, the web client's ease-out curve for every layout move.
pub fn ease_out() -> Easing {
    Easing::cubic_bezier(0.22, 1.0, 0.36, 1.0).expect("the curve's control points are within 0..=1")
}

pub fn layout() -> Transition {
    Transition::new(LAYOUT).easing(ease_out())
}

pub fn fade() -> Transition {
    Transition::new(FADE).easing(ease_out())
}

pub fn speaking() -> Transition {
    Transition::new(SPEAKING).easing(ease_out())
}

pub fn press() -> Transition {
    Transition::new(PRESS).easing(ease_out())
}

pub fn controls() -> Transition {
    Transition::new(CONTROLS).easing(ease_out())
}
