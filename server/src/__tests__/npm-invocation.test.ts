import { describe, expect, it } from "vitest";
import { npmInvocation } from "../services/npm-invocation.js";

describe("npmInvocation", () => {
  const base = "C:\\Node\\node.exe";
  it("uses npm off Windows", async () => {
    await expect(npmInvocation(["install"], { platform: "linux", execPath: base, exists: () => false, run: async () => ({ stdout: "" }) })).resolves.toEqual({ command: "npm", args: ["install"] });
  });
  it("uses bundled npm on Windows", async () => {
    const result = await npmInvocation(["install", "pkg&name"], { platform: "win32", execPath: base, exists: (p) => p.endsWith("npm-cli.js"), run: async () => ({ stdout: "" }) });
    expect(result.command).toBe(base);
    expect(result.args.at(-1)).toBe("pkg&name");
    expect(result.args[0]).toBe("C:\\Node\\node_modules\\npm\\bin\\npm-cli.js");
  });
  it("selects upgraded global npm, and falls back when prefix fails", async () => {
    const upgraded = "C:\\Global\\node_modules\\npm\\bin\\npm-cli.js";
    const exists = (p: string) => p.endsWith("npm-cli.js") || p.endsWith("npm-prefix.js");
    await expect(npmInvocation([], { platform: "win32", execPath: base, exists, run: async () => ({ stdout: "C:\\Global\r\n" }) })).resolves.toMatchObject({ args: [upgraded] });
    await expect(npmInvocation([], { platform: "win32", execPath: base, exists, run: async () => { throw new Error("bad prefix"); } })).resolves.toMatchObject({ args: ["C:\\Node\\node_modules\\npm\\bin\\npm-cli.js"] });
  });
  it("throws when bundled npm is missing", async () => {
    await expect(npmInvocation([], { platform: "win32", execPath: base, exists: () => false, run: async () => ({ stdout: "" }) })).rejects.toThrow("npm was not found next to Node");
  });
});
