//! The catalog needs a default locale and atomic replacement of a flushed
//! file. Keep both OS-specific operations out of the rule and agent code.
use std::{fs, io, path::Path};

#[cfg(windows)]
pub fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_ref().encode_wide().chain([0]).collect()
}

#[cfg(windows)]
pub fn language() -> &'static str {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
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

#[cfg(not(windows))]
pub fn language() -> &'static str {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()));
    match locale
        .as_deref()
        .and_then(|s| s.split(['_', '-', '.']).next())
    {
        Some("ko") => "ko-KR",
        _ => "en-US",
    }
}

#[cfg(not(windows))]
pub(crate) fn replace(temp: &Path, path: &Path) -> io::Result<()> {
    fs::rename(temp, path)
}

#[cfg(windows)]
pub(crate) fn publish_new(temp: &Path, path: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};

    // No REPLACE_EXISTING and no rename fallback on this installer path.
    let from = wide(temp);
    let to = wide(path);
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn replace(temp: &Path, path: &Path) -> io::Result<()> {
    use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let a = wide(temp.as_os_str());
    let b = wide(path.as_os_str());
    if unsafe {
        MoveFileExW(
            a.as_ptr(),
            b.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_ACCESS_DENIED as i32) {
            return Err(error);
        }
        // MoveFileExW can reject an open destination even when CLI
        // readers allow FILE_SHARE_DELETE. Rust's Windows rename
        // supports FileRenameInfoEx, keeping those readers on the
        // old file while new opens see the fully flushed snapshot.
        fs::rename(temp, path)?;
    }
    Ok(())
}
