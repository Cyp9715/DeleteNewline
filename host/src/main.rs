#![windows_subsystem = "windows"]
mod agent;
mod clipboard;
mod data;
mod desktop;
mod editor;
mod engine;
mod grid;
mod keys;
mod latest;
mod mcp;
mod os;
mod pattern;
mod window;
use anyhow::{Context, Result, ensure};
use std::{env, path::PathBuf, process::ExitCode};
use windows_sys::{
    Win32::{System::Com::*, UI::WindowsAndMessaging::*},
    core::w,
};

fn start() -> Result<i32> {
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    if args.iter().any(|a| a == "--version") {
        println!("Delete Newline {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }
    if args.iter().any(|a| a == "--install-skill") {
        os::install_skill()?;
        return Ok(0);
    }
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
    let list = args.iter().any(|a| a == "--profiles");
    if list || args.iter().any(|a| a == "--transform") {
        return Ok(agent::run(&dir.join("Settings.json"), list));
    }
    let show = args.iter().any(|a| a == "--show") && !args.iter().any(|a| a == "--startup");
    desktop::run(&dir, isolated.is_some(), show)?;
    Ok(0)
}

fn main() -> ExitCode {
    let gui = env::args_os().skip(1).all(|a| a == "--show");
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
                    MessageBoxW(
                        std::ptr::null_mut(),
                        os::wide(format!("{error:#}")).as_ptr(),
                        w!("Delete Newline"),
                        MB_ICONERROR | MB_OK,
                    );
                } else {
                    eprintln!("{error:#}")
                }
                ExitCode::FAILURE
            }
        }
    }
}
