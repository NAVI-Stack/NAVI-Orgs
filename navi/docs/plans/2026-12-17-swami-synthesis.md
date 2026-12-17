# NAVI Orgs × SWami synthesis plan

Date: 2026-12-17 · Status: phase 0 done, all decisions recorded, phase 1 next · Branch: `develop`

Bring SWami's strengths into NAVI Orgs: its security, human-in-the-loop, resilience and Aevex fit, plus OpenCode v2 server mode. Build it as plugins and an external adapter, so upstream Paperclip merges stay cheap. SWami source: `aevex-swami` (GitLab `base/enterpriseautomation/aevex-swami`).

## 1. Decisions

| ID | Decision |
|---|---|
| D1 | **Branches and location.**<br>`paperclip-main` (today's `master`) is a pure upstream mirror: fast-forward only, pushed by a scheduled sync job, protected, no force pushes.<br>`develop` takes upstream by merge PRs from `paperclip-main` (`sync/paperclip-YYYY-MM-DD`), previewed with `git merge-tree --write-tree` and gated on CI. Merge, never rebase.<br>All NAVI code lives under top-level `navi/` as its own pnpm workspace and lockfile. Upstream does the same for its sandbox-provider plugins.<br>Every upstream file NAVI edits is listed in `navi/CORE-PATCHES.md` with its reason and upstream PR link. |
| D2 | New standalone OpenCode v2 adapter **OpenCode-Orgs**: type `opencode_orgs`, package under `navi/adapters/opencode-orgs`. No port of the runner's v1 driver. |
| D3 | OpenCode permissions default to **ask**. Modes are switchable per agent, per run, or live:<br>• ask<br>• allow (routines may opt in)<br>• read-only/deny<br>• presets, e.g. "edit in workspace, ask for shell/network/git push"<br>Cards show **Allow once / Always allow / Deny** with an optional note. The note never changes the decision. Saved "always" rules can be listed and revoked. Every decision is logged. |
| D4 | Orgs keeps its own accounts and links other sign-in methods to them:<br>• generic **OIDC sign-in** (GitLab now; Keycloak, AD or Entra later)<br>• password sign-in kept as admin break-glass<br>• **built-in MFA on the password path**, so every way in uses MFA<br>The GitLab sign-in token may seed the user's GitLab credential. |
| D5 | Agents talk back through the Orgs API only (skill, run JWT, MCP tools). No SWami-style text tags. |
| D6 | JIRA and GitLab are on-ramps: import, plus short notes and status back. No two-way sync. |
| D7 | Dev boxes start as owner-scoped SSH environments. An Incus environment-driver plugin comes later. |
| D8 | "Remote authentication" means remote user sign-in, covered by D4. SWami's machine enrollment (dial-out tunnel) comes later with dev boxes. |
| D9 | Closed mode combines three things: an app egress guard, documented host and network controls, and an egress conformance test. |
| D10 | Attaching to an existing OpenCode server (e.g. SWami's) is supported but off by default. Orgs touches only sessions it created. |
| W1 | Desktop app: the OpenCode server stops when the app closes. An opt-in setting keeps it running and reattaches on next launch. |
| W2 | Security target is the **classified** baseline: RMF with the CNSSI 1253 classified overlays. This covers the NIST 800-53 and 800-171 technical controls. |
| W3 | **C.** On Windows desktops, agents run in a Linux container (or WSL distro) by default. Native Windows OpenCode server mode is the fallback where virtualization is blocked. The container path is built first. |

## 2. Findings

Verified:
- **Runner and OpenCode.** Upstream's native runner (`paperclip_runner`, driver `opencode_server`) already runs `opencode serve` on loopback. Its permission modes are allow / ask / deny, with durable "Input needed" cards, questions, and warm parking. But:
  - it pins **OpenCode v1.18.34** (v1 API);
  - release targets are linux and darwin only;
  - its default permission mode is `allow`.
- **CLI adapter.** `opencode_local` runs `opencode run --format json` with `dangerouslySkipPermissions: true` by default.
- **OpenCode v2 on Windows.** Probed v2.2.6 on Windows:
  - `opencode serve` runs as one process and enforces basic auth (401 without password).
  - `GET /api/info` works, and `taskkill /PID /T /F` stops the server cleanly.
  - The only shells offered were PowerShell and cmd.
- **OpenCode v2 API** (`/openapi.json`, 170 operations):
  - `PUT /api/session/{id}/environment` sets per-session env.
  - `permissions: [{action, resource, effect: allow|ask|deny}]` on `session.create` and `PATCH /api/session/{id}`, so permissions can change live.
  - Permission replies are `once|always|reject` plus an optional `message`.
  - `GET/PATCH/DELETE /api/permission/saved` manages saved rules.
  - Also present: `session.form.*`, `GET /api/event`, `experimental.mcp.add`.
- **Plugin SDK capabilities:** `webhooks.receive`, `api.routes.register`, `external.objects.*`, `jobs.schedule`, `environment.drivers.register`, `projects.git-credentials`, `ai.providers.provide`, `connectors.provide`, `agent.tools.register`, `http.outbound`, `issue.interactions.*`, `ui.*`. There are no auth-provider capabilities.
- **Security baseline.** Secrets are AES-encrypted with a master key (or kept in AWS SM). SSH strict host key checking defaults to true. CSP, redaction, auth rate limiting, run JWTs and company scoping are in place. The gaps:
  - telemetry is on by default (`telemetry.enabled ?? true`);
  - Sentry is enabled whenever a DSN is set;
  - quickstart uses `local_trusted`;
  - sandboxes install OpenCode with `curl | bash`, and `docker/agent-runtime/Dockerfile.opencode` installs `opencode-ai@latest` unpinned;
  - there is a large outbound connector catalog;
  - no SSO or MFA is enabled.
- **Task-level human-in-the-loop** exists: `ask_user_questions`, `request_confirmation`, checkbox and item verdicts, `request_decision_view`, approvals, and review/approval stages.
- **Spec → plan → implement** is SWami's development process (Superpowers), not a product feature. The product's equivalent is "Refine first".
- **This dev machine:** WSL2 is installed with only the `docker-desktop` distro. Docker Desktop 29.7.2 is running.

Phase 0 results (2026-12-17):
Phase 0 settled these (report: `agentworks/.agents/tasks/navi-orgs-phase0-2026-12-17/phase0-report.md`, which is gitignored):
- **CLI on v2: broken.** v2.2.6 rejects `--dir` and `--variant` before running. Everything else works:
  - env and `XDG_CONFIG_HOME` set on `opencode run` reach the shell tool, whether the run spawns its own server, attaches to a running `opencode service`, or uses `--standalone`;
  - no processes outlived a normal run or a `taskkill /T /F`;
  - v2 `--format json` parses with the existing parser, including usage and cost. A fixture is saved with the report.
- **v2 server API: confirmed at the API level.** Confirmed: `session.environment`, permission request / list / reply (once, always, reject), live `PATCH` of rulesets, saved-rule listing and removal, and runtime `experimental.mcp.add`.
  - Not yet qualified with a real model turn: the AI proxy key returned 401 (`token_not_found_in_db`) and `provider.no-route`.
  - `POST /api/session/{id}/shell` runs **without** raising a permission request, so it is a privileged path.
  - The `permission.replied` event does not carry the reply note.
- **Restart recovery: only the native runner reattaches** (PID and start-time evidence, then the same run resumes).
  - A live child of any other adapter is marked `process_detached` and blocked until an operator stops it.
  - A dead one fails with `process_lost`, and sessioned local adapters get one retry from scratch.
  - A standalone OpenCode-Orgs gets neither without new work.
- **Plugin loading: works.** `localPath` installs and `~/.paperclip/plugins` auto-discovery load code from outside the repo, offline at runtime.
  - A `navi/` workspace can't use `workspace:*` for `@paperclipai/plugin-sdk`, so it needs a pinned published version, a mirror, or a vendored copy.
  - Self-hosted installs have no `localPath` containment check (only cloud-managed ones do).
  - The stock `Dockerfile` doesn't copy `navi/`.
- **Egress: not clean with telemetry off.** The announcements feed (`pages.paperclip.ing`) is on by default (`PAPERCLIP_ANNOUNCEMENTS_ENABLED`). These are conditional and controlled separately:
  - feedback export, Sentry, OTLP and Cloud PostHog;
  - the OpenAI model catalog;
  - npm reinstall and install checks;
  - the CLI update check.
- **Auth.** There is **no account lockout**, only better-auth's per-IP rate limit (3 requests / 10 s on sign-in and sign-up). It is in memory, off outside `authenticated` mode, and collapses to one shared bucket behind an unconfigured proxy.
  - `genericOAuth` (OIDC) is config-only and not yet wired.
  - Two-factor needs a schema migration.
  - Passkey isn't in the dependency set.
- **Container (W3): works.** The v2.2.6 official Linux archive runs `opencode serve` in Docker, reachable from Windows on `127.0.0.1`-published ports with the password. The container reaches Windows-host services via `host.docker.internal`.
  - The image builds offline with `--network=none`.
  - The release `SHA256SUMS` matches but is unsigned.
  - Upstream `Dockerfile.opencode` resolves `opencode-ai@latest` to v1.19.6, so it isn't usable.
- **Orgs on native Windows: startup blocked by line endings.** The migration integrity guard (`packages/db/src/client.ts:1098-1107`) hashes migration SQL with SHA-256. This clone uses `core.autocrlf=true`, and migrations check out CRLF (`i/lf w/crlf`), so the hash mismatches and startup throws before listen. The fix is a `.gitattributes` rule (`*.sql text eol=lf`) or line-ending-normalized hashing. It belongs in the native-Windows desktop fixes and is worth upstreaming.

## 3. Architecture

```
navi/
  adapters/opencode-orgs/      OpenCode v2 adapter (managed + attach)
  plugins/gitlab/              git credentials, open-MR tool, MR detection, webhook, issue/MR import
  plugins/jira-dc/             import, polling, notes back, per-user PATs
  plugins/ai-proxy/            LiteLLM provider, per-user key, sole model endpoint in closed mode
  plugins/live/                session wall, cross-run "needs you" rail, interrupt, queued messages
  plugins/spec-plan-implement/ optional team template + skill
  plugins/incus-devbox/        later (D7)
  profiles/closed/             config baseline, egress conformance test, host/network control guide
  docs/
  CORE-PATCHES.md
```

**Core seams.** These are the only upstream edits, each generic and offered upstream:
1. **Egress policy.** A deny-by-default outbound allowlist enforced at startup on fetch/undici and http(s) agents. Plugin `http.outbound` is checked against the same list. UI CSP `connect-src` is set to self.
2. **OIDC sign-in.** better-auth `genericOAuth` configured from env.
3. **Built-in MFA.** The better-auth two-factor plugin. It needs a schema migration (`user.twoFactorEnabled` plus a `twoFactor` table).
4. **Account lockout (AC-7).** New code: better-auth has no lockout primitive. Also configure trusted proxies so the rate limit is per client.
5. **Run reattach after restart (P1).** Adapters declare a reattach capability, and recovery calls it instead of blocking or retrying the run.
6. **Windows line endings.** `.gitattributes` `eol=lf` for migration SQL, or normalized hashing.

**OpenCode-Orgs**
- **Managed mode.** One long-lived `opencode serve` per host, on loopback with a random password. It is reached directly or over SSH, and on reconnect it resyncs messages, forms and permissions before resubscribing to events.
- **Attach mode.** Uses an existing server, off by default. Orgs creates sessions only in its own directories.
- **Per-run credentials.** Delivered with `session.environment`. Tools are offered over MCP so talk-back doesn't depend on the shell.
- **Permissions.** Set as per-session rulesets and switched live. OpenCode permission requests become Orgs runtime-request cards; forms become question cards. Answering a question only resumes the agent.
- **Run end.** A run ends when its session goes idle. The outcome comes from upstream's structured finish output, with a `RESULT: pass|fail` text fallback.
- **Usage** is read through the API. If it can't be read, the run is marked `unpriced` and an alert is raised.
- **Pinning.** The OpenCode binary is pinned and checksummed per environment, with a qualification smoke test on every upgrade.

**ATO-ready baseline (W2).**
- **Crypto:** FIPS 140-3 validated, i.e. Node on FIPS OpenSSL. Existing AES-GCM/HKDF use is already approved.
- **Access:** MFA on all accounts (IA-2), account lockout (AC-7, new code, matching SWami's 5 failures → 15 min), session timeout and system-use banner (AC-8/11/12).
- **Audit:** an audit record of every permission decision (AU). Export is local (files or syslog) for a host-side forwarder to ship to the SIEM, so the app makes no outbound call for it (P2).
- **Supply chain:** SBOM, plus pinned and offline-installable dependencies and images (SR/SA).
- **Boundary:** egress boundary (SC-7), TLS (SC-8), encryption at rest (SC-28).
- **Models:** only authorized on-prem endpoints, via the AI proxy.

## 4. v2 CLI risk mitigations (`opencode_local`)

1. Detect the version in the environment test and choose the v1 or v2 flag set. Fail closed on an unknown major version.
2. v2 flag set: always `--standalone`, `--model provider/model#variant`, and the working directory set by process cwd.
3. Own the process tree: a Job Object on Windows, a process group elsewhere. After each run, kill or fail on any stray OpenCode process.
4. Run parser tests against recorded v1 and v2 fixtures. When usage can't be parsed, mark the run `unpriced` and alert.
5. Pin and checksum the binary, with a smoke test on every upgrade.
6. OpenCode-Orgs is the main v2 path. Offer fixes 1–5 upstream.

## 5. Human-in-the-loop mapping

| SWami | Orgs |
|---|---|
| Permission request | Runtime-request card: Allow once / Always allow / Deny + note |
| Question (form) | Question card; answering resumes the agent, it never approves anything |
| Question rail across sessions | `live` plugin page |
| Spawn proposals needing a click | `suggest_tasks` |
| Child question answered by parent or person, first answer wins | `resolverPolicy: anyone` |
| Refine first | Spec → plan → implement template: refine → `spec` doc → Approve button → `plan` doc → Approve → subtasks → review stage |

## 6. Windows desktop agents (W3: option C)

Running OpenCode inside Linux on the Windows machine, in a container or WSL distro, removes most Windows agent issues:
- agents get bash, so the skills work as-is;
- Linux paths and worktrees;
- POSIX process groups or container lifecycle;
- `--network none` plus an allowlisted proxy for closed mode.

To OpenCode-Orgs it is just another host. What it does not remove:
- The Orgs server still runs natively on Windows for the desktop app.
- Workspaces must live in the Linux filesystem (`/mnt/c` is slow and changes permissions and line endings). Reuse Orgs' SSH workspace round trip.
- Networking between agent and Orgs differs: WSL2 NAT needs mirrored mode or the host IP; Docker uses `host.docker.internal`.
- It needs virtualization and an admin install. Docker Desktop needs a paid license in larger organizations. Locked-down images may block it.
- Under W2, the container runtime and image join the authorization boundary and their STIGs apply.

Options:
- A. Native Windows only.
- B. Linux container (or WSL distro) as the local agent host, with native Windows server mode deferred.
- C. B as the default, with native Windows as the fallback where virtualization is blocked.

Decided: C, built as B first.

## 7. Phases

0. **Verify.** Done 2026-12-17 (section 2).
   - Follow-up 0b, once the AI proxy key works: qualify real model turns on v2. That covers tool-triggered permission requests, env seen by a model tool call, a pending request during a live `PATCH`, and MCP tool use.
1. **Closed profile:**
   - the egress seam, covering the whole inventory in section 2;
   - OIDC sign-in, TOTP MFA (with its migration), and AC-7 lockout;
   - trusted-proxy config;
   - plugin path containment;
   - secure defaults and the egress conformance test.

   In parallel, the native-Windows fixes for the desktop app, starting with migration line endings.
2. **OpenCode-Orgs managed mode:**
   - permission and question cards, and live mode switching;
   - reattach and resync on the P1 core seam;
   - finish outputs and accounting;
   - the pinned v2 image.

   Then the Windows container path per W3.
3. **GitLab plugin** and **AI proxy plugin**.
4. **JIRA DC plugin**, `live` plugin, spec → plan → implement template.
5. **Attach mode**, dev box and machine-enrollment plugins.

Verification uses Orgs' `pnpm verify`. Testing steps run in a Kiro workflow on GPT Luna.

## 8. Phase 0 follow-ups

Decisions (owner, 2026-12-17):

| ID | Decision |
|---|---|
| P1 | **Generic reattach seam in Core.** Adapters declare a reattach capability. Recovery calls it instead of marking `process_detached` or retrying from scratch, so an OpenCode-Orgs run survives an Orgs crash as the same run and resyncs. The seam is in `heartbeat/recovery.ts`, listed in `CORE-PATCHES.md`, and offered upstream. |
| P2 | **Closed mode turns off every non-allowlisted egress class**, including Sentry and OTLP. Audit and log export are written locally (files or syslog) for a host-side forwarder to ship. The app itself sends only to allowlisted business endpoints (GitLab, JIRA, AI proxy). |
| P3 | **Internal mirror of approved, internally signed artifacts** (npm packages, the OpenCode binary, base images). Closed builds pull only from the mirror. Development may use pinned public versions with checksums until the mirror exists. |
| P4 | **TOTP on the password (break-glass) path now, passkeys later.** Smart-card (CAC/PIV) MFA comes through the OIDC identity provider. |
| P5 | **NAVI plugins and adapters are baked into a NAVI image.** Under the closed profile, `localPath` installs are confined to that image's plugin root. |

Defaults applied (owner did not object):
- `opencode_local` v2: version-gated flags, `--standalone` by default.
- `POST /api/session/{id}/shell` is a privileged path: owner and admin only, audited, never exposed to agents.
- The permission reply note is stored in Orgs' own card and activity record, because the v2 event omits it.
- Runtime MCP registration is limited to Orgs-registered servers from an allowlist.
- Telemetry settings copy states what the toggle covers. Server and UI version checks join the CLI's update policy.
- AC-7 lockout is literal: 5 failures → 15 min, configurable, per account and per IP, with admin unlock and audit. Rate-limit and lockout state are DB-backed. Trusted proxies are required behind a proxy.
- A dedicated pinned v2 OpenCode image with in-build SHA-256 verification.
- Container contract: binds `0.0.0.0` inside the container network; the host publishes `127.0.0.1` only. A startup self-check covers `host.docker.internal`.
- `navi/` pins the published `@paperclipai/plugin-sdk` version that matches `develop`. Closed builds resolve it from the P3 source.
