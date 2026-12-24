//! Discovery of the 2004 game, GOG product 1668107107.
//! Never start an installer, edit the registry or fall back to the Steam folder.
use crate::install;
use std::{
    fs,
    path::{Path, PathBuf},
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
};

const PRODUCT: &str = "1668107107";
const NAME: &str = "Star Wars - Battlefront";

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
        || match (a.canonicalize(), b.canonicalize()) {
            (Ok(a), Ok(b)) => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
            _ => false,
        }
}
pub fn validate(path: &Path, player: Option<&Path>) -> Result<PathBuf, String> {
    let exe=install::locate(path).map_err(|_|"GOG files missing. Finish installing Battlefront (Classic, 2004), then select its folder or GameData.".to_string())?;
    let data = exe.parent().ok_or("Missing GameData folder.")?;
    if player.is_some_and(|p| same_path(p, &exe))
        || data.join("steam_api.dll").exists()
        || data.join("steam_api64.dll").exists()
    {
        return Err("That is the Steam player installation or a mixed folder. Select a separate GOG installation.".into());
    }
    if !data.join("Galaxy.dll").is_file() {
        return Err("Galaxy.dll is missing. Install the current GOG edition of Battlefront (Classic, 2004).".into());
    }
    for f in ["core.lvl", "mission.lvl"] {
        if !data.join("Data").join("_LVL_PC").join(f).is_file() {
            return Err(format!(
                "Missing {f}. Finish or repair the GOG installation before starting the server."
            ));
        }
    }
    Ok(exe)
}

fn candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut roots = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let key = RegKey::predef(hive);
        for view in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
            for (sub, fields) in [
                (
                    format!(r"Software\GOG.com\Games\{PRODUCT}"),
                    &["path", "exe", "workingDir"][..],
                ),
                (
                    format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{PRODUCT}_is1"),
                    &["InstallLocation"][..],
                ),
            ] {
                if let Ok(game) = key.open_subkey_with_flags(sub, KEY_READ | view) {
                    for field in fields {
                        if let Ok(s) = game.get_value::<String, _>(*field) {
                            paths.push(PathBuf::from(s.trim_matches('"')));
                        }
                    }
                }
            }
            if let Ok(client) =
                key.open_subkey_with_flags(r"Software\GOG.com\GalaxyClient\paths", KEY_READ | view)
            {
                for name in ["games", "gamesDir", "client"] {
                    if let Ok(s) = client.get_value::<String, _>(name) {
                        let p = PathBuf::from(s);
                        roots.push(p.join("Games"));
                        roots.push(p);
                    }
                }
            }
        }
    }
    for env in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(p) = std::env::var_os(env) {
            roots.push(PathBuf::from(p).join(r"GOG Galaxy\Games"));
        }
    }
    // Bound the fallback search to known folder names. No full drive traversal.
    for drive in ["C", "D", "E", "F"] {
        for dir in [
            "GOG Games",
            r"GOG Galaxy\Games",
            r"Games\GOG",
            r"Games\GOG Games",
            "Games",
        ] {
            roots.push(PathBuf::from(format!(r"{drive}:\{dir}")));
        }
    }
    if let Ok(app) = std::env::current_exe() {
        if let Some(root) = app.parent() {
            roots.push(root.to_owned());
            for name in ["GOG", "GOG Server", "GOG Games"] {
                paths.push(root.join(name));
                roots.push(root.join(name));
            }
        }
    }
    for root in roots {
        if !root.is_absolute() {
            continue;
        }
        for name in [
            NAME,
            "Star Wars Battlefront",
            "STAR WARS Battlefront (Classic, 2004)",
            "Star Wars Battlefront (Classic 2004)",
        ] {
            paths.push(root.join(name));
        }
    }
    paths
}
fn first_valid(paths: impl IntoIterator<Item = PathBuf>, player: Option<&Path>) -> Option<PathBuf> {
    paths
        .into_iter()
        .filter(|p| p.is_absolute())
        .find_map(|p| validate(&p, player).ok())
}
pub fn discover(player: Option<&Path>) -> Option<PathBuf> {
    first_valid(candidates(), player)
}

/// Optional metadata for the setup screen. A valid file layout also works for
/// a manually located installation without the original GOG metadata.
pub fn version(exe: &Path) -> Option<String> {
    let data = exe.parent()?;
    for root in [data.parent().unwrap_or(data), data] {
        let path = root.join(format!("goggame-{PRODUCT}.info"));
        if !fs::metadata(&path).is_ok_and(|m| m.len() < 1_048_576) {
            continue;
        }
        let Ok(body) = fs::read_to_string(path) else {
            continue;
        };
        let Ok(info) =
            serde_json::from_str::<serde_json::Value>(body.trim_start_matches('\u{feff}'))
        else {
            continue;
        };
        if let Some(v) = info["buildId"]
            .as_str()
            .filter(|v| !v.is_empty() && v.len() <= 24 && v.bytes().all(|b| b.is_ascii_digit()))
        {
            return Some(format!("GOG build {v}"));
        }
    }
    None
}

#[cfg(test)]
pub(crate) fn fixture(root: &Path) -> PathBuf {
    let data = root.join("GameData");
    fs::create_dir_all(data.join(r"Data\_LVL_PC")).unwrap();
    for name in [
        "Battlefront.exe",
        "Galaxy.dll",
        r"Data\_LVL_PC\core.lvl",
        r"Data\_LVL_PC\mission.lvl",
    ] {
        fs::write(data.join(name), b"fixture").unwrap();
    }
    data.join("Battlefront.exe")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_root_gamedata_and_executable_without_steam() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = fixture(tmp.path());
        for path in [tmp.path(), exe.parent().unwrap(), &exe] {
            assert_eq!(validate(path, None).unwrap(), exe);
        }
        assert!(validate(tmp.path(), Some(&exe)).is_err());
    }
    #[test]
    fn discovery_skips_steam_and_incomplete_games() {
        let tmp = tempfile::tempdir().unwrap();
        let steam = fixture(&tmp.path().join("Steam"));
        fs::write(steam.with_file_name("steam_api.dll"), b"").unwrap();
        let missing = fixture(&tmp.path().join("missing"));
        fs::remove_file(missing.with_file_name("Galaxy.dll")).unwrap();
        let incomplete = fixture(&tmp.path().join("partial"));
        fs::remove_file(
            incomplete
                .parent()
                .unwrap()
                .join(r"Data\_LVL_PC\mission.lvl"),
        )
        .unwrap();
        let gog = fixture(&tmp.path().join(NAME));
        assert_eq!(
            first_valid([steam, missing, incomplete, gog.clone()], None),
            Some(gog)
        );
    }
    #[test]
    fn reads_optional_gog_build() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = fixture(tmp.path());
        assert!(version(&exe).is_none());
        fs::write(
            tmp.path().join("goggame-1668107107.info"),
            "\u{feff}{\"buildId\":\"12345\"}",
        )
        .unwrap();
        assert_eq!(version(&exe).as_deref(), Some("GOG build 12345"));
    }
}
