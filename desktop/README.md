# Paperclip desktop

A Tauri v2 shell for Paperclip. It connects to a Paperclip server it remembers, or starts a local one from this checkout and stops it when the app closes.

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

## Environment

The local server inherits the app's environment, so it behaves like `pnpm paperclipai run` from this checkout:

- `PAPERCLIP_CONFIG`, `PAPERCLIP_INSTANCE_ID`: select the instance.
- `DATABASE_URL`: use an external database instead of embedded Postgres.
- `PORT`: preferred port (a free port is still used when it is taken).
- `PAPERCLIP_HOME`: moves all instances.

The shell overrides two variables for the server it starts: `PAPERCLIP_API_URL` is removed, and `PAPERCLIP_OPEN_ON_LISTEN` is set to `false`.

## What the app stops on close

The app always stops the local server and database it started. For things it did not start:

- A local server that was already running: on close the app asks whether to stop it. The default is No.
- An embedded database that was already running: same prompt, default No.
- When the app can't tell who started the database (an external `DATABASE_URL`, a postmaster adopted without a pid file, or a failed ownership check), it doesn't prompt and leaves the database as upstream does.

Every process of the app's local server tree is in the job object. Helper processes the shell spawns use `CREATE_NO_WINDOW`, except the Ctrl+C helper, which is `DETACHED_PROCESS`.

## How a found server is stopped

Answering "Yes, stop it" sends Ctrl+C to the server's console through a helper mode of the app's exe, waits up to 90 s, then runs `taskkill /T` on the process tree. A server without a console is force-stopped right away.

Time bounds:

- Found database stop: up to 90 s (10 + 60 + 10 + 10).
- Found server stop: up to 105 s (5 + 90 + 10).
- The app's own server: graceful stop up to 90 s, then the job is terminated.

## Known limits

- The server code is located from the checkout the exe was built in; installed builds come with the packaging follow-up.
- The local server uses the Node installed on the machine; bundling Node is a follow-up.
- A reply computed while the main window was on the shell page can reach a document that has already navigated, if that document fell back to `postMessage` IPC (accepted; see the design's Deferred section).
- Closing the app during a first-run setup can interrupt onboarding, initdb or migrations after the 90 s graceful window.
