use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const MAX_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_SCRIPT_BYTES: u64 = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 8192;
const MAX_DEPTH: usize = 24;

pub fn list(exe: &Path) -> Result<Vec<String>, String> {
    let addons = game_data(exe)?.join("AddOn");
    match fs::symlink_metadata(&addons) {
        Ok(metadata) if metadata.is_dir() && !is_reparse(&metadata) => {}
        Ok(_) => return Err("GameData\\AddOn is not an ordinary folder.".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Cannot inspect AddOn: {error}")),
    }
    let mut names = Vec::new();
    for entry in fs::read_dir(&addons).map_err(|error| format!("Cannot read AddOn: {error}"))? {
        let entry = entry.map_err(|error| format!("Cannot read AddOn entry: {error}"))?;
        let metadata = checked_metadata(&entry.path());
        if !metadata.is_ok_and(|meta| meta.is_dir()) {
            continue;
        }
        if checked_metadata(&entry.path().join("addme.script")).is_ok_and(|meta| meta.is_file()) {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort_by_key(|name| name.to_ascii_lowercase());
    Ok(names)
}

pub fn import(exe: &Path, source: &Path) -> Result<String, String> {
    let game_data = game_data(exe)?;
    let addons = game_data.join("AddOn");
    let source = checked_absolute(source)?;
    if !checked_metadata(&source)?.is_dir() {
        return Err(
            "Select an extracted map folder containing addme.script and Data\\_LVL_PC.".into(),
        );
    }
    let id = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_owned();
    if !(1..=16).contains(&id.len())
        || !id.bytes().all(|ch| ch.is_ascii_alphanumeric())
        || reserved_name(&id)
    {
        return Err("Map folder ID must contain 1–16 ASCII letters or digits, and must be a valid Windows folder name.".into());
    }

    let destination = addons.join(&id);
    if path_within(&addons, &source) || path_within(&source, &addons) {
        return Err(
            "Select a separate extracted map folder outside the game's AddOn directory.".into(),
        );
    }
    ensure_missing(&destination)?;

    let mut files = Vec::new();
    let mut total = 0;
    let mut entries = 0;
    let mut found_script = false;
    let mut found_level = false;
    collect_map_files(
        &source,
        Path::new(""),
        &mut files,
        &mut total,
        &mut entries,
        &mut found_script,
        &mut found_level,
    )?;
    if !found_script || !found_level {
        return Err("The map needs addme.script in its root and at least one .lvl file under Data\\_LVL_PC.".into());
    }

    match fs::create_dir(&addons) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(format!("Cannot create GameData\\AddOn: {error}")),
    }
    if !checked_metadata(&addons)?.is_dir() {
        return Err("GameData\\AddOn is not an ordinary folder.".into());
    }
    ensure_missing(&destination)?;
    let mut staging = Staging::create(&game_data)?;
    for (relative, size) in files {
        let input = source.join(&relative);
        let output = staging.path.join(&relative);
        checked_absolute(&input)?;
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent)
                .map_err(|error| format!("Cannot create staging folder: {error}"))?;
        }
        copy_bounded(&input, &output, size)?;
    }
    // Commit on the same volume. The no-replace rename never overwrites an existing map.
    checked_absolute(&addons)?;
    ensure_missing(&destination)?;
    rename_new(&staging.path, &destination)
        .map_err(|error| format!("Cannot install map {id}: {error}"))?;
    staging.committed = true;
    Ok(id)
}

fn game_data(exe: &Path) -> Result<PathBuf, String> {
    if !exe
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("Battlefront.exe"))
    {
        return Err("Select a valid Battlefront.exe installation first.".into());
    }
    let exe = checked_absolute(exe)?;
    if !checked_metadata(&exe)?.is_file() {
        return Err("Select a valid Battlefront.exe installation first.".into());
    }
    Ok(exe
        .parent()
        .ok_or("Battlefront.exe has no game folder.")?
        .to_path_buf())
}

fn is_reparse(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes junctions and other non-symlink reparse points.
        metadata.file_attributes() & 0x400 != 0 || metadata.file_type().is_symlink()
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

fn checked_metadata(path: &Path) -> Result<Metadata, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    if is_reparse(&metadata) {
        return Err(format!(
            "Links, junctions and reparse points are unsupported: {}",
            path.display()
        ));
    }
    Ok(metadata)
}

fn checked_absolute(path: &Path) -> Result<PathBuf, String> {
    if path
        .components()
        .any(|component| component == Component::ParentDir)
    {
        return Err("Select a path without parent-directory traversal.".into());
    }
    let path =
        std::path::absolute(path).map_err(|error| format!("Cannot resolve path: {error}"))?;
    for ancestor in path.ancestors() {
        if !ancestor.as_os_str().is_empty() {
            checked_metadata(ancestor)?;
        }
    }
    // Resolve equivalent spellings before comparing source and destination paths.
    fs::canonicalize(&path).map_err(|error| format!("Cannot resolve {}: {error}", path.display()))
}

fn path_within(path: &Path, root: &Path) -> bool {
    let mut path_components = path.components();
    root.components().all(|root_component| {
        path_components.next().is_some_and(|path_component| {
            path_component
                .as_os_str()
                .eq_ignore_ascii_case(root_component.as_os_str())
        })
    })
}

fn ensure_missing(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(format!(
            "A map folder named {} already exists. Existing maps are never overwritten.",
            path.file_name().unwrap().to_string_lossy()
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Cannot check map destination: {error}")),
    }
}

fn reserved_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(*prefix).is_some_and(|number| {
            matches!(
                number,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !reserved_name(name)
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|ch| {
            ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        })
}

/// Collect an ordinary extracted map tree before creating any staging files.
fn collect_map_files(
    root: &Path,
    relative: &Path,
    files: &mut Vec<(PathBuf, u64)>,
    total: &mut u64,
    entries: &mut usize,
    found_script: &mut bool,
    found_level: &mut bool,
) -> Result<(), String> {
    if relative.components().count() > MAX_DEPTH {
        return Err("Map folder nesting is too deep.".into());
    }
    let current_dir = root.join(relative);
    if !checked_metadata(&current_dir)?.is_dir() {
        return Err(format!(
            "Expected a map directory: {}",
            current_dir.display()
        ));
    }
    let directory =
        fs::read_dir(&current_dir).map_err(|error| format!("Cannot read map folder: {error}"))?;
    for entry in directory {
        let entry = entry.map_err(|error| format!("Cannot read map entry: {error}"))?;
        *entries += 1;
        if *entries > MAX_ENTRIES {
            return Err("Map exceeds 8192 files and folders.".into());
        }
        let name = entry.file_name();
        if !name.to_str().is_some_and(safe_name) {
            return Err(format!(
                "Map contains an unsupported path name: {}",
                name.to_string_lossy()
            ));
        }
        let file = relative.join(name);
        let metadata = checked_metadata(&entry.path())?;
        let components: Vec<_> = file
            .components()
            .map(|component| component.as_os_str())
            .collect();
        let under_levels = components.len() >= 2
            && components[0].eq_ignore_ascii_case("Data")
            && components[1].eq_ignore_ascii_case("_LVL_PC");
        if metadata.is_dir() {
            if !under_levels
                && !(components.len() == 1 && components[0].eq_ignore_ascii_case("Data"))
            {
                return Err(format!(
                    "Unsupported map directory {}. Only the Data\\_LVL_PC tree is imported.",
                    file.display()
                ));
            }
            collect_map_files(
                root,
                &file,
                files,
                total,
                entries,
                found_script,
                found_level,
            )?;
            continue;
        }
        let is_script = components.len() == 1 && components[0].eq_ignore_ascii_case("addme.script");
        let is_lvl = under_levels
            && components.len() > 2
            && file
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lvl"));
        let is_mvs = under_levels
            && components.len() > 2
            && file
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("mvs"));
        if !metadata.is_file() || !(is_script || is_lvl || is_mvs) {
            return Err(format!(
                "Unsupported map entry {}. Select a map containing only addme.script and compiled .lvl or .mvs files under Data\\_LVL_PC.",
                file.display()
            ));
        }
        let size = metadata.len();
        let limit = if is_script {
            MAX_SCRIPT_BYTES
        } else {
            MAX_FILE_BYTES
        };
        if size == 0 || size > limit {
            return Err(format!(
                "Map file {} is empty or exceeds {} MiB.",
                file.display(),
                limit / (1024 * 1024)
            ));
        }
        *total += size;
        if *total > MAX_TOTAL_BYTES {
            return Err("Map exceeds the 4 GiB import limit.".into());
        }
        *found_script |= is_script;
        *found_level |= is_lvl;
        files.push((file, size));
    }
    Ok(())
}

fn copy_bounded(source: &Path, target: &Path, expected: u64) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the file itself so a newly substituted reparse point is still detectable.
        options.custom_flags(0x0020_0000);
    }
    let input = options
        .open(source)
        .map_err(|error| format!("Cannot open {}: {error}", source.display()))?;
    let metadata = input
        .metadata()
        .map_err(|error| format!("Cannot inspect map file: {error}"))?;
    if !metadata.is_file() || is_reparse(&metadata) || metadata.len() != expected {
        return Err(format!(
            "Map file changed during import: {}",
            source.display()
        ));
    }
    let mut output: File = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| format!("Cannot stage {}: {error}", target.display()))?;
    let count = io::copy(&mut input.take(expected + 1), &mut output)
        .map_err(|error| format!("Cannot copy {}: {error}", source.display()))?;
    if count != expected {
        return Err(format!(
            "Map file changed during import: {}",
            source.display()
        ));
    }
    Ok(())
}

struct Staging {
    path: PathBuf,
    committed: bool,
}

impl Staging {
    fn create(parent: &Path) -> Result<Self, String> {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        for _ in 0..100 {
            let number = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".swbf-map-import-{}-{number}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    return Ok(Self {
                        path,
                        committed: false,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(format!("Cannot create import staging folder: {error}")),
            }
        }
        Err("Could not find an unused import staging folder.".into())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if !self.committed && checked_metadata(&self.path).is_ok_and(|metadata| metadata.is_dir()) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(windows)]
fn rename_new(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, destination: *const u16, flags: u32) -> i32;
    }
    let existing: Vec<_> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<_> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    // With neither REPLACE_EXISTING nor COPY_ALLOWED set this remains a no-replace rename.
    if unsafe { MoveFileExW(existing.as_ptr(), destination.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
fn rename_new(source: &Path, destination: &Path) -> io::Result<()> {
    if destination.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Map folder already exists",
        ));
    }
    fs::rename(source, destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(root: &Path) -> PathBuf {
        let game = root.join("GameData");
        fs::create_dir(&game).unwrap();
        let executable = game.join("Battlefront.exe");
        fs::write(&executable, b"fake test exe").unwrap();
        executable
    }

    fn map(root: &Path, name: &str) -> PathBuf {
        let map = root.join(name);
        let data = map.join("Data").join("_LVL_PC");
        fs::create_dir_all(&data).unwrap();
        fs::write(map.join("addme.script"), b"fake script").unwrap();
        fs::write(data.join("mission.lvl"), b"fake level").unwrap();
        map
    }

    #[test]
    fn lists_and_imports_without_overwriting() {
        let temp = tempfile::tempdir().unwrap();
        let exe = game(temp.path());
        let source = map(temp.path(), "Map1");
        assert!(list(&exe).unwrap().is_empty());
        assert_eq!(import(&exe, &source).unwrap(), "Map1");
        assert_eq!(list(&exe).unwrap(), vec!["Map1"]);
        let installed = exe.parent().unwrap().join("AddOn").join("Map1");
        assert_eq!(
            fs::read(installed.join("addme.script")).unwrap(),
            b"fake script"
        );
        assert_eq!(
            fs::read(installed.join("Data").join("_LVL_PC").join("mission.lvl")).unwrap(),
            b"fake level"
        );
        fs::write(source.join("addme.script"), b"changed source").unwrap();
        assert!(import(&exe, &source).is_err());
        assert_eq!(
            fs::read(installed.join("addme.script")).unwrap(),
            b"fake script"
        );
        assert!(import(&exe, &installed).is_err());
    }

    #[test]
    fn rejects_extra_files_bad_ids_and_incomplete_maps() {
        let temp = tempfile::tempdir().unwrap();
        let exe = game(temp.path());
        assert!(import(&exe, &map(temp.path(), "Bad Name")).is_err());
        let source = map(temp.path(), "Good1");
        fs::write(source.join("launcher.exe"), b"extra file").unwrap();
        assert!(import(&exe, &source).is_err());
        fs::remove_file(source.join("launcher.exe")).unwrap();
        fs::remove_file(source.join("addme.script")).unwrap();
        assert!(import(&exe, &source).is_err());
        assert!(list(&exe).unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinks_in_map() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let exe = game(temp.path());
        let source = map(temp.path(), "Map2");
        symlink(&exe, source.join("Data").join("_LVL_PC").join("linked.lvl")).unwrap();
        assert!(import(&exe, &source).is_err());
        assert!(list(&exe).unwrap().is_empty());
    }
}
