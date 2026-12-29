//! Paperclip desktop shell. Rust owns state, policy and process control; a static page renders
//! what Rust reports (design B0).

pub mod exec;
pub mod external;
pub mod flow;
pub mod history;
pub mod host;
pub mod job;
pub mod local_server;
pub mod logger;
pub mod menu;
pub mod probe;
pub mod proc;
pub mod server_url;
pub mod settings;
pub mod shell;

use std::sync::Arc;

use tauri::{Manager, RunEvent, WindowEvent};

use exec::TauriExec;
use flow::{Close, Event};
use history::History;
use host::WindowsHost;
use settings::SettingsFile;
use shell::Shell;

fn dispatch_from(app: &tauri::AppHandle, event: Event) {
    if let Some(shell) = app.try_state::<Arc<Shell>>() {
        if let Err(rejection) = shell.dispatch(event) {
            logger::info(format!("event rejected: {rejection:?}"));
        }
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        // Registered first so a second launch is detected before anything else starts.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let shutting_down = app
                .try_state::<Arc<Shell>>()
                .is_some_and(|shell| shell.model().close == Close::ShuttingDown);
            if shutting_down {
                return;
            }
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.show();
                let _ = main.unminimize();
                let _ = main.set_focus();
            }
            // A second launch with `--servers` or `--settings` opens the same thing as the
            // Servers or Settings menu item.
            if let Some(shell_event) = menu::event_for_args(&args) {
                dispatch_from(app, shell_event);
            }
        }))
        .on_menu_event(|app, event| {
            if let Some(shell_event) = menu::event_for(event.id().as_ref()) {
                dispatch_from(app, shell_event);
            }
        })
        .invoke_handler(tauri::generate_handler![
            shell::watch_state,
            shell::connect,
            shell::add_server,
            shell::remove_server,
            shell::set_settings,
            shell::set_tab
        ])
        .setup(|app| {
            if let Ok(dir) = app.path().app_log_dir() {
                logger::init(&dir);
            }
            let history = History::load(app.path().app_config_dir()?.join("servers.json"));
            let last = history.last();

            // Captured once, on the main thread: getters block when called off it (I8).
            let main = app
                .get_webview_window("main")
                .ok_or("the main window is missing")?;
            // Not `main.url()`: the webview still reports about:blank during setup.
            let use_https = app
                .config()
                .app
                .windows
                .iter()
                .find(|window| window.label == "main")
                .is_some_and(|window| window.use_https_scheme);
            let shell_url = exec::shell_page_url(use_https);

            menu::install(&main)?;

            // Log and config paths come from Tauri, never from %APPDATA% strings.
            let log_dir = app
                .path()
                .app_log_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("ing.paperclip.desktop"));
            let host = WindowsHost::new(local_server::repo_root(), log_dir);
            let exec = Arc::new(TauriExec::new(app.handle().clone(), main, shell_url, Box::new(host)));
            let settings_path = app.path().app_config_dir()?.join("settings.json");
            let settings = SettingsFile::at(&settings_path);
            let shell = Arc::new(Shell::with_settings(history, settings, exec.clone()));
            logger::info(format!(
                "settings loaded from {} ({}): {}",
                settings_path.display(),
                if settings_path.is_file() { "file present" } else { "no file, defaults" },
                shell.model().settings.summary()
            ));
            let weak = Arc::downgrade(&shell);
            exec.set_sink(Arc::new(move |event| {
                if let Some(shell) = weak.upgrade() {
                    if let Err(rejection) = shell.dispatch(event) {
                        logger::info(format!("event rejected: {rejection:?}"));
                    }
                }
            }));
            app.manage(shell.clone());

            if let Err(rejection) = shell.dispatch(Event::Launch(last)) {
                logger::error(format!("launch rejected: {rejection:?}"));
            }
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                logger::info("close requested");
                dispatch_from(window.app_handle(), Event::CloseRequested);
            }
            ("servers", WindowEvent::Destroyed) => {
                dispatch_from(window.app_handle(), Event::ServersWindowClosed);
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building the Paperclip desktop app");

    app.run(|handle, event| {
        // Keep the process alive until the shutdown thread calls `exit` with an explicit code.
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            let closing = handle
                .try_state::<Arc<Shell>>()
                .is_some_and(|shell| shell.close_requested());
            if closing {
                api.prevent_exit();
            }
        }
    });
}
