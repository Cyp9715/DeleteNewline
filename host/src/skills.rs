//! Per-user copies of the same offline helper and skill guide. No service,
//! global MCP configuration or application settings are installed here.
use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const NAME: &str = "delete-newline";
const FILES: [&str; 2] = ["SKILL.md", "Invoke-DeleteNewline.ps1"];
const ROOTS: [&str; 2] = [r".agents\skills", r".claude\skills"];
// The four-directory preview also installed here. Never create these paths.
const RETIRED_ROOTS: [&str; 2] = [r".copilot\skills", r".config\opencode\skills"];

// Upgrade only untouched guides from known 4.0 installers.
// An arbitrary pre-existing directory or a user-edited guide is never replaced.
fn known_guide(original: &[u8]) -> bool {
    use sha2::{Digest, Sha256};
    const PRIOR: [&str; 11] = [
        "FAFAD0E8AC2EE04C6929A120290055963CB4A371612A4C4B4CD9768233E534B2",
        "AB5078AF5FC783BDA8E67FC4C46E2F2641FD096173DA1C22AC00C7110EA96F06",
        "05B6BF1DCCB212570E555CD5E05F085EA0386794958AC94C49EC9C12313A22D2",
        "62215E1B388E7C1F6EBC08C770C2DE221E41FF3D271CBBAEAC4C2DF9314AF70A",
        "E7285CC2FF30487D30F25D961125B3F59867A0C6BC097EDAA00A19B1540DB578",
        // Previous guide as shipped with LF and CRLF checkouts.
        "B5A842B7721583BF93BD3D63BD925D7CCA39D368CEABCA5C2646D3E651FDD45E",
        "7700FFE01B67C19041B7F4C45DF5AE90B01754B10650073C23F203E732A884B4",
        "EBAA0DDBDC5AF75656722AFFF853C1728D34A9343444B2E318B74895C0BAEDC4",
        "469838DFDEC2BD7BDB85975DC0E8F3E42B7ECE078F4B35D823A1EF58381FD4BD",
        "7B58E270C37F68023E5DFE8DB03651597BE9CB49A2836780B2EE54F7198D0CD8",
        "BFE3774B9F4191EEC8B1374A7D4D96C06CE8998EA13AB99FE5B0DE3D828C925A",
    ];
    PRIOR.contains(&format!("{:X}", Sha256::digest(original)).as_str())
}

fn refresh_guide(source: &Path, dest: &Path) -> Result<()> {
    let guide = dest.join("SKILL.md");
    if !guide.is_file()
        || guide.is_symlink()
        || dest.is_symlink()
        || !dest.join("Invoke-DeleteNewline.ps1").is_file()
    {
        return Ok(());
    }
    let original = fs::read(&guide)?;
    if !known_guide(&original) {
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
fn install_files(source: &Path, dest: &Path) -> Result<()> {
    if dest.try_exists()? {
        return refresh_guide(source, dest);
    }
    let parent = dest.parent().context("Missing skill directory")?;
    fs::create_dir_all(parent)?;
    let temp = parent.join(format!(".DeleteNewline-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&temp)?;
    let files = FILES;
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
// Older installers used DeleteNewline in the shared directory. Only rename
// our original, unmodified two-file bundle. Keep a customized folder in
// place without installing a second definition of the same skill beside it.
fn install_at(source: &Path, root: &Path) -> Result<()> {
    let dest = root.join(NAME);
    let old = root.join("DeleteNewline");
    if !dest.try_exists()? && old.try_exists()? {
        if !old.is_dir()
            || old.is_symlink()
            || fs::read_dir(&old)?.count() != FILES.len()
            || FILES
                .iter()
                .any(|f| !old.join(f).is_file() || old.join(f).is_symlink())
            || !known_guide(&fs::read(old.join(FILES[0]))?)
            || fs::read_to_string(old.join(FILES[1]))?.replace("\r\n", "\n")
                != fs::read_to_string(source.join(FILES[1]))?.replace("\r\n", "\n")
        {
            return Ok(());
        }
        fs::rename(&old, &dest)?;
    }
    install_files(source, &dest)?;
    ensure!(
        FILES.iter().all(|f| dest.join(f).is_file()),
        "An existing skill directory is incomplete. Your files were preserved."
    );
    Ok(())
}

// Only retire an exact duplicate after the shared copy is available. A
// junction anywhere in either path could make the two folders aliases.
fn remove_duplicate(source: &Path, home: &Path, old: &Path) -> std::io::Result<()> {
    use std::io::Read;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ,
    };

    if !old.is_dir() {
        return Ok(());
    }
    let shared = home.join(ROOTS[0]).join(NAME);
    let claude = home.join(ROOTS[1]).join(NAME);
    for dir in [old, &shared, &claude] {
        for path in dir.ancestors().take_while(|p| *p != home) {
            if fs::symlink_metadata(path)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Ok(());
            }
        }
        for name in FILES {
            let info = fs::symlink_metadata(dir.join(name))?;
            if !info.is_file()
                || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || (dir == old && info.permissions().readonly())
            {
                return Ok(());
            }
        }
    }
    if fs::read_dir(old)?.count() != FILES.len() {
        return Ok(());
    }
    // Check both files for locks before removing either. Keep writers out
    // while comparing the guide and helper with the packaged originals.
    let mut guards = Vec::with_capacity(FILES.len());
    for name in FILES {
        let mut file = fs::File::options()
            .access_mode(FILE_GENERIC_READ | DELETE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(old.join(name))?;
        let bundled = fs::read(source.join(name))?;
        if file.metadata()?.len() != bundled.len() as u64
            || fs::metadata(shared.join(name))?.len() != bundled.len() as u64
            || fs::read(shared.join(name))? != bundled
        {
            return Ok(());
        }
        let mut contents = Vec::with_capacity(bundled.len());
        file.read_to_end(&mut contents)?;
        if contents != bundled {
            return Ok(());
        }
        guards.push(file);
    }
    for name in FILES {
        fs::remove_file(old.join(name))?;
    }
    drop(guards);
    fs::remove_dir(old)
}

fn install_all(source: &Path, home: &Path) -> Result<()> {
    let mut result = Ok(());
    for path in ROOTS {
        // A locked or user-managed client directory must not block others.
        let root = home.join(path);
        if let Err(e) = install_at(source, &root)
            && result.is_ok()
        {
            result = Err(e.context(format!("Could not install skill in {}", root.display())));
        }
    }
    result?;
    for root in RETIRED_ROOTS {
        // A locked or inaccessible former copy must not break installation.
        let _ = remove_duplicate(source, home, &home.join(root).join(NAME));
    }
    Ok(())
}

fn home() -> Result<PathBuf> {
    Ok(env::var_os("USERPROFILE")
        .context("Missing home directory")?
        .into())
}

pub fn install() -> Result<()> {
    install_all(&crate::os::exe_dir()?.join("Skill"), &home()?)
}

pub fn maintain(dir: &Path) -> Result<()> {
    let marker = dir.join("skill-v4.installed");
    const GUIDE_VERSION: &str = "4-guarded-indices";
    if fs::read_to_string(&marker).as_deref().ok() == Some(GUIDE_VERSION) {
        return Ok(());
    }
    let shared = home()?.join(ROOTS[0]);
    // An intentionally removed guide stays removed across Store launches.
    if !marker.try_exists()? || shared.join(NAME).is_dir() || shared.join("DeleteNewline").is_dir()
    {
        install()?;
    }
    fs::write(marker, GUIDE_VERSION)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (PathBuf, PathBuf) {
        let root = env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let source = root.join("payload");
        fs::create_dir_all(&source).unwrap();
        for file in FILES {
            fs::write(source.join(file), "built in").unwrap();
        }
        (root, source)
    }

    #[test]
    fn installs_only_shared_and_claude_and_retires_untouched_duplicates() {
        let (root, source) = fixture();
        install_all(&source, &root).unwrap();
        for dir in RETIRED_ROOTS {
            assert!(!root.join(dir).exists());
            install_at(&source, &root.join(dir)).unwrap();
        }
        install_all(&source, &root).unwrap();
        install_all(&source, &root).unwrap();
        for dir in RETIRED_ROOTS {
            assert!(!root.join(dir).join(NAME).exists());
        }
        for dir in ROOTS {
            for file in FILES {
                assert_eq!(
                    fs::read_to_string(root.join(dir).join(NAME).join(file)).unwrap(),
                    "built in"
                );
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn preserves_locked_and_custom_copies() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

        let (root, source) = fixture();
        for dir in RETIRED_ROOTS {
            install_at(&source, &root.join(dir)).unwrap();
        }
        let locked = root.join(RETIRED_ROOTS[0]).join(NAME);
        let edited = root.join(RETIRED_ROOTS[1]).join(NAME);
        fs::write(edited.join(FILES[1]), "my edits").unwrap();
        let lock = fs::File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(locked.join(FILES[1]))
            .unwrap();
        install_all(&source, &root).unwrap();
        assert!(locked.join(FILES[0]).exists());
        assert!(edited.join(FILES[0]).exists());
        assert_eq!(
            fs::read_to_string(edited.join(FILES[1])).unwrap(),
            "my edits"
        );
        drop(lock);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn installs_each_client_independently_and_preserves_custom_legacy_guide() {
        let (root, source) = fixture();
        let legacy = root.join(ROOTS[0]).join("DeleteNewline");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join(FILES[0]), "my guide").unwrap();
        fs::write(legacy.join(FILES[1]), "built in").unwrap();
        install_all(&source, &root).unwrap();
        let partial = root.join(ROOTS[1]).join(NAME);
        assert!(partial.join(FILES[1]).exists());
        fs::remove_file(partial.join(FILES[1])).unwrap();
        fs::write(partial.join(FILES[0]), "custom").unwrap();
        assert!(install_all(&source, &root).is_err());
        assert!(!root.join(ROOTS[0]).join(NAME).exists());
        assert_eq!(
            fs::read_to_string(legacy.join(FILES[0])).unwrap(),
            "my guide"
        );
        assert_eq!(
            fs::read_to_string(partial.join(FILES[0])).unwrap(),
            "custom"
        );
        assert!(!partial.join(FILES[1]).exists());
        fs::remove_dir_all(root).unwrap();
    }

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
