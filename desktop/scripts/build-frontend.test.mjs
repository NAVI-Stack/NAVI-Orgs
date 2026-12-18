import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildFrontend, extractCharacterSvg, extractOfflineCss } from "./build-frontend.mjs";

test("extracts the real offline assets and builds dist", () => {
  const dist = buildFrontend({
    root: join(process.cwd(), ".."),
    desktop: process.cwd(),
  });
  assert.match(readFileSync(join(dist, "offline.css"), "utf8"), /--offline-background/);
  assert.match(readFileSync(join(dist, "index.html"), "utf8"), /paperclip-offline-character/);
  assert.ok(readFileSync(join(dist, "shell.mjs"), "utf8"));
  assert.ok(readFileSync(join(dist, "view-model.mjs"), "utf8"));
});

test("extractors reject missing CSS and SVG while naming the source file", () => {
  assert.throws(() => extractOfflineCss("", "fixture.css"), /fixture\.css/);
  assert.throws(() => extractCharacterSvg("", "fixture.js"), /fixture\.js/);
  assert.equal(extractOfflineCss("/* offline-recovery:start */\nbody{}\n/* offline-recovery:end */", "fixture.css"), "body{}");
  assert.equal(extractCharacterSvg('<svg class="paperclip-offline-character"><path/></svg>', "fixture.js"), '<svg class="paperclip-offline-character"><path/></svg>');
});
