import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import net from "node:net";
import { afterEach, describe, expect, it } from "vitest";
import { isLoopbackPortListening, removeStalePostmasterPid } from "./embedded-postgres-lock.js";

const servers: net.Server[] = [];
afterEach(async () => { await Promise.all(servers.splice(0).map((server) => new Promise<void>((resolve) => server.close(() => resolve())))); });

async function listeningServer() {
  const server = net.createServer();
  servers.push(server);
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", () => resolve()));
  return server;
}

describe("embedded PostgreSQL lock helpers", () => {
  it("detects closed and listening loopback ports", async () => {
    const server = await listeningServer();
    const address = server.address() as net.AddressInfo;
    expect(await isLoopbackPortListening(address.port)).toBe(true);
    await new Promise<void>((resolve) => server.close(() => resolve()));
    servers.splice(servers.indexOf(server), 1);
    expect(await isLoopbackPortListening(address.port, 50)).toBe(false);
  });
  it("retries lock removal", async () => {
    const lock = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "pg-lock-")), "postmaster.pid"); fs.writeFileSync(lock, "pid");
    let calls = 0;
    await expect(removeStalePostmasterPid(lock, { delayMs: 0, rm: () => { if (++calls < 3) throw new Error("busy"); } })).resolves.toBeUndefined();
    expect(calls).toBe(3);
  });
  it("reports the actionable error after five failures", async () => {
    const lock = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "pg-lock-")), "postmaster.pid"); fs.writeFileSync(lock, "pid");
    await expect(removeStalePostmasterPid(lock, { delayMs: 0, rm: () => { throw new Error("busy"); } })).rejects.toThrow(`Failed to remove stale embedded PostgreSQL lock file at ${lock}: busy. Stop any old Paperclip/PostgreSQL process`);
  });
});
