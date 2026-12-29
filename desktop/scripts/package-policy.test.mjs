import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const packageJson = JSON.parse(readFileSync(join(process.cwd(), "package.json"), "utf8"));

test("desktop package is private and pins the supported Node engine", () => {
  assert.equal(packageJson.private, true);
  assert.equal(packageJson.engines?.node, ">=24.11.0");

  for (const section of [packageJson.dependencies, packageJson.devDependencies]) {
    const nodeTypes = section?.["@types/node"];
    if (nodeTypes !== undefined) {
      assert.match(nodeTypes, /^\^24(?:\.|$)/);
    }
  }
});
