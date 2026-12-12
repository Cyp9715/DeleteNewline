use anyhow::{Context, Result, ensure};
use std::{
    env,
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows::{
    ApplicationModel::{StartupTask, StartupTaskState},
    Storage::ApplicationData,
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME},
    Storage::Packaging::Appx::GetCurrentPackageFullName,
    System::Registry::*,
};
use windows_sys::core::w;
pub fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}
pub fn exe_dir() -> Result<PathBuf> {
    Ok(env::current_exe()?
        .parent()
        .context("Missing executable folder")?
        .to_owned())
}
pub fn packaged() -> bool {
    unsafe { GetCurrentPackageFullName(&mut 0, null_mut()) == ERROR_INSUFFICIENT_BUFFER }
}
pub fn directory() -> Result<PathBuf> {
    if packaged() {
        return Ok(ApplicationData::Current()?
            .LocalFolder()?
            .Path()?
            .to_string_lossy()
            .into());
    }
    Ok(
        PathBuf::from(env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is unavailable")?)
            .join(r"CypSoft\DeleteNewline"),
    )
}
pub fn language() -> &'static str {
    // Read the preferred UI languages without loading the WinRT
    // globalization component on each unpackaged tray startup.
    let mut names = [0u16; 1024];
    let mut size = names.len() as u32;
    let mut count = 0;
    if unsafe {
        GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, names.as_mut_ptr(), &mut size)
    } != 0
    {
        for name in names.split(|&c| c == 0).take(count as usize) {
            match String::from_utf16_lossy(name).split('-').next() {
                Some("ko") => return "ko-KR",
                Some("en") => return "en-US",
                _ => {}
            }
        }
    }
    "en-US"
}

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("CypSoft.DeleteNewline.GPUI");
fn login_entry() -> Result<Option<String>> {
    let mut size = 0;
    unsafe {
        let err = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            &mut size,
        );
        if err == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        ensure!(
            err == ERROR_SUCCESS && size <= 65536,
            "Cannot read startup setting ({err})"
        );
        let mut data = vec![0u16; size as usize / 2 + 1];
        let err = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut size,
        );
        ensure!(err == ERROR_SUCCESS, "Cannot read startup setting ({err})");
        Ok(Some(
            String::from_utf16_lossy(&data)
                .trim_end_matches('\0')
                .trim_matches('"')
                .to_owned(),
        ))
    }
}
fn task() -> Result<StartupTask> {
    Ok(StartupTask::GetAsync(&"DeleteNewlineStartupTask".into())?.get()?)
}
pub fn startup() -> Result<bool> {
    if packaged() {
        return Ok(matches!(
            task()?.State()?,
            StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy
        ));
    }
    Ok(login_entry()?.is_some_and(|s| {
        env::current_exe().is_ok_and(|e| s.eq_ignore_ascii_case(&e.to_string_lossy()))
    }))
}
pub fn set_startup(enabled: bool) -> Result<()> {
    if packaged() {
        let task = task()?;
        if enabled {
            task.RequestEnableAsync()?.get()?;
        } else {
            task.Disable()?;
        }
        ensure!(
            startup()? == enabled,
            "Check Startup apps in Windows Settings."
        );
        return Ok(());
    }
    if !enabled && !startup()? {
        return Ok(());
    }
    let command = wide(format!("\"{}\"", env::current_exe()?.display()));
    unsafe {
        let mut key = null_mut();
        let e = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN,
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        );
        ensure!(e == ERROR_SUCCESS, "Cannot open startup key ({e})");
        let result = if enabled {
            RegSetValueExW(
                key,
                NAME,
                0,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(key, NAME)
        };
        RegCloseKey(key);
        ensure!(
            result == ERROR_SUCCESS || (!enabled && result == ERROR_FILE_NOT_FOUND),
            "Cannot change login setting ({result})"
        );
    }
    Ok(())
}
