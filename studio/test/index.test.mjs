import test from "node:test";
import assert from "node:assert/strict";
import { releaseLabel } from "../src/index.js";

test("releaseLabel formats a validated release identifier", () => {
  assert.equal(releaseLabel({ projectId: "thermal-demo", revision: 4 }), "thermal-demo@r4");
});

test("releaseLabel rejects invalid metadata", () => {
  assert.throws(() => releaseLabel({ projectId: " ", revision: 1 }), /projectId/);
  assert.throws(() => releaseLabel({ projectId: "demo", revision: -1 }), /revision/);
});
