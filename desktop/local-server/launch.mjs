// Entry for the desktop shell's local server. argv[2] = repo root. Run with the tsx loader (--import).
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import {
  defaultPortOwner,
  findRunningServerFrom,
  isAlive,
  isPaperclipHealthy,
  readPostmasterPid,
  runLauncher,
} from "./launcher-core.mjs";

const root = resolve(process.argv[2] ?? "");
const load = (relative) => import(pathToFileURL(join(root, relative)).href);

await runLauncher({
  findRunningServer: async () => {
    const [{ readRuntimeInfo }, { resolvePaperclipInstanceId }] = await Promise.all([
      load("cli/src/runtime-info.ts"),
      load("cli/src/config/home.ts"),
    ]);
    return findRunningServerFrom({
      readRuntimeInfo: () => readRuntimeInfo(resolvePaperclipInstanceId()),
      isAlive,
      isHealthy: isPaperclipHealthy,
      portOwner: defaultPortOwner,
    });
  },
  loadRunCommand: async () => (await load("cli/src/commands/run.ts")).runCommand,
  describeDatabase: async () => {
    const { loadConfig } = await load("server/src/config.ts");
    const config = loadConfig();
    if (config.databaseUrl) return null;
    const dataDir = resolve(config.embeddedPostgresDataDir);
    return { dataDir, pid: readPostmasterPid(join(dataDir, "postmaster.pid")) };
  },
  stdin: process.stdin,
  write: (text) => process.stdout.write(text),
  exit: (code) => process.exit(code),
});
