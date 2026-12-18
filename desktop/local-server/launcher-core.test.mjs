import test from "node:test";
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { mkdtempSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { tmpdir } from "node:os";
import {
  FOUND_PREFIX,
  READY_PREFIX,
  findRunningServerFrom,
  isAlive,
  isPaperclipHealthy,
  parseNetstatListening,
  readPostmasterPid,
  runLauncher,
} from "./launcher-core.mjs";

function input() { const stream = new EventEmitter(); stream.resume = () => {}; return stream; }
function harness(overrides = {}) {
  const stdin = overrides.stdin ?? input();
  const output = [];
  const exits = [];
  return { stdin, output, exits, write: (line) => output.push(line), exit: (code) => exits.push(code), ...overrides };
}

test("found server writes found line, exits zero, and never starts", async () => {
  let loaded = false;
  const h = harness({ findRunningServer: async () => ({ url: "http://127.0.0.1:3000", pid: 8 }), loadRunCommand: async () => { loaded = true; } });
  await runLauncher(h);
  assert.equal(loaded, false);
  assert.equal(h.exits.at(-1), 0);
  assert.match(h.output.join(""), new RegExp(`${FOUND_PREFIX}.*127\\.0\\.0\\.1`));
});

test("stop during lookup exits without loading or running the server", async () => {
  let resolveLookup;
  let loaded = false;
  const h = harness({
    findRunningServer: () => new Promise((resolve) => { resolveLookup = resolve; }),
    loadRunCommand: async () => { loaded = true; },
  });
  const pending = runLauncher(h);
  await new Promise((resolve) => setImmediate(resolve));
  h.stdin.emit("end");
  resolveLookup(null);
  await pending;
  assert.equal(loaded, false);
  assert.equal(h.exits.at(-1), 0);
});

test("ready line includes database and stop after ready calls shutdown", async () => {
  let server;
  const h = harness({
    findRunningServer: async () => null,
    loadRunCommand: async () => async (options) => {
      server = { apiUrl: "http://localhost:4000/api", shutdown: async (signal) => { server.signal = signal; } };
      await options.afterStart(server);
      h.stdin.emit("end");
    },
    describeDatabase: () => ({ dataDir: "data", pid: 42 }),
  });
  await runLauncher(h);
  assert.match(h.output.join(""), new RegExp(`${READY_PREFIX}.*\"database\":\\{`));
  assert.equal(server.signal, "SIGTERM");
  assert.equal(h.exits.at(-1), 0);
});

test("describeDatabase failure reports database null and stop during startup shuts down after ready", async () => {
  let release;
  let server;
  const gate = new Promise((resolve) => { release = resolve; });
  const h = harness({
    findRunningServer: async () => null,
    describeDatabase: () => { throw new Error("database unavailable"); },
    loadRunCommand: async () => async (options) => {
      server = { apiUrl: "http://localhost:4001/api", shutdown: async () => { server.stopped = true; } };
      const started = options.afterStart(server);
      h.stdin.emit("end");
      await started;
      await gate;
    },
  });
  const pending = runLauncher(h);
  await new Promise((resolve) => setImmediate(resolve));
  release();
  await pending;
  assert.match(h.output.join(""), /database ownership unknown/);
  assert.match(h.output.join(""), new RegExp(`${READY_PREFIX}.*database\\":null`));
  assert.equal(server.stopped, true);
  assert.equal(h.exits.at(-1), 0);
});

test("run failures write the stack and exit one; run options pass through", async () => {
  let received;
  const h = harness({
    findRunningServer: async () => null,
    runOptions: { port: 4567 },
    loadRunCommand: async () => async (options) => { received = options; throw new Error("boom"); },
  });
  await runLauncher(h);
  assert.equal(received.port, 4567);
  assert.match(h.output.join(""), /Error: boom/);
  assert.equal(h.exits.at(-1), 1);
});

test("isAlive treats EPERM as alive and ESRCH as dead", () => {
  const original = process.kill;
  process.kill = (_pid, signal) => { assert.equal(signal, 0); const error = new Error(); error.code = process.env.TEST_ALIVE_CASE; throw error; };
  try {
    process.env.TEST_ALIVE_CASE = "EPERM";
    assert.equal(isAlive(4), true);
    process.env.TEST_ALIVE_CASE = "ESRCH";
    assert.equal(isAlive(4), false);
  } finally { process.kill = original; delete process.env.TEST_ALIVE_CASE; }
});

test("health accepts only 2xx JSON objects with string status and observes timeout", async () => {
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async (_url, options) => { assert.ok(options.signal); return { status: 200, json: async () => ({ status: "ok" }) }; };
    assert.equal(await isPaperclipHealthy("http://localhost:1"), true);
    globalThis.fetch = async () => ({ status: 200, json: async () => (["ok"]) });
    assert.equal(await isPaperclipHealthy("http://localhost:1"), false);
    globalThis.fetch = async () => ({ status: 500, json: async () => ({ status: "ok" }) });
    assert.equal(await isPaperclipHealthy("http://localhost:1"), false);
    globalThis.fetch = async () => { throw new Error("timeout"); };
    assert.equal(await isPaperclipHealthy("http://localhost:1", { timeoutMs: 1 }), false);
  } finally { globalThis.fetch = original; }
});

test("readPostmasterPid accepts a positive first line only", () => {
  const dir = mkdtempSync(join(tmpdir(), "paperclip-pid-"));
  const file = join(dir, "postmaster.pid");
  writeFileSync(file, "1234\nother"); assert.equal(readPostmasterPid(file), 1234);
  writeFileSync(file, "garbage\n123"); assert.equal(readPostmasterPid(file), null);
  assert.equal(readPostmasterPid(join(dir, "missing")), null);
});

test("port ownership checks reject stale or throwing owners", async () => {
  const base = { dashboardUrl: "http://localhost:3000", pid: 12, port: 3000 };
  const args = (owner) => ({ readRuntimeInfo: async () => base, isAlive: () => true, isHealthy: async () => true, portOwner: owner });
  assert.deepEqual(await findRunningServerFrom(args(async () => 99)), null);
  assert.deepEqual(await findRunningServerFrom(args(async () => 12)), { url: base.dashboardUrl, pid: 12 });
  assert.deepEqual(await findRunningServerFrom(args(async () => { throw new Error("netstat"); })), null);
});

test("parseNetstatListening handles IPv4, IPv6, wrong state, and other port", () => {
  const output = [
    "  TCP    127.0.0.1:3000    0.0.0.0:0    LISTENING    1234",
    "  TCP    [::1]:4000        [::]:0        LISTENING    5678",
    "  TCP    127.0.0.1:3000    0.0.0.0:0    ESTABLISHED  9999",
  ].join("\n");
  assert.equal(parseNetstatListening(output, 3000), 1234);
  assert.equal(parseNetstatListening(output, 4000), 5678);
  assert.equal(parseNetstatListening(output, 5000), null);
});
