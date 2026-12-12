#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
#[path = "../../src/countdown.rs"]
mod countdown;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod editor_process;
#[cfg(windows)]
#[path = "../../src/fluent.rs"]
pub mod fluent;
#[cfg(windows)]
mod latest;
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
use windows_sys::Win32::System::Com::*;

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
    if args.iter().any(|a| a == "--remove-login-entry") {
        os::set_startup(false)?;
        return Ok(0);
    }
    let isolated = args
        .iter()
        .position(|a| a == "--data-dir")
        .filter(|_| !os::packaged());
    let dir = if let Some(i) = isolated {
        let p = PathBuf::from(args.get(i + 1).context("Missing --data-dir value")?);
        ensure!(!p.as_os_str().is_empty(), "Missing --data-dir value");
        std::path::absolute(p)?
    } else {
        os::directory()?
    };
    if args.iter().any(|a| a == "--mcp-stdio") {
        mcp::stdio(dir.join("Settings.json"))?;
        return Ok(0);
    }
    let list = args.iter().any(|a| a == "--profiles");
    if list || args.iter().any(|a| a == "--transform") {
        return Ok(agent::run(&dir.join("Settings.json"), list));
    }
    #[cfg(windows)]
    {
        let show = args.iter().any(|a| a == "--show") && !args.iter().any(|a| a == "--startup");
        desktop::run(&dir, isolated.is_some(), show)?;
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

// A startup failure can occur before a Host exists. Read only the locale
// on this error path, without initializing or repairing the settings file.
#[cfg(windows)]
fn startup_is_korean() -> bool {
    #[derive(serde::Deserialize)]
    struct Language {
        #[serde(rename = "Localization")]
        tag: String,
    }
    let saved = os::directory()
        .ok()
        .and_then(|dir| std::fs::read(dir.join("Settings.json")).ok())
        .and_then(|raw| {
            serde_json::from_slice::<Language>(raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw))
                .ok()
        });
    match saved.as_ref().map(|lang| lang.tag.as_str()) {
        Some("ko-KR") => true,
        Some("en-US") => false,
        _ => os::language() == "ko-KR",
    }
}

#[cfg(windows)]
fn main() -> ExitCode {
    let gui = env::args_os()
        .skip(1)
        .all(|a| a == "--show" || a == "--startup");
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32);
        let result = start();
        if com >= 0 {
            CoUninitialize()
        }
        match result {
            Ok(code) => ExitCode::from(code as u8),
            Err(error) => {
                if gui {
                    toast::startup_error(&messages::display(
                        &error,
                        startup_is_korean(),
                        messages::STARTUP,
                    ));
                } else {
                    eprintln!("{error:#}")
                }
                ExitCode::FAILURE
            }
        }
    }
}
