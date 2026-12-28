//! The window menu and the servers window (design B2.6).

use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::exec::EventSink;
use crate::flow::Event;
use crate::logger;

/// Menu item id of the top-level "Servers" item.
pub const SERVERS_ID: &str = "servers";
/// Menu item id of the top-level "Settings" item.
pub const SETTINGS_ID: &str = "settings";
/// Label of the owned servers window (also named in `capabilities/default.json`).
pub const SERVERS_LABEL: &str = "servers";
pub const SERVERS_TITLE: &str = "Servers";
pub const SERVERS_WIDTH: f64 = 440.0;
pub const SERVERS_HEIGHT: f64 = 560.0;

/// Sets the menu with the top-level "Servers" and "Settings" items on `main`. Call on the main
/// thread.
pub fn install(main: &WebviewWindow) -> tauri::Result<()> {
    let servers = MenuItem::with_id(main, SERVERS_ID, "Servers", true, None::<&str>)?;
    let settings = MenuItem::with_id(main, SETTINGS_ID, "Settings", true, None::<&str>)?;
    let menu = Menu::with_items(main, &[&servers, &settings])?;
    main.set_menu(menu)?;
    Ok(())
}

/// The shell event for a menu click, if it is ours.
pub fn event_for(id: &str) -> Option<Event> {
    match id {
        SERVERS_ID => Some(Event::ShowServers),
        SETTINGS_ID => Some(Event::ShowSettings),
        _ => None,
    }
}

/// Command-line flags that open the manager in the running app, exactly like the Servers and
/// Settings menu items. A second launch passes them on to the first instance.
pub const SERVERS_FLAG: &str = "--servers";
pub const SETTINGS_FLAG: &str = "--settings";

/// The shell event for the arguments of a second launch, if any is ours. The first argument is
/// the exe path and is skipped; the first flag wins.
pub fn event_for_args(args: &[String]) -> Option<Event> {
    args.iter().skip(1).find_map(|arg| match arg.as_str() {
        SERVERS_FLAG => Some(Event::ShowServers),
        SETTINGS_FLAG => Some(Event::ShowSettings),
        _ => None,
    })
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
