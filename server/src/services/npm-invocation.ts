import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

export interface NpmInvocation {
  command: string;
  args: string[];
}

export interface NpmInvocationDeps {
  platform: NodeJS.Platform;
  execPath: string;
  exists: (candidate: string) => boolean;
  run: (
    command: string,
    args: string[],
    options: { windowsHide: boolean; timeout: number },
  ) => Promise<{ stdout: string }>;
}

const defaultDeps: NpmInvocationDeps = {
  platform: process.platform,
  execPath: process.execPath,
  exists: existsSync,
  run: async (command, args, options) => {
    const { stdout } = await execFileAsync(command, args, options);
    return { stdout: String(stdout) };
  },
};

/**
 * How to run npm. Off Windows this is plain `npm`. On Windows `npm` is a `.cmd`
 * wrapper that needs a shell, which mangles arguments such as a package spec
 * containing `&`. This mirrors what `npm.cmd` does instead: run `npm-cli.js`
 * with the current Node, without a shell. A global npm installed under the npm
 * prefix (an upgraded npm) wins over the copy bundled next to Node.
 */
export async function npmInvocation(
  args: string[],
  deps: NpmInvocationDeps = defaultDeps,
): Promise<NpmInvocation> {
  if (deps.platform !== "win32") return { command: "npm", args };

  const win32 = path.win32;
  const binDir = win32.join(win32.dirname(deps.execPath), "node_modules", "npm", "bin");
  const bundledCli = win32.join(binDir, "npm-cli.js");
  if (!deps.exists(bundledCli)) {
    throw new Error(`npm was not found next to Node (${bundledCli}).`);
  }

  let npmCli = bundledCli;
  const prefixScript = win32.join(binDir, "npm-prefix.js");
  if (deps.exists(prefixScript)) {
    try {
      const { stdout } = await deps.run(deps.execPath, [prefixScript], { windowsHide: true, timeout: 10_000 });
      const prefix = stdout.split(/\r?\n/)[0]?.trim();
      if (prefix) {
        const prefixed = win32.join(prefix, "node_modules", "npm", "bin", "npm-cli.js");
        if (deps.exists(prefixed)) npmCli = prefixed;
      }
    } catch {
      // Fall back to the bundled npm.
    }
  }

  return { command: deps.execPath, args: [npmCli, ...args] };
}
