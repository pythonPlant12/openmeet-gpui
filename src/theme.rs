//! The Harbor design system for the call screen.
//!
//! This is the only module that may name raw colors. The values mirror the dark call palette in
//! `openmeet-client/src/assets/index.css` (`.call-screen-dark`), so the native and web call screens match.
//! Everything else reads them through [`HarborTheme`] or GPUI Kit's `cx.theme()`.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;

/// Meeting roles that GPUI Kit's theme has no slot for.
#[derive(Clone, Copy)]
pub struct HarborTheme {
    /// The stage behind the tiles (`--harbor-app` on the call screen).
    pub stage: Hsla,
    /// A tile while it has no video (`bg-[#161C1E]`).
    pub tile: Hsla,
    /// The speaking border, and its ring at 25% alpha (`--harbor-accent` on the call screen).
    pub speaking: Hsla,
    pub speaking_ring: Hsla,
    /// The dark chip under a name over video (`.meeting-glass-bubble`).
    pub scrim: Hsla,
    pub scrim_foreground: Hsla,
    /// Call control trays and chips (`.call-tray`, `.call-chip`).
    pub tray: Hsla,
    pub tray_border: Hsla,
    pub control: Hsla,
    pub control_hover: Hsla,
    pub control_foreground: Hsla,
    /// A muted microphone or camera: red icon on a red-tinted fill (`.call-media[data-off]`).
    pub control_off: Hsla,
    pub control_off_hover: Hsla,
    pub control_off_foreground: Hsla,
    /// The leave button (`.call-button-leave`).
    pub leave: Hsla,
    pub leave_hover: Hsla,
    pub leave_foreground: Hsla,
    pub muted_foreground: Hsla,
    /// The stand-in "video" of a simulated participant: the live-call gradient stops (`--harbor-live-call-*`).
    pub aurora: [Hsla; 3],
    /// The accent used by the connecting ripple (`text-harbor-accent`).
    pub ripple: Hsla,
}

impl Global for HarborTheme {}

impl HarborTheme {
    fn dark() -> Self {
        Self {
            stage: rgb(0x111416).into(),
            tile: rgb(0x161c1e).into(),
            speaking: rgb(0xd1d7db).into(),
            speaking_ring: rgba(0xd1d7db40).into(),
            scrim: rgba(0x111b219e).into(),
            scrim_foreground: rgb(0xffffff).into(),
            tray: rgb(0x1e2124).into(),
            tray_border: rgb(0x34393d).into(),
            control: rgb(0x30363a).into(),
            control_hover: rgb(0x3a4145).into(),
            control_foreground: rgb(0xe9edef).into(),
            control_off: rgb(0x40221d).into(),
            control_off_hover: rgb(0x4d2922).into(),
            control_off_foreground: rgb(0xd9897b).into(),
            leave: rgb(0xc4513d).into(),
            leave_hover: rgb(0xa94332).into(),
            leave_foreground: rgb(0xffffff).into(),
            muted_foreground: rgb(0x96a3ab).into(),
            aurora: [
                rgb(0x7c3aed).into(),
                rgb(0xe0335b).into(),
                rgb(0xf5b82e).into(),
            ],
            ripple: rgb(0xd1d7db).into(),
        }
    }
}

/// Installs the call palette into GPUI Kit's theme and registers [`HarborTheme`]. Call once, after
/// `gpui_kit::init`.
pub fn install(cx: &mut App) {
    let harbor = HarborTheme::dark();
    cx.set_global(harbor);

    // The mode switch loads the registered dark theme, so the palette goes in a second update; in the same
    // closure the load would replace it.
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.colors.background = harbor.stage;
        theme.colors.foreground = harbor.control_foreground;
        theme.colors.border = harbor.tray_border;
        theme.colors.muted_foreground = harbor.muted_foreground;
        theme.colors.popover = harbor.tray;
        theme.colors.popover_foreground = harbor.control_foreground;
        theme.colors.ring = harbor.speaking;
    });
}

/// Read access for views: `cx.harbor().tile`.
pub trait ActiveHarbor {
    fn harbor(&self) -> &HarborTheme;
}

impl ActiveHarbor for App {
    fn harbor(&self) -> &HarborTheme {
        self.global::<HarborTheme>()
    }
}
