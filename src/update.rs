//! Update only the running launcher. A Family export uses the same binary.
use serde::Deserialize;
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    thread::JoinHandle,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
#[derive(Clone, Deserialize)]
pub struct Release {
    pub tag: String,
    digest: String,
    size: u64,
}
#[derive(Default)]
pub struct Updater {
    pub available: Option<Release>,
    pub check: Option<JoinHandle<Result<Option<Release>, String>>>,
    pub install: Option<JoinHandle<Result<(), String>>>,
    pub restarting: bool,
}
fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut numbers = [0; 3];
    for n in &mut numbers {
        let p = parts.next()?;
        if p.is_empty()
            || !p.bytes().all(|b| b.is_ascii_digit())
            || (p.len() > 1 && p.starts_with('0'))
        {
            return None;
        }
        *n = p.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}
fn parse(json: &[u8], current: &str) -> Result<Option<Release>, String> {
    let r: Release = serde_json::from_slice(json)
        .map_err(|_| "GitHub returned incomplete release information.")?;
    let latest = r
        .tag
        .strip_prefix('v')
        .and_then(version)
        .ok_or("Unexpected GitHub version.")?;
    if latest <= version(current).ok_or("Unexpected installed version.")? {
        return Ok(None);
    }
    if !(1024..=134217728).contains(&r.size)
        || !r
            .digest
            .strip_prefix("sha256:")
            .is_some_and(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Release has no valid GitHub SHA-256 digest or size.".into());
    }
    Ok(Some(r))
}
fn powershell() -> Result<Command, String> {
    let root = PathBuf::from(env::var_os("SystemRoot").ok_or("Windows directory missing.")?);
    let mut cmd = Command::new(root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    cmd.creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("update.ps1"),
        ])
        .env_remove("BF_UPDATE_TAG");
    Ok(cmd)
}
pub fn check() -> Result<Option<Release>, String> {
    let error = "Could not check GitHub. Check your internet connection or try again later.";
    let out = powershell()?.output().map_err(|_| error)?;
    if !out.status.success() {
        return Err(error.into());
    }
    parse(&out.stdout, VERSION)
}
fn stage(r: &Release, exe: &Path, dir: &Path) -> Result<PathBuf, String> {
    let result = powershell()?
        .env("BF_UPDATE_TAG", &r.tag)
        .env("BF_UPDATE_SHA", &r.digest)
        .env("BF_UPDATE_SIZE", r.size.to_string())
        .env("BF_UPDATE_DIR", dir)
        .env("BF_UPDATE_LOADER", exe.with_file_name("WebView2Loader.dll"))
        .output()
        .map_err(|e| e.to_string())?;
    let staged = dir.join("new.exe");
    if !result.status.success() || !staged.is_file() {
        #[cfg(test)]
        eprintln!("{}", String::from_utf8_lossy(&result.stderr));
        return Err("Could not download or verify the release. Your app is unchanged. Try the complete ZIP from GitHub Releases.".into());
    }
    Ok(staged)
}
fn swap(
    exe: &Path,
    staged: &Path,
    launch: impl FnOnce() -> std::io::Result<()>,
) -> Result<(), String> {
    let backup = exe.with_extension(format!("v{VERSION}.bak"));
    if backup.exists() {
        return Err(format!(
            "Move the earlier backup {} and retry.",
            backup.display()
        ));
    }
    fs::rename(exe, &backup)
        .map_err(|e| format!("Cannot update this folder. Check write access. {e}"))?;
    if let Err(e) = fs::rename(staged, exe).and_then(|_| launch()) {
        fs::rename(&backup, exe).map_err(|_| {
            format!(
                "Restore the backup at {} before reopening.",
                backup.display()
            )
        })?;
        return Err(format!("Restored your previous launcher. {e}"));
    }
    Ok(())
}
pub fn install(r: Release, player: bool) -> Result<(), String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let dir = tempfile::Builder::new()
        .prefix(".bf-update-")
        .tempdir_in(exe.parent().ok_or("Missing launcher folder.")?)
        .map_err(|e| format!("Cannot stage update here. {e}"))?;
    let staged = stage(&r, &exe, dir.path())?;
    swap(&exe, &staged, || {
        let mut cmd = Command::new(&exe);
        if player {
            cmd.arg("--client");
        }
        cmd.spawn().map(|_| ())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_newer_stable_verified_assets() {
        let data = |tag: &str, digest: &str| {
            format!(r#"{{"tag":"{tag}","size":9000,"digest":"sha256:{digest}"}}"#)
        };
        let sha = "a".repeat(64);
        let read = |tag: &str| parse(data(tag, &sha).as_bytes(), "0.9.0");
        assert!(read("v0.10.0").unwrap().is_some());
        assert!(read("v0.9.0").unwrap().is_none());
        assert!(read("v0.8.8").unwrap().is_none());
        for invalid in ["v1.0.0-rc1", "v1.0", "v1.0.0/extra", "v01.0.0", "1.0.0"] {
            assert!(read(invalid).is_err())
        }
        assert!(parse(data("v1.0.0", "bad").as_bytes(), VERSION).is_err());
    }
    #[test]
    fn update_rolls_back_and_preserves_family_name() {
        let d = tempfile::tempdir().unwrap();
        let exe = d.path().join("Battlefront Play.exe");
        let stage = d.path().join("new.exe");
        let name = d.path().join("Family LAN.txt");
        fs::write(&name, "Custom").unwrap();
        fs::write(&exe, "old").unwrap();
        fs::write(&stage, "new").unwrap();
        assert!(swap(&exe, &stage, || Err(std::io::Error::other("failed"))).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        fs::write(&stage, "new").unwrap();
        swap(&exe, &stage, || Ok(())).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert_eq!(fs::read(&name).unwrap(), b"Custom");
    }
    #[test]
    #[ignore = "checks the actual public release without installing it"]
    fn public_release() {
        let out = powershell().unwrap().output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let r = parse(&out.stdout, "0.0.0").unwrap().unwrap();
        println!("Checking {} via GitHub", r.tag);
        let exe = env::current_dir().unwrap().join("Battlefront Command.exe");
        let dir = tempfile::tempdir_in(exe.parent().unwrap()).unwrap();
        let file = stage(&r, &exe, dir.path()).unwrap();
        assert_eq!(fs::read(file).unwrap() == fs::read(exe).unwrap(), true);
        assert!(parse(&out.stdout, VERSION).unwrap().is_none());
    }
}
