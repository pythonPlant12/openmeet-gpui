//! Presentation shared by every participant tile. These are value-like `RenderOnce` pieces: the tile entity that
//! owns the state builds them on each of its renders, and they keep nothing of their own except keyed motion.

use std::f32::consts::PI;

use gpui_kit::assets::IconName;
use gpui_kit::base::transition;
use gpui_kit::base::{StyledExt as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::motion;
use crate::theme::ActiveHarbor as _;

use super::participant::ParticipantId;

/// The tile's corner radius (`rounded-[1.4rem]` in `ParticipantTile.vue`).
const RADIUS_REMS: f32 = 1.4;

/// The rounded tile: surface, speaking border and ring, and a corner mask over its content.
///
/// Its content is clipped to the tile's rectangle, but not to its rounded corners: GPUI's content mask is
/// rectangular, and a camera `surface()` ignores corner radii. So the frame paints the stage color over the four
/// corners, then the border on top.
#[derive(IntoElement)]
pub struct TileFrame {
    id: ParticipantId,
    speaking: bool,
    children: Vec<AnyElement>,
}

impl TileFrame {
    pub fn new(id: ParticipantId, speaking: bool) -> Self {
        Self {
            id,
            speaking,
            children: Vec::new(),
        }
    }
}

impl ParentElement for TileFrame {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for TileFrame {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let harbor = *cx.harbor();
        let speaking = transition(
            (("tile", self.id), "speaking"),
            if self.speaking { 1.0_f32 } else { 0.0 },
            motion::speaking(),
            window,
            cx,
        );
        let radius = rems(RADIUS_REMS);
        // The ring sits outside the border, like CSS `ring-[3px]`: a physical hairline, so it does not zoom.
        let ring = px(3.);

        div()
            .relative()
            .size_full()
            .child(
                div()
                    .absolute()
                    .top(-ring)
                    .left(-ring)
                    .right(-ring)
                    .bottom(-ring)
                    .rounded(radius.to_pixels(window.rem_size()) + ring)
                    .border(ring)
                    .border_color(harbor.speaking_ring.opacity(speaking)),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .overflow_hidden()
                    .rounded(radius)
                    .bg(harbor.tile)
                    .children(self.children),
            )
            .child(corner_mask(harbor.stage))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border_2()
                    .border_color(harbor.speaking.opacity(speaking)),
            )
    }
}

/// Paints `color` over the parts of the four corners that lie outside the tile's rounded outline.
fn corner_mask(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let radius = rems(RADIUS_REMS).to_pixels(window.rem_size());
            let Bounds { origin, size } = bounds;
            let corners = [
                (origin, point(radius, px(0.)), point(px(0.), radius)),
                (
                    point(origin.x + size.width, origin.y),
                    point(px(0.), radius),
                    point(-radius, px(0.)),
                ),
                (
                    point(origin.x + size.width, origin.y + size.height),
                    point(-radius, px(0.)),
                    point(px(0.), -radius),
                ),
                (
                    point(origin.x, origin.y + size.height),
                    point(px(0.), -radius),
                    point(radius, px(0.)),
                ),
            ];
            for (corner, first, second) in corners {
                let mut path = PathBuilder::fill();
                path.move_to(corner);
                path.line_to(corner + first);
                path.arc_to(point(radius, radius), px(0.), false, false, corner + second);
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The name chip in a tile's bottom left corner (`ParticipantNameTag.vue`).
#[derive(IntoElement)]
pub struct NameTag {
    name: SharedString,
    muted: bool,
    speaking: bool,
}

impl NameTag {
    pub fn new(name: SharedString, muted: bool, speaking: bool) -> Self {
        Self {
            name,
            muted,
            speaking,
        }
    }
}

impl RenderOnce for NameTag {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let harbor = cx.harbor();
        h_flex()
            .absolute()
            .left_2()
            .bottom_2()
            .h_7()
            .px_2p5()
            .gap_1p5()
            .max_w(relative(0.8))
            .rounded_full()
            .bg(harbor.scrim)
            .text_color(harbor.scrim_foreground)
            .text_size(rems(0.8125))
            .font_semibold()
            .when(self.muted, |tag| {
                tag.child(
                    crate::assets::icon(IconName::MicOff)
                        .size_4()
                        .flex_shrink_0(),
                )
            })
            .child(div().min_w_0().truncate().child(self.name))
            .when(self.speaking && !self.muted, |tag| {
                tag.child(speaking_pulse(harbor.scrim_foreground))
            })
    }
}

/// The audio-lines icon beating while someone speaks. The scene advances it on the GPU, so no render pass runs
/// while it beats.
#[cfg(not(target_os = "ios"))]
fn speaking_pulse(color: Hsla) -> impl IntoElement {
    crate::assets::svg_asset(&IconName::AudioLines.path())
        .size_4()
        .flex_shrink_0()
        .text_color(color)
        .with_timed_transformation(
            TimedTransformation::new(std::time::Duration::from_millis(1100))
                .from(Transformation::default())
                .to(Transformation::scale(size(1.0, 1.25)).with_alpha(0.6))
                .with_easing(Easing::Heartbeat),
        )
}

/// The mobile renderer has no GPU-timed sprite animation, and a render pass per beat is not worth it for a cue the
/// speaking ring already gives, so the icon stays still.
#[cfg(target_os = "ios")]
fn speaking_pulse(color: Hsla) -> impl IntoElement {
    crate::assets::svg_asset(&IconName::AudioLines.path())
        .size_4()
        .flex_shrink_0()
        .text_color(color)
}

/// Three rings that grow and fade in turn while a participant connects (`LoadingRipple.vue`, size `lg`).
#[derive(IntoElement)]
pub struct LoadingRipple {
    id: ParticipantId,
}

impl LoadingRipple {
    pub fn new(id: ParticipantId) -> Self {
        Self { id }
    }
}

impl RenderOnce for LoadingRipple {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = cx.harbor().ripple;
        let diameter = 3.0;
        let offset = motion::RIPPLE_STAGGER.as_secs_f32() / motion::RIPPLE.as_secs_f32();

        // Each ring changes its size, which is layout, so the GPU-only sprite animation cannot drive it. It is shown
        // only while someone connects, and capped below the display rate.
        div()
            .relative()
            .size(rems(diameter))
            .children((0..3).map(move |ring| {
                div()
                    .absolute()
                    .rounded_full()
                    .border_2()
                    .border_color(color)
                    .with_animation(
                        ("ripple", self.id * 3 + ring),
                        Animation::new(motion::RIPPLE).repeat().with_max_fps(60.),
                        move |circle, progress| {
                            let phase = (progress - ring as f32 * offset).rem_euclid(1.0);
                            let eased = 1.0 - (1.0 - phase).powi(3);
                            let scale = 0.2 + 0.8 * eased;
                            let inset = diameter * (1.0 - scale) / 2.0;
                            circle
                                .left(rems(inset))
                                .top(rems(inset))
                                .size(rems(diameter * scale))
                                .opacity(0.7 * (PI * phase).sin())
                        },
                    )
            }))
    }
}

/// A camera frame filling its tile.
///
/// On macOS every tile that shows the same frame paints the same `CVPixelBuffer`, so more tiles cost no copy. On
/// iOS they share one `RenderImage`, which the atlas uploads once however many tiles draw it.
#[cfg(target_os = "macos")]
pub fn camera_video(frame: &crate::camera::VideoFrame) -> AnyElement {
    surface(frame.pixel_buffer())
        .object_fit(ObjectFit::Cover)
        .size_full()
        .into_any_element()
}

#[cfg(target_os = "ios")]
pub fn camera_video(frame: &crate::camera::VideoFrame) -> AnyElement {
    img(frame.image())
        .object_fit(ObjectFit::Cover)
        .size_full()
        .into_any_element()
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub fn camera_video(_frame: &crate::camera::VideoFrame) -> AnyElement {
    gpui_kit::Empty.into_any_element()
}
