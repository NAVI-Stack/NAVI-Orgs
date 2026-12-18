//! The window menu and the servers window (design B2.6).

use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::exec::EventSink;
use crate::flow::Event;
use crate::logger;

/// Menu item id of the top-level "Servers" item.
pub const SERVERS_ID: &str = "servers";
/// Label of the owned servers window (also named in `capabilities/default.json`).
pub const SERVERS_LABEL: &str = "servers";
pub const SERVERS_TITLE: &str = "Servers";
pub const SERVERS_WIDTH: f64 = 440.0;
pub const SERVERS_HEIGHT: f64 = 560.0;

/// Sets the menu with one top-level "Servers" item on `main`. Call on the main thread.
pub fn install(main: &WebviewWindow) -> tauri::Result<()> {
    let item = MenuItem::with_id(main, SERVERS_ID, "Servers", true, None::<&str>)?;
    let menu = Menu::with_items(main, &[&item])?;
    main.set_menu(menu)?;
    Ok(())
}

/// The shell event for a menu click, if it is ours.
pub fn event_for(id: &str) -> Option<Event> {
    (id == SERVERS_ID).then_some(Event::ShowServers)
}

/// Builds the servers window. Blocks until the main thread has created it, so call it only from
/// a thread that holds no lock (`OpenServersWindow` is a deferred effect). Reports
/// `ServersWindowOpened`, or logs the error and reports `ServersWindowClosed`.
pub fn open_servers_window(app: &AppHandle, sink: &EventSink) {
    let Some(main) = app.get_webview_window("main") else {
        logger::error("the main window is missing; cannot open the servers window");
        sink(Event::ServersWindowClosed);
        return;
    };
    let built = WebviewWindowBuilder::new(app, SERVERS_LABEL, WebviewUrl::App("index.html".into()))
        .title(SERVERS_TITLE)
        .inner_size(SERVERS_WIDTH, SERVERS_HEIGHT)
        .resizable(false)
        .center()
        .parent(&main)
        .and_then(|builder| builder.build());
    match built {
        Ok(_) => sink(Event::ServersWindowOpened),
        Err(err) => {
            logger::error(format!("could not open the servers window: {err}"));
            sink(Event::ServersWindowClosed);
        }
    }
}
