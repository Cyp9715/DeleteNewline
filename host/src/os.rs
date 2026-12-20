use anyhow::{Context, Result, ensure};
pub use delete_newline_core::platform::{language, wide};
use std::{
    env,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows::{
    ApplicationModel::{StartupTask, StartupTaskState},
    Storage::ApplicationData,
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    Storage::Packaging::Appx::GetCurrentPackageFullName,
    System::Registry::*,
};
use windows_sys::core::w;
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
#[cfg(not(test))]
fn run_key() -> *const u16 {
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
}
// Registry tests must never change the user's real sign-in configuration.
#[cfg(test)]
fn run_key() -> *const u16 {
    static KEY: std::sync::LazyLock<Vec<u16>> = std::sync::LazyLock::new(|| {
        wide(format!(
            r"Software\DeleteNewlineTest-{}",
            uuid::Uuid::new_v4()
        ))
    });
    KEY.as_ptr()
}
const NAME: *const u16 = w!("CypSoft.DeleteNewline.GPUI");
fn login_entry() -> Result<Option<String>> {
    let mut size = 0;
    unsafe {
        let err = RegGetValueW(
            HKEY_CURRENT_USER,
            run_key(),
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
            run_key(),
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
// Only a fresh MSI install calls this. Store registration is owned by the
// package manifest, and upgrades keep the user's Windows startup preference.
pub fn register_msi_startup() -> Result<()> {
    if login_entry()?.is_none() {
        set_startup(true)?;
    }
    Ok(())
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
            run_key(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_msi_registers_the_executable_and_can_disable_it() -> Result<()> {
        assert!(!packaged());
        assert!(login_entry()?.is_none());
        register_msi_startup()?;
        assert!(startup()?);
        assert_eq!(
            login_entry()?.unwrap(),
            env::current_exe()?.to_string_lossy()
        );
        set_startup(false)?;
        assert!(!startup()?);
        assert_eq!(
            unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, run_key()) },
            ERROR_SUCCESS
        );
        Ok(())
    }
}
