//! Keep the Steam player and the dedicated server independent.
//! Never terminate by image name. A server always has its own process handle.
use crate::{
    lan,
    rules::{self, Config},
};
use std::{
    ffi::OsString,
    io,
    os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::{CommandExt, ExitStatusExt},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus},
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{Diagnostics::ToolHelp::*, Threading::*},
};

const APP_ID: &str = "1058020";
pub fn server_command(exe: &Path, c: &Config, steam: bool) -> Result<Command, String> {
    let mut cmd = Command::new(exe);
    cmd.current_dir(exe.parent().ok_or("Missing game directory")?)
        .args(rules::args(c)?);
    if steam {
        cmd.env("SteamAppId", APP_ID).env("SteamGameId", APP_ID);
    } else {
        cmd.env_remove("SteamAppId").env_remove("SteamGameId");
    }
    Ok(cmd)
}

pub fn processes(exe: &Path) -> Vec<u32> {
    let mut found = Vec::new();
    // SAFETY: the snapshot is owned for the iteration. Process32First/Next
    // write into a sized, initialized PROCESSENTRY32W.
    unsafe {
        let ptr = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if ptr == INVALID_HANDLE_VALUE {
            return found;
        }
        let snapshot = OwnedHandle::from_raw_handle(ptr);
        let mut e = PROCESSENTRY32W::default();
        e.dwSize = std::mem::size_of_val(&e) as u32;
        let mut more = Process32FirstW(snapshot.as_raw_handle(), &mut e);
        while more != 0 {
            let n = e
                .szExeFile
                .iter()
                .position(|v| *v == 0)
                .unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case("Battlefront.exe")
                && open_checked(e.th32ProcessID, exe, 0).is_some()
            {
                found.push(e.th32ProcessID);
            }
            more = Process32NextW(snapshot.as_raw_handle(), &mut e);
        }
    }
    found
}

fn open_checked(pid: u32, exe: &Path, rights: u32) -> Option<OwnedHandle> {
    // SAFETY: validate the requested process image on the same handle that
    // remains open for any later status checks or stop request.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | rights, 0, pid);
        if raw.is_null() {
            return None;
        }
        let handle = OwnedHandle::from_raw_handle(raw);
        let mut buffer = vec![0u16; 32768];
        let mut len = buffer.len() as u32;
        if QueryFullProcessImageNameW(raw, 0, buffer.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let path = PathBuf::from(OsString::from_wide(&buffer[..len as usize]));
        path.as_os_str()
            .eq_ignore_ascii_case(exe.as_os_str())
            .then_some(handle)
    }
}

pub enum Server {
    Started(Child),
    Reconnected { pid: u32, handle: OwnedHandle },
}
impl Server {
    pub fn id(&self) -> u32 {
        match self {
            Self::Started(child) => child.id(),
            Self::Reconnected { pid, .. } => *pid,
        }
    }
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match self {
            Self::Started(child) => child.try_wait(),
            Self::Reconnected { handle, .. } => {
                // SAFETY: this owned handle has SYNCHRONIZE and query access.
                unsafe {
                    let h = handle.as_raw_handle();
                    match WaitForSingleObject(h, 0) {
                        WAIT_TIMEOUT => Ok(None),
                        WAIT_OBJECT_0 => {
                            let mut code = 0;
                            if GetExitCodeProcess(h, &mut code) == 0 {
                                return Err(io::Error::last_os_error());
                            }
                            Ok(Some(ExitStatus::from_raw(code)))
                        }
                        _ => Err(io::Error::last_os_error()),
                    }
                }
            }
        }
    }
    pub fn stop(&mut self) -> io::Result<()> {
        if self.try_wait()?.is_some() {
            return Ok(());
        }
        match self {
            Self::Started(child) => {
                child.kill()?;
                child.wait()?;
            }
            Self::Reconnected { handle, .. } => {
                // SAFETY: only reconnect() can create this variant. It pins the
                // verified server object even if Windows later reuses its PID.
                unsafe {
                    let h = handle.as_raw_handle();
                    if TerminateProcess(h, 0) == 0 {
                        return Err(io::Error::last_os_error());
                    }
                    if WaitForSingleObject(h, 4000) != WAIT_OBJECT_0 {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "Waiting for the dedicated server to close",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

pub fn format_args(args: &[String]) -> String {
    args.iter()
        .map(|s| {
            if s.contains(' ') {
                format!("\"{s}\"")
            } else {
                s.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn matches_launch(cmd: &str, exe: &Path, c: &Config) -> bool {
    let Ok(args) = rules::args(c) else {
        return false;
    };
    let suffix = format!(" {}", format_args(&args));
    cmd.trim().strip_suffix(&suffix).is_some_and(|path| {
        path.trim_matches('"')
            .eq_ignore_ascii_case(&exe.to_string_lossy())
    })
}

// Reattach after a manager restart or Steam handoff only when the full image,
// exact validated dedicated arguments and BOTH UDP listeners agree.
pub fn reconnect(pid: u32, exe: &Path, c: &Config) -> Option<Server> {
    if !lan::listening(pid) {
        return None;
    }
    let handle = open_checked(pid, exe, PROCESS_TERMINATE | PROCESS_SYNCHRONIZE)?;
    let ps = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    // The only interpolation is a numeric PID. No profile or game input
    // reaches the shell. This query runs only when adopting an existing host.
    let script = format!(
        r#"[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); (Get-CimInstance Win32_Process -Filter 'ProcessId={pid}').CommandLine"#
    );
    let result = Command::new(ps)
        .creation_flags(CREATE_NO_WINDOW)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    if !result.status.success()
        || !matches_launch(&String::from_utf8_lossy(&result.stdout), exe, c)
        || !lan::listening(pid)
    {
        return None;
    }
    Some(Server::Reconnected { pid, handle })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_is_never_reconnected_as_host() {
        let c = Config::default();
        let exe = Path::new(r"D:\Game Files\Battlefront.exe");
        let cmd = format!(
            "\"{}\" {}",
            exe.display(),
            format_args(&rules::args(&c).unwrap())
        );
        assert!(matches_launch(&cmd, exe, &c));
        assert!(!matches_launch(&format!("\"{}\"", exe.display()), exe, &c));
        assert!(!matches_launch(&cmd.replace("dedicated", "pc"), exe, &c));
        assert!(!matches_launch(
            &cmd.replace("Family LAN", "Other LAN"),
            exe,
            &c
        ));
        assert!(!matches_launch(&cmd.replace("D:", "E:"), exe, &c));
    }
    #[test]
    fn separate_install_does_not_inherit_steam_ids() {
        let cmd = server_command(
            Path::new(r"D:\Game\Battlefront.exe"),
            &Config::default(),
            false,
        )
        .unwrap();
        for key in ["SteamAppId", "SteamGameId"] {
            assert!(cmd.get_envs().any(|(k, v)| k == key && v.is_none()));
        }
    }
    #[test]
    fn steam_settings_are_scoped_to_server_child() {
        let cmd = server_command(
            Path::new(r"D:\Game\Battlefront.exe"),
            &Config::default(),
            true,
        )
        .unwrap();
        for key in ["SteamAppId", "SteamGameId"] {
            assert!(
                cmd.get_envs()
                    .any(|(k, v)| k == key && v == Some(std::ffi::OsStr::new(APP_ID)))
            );
        }
        assert!(cmd.get_args().any(|s| s == "dedicated"));
    }
}
