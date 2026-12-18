// Builds desktop/dist from desktop/src plus the offline-recovery look of the Paperclip UI.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const desktopDir = join(dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = join(desktopDir, "..");

export const CSS_PATTERN = /\/\* offline-recovery:start \*\/([\s\S]*?)\/\* offline-recovery:end \*\//;
export const SVG_PATTERN = /<svg class="paperclip-offline-character"[\s\S]*?<\/svg>/;
export const CHARACTER_PLACEHOLDER = "<!-- offline-character -->";

/** Returns the trimmed CSS between the offline-recovery markers. Throws naming `fileName` when empty. */
export function extractOfflineCss(source, fileName = "ui/src/index.css") {
  const css = CSS_PATTERN.exec(source)?.[1]?.trim();
  if (!css) throw new Error(`${fileName}: no offline-recovery CSS found between the offline-recovery markers`);
  return css;
}

/** Returns the first offline character <svg>. Throws naming `fileName` when absent. */
export function extractCharacterSvg(source, fileName = "ui/public/sw.js") {
  const svg = SVG_PATTERN.exec(source)?.[0];
  if (!svg) throw new Error(`${fileName}: no paperclip-offline-character <svg> found`);
  return svg;
}

export function buildFrontend({ root = repoRoot, desktop = desktopDir } = {}) {
  const srcDir = join(desktop, "src");
  const distDir = join(desktop, "dist");
  const css = extractOfflineCss(readFileSync(join(root, "ui", "src", "index.css"), "utf8"), "ui/src/index.css");
  const svg = extractCharacterSvg(readFileSync(join(root, "ui", "public", "sw.js"), "utf8"), "ui/public/sw.js");

  rmSync(distDir, { recursive: true, force: true });
  mkdirSync(distDir, { recursive: true });
  cpSync(srcDir, distDir, { recursive: true, filter: (path) => !path.endsWith(".test.mjs") });

  writeFileSync(join(distDir, "offline.css"), `${css}\n`);
  const indexPath = join(distDir, "index.html");
  const html = readFileSync(indexPath, "utf8");
  if (!html.includes(CHARACTER_PLACEHOLDER)) {
    throw new Error(`${indexPath}: missing ${CHARACTER_PLACEHOLDER} placeholder`);
  }
  writeFileSync(indexPath, html.replace(CHARACTER_PLACEHOLDER, () => svg));
  return distDir;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  console.log(`built ${buildFrontend()}`);
}
