//! The app's asset source: GPUI Kit's component icons, the extra Lucide icons the call screen uses, and the
//! app's own images. Only the listed icons are embedded, not the whole catalog.

use std::borrow::Cow;

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{AssetSource, Result, SharedString, Svg, svg};

gpui_kit::assets::icon_assets!(
    MeetingIcons,
    [
        AudioLines,
        Maximize,
        Mic,
        MicOff,
        Minimize,
        PhoneOff,
        UserRoundPlus,
        Users,
        Video,
        VideoOff
    ]
);

/// A soft round glow. Simulated participants paint it as their stand-in video.
pub const ORB: &str = "openmeet/orb.svg";

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == ORB {
            return Ok(Some(Cow::Borrowed(include_bytes!("../assets/orb.svg"))));
        }
        if let Some(bytes) = MeetingIcons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(MeetingIcons.list(path)?);
        if ORB.starts_with(path) {
            paths.push(ORB.into());
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// A named icon for GPUI Kit components.
pub fn icon(name: IconName) -> Icon {
    #[cfg(not(target_os = "ios"))]
    {
        Icon::new(name)
    }
    // The mobile platform starts GPUI without an asset source the app can set, so the icon carries its SVG.
    #[cfg(target_os = "ios")]
    {
        let bytes = bytes(&name.path());
        Icon::new(name).data(&bytes)
    }
}

/// A single-color SVG by asset path, such as an icon's `IconName::path()` or [`ORB`].
pub fn svg_asset(path: &str) -> Svg {
    #[cfg(not(target_os = "ios"))]
    {
        svg().path(SharedString::from(path.to_owned()))
    }
    #[cfg(target_os = "ios")]
    {
        svg().data(&bytes(path))
    }
}

#[cfg(target_os = "ios")]
fn bytes(path: &str) -> Cow<'static, [u8]> {
    AppAssets.load(path).ok().flatten().unwrap_or_default()
}
