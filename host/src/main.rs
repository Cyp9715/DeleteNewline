#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod editor_process;
#[cfg(windows)]
mod latest;
#[cfg(windows)]
mod menu_mask;
#[cfg(windows)]
mod os;
#[cfg(windows)]
mod skills;
#[cfg(windows)]
mod toast;
#[cfg(windows)]
mod window;

use anyhow::{Context, Result, ensure};
use delete_newline_core::{agent, mcp};
#[cfg(windows)]
use delete_newline_core::{data, editor, engine, keys, messages};
use std::{env, path::PathBuf, process::ExitCode};
#[cfg(windows)]
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

#[cfg(not(windows))]
mod os {
    use super::*;

    pub fn directory() -> Result<PathBuf> {
        let base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
            .context("Pass --data-dir or set HOME")?;
        Ok(base.join("delete-newline"))
    }

    pub fn packaged() -> bool {
        false
    }
}

fn start() -> Result<i32> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.iter().any(|a| a == "--version") {
        println!("Delete Newline {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    #[cfg(windows)]
    if args.iter().any(|a| a == "--install-skill") {
        skills::install()?;
        return Ok(0);
    }
    #[cfg(windows)]
    if args.iter().any(|a| a == "--init-settings") {
        let created = data::Settings::install_starter(&os::directory()?.join("Settings.json"))?;
        if created && args.iter().any(|a| a == "--enable-startup") && !os::packaged() {
            os::register_msi_startup()?;
        }
        return Ok(0);
    }
    #[cfg(windows)]
    if args.iter().any(|a| a == "--remove-login-entry") {
        os::set_startup(false)?;
        return Ok(0);
    }
    let list = args.iter().any(|a| a == "--profiles");
    let transform = args.iter().any(|a| a == "--transform");
    let stdio = args.iter().any(|a| a == "--mcp-stdio");
    let override_dir = args
        .iter()
        .position(|a| a == "--data-dir")
        .filter(|_| !os::packaged());
    let dir = if let Some(i) = override_dir {
        ensure!(
            list || transform || stdio,
            "--data-dir requires --profiles, --transform or --mcp-stdio"
        );
        let p = PathBuf::from(args.get(i + 1).context("Missing --data-dir value")?);
        ensure!(!p.as_os_str().is_empty(), "Missing --data-dir value");
        std::path::absolute(p)?
    } else {
        os::directory()?
    };
    if stdio {
        mcp::stdio(dir.join("Settings.json"))?;
        return Ok(0);
    }
    if list || transform {
        return Ok(agent::run(&dir.join("Settings.json"), list));
    }
    #[cfg(windows)]
    {
        let show = args.iter().any(|a| a == "--show") && !args.iter().any(|a| a == "--startup");
        desktop::run(&dir, show)?;
        Ok(0)
    }
    #[cfg(not(windows))]
    anyhow::bail!("Choose --profiles, --transform or --mcp-stdio. The desktop requires Windows.")
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    match start() {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

// A startup failure can occur before a Host exists. Read only the notification
// preferences on this path, without initializing or repairing the settings file.
#[cfg(windows)]
fn startup_preferences() -> (bool, data::NotificationMode) {
    #[derive(Default, serde::Deserialize)]
    #[serde(default, rename_all = "PascalCase")]
    struct Preferences {
        localization: Option<String>,
        notification: Option<bool>,
        notification_sound: bool,
    }
    let saved = os::directory()
        .ok()
        .and_then(|dir| std::fs::read(dir.join("Settings.json")).ok())
        .and_then(|raw| {
            serde_json::from_slice::<Preferences>(
                raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw),
            )
            .ok()
        })
        .unwrap_or_default();
    let ko = match saved.localization.as_deref() {
        Some("ko-KR") => true,
        Some("en-US") => false,
        _ => os::language() == "ko-KR",
    };
    (
        ko,
        data::NotificationMode::from_flags(
            saved.notification.unwrap_or(true),
            saved.notification_sound,
        ),
    )
}

#[cfg(windows)]
fn main() -> ExitCode {
    let gui = env::args_os()
        .skip(1)
        .all(|a| a == "--show" || a == "--startup");
    unsafe {
        let runtime = RoInitialize(RO_INIT_MULTITHREADED);
        let code = match start() {
            Ok(code) => ExitCode::from(code as u8),
            Err(error) => {
                if gui {
                    let (ko, mode) = startup_preferences();
                    let message = messages::display(&error, ko, messages::STARTUP);
                    // No tray window exists yet. Submit before leaving the COM apartment.
                    let _ = toast::Notice::App(&message).show(mode);
                } else {
                    eprintln!("{error:#}")
                }
                ExitCode::FAILURE
            }
        };
        if runtime.is_ok() {
            RoUninitialize()
        }
        code
    }
}
