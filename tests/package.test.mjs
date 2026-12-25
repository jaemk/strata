// The npm package, installed from its tarball: it has what it should, and it
// reads a pack to the same section as the command line reads from the clone.
// Needs `make npm build`.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

const file = (path) => fileURLToPath(new URL(path, import.meta.url));
const { version } = JSON.parse(readFileSync(file("../target/npm/package/package.json")));
let user, repo, module, Reader, resolve;

function git(args, input) {
  const who = { NAME: "A", EMAIL: "a@example.com" };
  const env = { ...process.env, GIT_PROTOCOL: "version=2", GIT_CONFIG_GLOBAL: "/dev/null" };
  for (const role of ["AUTHOR", "COMMITTER"])
    for (const [what, value] of Object.entries(who)) env[`GIT_${role}_${what}`] = value;
  return execFileSync("git", args, { cwd: repo, input, env });
}

before(async () => {
  user = mkdtempSync(join(tmpdir(), "user-"));
  writeFileSync(join(user, "package.json"), "{}");
  const tarball = file(`../target/npm/jaemk-strata-${version}.tgz`);
  const quiet = ["--offline", "--no-audit", "--no-fund", "--silent"];
  execFileSync("npm", ["install", ...quiet, tarball], { cwd: user });
  resolve = createRequire(join(user, "index.js")).resolve;
  ({ Reader } = await import(pathToFileURL(resolve("@jaemk/strata"))));
  module = await WebAssembly.compile(readFileSync(resolve("@jaemk/strata/strata.wasm")));

  repo = mkdtempSync(join(tmpdir(), "quarry-"));
  git(["init", "-q", "-b", "main"]);
  const lines = Array.from({ length: 50 }, (_, i) => `line number ${i}`);
  for (let round = 0; round < 12; round++) {
    lines[(round * 7) % 50] = `edited in ${round}, caf\u00e9`;
    writeFileSync(join(repo, "a.txt"), lines.join("\n"));
    git(["add", "-A"]);
    git(["commit", "-q", "-m", `round ${round}`]);
  }
  git(["repack", "-q", "-a", "-d", "-f"]);
});
after(() => {
  for (const dir of [user, repo]) if (dir) rmSync(dir, { recursive: true });
});

function answer(head) {
  const line = (text) => (text.length + 4).toString(16).padStart(4, "0") + text;
  const wanted = ["no-progress\n", "ofs-delta\n", `want ${head}\n`, "done\n"].map(line).join("");
  const request = `${line("command=fetch\n")}0001${wanted}0000`;
  return git(["upload-pack", "--stateless-rpc", "."], request);
}

test("the package has the page, the types, and the licenses", () => {
  const installed = join(user, "node_modules/@jaemk/strata");
  assert.deepEqual(readdirSync(installed).sort(), [
    "LICENSE",
    "README.md",
    "THIRD-PARTY-NOTICES",
    "package.json",
    "strata.d.ts",
    "web",
  ]);
  const page = readdirSync(join(installed, "web"));
  assert.ok(!page.some((name) => name.includes(".test.")), `${page}`);
  // Every file that one of them names is there.
  const named = /["']\.?\/?([\w-]+\.(?:js|css|wasm|woff2))["']/g;
  for (const name of page.filter((name) => /\.(html|js|css)$/.test(name)))
    for (const [, other] of readFileSync(join(installed, "web", name), "utf8").matchAll(named))
      assert.ok(page.includes(other), `${name} names ${other}`);
  assert.equal(resolve("@jaemk/strata/web/index.html"), join(installed, "web/index.html"));
  const notices = readFileSync(join(installed, "THIRD-PARTY-NOTICES"), "utf8");
  for (const crate of ["imara-diff", "miniz_oxide", "serde_json"])
    assert.ok(notices.includes(`${crate} `), crate);
  assert.ok(!notices.includes("clap"));
});

test("the wasm does not say where it was built", () => {
  const wasm = readFileSync(resolve("@jaemk/strata/strata.wasm"));
  assert.ok(wasm.includes("/cargo/registry/"));
  for (const place of [homedir(), file("..")]) assert.ok(!wasm.includes(place), place);
});

test("the package's section is the command line's", () => {
  const head = git(["rev-parse", "HEAD"]).toString().trim();
  const expected = JSON.parse(execFileSync(file("../target/release/strata"), ["data", repo]));
  const stages = new Set();
  const reader = new Reader(module, (stage) => stages.add(stage));
  const got = answer(head);
  for (let at = 0; at < got.length; at += 777) reader.receive(got.subarray(at, at + 777));
  const section = reader.draw({ name: expected.name, url: null, head, tags: [] });
  assert.deepEqual(section, expected);
  assert.equal(section.beds.length, 12);
  assert.ok(section.finds.some((find) => find.text.includes("caf\u00e9")));
  assert.deepEqual([...stages], [0, 1]);
});

test("what is wrong is said", () => {
  const head = "0".repeat(40);
  const reader = new Reader(module);
  assert.throws(() => reader.receive(new TextEncoder().encode("0013ERR not allowed")), {
    message: "GitHub said: not allowed",
  });
  assert.throws(() => new Reader(module).draw({ name: "x", url: null, head, tags: [] }), {
    message: "the pack is damaged: it ends too early",
  });
});
