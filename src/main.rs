#![windows_subsystem = "windows"]
mod addons;
mod gog;
mod install;
mod lan;
mod manager;
mod rules;
mod session;
mod update;
use base64::{Engine, engine::general_purpose::STANDARD};
use bevy_app::{App, Update};
use bevy_ecs::schedule::IntoScheduleConfigs;
use manager::{Manager, Request};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

fn html() -> String {
    include_str!("../ui/index.html")
        .replace("/*STYLE*/", include_str!("../ui/style.css"))
        .replace("/*SCRIPT*/", include_str!("../ui/app.js"))
        .replace(
            "DUSK_IMAGE",
            &STANDARD.encode(include_bytes!("../ui/dusk.jpg")),
        )
}
fn main() {
    if let Err(e) = run() {
        rfd::MessageDialog::new()
            .set_title("Battlefront Command")
            .set_description(format!(
                "Could not start the dashboard. Check Microsoft Edge WebView2 Runtime.\n{e}"
            ))
            .show();
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let player = std::env::args().any(|a| a == "--client")
        || std::env::current_exe()?.file_stem().is_some_and(|n| {
            n.to_string_lossy()
                .to_lowercase()
                .starts_with("battlefront play")
        });
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA missing")?)
        .join("BattlefrontCommand");
    let mut app = App::new();
    app.insert_resource(Manager::new(
        dir.join(if player { "player.json" } else { "host.json" }),
        player,
    ))
    .add_systems(Update, (manager::dispatch, manager::monitor).chain());
    let events = EventLoopBuilder::<String>::with_user_event().build();
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title(if player {
            "Battlefront Play  |  Family LAN"
        } else {
            concat!(
                "Battlefront Command  |  Classic 2004  •  ",
                env!("CARGO_PKG_VERSION")
            )
        })
        .with_window_icon(Some(tao::window::Icon::from_rgba(
            include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec(),
            64,
            64,
        )?))
        .with_inner_size(LogicalSize::new(1200., 820.))
        .with_min_inner_size(LogicalSize::new(760., 540.))
        .build(&events)?;
    let mut context = WebContext::new(Some(dir.join("WebView")));
    // Allow the single embedded NavigateToString load. Reject subsequent navigation.
    let initial_load = std::cell::Cell::new(true);
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(html())
        .with_navigation_handler(move |_| initial_load.replace(false))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if req.body().len() < 16384 {
                let _ = proxy.send_event(req.into_body());
            }
        })
        .build(&window)?;
    let mut tick = Instant::now();
    events.run(move |event, _, flow| {
        let _keep = (&context, &window);
        let mut update = false;
        match event {
            Event::UserEvent(body) => {
                if let Ok(request) = serde_json::from_str::<Request>(&body) {
                    app.world_mut().resource_mut::<Manager>().pending = Some(request);
                    update = true;
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if app.world().resource::<Manager>().busy() {
                    let _ = web.evaluate_script("window.closeWarning()");
                } else {
                    *flow = ControlFlow::Exit;
                    return;
                }
            }
            Event::MainEventsCleared if Instant::now() >= tick => {
                tick = Instant::now() + Duration::from_millis(350);
                update = true;
            }
            _ => {}
        }
        if update {
            app.update();
            if app.world().resource::<Manager>().updater.restarting {
                *flow = ControlFlow::Exit;
                return;
            }
            if let Some(state) = app.world_mut().resource_mut::<Manager>().reply.take() {
                let _ = web.evaluate_script(&format!("window.receive({state})"));
            }
        }
        *flow = ControlFlow::WaitUntil(tick);
    });
}
