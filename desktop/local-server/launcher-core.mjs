// Launcher logic for the desktop shell's local server (design B2.3). Pure of upstream imports so it is testable with fakes.
import { execFile } from "node:child_process";
import { readFileSync } from "node:fs";

export const READY_PREFIX = "@@paperclip-desktop:ready ";
export const FOUND_PREFIX = "@@paperclip-desktop:found ";

export async function runLauncher({
  findRunningServer,
  loadRunCommand,
  describeDatabase,
  stdin,
  write,
  exit,
  runOptions = {},
}) {
  let server = null;
  let stopRequested = false;
  let stopping = false;
  const stop = async () => {
    if (stopping) return;
    stopping = true;
    try {
      await server?.shutdown?.("SIGTERM");
    } finally {
      exit(0);
    }
  };
  const onStdinClosed = () => {
    stopRequested = true;
    if (server) void stop();
  };
  stdin.on("end", onStdinClosed);
  stdin.on("close", onStdinClosed);
  stdin.on("error", onStdinClosed);
  stdin.resume();
  try {
    const found = await Promise.resolve()
      .then(() => findRunningServer())
      .catch(() => null);
    if (found) {
      write(`\n${FOUND_PREFIX}${JSON.stringify(found)}\n`);
      return exit(0); // never stopped by the launcher
    }
    if (stopRequested) return exit(0);
    const runCommand = await loadRunCommand();
    if (stopRequested) return exit(0);
    await runCommand({
      yes: true,
      ...runOptions,
      afterStart: async (started) => {
        server = started;
        const url = started.apiUrl.replace(/\/api\/?$/, "");
        const database = await Promise.resolve()
          .then(() => describeDatabase())
          .catch((error) => {
            write(`\n[desktop] database ownership unknown: ${error?.message ?? error}\n`);
            return null;
          });
        write(`\n${READY_PREFIX}${JSON.stringify({ url, database })}\n`);
        if (stopRequested) void stop();
      },
    });
  } catch (error) {
    write(`\n${String(error?.stack ?? error)}\n`);
    exit(1);
  }
}

/** EPERM means the process exists under another user, so it is alive. */
export function isAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return error?.code === "EPERM";
  }
}

/** Healthy only for a 2xx response whose body is a JSON object with a string `status`. */
export async function isPaperclipHealthy(url, { timeoutMs = 3000 } = {}) {
  try {
    const response = await fetch(new URL("/api/health", url), { signal: AbortSignal.timeout(timeoutMs) });
    if (response.status < 200 || response.status > 299) return false;
    const body = await response.json();
    return body !== null && typeof body === "object" && !Array.isArray(body) && typeof body.status === "string";
  } catch {
    return false;
  }
}

/** First line of postmaster.pid as a positive integer, else null. */
export function readPostmasterPid(file) {
  try {
    const first = readFileSync(file, "utf8").split(/\r?\n/, 1)[0].trim();
    if (!/^\d+$/.test(first)) return null;
    const pid = Number.parseInt(first, 10);
    return Number.isSafeInteger(pid) && pid > 0 ? pid : null;
  } catch {
    return null;
  }
}

/** Parses `netstat -ano` output for the pid listening on `port` (IPv4 and IPv6 rows). */
export function parseNetstatListening(output, port) {
  for (const line of String(output).split(/\r?\n/)) {
    const columns = line.trim().split(/\s+/);
    if (columns.length < 5 || columns[0]?.toUpperCase() !== "TCP") continue;
    const localAddress = columns[1] ?? "";
    const localPort = Number.parseInt(localAddress.slice(localAddress.lastIndexOf(":") + 1), 10);
    const state = columns.at(-2)?.toUpperCase();
    const pid = Number.parseInt(columns.at(-1) ?? "", 10);
    if (localPort === port && state === "LISTENING" && Number.isInteger(pid) && pid > 0) return pid;
  }
  return null;
}

function run(file, args, options) {
  return new Promise((resolve, reject) => {
    execFile(file, args, options, (error, stdout) => (error ? reject(error) : resolve(String(stdout))));
  });
}

/** Pid listening on `port`, or null. Rejects when the lookup itself fails. */
export async function defaultPortOwner(port) {
  if (!Number.isInteger(port) || port <= 0) return null;
  if (process.platform === "win32") {
    const stdout = await run("netstat", ["-ano"], { windowsHide: true, timeout: 5000 });
    return parseNetstatListening(stdout, port);
  }
  let stdout;
  try {
    stdout = await run("lsof", ["-nP", `-iTCP:${port}`, "-sTCP:LISTEN", "-t"], { timeout: 5000 });
  } catch (error) {
    if (error?.code === 1) return null; // lsof exits 1 when nothing matches
    throw error;
  }
  const first = stdout
    .split("\n")
    .map((line) => Number.parseInt(line.trim(), 10))
    .find((value) => Number.isInteger(value) && value > 0);
  return first ?? null;
}

/**
 * A recorded server counts as running only when its pid is alive, the URL is healthy,
 * and that pid owns the recorded port (a stale record whose pid was reused fails the last check).
 */
export async function findRunningServerFrom({ readRuntimeInfo, isAlive: alive, isHealthy, portOwner }) {
  const info = await readRuntimeInfo();
  if (!info) return null;
  if (!alive(info.pid)) return null;
  if (!(await isHealthy(info.dashboardUrl))) return null;
  let owner;
  try {
    owner = await portOwner(info.port);
  } catch {
    return null;
  }
  if (owner !== info.pid) return null;
  return { url: info.dashboardUrl, pid: info.pid };
}
