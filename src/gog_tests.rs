use super::*;

#[test]
fn independent_host_never_falls_back_to_steam() {
    let temp = tempfile::tempdir().unwrap();
    let mut m = Manager::new(temp.path().join("settings.json"), false);
    let gog = gog::fixture(&temp.path().join("GOG"));
    m.settings.game = None;
    m.settings.use_gog = Some(true);
    m.settings.separate_server = Some(gog.clone());
    assert_eq!(m.server_exe().unwrap(), gog);
    assert!(m.exe().is_err());
    let steam = gog::fixture(&temp.path().join("Steam"));
    fs::write(steam.with_file_name("steam_api.dll"), b"steam").unwrap();
    m.settings.game = Some(steam.clone());
    assert_eq!(m.exe().unwrap(), steam);
    for (action, expected) in [("server_default", &steam), ("server_gog", &gog)] {
        m.handle(Request {
            action: action.into(),
            config: None,
            recover: false,
        })
        .unwrap();
        assert_eq!(&m.server_exe().unwrap(), expected);
    }
    assert_eq!(
        Manager::new(m.file.clone(), false).server_exe().unwrap(),
        gog
    );
    fs::remove_file(gog).unwrap();
    assert!(m.server_exe().is_err());
    assert_eq!(m.exe().unwrap(), steam);
}

#[test]
fn v2_folder_setting_migrates() {
    let s: Settings = serde_json::from_str(r#"{"separate_server":"GOG/Battlefront.exe"}"#).unwrap();
    assert!(s.gog());
    assert!(!Settings::default().gog());
}

#[test]
#[ignore = "requires a GOG install and no running dedicated server"]
fn live_gog_server() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Manager::new(tmp.path().join("test.json"), false);
    m.handle(Request {
        action: "gog_detect".into(),
        config: None,
        recover: false,
    })
    .unwrap();
    let gog = m.server_exe().unwrap();
    assert!(m.settings.gog());
    let before = m
        .exe()
        .ok()
        .map(|p| session::processes(&p))
        .unwrap_or_default();
    println!(
        "Detected {:?}. Steam player PIDs before launch: {:?}",
        gog::version(&gog),
        before
    );
    assert!(session::processes(&gog).is_empty());
    m.handle(Request {
        action: "start".into(),
        config: Some(Config::default()),
        recover: false,
    })
    .unwrap();
    let pid = m.host.as_ref().unwrap().process.id();
    println!("GOG dedicated PID {pid}");
    let mut ready = false;
    for _ in 0..100 {
        if lan::listening(pid) {
            ready = true;
            break;
        }
        if let Some(code) = m.host.as_mut().unwrap().process.try_wait().unwrap() {
            panic!("GOG server closed with {code}")
        }
        thread::sleep(std::time::Duration::from_secs(1));
    }
    let own_path = session::processes(&gog).contains(&pid);
    let reconnected = ready && session::reconnect(pid, &gog, &m.settings.config).is_some();
    let during = m
        .exe()
        .ok()
        .map(|p| session::processes(&p))
        .unwrap_or_default();
    m.stop().unwrap();
    let after = m
        .exe()
        .ok()
        .map(|p| session::processes(&p))
        .unwrap_or_default();
    println!(
        "GOG image match = {own_path}, ports ready = {ready}, reconnect = {reconnected}, Steam players during and after = {during:?}, {after:?}"
    );
    assert!(own_path && ready && reconnected);
    assert_eq!(before, during);
    assert_eq!(before, after);
    assert!(!session::processes(&gog).contains(&pid));
}

#[test]
#[ignore = "read-only check of the current host profile and live dedicated server"]
fn inspect_running_gog() {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("BattlefrontCommand");
    let mut manager = Manager::new(dir.join("host.json"), false);
    assert!(manager.settings.gog());
    manager
        .handle(Request {
            action: "init".into(),
            config: None,
            recover: false,
        })
        .unwrap();
    let h = manager
        .host
        .as_ref()
        .expect("Expected a GOG server matching the saved game settings");
    assert!(h.ready && lan::listening(h.process.id()));
    println!(
        "Recognized running GOG server {} and local Steam player {:?}",
        h.process.id(),
        manager.client_pid
    );
}
