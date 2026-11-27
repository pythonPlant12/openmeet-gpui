//! Build tasks for the desktop client. Run them through the aliases in `.cargo/config.toml`:
//!
//! - `cargo verify`: format check, Clippy with warnings as errors, and tests.
//! - `cargo bundle [macos|windows|linux]`: installers for one OS, by default this one.
//! - `cargo ios [--debug]`: build the iOS app, then install and launch it on the connected iPhone.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{Context as _, Result, bail};

const USAGE: &str = "usage: cargo xtask <verify | bundle [macos|windows|linux] | ios [--debug]>";

/// The iOS app's bundle identifier, as set in `ios/app/project.yml`.
const IOS_BUNDLE_ID: &str = "eu.openmeets.gpui";

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let result = match args.next().as_deref() {
        Some("verify") => verify(),
        Some("bundle") => bundle(args.next().as_deref()),
        Some("ios") => ios(args.next().as_deref() == Some("--debug")),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn verify() -> Result<()> {
    cargo(&["fmt", "--all", "--check"])?;
    cargo(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ])?;
    cargo(&["test", "--workspace"])
}

fn bundle(requested: Option<&str>) -> Result<()> {
    let host =
        Platform::host().context("installers can only be built on macOS, Windows, or Linux")?;
    let os = requested.map(Platform::parse).transpose()?.unwrap_or(host);
    if os != host {
        bail!(
            "{} installers build on {}. GPUI links against each platform's graphics stack, so there is no \
             cross build: run `cargo bundle` on that OS or in CI.",
            os.name(),
            os.name()
        );
    }

    let root = workspace_root();
    // Arguments after the program name, as the packager's own binary passes them.
    let args: Vec<OsString> = vec![
        "--release".into(),
        "--manifest-path".into(),
        root.join("Cargo.toml").into(),
        "--formats".into(),
        os.formats().into(),
    ];
    // The packager runs `beforePackagingCommand` (the release build) from the current directory.
    env::set_current_dir(&root)?;
    cargo_packager::cli::try_run(args, Some("cargo bundle".into()))?;
    println!(
        "Installers are in {}",
        root.join("target/release").display()
    );
    Ok(())
}

/// Builds the iOS app with Xcode (which builds the Rust library first) and runs it on the connected iPhone.
fn ios(debug: bool) -> Result<()> {
    if !cfg!(target_os = "macos") {
        bail!("the iOS app builds on macOS with Xcode");
    }
    let device = connected_iphone()?;
    let app_dir = workspace_root().join("ios/app");
    let configuration = if debug { "Debug" } else { "Release" };

    run(Command::new("xcodegen")
        .args(["generate", "--spec", "project.yml"])
        .current_dir(&app_dir))
    .context("XcodeGen is required: `brew install xcodegen`")?;

    let mut build = Command::new("xcodebuild");
    build
        .args([
            "-project",
            "OpenMeetGPUI.xcodeproj",
            "-scheme",
            "OpenMeetGPUI",
        ])
        .args(["-configuration", configuration])
        .args(["-destination", &format!("id={}", device.udid)])
        .args([
            "-derivedDataPath",
            "build",
            "-allowProvisioningUpdates",
            "build",
        ])
        .current_dir(&app_dir);
    if let Some(team) = env::var_os("IOS_DEVELOPMENT_TEAM") {
        let mut setting = OsString::from("DEVELOPMENT_TEAM=");
        setting.push(team);
        build.arg(setting);
    }
    run(&mut build)?;

    let app = app_dir.join(format!(
        "build/Build/Products/{configuration}-iphoneos/OpenMeetGPUI.app"
    ));
    run(Command::new("xcrun")
        .args([
            "devicectl",
            "device",
            "install",
            "app",
            "--device",
            &device.identifier,
        ])
        .arg(&app))?;
    run(Command::new("xcrun").args([
        "devicectl",
        "device",
        "process",
        "launch",
        "--terminate-existing",
        "--device",
        &device.identifier,
        IOS_BUNDLE_ID,
    ]))?;
    println!("OpenMeet GPUI is running on {}", device.name);
    Ok(())
}

struct Iphone {
    /// CoreDevice's identifier, which `devicectl` takes.
    identifier: String,
    /// The hardware UDID, which `xcodebuild -destination` takes.
    udid: String,
    name: String,
}

/// The first paired iPhone that CoreDevice knows about.
fn connected_iphone() -> Result<Iphone> {
    let list = env::temp_dir().join("openmeet-gpui-devices.json");
    run(Command::new("xcrun")
        .args(["devicectl", "list", "devices", "--quiet", "--json-output"])
        .arg(&list))?;
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&list)?)?;
    let devices = json["result"]["devices"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    devices
        .iter()
        .find(|device| {
            device["hardwareProperties"]["deviceType"] == "iPhone"
                && device["connectionProperties"]["pairingState"] == "paired"
        })
        .and_then(|device| {
            Some(Iphone {
                identifier: device["identifier"].as_str()?.to_owned(),
                udid: device["hardwareProperties"]["udid"].as_str()?.to_owned(),
                name: device["deviceProperties"]["name"]
                    .as_str()
                    .unwrap_or("the iPhone")
                    .to_owned(),
            })
        })
        .context("no paired iPhone found: connect it, unlock it, and trust this Mac")
}

fn run(command: &mut Command) -> Result<()> {
    let status = command.status().with_context(|| {
        format!(
            "could not start `{}`",
            command.get_program().to_string_lossy()
        )
    })?;
    if !status.success() {
        bail!("`{}` failed", command.get_program().to_string_lossy());
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Platform {
    MacOs,
    Windows,
    Linux,
}

impl Platform {
    fn host() -> Option<Self> {
        if cfg!(target_os = "macos") {
            Some(Self::MacOs)
        } else if cfg!(target_os = "windows") {
            Some(Self::Windows)
        } else if cfg!(target_os = "linux") {
            Some(Self::Linux)
        } else {
            None
        }
    }

    fn parse(name: &str) -> Result<Self> {
        match name {
            "macos" => Ok(Self::MacOs),
            "windows" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            other => bail!("unknown OS `{other}`; expected macos, windows, or linux"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::MacOs => "macOS",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
        }
    }

    /// The installer formats, matching the Tauri app's `build:<os>` scripts where cargo-packager has them.
    fn formats(self) -> &'static str {
        match self {
            Self::MacOs => "app,dmg",
            Self::Windows => "nsis,wix",
            Self::Linux => "deb,appimage",
        }
    }
}

fn cargo(args: &[&str]) -> Result<()> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args(args)
        .current_dir(workspace_root())
        .status()
        .with_context(|| format!("could not start `cargo {}`", args.join(" ")))?;
    if !status.success() {
        bail!("`cargo {}` failed", args.join(" "));
    }
    Ok(())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the workspace")
        .to_path_buf()
}
