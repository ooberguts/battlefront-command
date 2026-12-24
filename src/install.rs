use std::fs;
use std::path::{Component, Path, PathBuf};

const APP_ID: &str = "1058020";
const GAME_EXE: &str = "Battlefront.exe";

/// Finds the Steam installation of the original 2004 game.
pub fn discover() -> Option<PathBuf> {
    let roots = steam_roots();
    let mut libraries = Vec::new();
    for root in roots {
        add_library(&mut libraries, root.clone());
        for vdf in [
            root.join("steamapps").join("libraryfolders.vdf"),
            root.join("config").join("libraryfolders.vdf"),
        ] {
            if let Ok(contents) = fs::read_to_string(vdf) {
                for library in library_paths(&contents) {
                    add_library(&mut libraries, library);
                }
            }
        }
    }
    discover_in_libraries(&libraries)
}

fn discover_in_libraries(libraries: &[PathBuf]) -> Option<PathBuf> {
    for library in libraries {
        let steamapps = library.join("steamapps");
        let Ok(manifest) = fs::read_to_string(steamapps.join(format!("appmanifest_{APP_ID}.acf")))
        else {
            continue;
        };
        let Some(directory) = manifest_directory(&manifest) else {
            continue;
        };
        if let Ok(executable) = locate(&steamapps.join("common").join(directory)) {
            return Some(executable);
        }
    }
    None
}

fn add_library(libraries: &mut Vec<PathBuf>, path: PathBuf) {
    if path.is_absolute()
        && path.is_dir()
        && !libraries.iter().any(|existing| {
            existing
                .to_string_lossy()
                .eq_ignore_ascii_case(&path.to_string_lossy())
        })
    {
        libraries.push(path);
    }
}

fn steam_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        };

        for (hive, flags) in [
            (HKEY_CURRENT_USER, KEY_READ),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
            (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
        ] {
            let Ok(key) =
                RegKey::predef(hive).open_subkey_with_flags("Software\\Valve\\Steam", flags)
            else {
                continue;
            };
            for name in ["SteamPath", "InstallPath"] {
                if let Ok(value) = key.get_value::<String, _>(name) {
                    add_library(&mut roots, PathBuf::from(value));
                }
            }
            if let Ok(value) = key.get_value::<String, _>("SteamExe") {
                if let Some(parent) = Path::new(&value).parent() {
                    add_library(&mut roots, parent.to_path_buf());
                }
            }
        }
    }
    for variable in ["ProgramFiles(x86)", "ProgramFiles", "ProgramW6432"] {
        if let Some(directory) = std::env::var_os(variable) {
            add_library(&mut roots, PathBuf::from(directory).join("Steam"));
        }
    }
    roots
}

/// Checks a Steam game folder, its GameData folder, or Battlefront.exe itself.
pub fn locate(path: &Path) -> Result<PathBuf, String> {
    let path =
        std::path::absolute(path).map_err(|error| format!("Cannot resolve game path: {error}"))?;
    let candidates = if path.is_dir() {
        vec![path.join(GAME_EXE), path.join("GameData").join(GAME_EXE)]
    } else if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(GAME_EXE))
    {
        vec![path.clone()]
    } else {
        return Err(format!("Choose the game folder, GameData, or {GAME_EXE}."));
    };

    let mut found_executable = false;
    for executable in candidates {
        if !executable.is_file() {
            continue;
        }
        found_executable = true;
        // The retail game stores its packaged map and mission data beside its executable.
        let level_dir = executable.parent().unwrap().join("Data").join("_LVL_PC");
        let has_levels = fs::read_dir(&level_dir).ok().is_some_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                entry.path().is_file()
                    && entry
                        .path()
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("lvl"))
            })
        });
        if has_levels {
            return Ok(executable);
        }
    }
    if found_executable {
        return Err(format!(
            "Found {GAME_EXE}, but its Data\\_LVL_PC game files are missing. Verify the game installation in Steam."
        ));
    }

    Err(format!("Could not find {GAME_EXE} in {}.", path.display()))
}

pub fn gog_library() -> Result<(), String> {
    open_uri("https://www.gog.com/account", "your GOG library")
}
/// Asks the registered Steam URL handler to open the requested action.
pub fn steam(action: &str) -> Result<(), String> {
    let uri = match action {
        "install" => "steam://install/1058020",
        "validate" => "steam://validate/1058020",
        "play" => "steam://rungameid/1058020",
        "open" => "steam://nav/games/details/1058020",
        _ => return Err(format!("Unknown Steam action: {action}")),
    };
    open_uri(uri, "Steam")
}

#[cfg(windows)]
fn open_uri(uri: &str, label: &str) -> Result<(), String> {
    use std::ffi::c_void;
    use std::ptr::null;

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> isize;
    }

    let operation: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let file: Vec<u16> = uri.encode_utf16().chain(Some(0)).collect();
    // A fixed URL is passed directly to Windows; no commands or user arguments are interpreted.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            1,
        )
    };
    if result > 32 {
        Ok(())
    } else {
        Err(format!("Windows could not open {label} (error {result})."))
    }
}

#[cfg(not(windows))]
fn open_uri(_uri: &str, _label: &str) -> Result<(), String> {
    Err("Opening Steam from this manager requires Windows.".into())
}

#[derive(Debug, PartialEq)]
enum VdfValue {
    Text(String),
    Object(Vec<(String, VdfValue)>),
}

impl VdfValue {
    fn get(&self, key: &str) -> Option<&Self> {
        let Self::Object(entries) = self else {
            return None;
        };
        entries
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value)
    }

    fn text(&self) -> Option<&str> {
        match self {
            Self::Text(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq)]
enum Token {
    Text(String),
    Open,
    Close,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let mut chars = input.trim_start_matches('\u{feff}').chars().peekable();
    let mut tokens = Vec::new();
    while let Some(character) = chars.next() {
        match character {
            c if c.is_whitespace() => {}
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            '{' => tokens.push(Token::Open),
            '}' => tokens.push(Token::Close),
            '"' => {
                let mut value = String::new();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('\\' | '"') => value.push(c),
                            c => {
                                value.push('\\');
                                value.push(c);
                            }
                        },
                        c => value.push(c),
                    }
                }
                tokens.push(Token::Text(value));
            }
            c => {
                let mut value = String::from(c);
                while chars
                    .peek()
                    .is_some_and(|c| !c.is_whitespace() && !matches!(c, '{' | '}' | '"'))
                {
                    value.push(chars.next().unwrap());
                }
                tokens.push(Token::Text(value));
            }
        }
    }
    Some(tokens)
}

fn parse_vdf(input: &str) -> Option<VdfValue> {
    let tokens = tokenize(input)?;
    parse_object(&mut tokens.into_iter(), false, 0)
}

fn parse_object(
    tokens: &mut impl Iterator<Item = Token>,
    nested: bool,
    depth: usize,
) -> Option<VdfValue> {
    if depth > 64 {
        return None;
    }
    let mut entries = Vec::new();
    loop {
        match tokens.next() {
            Some(Token::Text(key)) => {
                let value = match tokens.next()? {
                    Token::Text(value) => VdfValue::Text(value),
                    Token::Open => parse_object(tokens, true, depth + 1)?,
                    Token::Close => return None,
                };
                entries.push((key, value));
            }
            Some(Token::Close) if nested => return Some(VdfValue::Object(entries)),
            None if !nested => return Some(VdfValue::Object(entries)),
            _ => return None,
        }
    }
}

fn library_paths(input: &str) -> Vec<PathBuf> {
    let Some(parsed) = parse_vdf(input) else {
        return Vec::new();
    };
    let Some(VdfValue::Object(entries)) = parsed.get("libraryfolders") else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|(key, value)| {
            key.parse::<u32>().ok()?;
            let directory = value.text().or_else(|| value.get("path")?.text())?;
            Some(PathBuf::from(directory))
        })
        .collect()
}

fn manifest_directory(input: &str) -> Option<PathBuf> {
    let parsed = parse_vdf(input)?;
    let state = parsed.get("AppState")?;
    if state.get("appid")?.text()? != APP_ID {
        return None;
    }
    let directory = PathBuf::from(state.get("installdir")?.text()?);
    // Steam's installdir is a single directory name within steamapps/common.
    let mut components = directory.components();
    if matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none() {
        Some(directory)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_game(root: &Path) -> PathBuf {
        let game_data = root.join("GameData");
        let level_dir = game_data.join("Data").join("_LVL_PC");
        fs::create_dir_all(&level_dir).unwrap();
        fs::write(level_dir.join("core.lvl"), b"game data").unwrap();
        let executable = game_data.join(GAME_EXE);
        fs::write(&executable, b"game executable").unwrap();
        executable
    }

    #[test]
    fn locates_all_accepted_path_types_and_requires_data() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("Game");
        let exe = make_game(&root);
        assert_eq!(locate(&root).unwrap(), exe);
        assert_eq!(locate(exe.parent().unwrap()).unwrap(), exe);
        assert_eq!(locate(&exe).unwrap(), exe);
        fs::remove_file(
            exe.parent()
                .unwrap()
                .join("Data")
                .join("_LVL_PC")
                .join("core.lvl"),
        )
        .unwrap();
        assert!(locate(&root).is_err());
    }

    #[test]
    fn parses_modern_and_legacy_library_paths() {
        let modern = r#""libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" "apps" { "1058020" "10" } } "1" { "path" "D:\\Steam Library" } }"#;
        let legacy = r#""LibraryFolders" { // legacy comments
            "TimeNextStatsReport" "0" "1" "D:\\Steam Library" }"#;
        assert_eq!(
            library_paths(modern),
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\Steam Library")
            ]
        );
        assert_eq!(
            library_paths(legacy),
            vec![PathBuf::from(r"D:\Steam Library")]
        );
        assert!(library_paths(r#""libraryfolders" { "0" "D:\\Steam""#).is_empty());
    }

    #[test]
    fn manifest_discovery_uses_actual_directory_in_any_library() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let steamapps = second.path().join("steamapps");
        let exe = make_game(&steamapps.join("common").join("Any real install name"));
        fs::write(
            steamapps.join("appmanifest_1058020.acf"),
            r#""AppState" { "appid" "1058020" "installdir" "Any real install name" }"#,
        )
        .unwrap();
        let libraries = [first.path().to_path_buf(), second.path().to_path_buf()];
        assert_eq!(discover_in_libraries(&libraries), Some(exe));
    }

    #[test]
    fn rejects_wrong_app_or_directory_traversal() {
        assert!(
            manifest_directory(r#""AppState" { "appid" "123" "installdir" "Battlefront" }"#)
                .is_none()
        );
        assert!(
            manifest_directory(r#""AppState" { "appid" "1058020" "installdir" "../Battlefront" }"#)
                .is_none()
        );
        assert!(
            manifest_directory(r#""AppState" { "appid" "1058020" "installdir" "/Battlefront" }"#)
                .is_none()
        );
        assert!(steam("arbitrary-command").is_err());
    }
}
