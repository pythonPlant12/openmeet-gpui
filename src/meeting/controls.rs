//! The call control button (`.call-button` in the web client), built on GPUI Kit's `Button` so it keeps the
//! component's focus, keyboard, tooltip, and accessibility behavior.

use gpui_kit::assets::IconName;
use gpui_kit::base::h_flex;
use gpui_kit::component::button::{
    Button, ButtonCustomVariant, ButtonRounded, ButtonVariants as _,
};
use gpui_kit::component::{Disableable as _, Sizable as _, Size};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::ActiveHarbor as _;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// A microphone or camera that is on, and other controls: grey fill.
    Control,
    /// A muted microphone or a camera that is off: red icon on a red-tinted fill.
    Off,
    /// Leave the call: solid red, a little wider.
    Leave,
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct CallButton {
    id: ElementId,
    icon: IconName,
    label: SharedString,
    tone: Tone,
    labeled: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl CallButton {
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            tone: Tone::Control,
            labeled: false,
            disabled: false,
            on_click: None,
        }
    }

    /// Shows the label next to the icon, for a command a touch screen cannot explain with a tooltip.
    pub fn labeled(mut self) -> Self {
        self.labeled = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for CallButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let harbor = *cx.harbor();
        let (fill, hover, foreground) = match self.tone {
            Tone::Control => (
                harbor.control,
                harbor.control_hover,
                harbor.control_foreground,
            ),
            Tone::Off => (
                harbor.control_off,
                harbor.control_off_hover,
                harbor.control_off_foreground,
            ),
            Tone::Leave => (harbor.leave, harbor.leave_hover, harbor.leave_foreground),
        };
        let variant = ButtonCustomVariant::new(cx)
            .color(fill)
            .hover(hover)
            .active(hover)
            .foreground(foreground)
            .shadow(false);
        // `Button` sizes its icon from its own size, so the icon size comes from there and the box from the
        // instance style, which the component applies last. Both follow the rem size, like `--meeting-control-*`.
        let rem = window.rem_size();

        Button::new(self.id)
            .icon(crate::assets::icon(self.icon))
            .with_size(Size::Size(rem * if self.labeled { 1.4 } else { 1.75 }))
            .custom(variant)
            .rounded(ButtonRounded::Size(rem * 1.2))
            .disabled(self.disabled)
            .accessibility_label(self.label.clone())
            // A custom variant rests at a 20% tint of its color; call controls are solid like the web ones. The
            // instance fill sets the resting color, and the variant's hover and active states still apply on top.
            .bg(fill)
            .map(|button| {
                if self.labeled {
                    button.label(self.label).h_12().px_4().gap_2()
                } else {
                    button.tooltip(self.label).size_12()
                }
            })
            .when(self.tone == Tone::Leave, |button| {
                button.w(rems(3.75)).h(rems(3.625))
            })
            .when(self.tone == Tone::Off, |button| {
                button.border_1().border_color(foreground.opacity(0.3))
            })
            .when_some(self.on_click, |button, handler| button.on_click(handler))
    }
}

/// A pill holding related controls (`.call-tray`).
pub fn tray(cx: &App) -> Div {
    let harbor = cx.harbor();
    h_flex()
        .gap_1()
        .p_1()
        .rounded(rems(1.45))
        .border_1()
        .border_color(harbor.tray_border)
        .bg(harbor.tray)
        .shadow_lg()
}
