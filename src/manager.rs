use crate::{
    addons, gog, install, lan,
    rules::{self, Config},
    session, update,
};
use bevy_ecs::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::Instant,
};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    config: Config,
    game: Option<PathBuf>,
    separate_server: Option<PathBuf>,
    use_gog: Option<bool>,
    recover: bool,
}
#[derive(Deserialize)]
pub struct Request {
    pub action: String,
    config: Option<Config>,
    #[serde(default)]
    recover: bool,
}
enum WaitFor {
    Client(Option<(u32, Instant)>),
    SteamServer,
}
struct Pending {
    mode: WaitFor,
    config: Config,
    since: Instant,
    retries: u8,
}
struct Host {
    process: session::Server,
    since: Instant,
    ready: bool,
    config: Config,
    retries: u8,
}
type Scan = Result<Vec<lan::Found>, String>;
#[derive(Resource)]
pub struct Manager {
    pub updater: update::Updater,
    pub pending: Option<Request>,
    pub reply: Option<Value>,
    settings: Settings,
    file: PathBuf,
    player: bool,
    host: Option<Host>,
    waiting: Option<Pending>,
    client_pid: Option<u32>,
    scan: Option<JoinHandle<Scan>>,
    installing: Option<JoinHandle<Result<String, String>>>,
    found: Vec<lan::Found>,
    history: Vec<String>,
    next_poll: Instant,
}
impl Settings {
    fn gog(&self) -> bool {
        self.use_gog.unwrap_or(self.separate_server.is_some())
    }
    fn gog_exe(&self) -> Result<PathBuf, String> {
        let path = self.separate_server.as_deref().ok_or(
            "Install Battlefront (Classic, 2004) from GOG, then choose Find GOG or Browse.",
        )?;
        gog::validate(path, self.game.as_deref())
    }
}
fn write_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    let dir = path.parent().ok_or("Missing profile directory")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(
        &temp,
        serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    fs::rename(temp, path).map_err(|e| format!("Cannot save profile: {e}"))
}
fn export_player(exe: &Path, folder: &Path, name: &str) -> Result<(), String> {
    let loader = exe.with_file_name("WebView2Loader.dll");
    if !loader.is_file() {
        return Err("The manager folder is missing WebView2Loader.dll. Restore the complete app package before exporting.".into());
    }
    let kit = folder.join("Battlefront Family");
    fs::create_dir(&kit).map_err(|e| {
        format!("Choose a location without an existing Battlefront Family folder. {e}")
    })?;
    let dll = kit.join("WebView2Loader.dll");
    let target = kit.join("Battlefront Play.exe");
    let profile = kit.join("Family LAN.txt");
    let write = || -> std::io::Result<()> {
        fs::copy(&loader, &dll)?;
        fs::write(&profile, name)?;
        fs::copy(exe, &target)?;
        Ok(())
    };
    if let Err(err) = write() {
        for file in [&dll, &target, &profile] {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_dir(&kit);
        return Err(format!(
            "Could not export the complete player folder: {err}"
        ));
    }
    Ok(())
}
impl Manager {
    pub fn new(file: PathBuf, player: bool) -> Self {
        let mut history = vec![];
        let mut settings: Settings = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                history
                    .push("Could not read your settings. Loaded defaults for this session.".into());
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        if rules::args(&settings.config).is_err() {
            settings.config = Config::default();
        }
        settings.game = settings
            .game
            .as_deref()
            .and_then(|p| install::locate(p).ok())
            .filter(|p| p.with_file_name("steam_api.dll").is_file())
            .or_else(install::discover);
        if !player && settings.gog_exe().is_err() {
            if let Some(path) = gog::discover(settings.game.as_deref()) {
                let selected = settings.use_gog.unwrap_or(true);
                settings.separate_server = Some(path);
                settings.use_gog = Some(selected);
            }
        }
        if player {
            settings.use_gog = Some(false);
            settings.separate_server = None;
            if let Ok(exe) = std::env::current_exe() {
                if let Ok(text) = fs::read_to_string(exe.with_file_name("Family LAN.txt")) {
                    let proposed = Config {
                        name: text.trim().to_owned(),
                        ..Config::default()
                    };
                    if rules::args(&proposed).is_ok() {
                        settings.config = proposed;
                    }
                }
            }
        }
        Self {
            updater: Default::default(),
            pending: None,
            reply: None,
            settings,
            file,
            player,
            host: None,
            waiting: None,
            client_pid: None,
            scan: None,
            installing: None,
            found: vec![],
            history,
            next_poll: Instant::now(),
        }
    }
    pub fn busy(&self) -> bool {
        self.host.is_some()
            || self.waiting.is_some()
            || self.installing.is_some()
            || self.updater.install.is_some()
    }
    fn exe(&self) -> Result<PathBuf, String> {
        install::locate(
            self.settings
                .game
                .as_deref()
                .ok_or("Install Battlefront (2004) in Steam or choose its game folder.")?,
        )
    }
    fn server_exe(&self) -> Result<PathBuf, String> {
        if self.settings.gog() {
            self.settings.gog_exe()
        } else {
            self.exe()
        }
    }
    fn log(&mut self, msg: String) {
        self.history.insert(0, msg);
        self.history.truncate(40);
    }
    fn respond(&mut self, action: &str, result: Result<String, String>) {
        let ok = result.is_ok();
        let message = result.unwrap_or_else(|e| e);
        if !message.is_empty() {
            self.log(message.clone());
        }
        let mut out = json!({"action":action,"ok":ok,"message":message,"player":self.player,
          "waiting":self.waiting.as_ref().map(|w|match w.mode{WaitFor::Client(None)=>"Opening Steam client",WaitFor::Client(Some(_))=>"Loading player",WaitFor::SteamServer=>"Waiting for Steam"}),
          "client":self.client_pid,"separate":self.settings.separate_server,"game":self.settings.game,"host":self.host.as_ref().map(|h|json!({"pid":h.process.id(),"ready":h.ready,
          "seconds":h.since.elapsed().as_secs(),"name":h.config.name,"retries":h.retries})),
          "scanning":self.scan.is_some(),"installing":self.installing.is_some(),"found":self.found,"history":self.history});
        if ["init", "save", "start", "both", "restart"].contains(&action) {
            out["config"] = json!(self.settings.config);
            out["recover"] = json!(self.settings.recover);
        }
        out["version"] = json!(update::VERSION);
        out["checking"] = json!(self.updater.check.is_some());
        out["updating"] = json!(self.updater.install.is_some());
        out["newVersion"] = json!(self.updater.available.as_ref().map(|r| &r.tag));
        out["portConflict"] = json!(
            self.host.as_ref().is_some_and(|h| !h.ready)
                && self.client_pid.is_some_and(lan::listening)
        );
        if action != "tick" && !self.player {
            let valid = self.settings.gog_exe();
            out["gog"] = json!(self.settings.gog());
            out["gogPath"] = json!(valid.as_ref().ok());
            out["gogError"] = json!(valid.as_ref().err());
            out["gogBuild"] = json!(valid.as_ref().ok().and_then(|p| gog::version(p)));
        }
        if action == "init" {
            out["catalog"] = json!(rules::catalog());
        }
        if ["init", "browse", "detect", "added", "addons"].contains(&action) {
            out["addons"] = json!(
                self.exe()
                    .and_then(|e| addons::list(&e))
                    .unwrap_or_default()
            );
        }
        if action == "preview" && ok {
            out["preview"] = json!(message);
        }
        self.reply = Some(out);
    }
    fn launch(&mut self, c: Config, retries: u8) -> Result<String, String> {
        if self.host.is_some() || self.scan.is_some() || self.installing.is_some() {
            return Err("Finish the current task before starting a server.".into());
        }
        let exe = self.server_exe()?;
        let mut running = session::processes(&exe);
        if self.settings.gog() {
            if let Ok(player) = self.exe() {
                running.extend(session::processes(&player));
            }
        }
        if running.iter().any(|pid| lan::listening(*pid)) {
            return Err(
                "Battlefront is using the LAN ports. Return to the main menu or stop the other server, then retry."
                    .into(),
            );
        }
        self.client_pid = self
            .exe()
            .ok()
            .and_then(|path| session::processes(&path).first().copied());
        let process = session::server_command(&exe, &c, !self.settings.gog())?
            .spawn()
            .map_err(|e| format!("Could not launch Battlefront: {e}"))?;
        self.host = Some(Host {
            process: session::Server::Started(process),
            since: Instant::now(),
            ready: false,
            config: c,
            retries,
        });
        self.found.clear();
        Ok("Loading the map. Stay at the main menu until both LAN ports open.".into())
    }
    fn attach(&mut self, c: &Config, retries: u8) -> bool {
        let Ok(exe) = self.server_exe() else {
            return false;
        };
        let ids = session::processes(&exe);
        for &pid in &ids {
            if let Some(process) = session::reconnect(pid, &exe, c) {
                self.host = Some(Host {
                    process,
                    since: Instant::now(),
                    ready: true,
                    config: c.clone(),
                    retries,
                });
                self.client_pid = self
                    .exe()
                    .ok()
                    .and_then(|path| session::processes(&path).into_iter().find(|id| *id != pid));
                self.waiting = None;
                return true;
            }
        }
        false
    }
    fn begin_pair(&mut self, config: Config) -> Result<String, String> {
        let ids = session::processes(&self.exe()?);
        if ids.iter().any(|id| lan::listening(*id)) {
            return Err(
                "Return to the main menu or stop the other server before using Host & Play.".into(),
            );
        }
        let client = ids.first().map(|&pid| (pid, Instant::now()));
        if client.is_none() {
            install::steam("play")?;
        }
        self.client_pid = ids.first().copied();
        self.waiting = Some(Pending {
            mode: WaitFor::Client(client),
            config,
            since: Instant::now(),
            retries: 0,
        });
        Ok("Keep Battlefront open at the menu. The dedicated server will start in a separate window.".into())
    }
    fn advance(&mut self) -> Result<String, String> {
        let mut pending = self.waiting.take().unwrap();
        let age = pending.since.elapsed().as_secs();
        match &mut pending.mode {
            WaitFor::SteamServer => {
                if self.attach(&pending.config, pending.retries) {
                    return Ok(
                        "Connected to Steam’s dedicated server. Both LAN ports are open.".into(),
                    );
                }
                if age >= 120 {
                    return Err("Steam handoff timed out (53). Check for a Steam launch prompt or a running game. If you want to play on this PC, use Host & Play.".into());
                }
            }
            WaitFor::Client(seen) => {
                let ids = session::processes(&self.exe()?);
                if ids.iter().any(|pid| lan::listening(*pid)) {
                    return Err("Battlefront is using the LAN ports. Leave Multiplayer and stay at the main menu until the server is ready.".into());
                }
                if let Some((pid, since)) = *seen {
                    if !ids.contains(&pid) {
                        self.client_pid = None;
                        return Err(
                            "Player closed before the server started. Try Host & Play again."
                                .into(),
                        );
                    }
                    if since.elapsed().as_secs() >= 15 {
                        return self.launch(pending.config, 0);
                    }
                } else if let Some(&pid) = ids.first() {
                    self.client_pid = Some(pid);
                    *seen = Some((pid, Instant::now()));
                } else if age >= 90 {
                    return Err("Steam did not open the player. Sign in, open Battlefront to its menu, then use Host & Play.".into());
                }
            }
        }
        self.waiting = Some(pending);
        Ok(String::new())
    }
    fn stop(&mut self) -> Result<String, String> {
        if self.waiting.take().is_some() {
            return Ok(
                "Stopped waiting. Any open game or Steam prompt is still yours to close.".into(),
            );
        }
        let host = self.host.as_mut().ok_or("No managed server is running.")?;
        host.process
            .stop()
            .map_err(|e| format!("Could not stop the server: {e}"))?;
        self.host = None;
        self.found.clear();
        Ok("Dedicated server stopped. The player window is independent.".into())
    }
    fn handle(&mut self, r: Request) -> Result<String, String> {
        let op = r.action.as_str();
        if self.updater.install.is_some() {
            return Err("Wait for the update to finish.".into());
        }
        if self.player
            && !matches!(
                op,
                "init"
                    | "detect"
                    | "browse"
                    | "play"
                    | "scan"
                    | "install"
                    | "open"
                    | "addons"
                    | "add"
                    | "validate"
                    | "check"
                    | "update"
            )
        {
            return Err("Open Battlefront Command on the host to manage the server.".into());
        }
        if self.waiting.is_some() && matches!(op, "scan" | "play" | "restart" | "save") {
            return Err("Wait for startup to finish or choose Cancel.".into());
        }
        if self.busy() && matches!(op, "browse" | "detect" | "validate" | "add" | "install") {
            return Err("Stop the server and finish any map import first.".into());
        }
        match op {
            "init" if !self.busy() => {
                self.client_pid = self
                    .exe()
                    .ok()
                    .and_then(|e| session::processes(&e).first().copied());
                if self.player {
                    return Ok(String::new());
                }
                let c = self.settings.config.clone();
                if self.attach(&c, 0) {
                    return Ok("Reconnected to your running LAN server.".into());
                }
                Ok(String::new())
            }
            "init" | "addons" => Ok(String::new()),
            "check" => {
                if self.updater.check.is_none() {
                    self.updater.check = Some(thread::spawn(update::check));
                }
                Ok(String::new())
            }
            "update" => {
                if self.busy() || self.updater.check.is_some() {
                    return Err("Stop hosting and finish other tasks first.".into());
                }
                let release = self
                    .updater
                    .available
                    .take()
                    .ok_or("Check for a new version first.")?;
                let player = self.player;
                self.updater.install =
                    Some(thread::spawn(move || update::install(release, player)));
                Ok("Downloading and verifying the Windows release…".into())
            }
            "gog_library" => {
                install::gog_library()?;
                Ok("Install the 2004 game from your GOG library, then choose Find GOG.".into())
            }
            "server_folder" | "server_default" | "server_gog" | "gog_detect" => {
                if self.busy() {
                    return Err("Stop the running server before switching folders.".into());
                }
                let mut next = self.settings.clone();
                next.use_gog = Some(op != "server_default");
                if op == "server_folder" {
                    let Some(path) = rfd::FileDialog::new()
                        .set_title("Choose GOG Battlefront (2004) or GameData")
                        .pick_folder()
                    else {
                        return Ok(String::new());
                    };
                    next.separate_server = Some(gog::validate(&path, next.game.as_deref())?);
                } else if next.gog() && (op == "gog_detect" || next.gog_exe().is_err()) {
                    if let Some(found) = gog::discover(next.game.as_deref()) {
                        next.separate_server = Some(found);
                    }
                }
                write_settings(&self.file, &next)?;
                self.settings = next;
                if self.settings.gog() {
                    self.settings.gog_exe()?;
                    Ok("GOG server selected. Server only launches without Steam.".into())
                } else {
                    Ok("Steam server selected. Your GOG folder is remembered.".into())
                }
            }
            "detect" | "browse" => {
                let game = if op == "browse" {
                    let Some(p) = rfd::FileDialog::new()
                        .set_title("Select Battlefront (2004) or GameData")
                        .pick_folder()
                    else {
                        return Ok(String::new());
                    };
                    install::locate(&p)?
                } else {
                    install::discover().ok_or("Battlefront 2004 was not found in Steam. Finish installation or choose the game folder.")?
                };
                if !game.with_file_name("steam_api.dll").is_file() {
                    return Err(
                        "Choose the Steam player installation here. GOG is for hosting only."
                            .into(),
                    );
                }
                self.settings.game = Some(game);
                write_settings(&self.file, &self.settings)?;
                Ok("Game files located.".into())
            }
            "install" | "validate" | "open" | "play" => {
                if op == "play" && (self.scan.is_some() || self.installing.is_some()) {
                    return Err("Wait for discovery or map import to finish.".into());
                }
                if op == "play" {
                    self.exe()?;
                }
                install::steam(op)?;
                Ok(match op {
                    "install" => "Finish installing in Steam, then choose Detect game.",
                    "play" => "Opening Steam. Choose Multiplayer → LAN in the game.",
                    _ => "Request sent to Steam.",
                }
                .into())
            }
            "scan" => {
                if !self.player && self.host.is_none() && !self.busy() && self.settings.gog() {
                    let c = self.settings.config.clone();
                    self.attach(&c, 0);
                }
                if self.scan.is_some() {
                    return Err("A LAN search is already running.".into());
                }
                self.found.clear();
                if let Some(h) = &self.host {
                    if !h.ready {
                        return Err("Server ports are not ready yet.".into());
                    }
                    self.found.push(lan::Found {
                        name: h.config.name.clone(),
                        ip: "This PC".into(),
                    });
                } else {
                    self.scan = Some(thread::spawn(lan::scan));
                }
                Ok(String::new())
            }
            "stop" => self.stop(),
            "add" => {
                let exe = self.exe()?;
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Select the map folder containing addme.script")
                    .pick_folder()
                {
                    self.installing = Some(thread::spawn(move || addons::import(&exe, &path)));
                }
                Ok(String::new())
            }
            "preview" | "save" | "start" | "both" | "restart" | "export" => {
                let mut c = r.config.ok_or("Missing settings")?;
                c.name = c.name.trim().to_string();
                let args = rules::args(&c)?;
                if op == "preview" {
                    return Ok(format!("Battlefront.exe {}", session::format_args(&args)));
                }
                if op == "export" {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title("Select a destination for the family player folder")
                        .pick_folder()
                    {
                        export_player(
                            &std::env::current_exe().map_err(|e| e.to_string())?,
                            &folder,
                            &c.name,
                        )?;
                        return Ok(
                            "Copy the new Battlefront Family folder to each player PC.".into()
                        );
                    }
                    return Ok(String::new());
                }
                if matches!(op, "start" | "both") && (self.busy() || self.scan.is_some()) {
                    return Err("Server is already running.".into());
                }
                if op != "save" {
                    self.server_exe()?;
                    if op == "both" {
                        self.exe()?;
                    }
                }
                let next = Settings {
                    config: c.clone(),
                    recover: r.recover,
                    game: self.settings.game.clone(),
                    separate_server: self.settings.separate_server.clone(),
                    use_gog: self.settings.use_gog,
                };
                write_settings(&self.file, &next)?;
                self.settings = next;
                if op == "save" {
                    return Ok(if self.host.is_some() {
                        "Saved. Restart to apply changes."
                    } else {
                        "Profile saved."
                    }
                    .into());
                }
                if op == "both" {
                    return self.begin_pair(c);
                }
                if op == "restart" {
                    self.stop()?;
                }
                self.launch(c, 0)
            }
            _ => Err("Unknown action".into()),
        }
    }
}
pub fn dispatch(mut m: ResMut<Manager>) {
    if let Some(r) = m.pending.take() {
        let op = r.action.clone();
        let result = m.handle(r);
        m.respond(&op, result);
    }
}
pub fn monitor(mut m: ResMut<Manager>) {
    if m.reply.is_some() {
        return;
    }
    if m.updater.check.as_ref().is_some_and(|t| t.is_finished()) {
        let result = m
            .updater
            .check
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err("Update check interrupted.".into()))
            .map(|r| {
                m.updater.available = r;
                if m.updater.available.is_some() {
                    String::new()
                } else {
                    format!(
                        "Up to date. You have Battlefront Command v{}.",
                        update::VERSION
                    )
                }
            });
        m.respond("checked", result);
        return;
    }
    if m.updater.install.as_ref().is_some_and(|t| t.is_finished()) {
        let result = m
            .updater
            .install
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err("Update interrupted.".into()));
        m.updater.restarting = result.is_ok();
        m.respond("updated", result.map(|_| String::new()));
        return;
    }
    if m.scan.as_ref().is_some_and(|task| task.is_finished()) {
        let result = m
            .scan
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err("Search interrupted.".into()));
        let msg = result.map(|found| {
            m.found = found;
            String::new()
        });
        m.respond("found", msg);
        return;
    }
    if m.installing.as_ref().is_some_and(|task| task.is_finished()) {
        let result = m
            .installing
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err("Import interrupted.".into()));
        m.respond("added", result);
        return;
    }
    if Instant::now() < m.next_poll {
        return;
    }
    m.next_poll = Instant::now() + std::time::Duration::from_secs(1);
    if m.host.is_none() && m.waiting.is_none() {
        let player = m
            .exe()
            .ok()
            .and_then(|e| session::processes(&e).first().copied());
        if player != m.client_pid {
            m.client_pid = player;
            m.respond("tick", Ok(String::new()));
        }
        return;
    }
    if m.waiting.is_some() {
        let result = m.advance();
        m.respond("tick", result);
        return;
    }
    if let Ok(exe) = m.exe() {
        let pid = m.host.as_ref().unwrap().process.id();
        m.client_pid = session::processes(&exe).into_iter().find(|&id| id != pid);
    }
    let h = m.host.as_mut().unwrap();
    let result = match h.process.try_wait() {
        Ok(Some(code)) => {
            let h = m.host.take().unwrap();
            m.found.clear();
            if !m.settings.gog() && code.code() == Some(53) && !h.ready {
                m.waiting = Some(Pending {
                    mode: WaitFor::SteamServer,
                    config: h.config,
                    retries: h.retries,
                    since: Instant::now(),
                });
                Ok("Steam took over startup. Check its launch prompt. Waiting for the dedicated server…".into())
            } else if !code.success()
                && m.settings.recover
                && h.retries < 2
                && h.since.elapsed().as_secs() >= 20
            {
                m.launch(h.config, h.retries + 1).map(|_| {
                    "Server exited unexpectedly. Restarted the last running profile.".into()
                })
            } else if m.settings.gog() {
                Err(format!(
                    "GOG server closed ({code}). Check the GOG install and close other Battlefront servers. For local play, use Host & Play with the Steam player first."
                ))
            } else {
                Err(format!(
                    "The dedicated process closed ({code}). Keep Steam signed in. For a local player, use Host & Play so the player opens first."
                ))
            }
        }
        Ok(None) => {
            let ready = lan::listening(h.process.id());
            let first = ready && !h.ready;
            h.ready = ready;
            Ok(if first {
                "Server ready. Open Multiplayer → LAN in Battlefront now."
            } else {
                ""
            }
            .into())
        }
        Err(e) => Err(format!("Could not read process status: {e}")),
    };
    m.respond("tick", result);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_cannot_issue_host_commands() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Manager::new(dir.path().join("test.json"), true);
        for op in [
            "save",
            "start",
            "both",
            "restart",
            "stop",
            "export",
            "server_folder",
            "server_default",
            "server_gog",
            "gog_detect",
            "gog_library",
        ] {
            assert!(
                m.handle(Request {
                    action: op.into(),
                    config: Some(Config::default()),
                    recover: false
                })
                .is_err()
            );
        }
        assert!(!m.file.exists());
    }
    #[test]
    fn profile_round_trip_and_reject_invalid_update() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.json");
        let mut m = Manager::new(path.clone(), false);
        for n in [8, 16, 99] {
            let c = Config {
                players: n,
                ..Default::default()
            };
            assert_eq!(
                m.handle(Request {
                    action: "save".into(),
                    config: Some(c),
                    recover: true
                })
                .is_ok(),
                n <= 32
            );
        }
        assert_eq!(Manager::new(path, false).settings.config.players, 16);
    }
    #[test]
    fn export_requires_and_includes_the_webview_loader() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let exe = root.join("Battlefront Command.exe");
        let kit = root.join("Battlefront Family");
        fs::write(&exe, b"manager").unwrap();
        assert!(export_player(&exe, root, "Family").is_err());
        assert!(!kit.exists());
        fs::write(root.join("WebView2Loader.dll"), b"loader").unwrap();
        export_player(&exe, root, "Family").unwrap();
        assert_eq!(fs::read(kit.join("WebView2Loader.dll")).unwrap(), b"loader");
        assert_eq!(
            fs::read(kit.join("Battlefront Play.exe")).unwrap(),
            b"manager"
        );
        assert!(export_player(&exe, root, "Other").is_err());
        assert_eq!(
            fs::read_to_string(kit.join("Family LAN.txt")).unwrap(),
            "Family"
        );
    }
    /// Manual integration check. Starts the licensed game in Steam, leaves
    /// the player open and closes only the test's own dedicated child.
    #[test]
    #[ignore = "requires a signed-in Steam desktop with Battlefront installed and closed"]
    fn live_pair_smoke_test() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = Manager::new(dir.path().join("test.json"), false);
        let exe = m.exe().unwrap();
        assert!(
            session::processes(&exe).is_empty(),
            "Close all Battlefront windows before the test"
        );
        let c = Config::default();
        let request = Request {
            action: "both".into(),
            config: Some(c.clone()),
            recover: false,
        };
        println!("{}", m.handle(request).unwrap());
        while m.waiting.is_some() {
            thread::sleep(std::time::Duration::from_secs(1));
            let message = m.advance().unwrap();
            if !message.is_empty() {
                println!("{message}")
            }
        }
        let client = m.client_pid.expect("Missing player");
        let host = m.host.as_ref().unwrap().process.id();
        println!("Player {client}, server {host}");
        assert_ne!(host, client);
        let mut ready = false;
        for _ in 0..100 {
            if lan::listening(host) {
                ready = true;
                break;
            }
            if let Some(code) = m.host.as_mut().unwrap().process.try_wait().unwrap() {
                panic!("Dedicated game exited during startup: {code}")
            }
            thread::sleep(std::time::Duration::from_secs(1));
        }
        let server_exe = m.server_exe().unwrap();
        let reconnected = ready && session::reconnect(host, &server_exe, &c).is_some();
        let player_before = session::processes(&exe).contains(&client);
        let refused_player = session::reconnect(client, &exe, &c).is_none();
        println!(
            "Both LAN ports open = {ready}, recognized host = {reconnected}, excluded player = {refused_player}"
        );
        m.stop().unwrap();
        let remaining = session::processes(&exe);
        assert!(!session::processes(&server_exe).contains(&host));
        assert!(
            player_before && remaining.contains(&client),
            "Player must survive server shutdown"
        );
        println!("Player still running after stopping the server");
        assert!(ready && reconnected && refused_player);
    }
}

#[cfg(test)]
#[path = "gog_tests.rs"]
mod gog_tests;
