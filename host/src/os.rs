use anyhow::{Context, Result, ensure};
use std::{
    env,
    ffi::OsStr,
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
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

fn skill_dir() -> Result<PathBuf> {
    Ok(
        PathBuf::from(env::var_os("USERPROFILE").context("Missing home directory")?)
            .join(r".agents\skills\DeleteNewline"),
    )
}
// Upgrade only the untouched guide from the previous 4.0 test installer.
// An arbitrary pre-existing directory or a user-edited guide is never replaced.
fn refresh_guide(source: &Path, dest: &Path) -> Result<()> {
    use sha2::{Digest, Sha256};
    const PRIOR: &str = "E7285CC2FF30487D30F25D961125B3F59867A0C6BC097EDAA00A19B1540DB578";
    let guide = dest.join("SKILL.md");
    if !guide.is_file()
        || guide.is_symlink()
        || dest.is_symlink()
        || !dest.join("Invoke-DeleteNewline.ps1").is_file()
    {
        return Ok(());
    }
    let original = fs::read(&guide)?;
    if format!("{:X}", Sha256::digest(&original)) != PRIOR {
        return Ok(());
    }
    let temp = dest.join(format!(".guide-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| -> Result<()> {
        fs::copy(source.join("SKILL.md"), &temp)?;
        ensure!(
            fs::read(&guide)? == original,
            "The skill changed while the installer was running."
        );
        fs::rename(&temp, &guide)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
pub fn install_files(source: &Path, dest: &Path) -> Result<()> {
    if dest.try_exists()? {
        return refresh_guide(source, dest);
    }
    let parent = dest.parent().context("Missing skill directory")?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".DeleteNewline-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&temp)?;
    let files = ["SKILL.md", "Invoke-DeleteNewline.ps1"];
    let result = (|| -> Result<()> {
        for f in files {
            fs::copy(source.join(f), temp.join(f))?;
        }
        fs::rename(&temp, dest)?;
        Ok(())
    })();
    if result.is_err() {
        for f in files {
            let _ = fs::remove_file(temp.join(f));
        }
        let _ = fs::remove_dir(&temp);
    }
    result
}
pub fn install_skill() -> Result<()> {
    let dest = skill_dir()?;
    install_files(&exe_dir()?.join("Skill"), &dest)?;
    ensure!(
        dest.join("SKILL.md").is_file() && dest.join("Invoke-DeleteNewline.ps1").is_file(),
        "An existing skill directory is incomplete. Your files were preserved."
    );
    Ok(())
}
pub fn skill_status(dir: &Path) -> &'static str {
    let marker = dir.join("skill-v4.installed");
    if !marker.exists() {
        if install_skill().is_err() {
            return "unavailable";
        }
        let _ = fs::write(marker, "4-rust");
    } else if fs::read_to_string(&marker).as_deref().ok() != Some("4-rust") {
        // A previously removed skill stays removed across a Store upgrade.
        if let Ok(dest) = skill_dir()
            && dest.is_dir()
            && install_skill().is_err()
        {
            return "unavailable";
        }
        let _ = fs::write(marker, "4-rust");
    }
    if skill_dir()
        .is_ok_and(|d| d.join("SKILL.md").is_file() && d.join("Invoke-DeleteNewline.ps1").is_file())
    {
        "installed"
    } else {
        "missing"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skill_preserves_edits() {
        let root = env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let target = root.join("target");
        fs::create_dir(&root).unwrap();
        assert!(install_files(&root, &target).is_err());
        assert!(!target.exists());
        let files = ["SKILL.md", "Invoke-DeleteNewline.ps1"];
        for f in files {
            fs::write(root.join(f), "version1").unwrap()
        }
        install_files(&root, &target).unwrap();
        fs::write(target.join(files[0]), "edited").unwrap();
        install_files(&root, &target).unwrap();
        assert_eq!(fs::read_to_string(target.join(files[0])).unwrap(), "edited");
        for f in files {
            fs::remove_file(target.join(f)).unwrap();
            fs::remove_file(root.join(f)).unwrap()
        }
        fs::remove_dir(target).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
