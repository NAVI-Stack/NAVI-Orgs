# Paperclip desktop

A Tauri v2 shell for Paperclip. It connects to a Paperclip server it remembers, or starts a local one from this checkout and, by default, stops it when the app closes.

`desktop/` is its own pnpm workspace (own `pnpm-workspace.yaml` and `pnpm-lock.yaml`), separate from the repository root workspace.

## Prerequisites

- Node.js >= 24.11 on `PATH` (the local server uses the installed Node)
- pnpm 9
- Rust with the `stable-x86_64-pc-windows-msvc` toolchain (pinned by `src-tauri/rust-toolchain.toml`)
- `pnpm install` run at the repository root, so the server's `tsx` loader exists

## Commands

Run from `desktop/`:

| Command | What it does |
| --- | --- |
| `pnpm install` | Installs the Tauri CLI. |
| `pnpm build:web` | Builds `dist/` from `src/` and the offline-recovery look of the Paperclip UI. |
| `pnpm dev` | `tauri dev`. |
| `pnpm build` | `tauri build --no-bundle`. |
| `pnpm test` | Frontend build, `node --test` over `scripts`, `src` and `local-server`, then `cargo test`. |

Run `cargo` only inside `src-tauri` (the Tauri CLI and `pnpm test` already do). The default rustup toolchain on this machine is the unusable gnu one; the pinned msvc toolchain applies only there. Build `dist/` before any `cargo build` or `cargo test`, because `tauri-codegen` fails when `frontendDist` is missing.

If `pnpm install` writes a lockfile outside `desktop/`, use `pnpm install --ignore-workspace` instead. (Not needed here: it writes only `desktop/pnpm-lock.yaml`.)

## Where things live

- App log: `%LOCALAPPDATA%\ing.paperclip.desktop\logs\desktop.log`
- Local server output: `%LOCALAPPDATA%\ing.paperclip.desktop\logs\local-server.log` (previous run kept as `local-server.previous.log`)
- Connection history: `%APPDATA%\ing.paperclip.desktop\servers.json`
- Settings: `%APPDATA%\ing.paperclip.desktop\settings.json` (`autoStartLocal`, `stopLocalOnClose`; both default to `true`)

## Environment

The local server inherits the app's environment, so it behaves like `pnpm paperclipai run` from this checkout:

- `PAPERCLIP_CONFIG`, `PAPERCLIP_INSTANCE_ID`: select the instance.
- `DATABASE_URL`: use an external database instead of embedded Postgres.
- `PAPERCLIP_HOME`: moves all instances.

The shell overrides three variables for the server it starts: `PAPERCLIP_API_URL` is removed, `PAPERCLIP_OPEN_ON_LISTEN` is set to `false`, and `PORT` is set to `3742`, replacing any `PORT` the app inherited.

## Port

The local server the app starts listens on port 3742. If 3742 is taken, the server uses the next free port, as it does for any requested port. This applies only to the server the app starts: Paperclip's own default (3100) is unchanged for `pnpm dev` and the CLI, and no file outside `desktop/` changes. A server that is already running is found through its `runtime-info.json` on whatever port it uses, so the app connects to a CLI server on 3100 as before.

## Local server on open and close

There is no close-time prompt. What happens on close depends on who started the local server:

- A local server (or embedded database) that was already running when the app looked is left running. The app just exits.
- The local server the app started is stopped in the background when the app closes. The window hides at once. The graceful stop takes up to 90 s, then the job is terminated.
- With the `stopLocalOnClose` setting off, the local server the app started keeps running after the app exits. The next launch finds it running and connects to it.

The `autoStartLocal` setting controls the launch: when the last server was the local one, the app starts or connects to it. With the setting off, the app opens on the Servers manager instead.

Every process of the app's local server tree is in the job object while the app runs, and every process the shell spawns uses `CREATE_NO_WINDOW`. With the default settings the app exits only after the launcher has exited and the job is empty; the job also kills any survivor when the app's process ends. Only the `stopLocalOnClose` setting off releases the job so the tree survives.

`desktop.log` records `settings loaded from <path> (...): ...` at start, `settings changed: ...` on each change, and a `closing: ...` line on close that names the `stopLocalOnClose` value the close followed. Check it first when a server tree is still running after the app closed.

The launcher's stdout and stderr go straight to `local-server.log` (no pipes), so a server that outlives the app never writes to a dead pipe. The app follows the file to see the ready line.

## Opening the Servers manager from outside

`paperclip-desktop.exe --servers` opens the Servers manager in the running app, like the Servers menu item. A second launch passes the flag to the first instance. The rendered checks use this to reach the native menu action.

## Known limits

- The server code is located from the checkout the exe was built in; installed builds come with the packaging follow-up.
- The local server uses the Node installed on the machine; bundling Node is a follow-up.
- A reply computed while the main window was on the shell page can reach a document that has already navigated, if that document fell back to `postMessage` IPC (accepted; see the design's Deferred section).
- Closing the app during a first-run setup can interrupt onboarding, initdb or migrations after the 90 s graceful window (unless the `stopLocalOnClose` setting is off).
