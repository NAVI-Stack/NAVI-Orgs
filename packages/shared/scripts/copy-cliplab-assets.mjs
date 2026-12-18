// Cross-platform replacement for `mkdir -p dist/cliplab && cp ...` (cmd.exe has no `mkdir -p`/`cp`).
import { cpSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "dist", "cliplab");
mkdirSync(outDir, { recursive: true });
for (const file of ["LICENSE", "PROVENANCE.md"]) {
  cpSync(join(root, "src", "cliplab", file), join(outDir, file));
}
