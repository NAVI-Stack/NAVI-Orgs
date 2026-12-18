import { existsSync, rmSync } from "node:fs";
import net from "node:net";
import { setTimeout as delay } from "node:timers/promises";

/** True when something accepts a TCP connection on 127.0.0.1:`port`. */
export async function isLoopbackPortListening(port: number, timeoutMs = 1_000): Promise<boolean> {
  return await new Promise((resolve) => {
    const socket = net.connect({ host: "127.0.0.1", port });
    const done = (ok: boolean) => {
      socket.destroy();
      resolve(ok);
    };
    socket.setTimeout(timeoutMs, () => done(false));
    socket.once("connect", () => done(true));
    socket.once("error", () => done(false));
  });
}

/**
 * Removes a stale `postmaster.pid`. On Windows the file can stay locked for a moment
 * after the owning process exits, so removal is retried before giving up.
 */
export async function removeStalePostmasterPid(
  file: string,
  {
    attempts = 5,
    delayMs = 100,
    rm = rmSync,
  }: {
    attempts?: number;
    delayMs?: number;
    rm?: (file: string, options: { force: boolean }) => void;
  } = {},
): Promise<void> {
  if (!existsSync(file)) return;
  let lastError: unknown;
  for (let attempt = 1; attempt <= attempts; attempt += 1) {
    try {
      rm(file, { force: true });
      return;
    } catch (error) {
      lastError = error;
      if (attempt < attempts) await delay(delayMs);
    }
  }
  const detail = lastError instanceof Error ? lastError.message : String(lastError);
  throw new Error(
    `Failed to remove stale embedded PostgreSQL lock file at ${file}: ${detail}. Stop any old Paperclip/PostgreSQL process that may still hold it, then retry.`,
  );
}
