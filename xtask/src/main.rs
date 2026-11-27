//! Build tasks for the desktop client. Run them through the aliases in `.cargo/config.toml`:
//!
//! - `cargo verify`: format check, Clippy with warnings as errors, and tests.
//! - `cargo bundle [macos|windows|linux]`: installers for one OS, by default this one.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use anyhow::{Context as _, Result, bail};

const USAGE: &str = "usage: cargo xtask <verify | bundle [macos|windows|linux]>";

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let result = match args.next().as_deref() {
        Some("verify") => verify(),
        Some("bundle") => bundle(args.next().as_deref()),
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
