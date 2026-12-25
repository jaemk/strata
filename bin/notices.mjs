// Prints the licenses of the crates in strata.wasm, for the npm package:
//
//   node bin/notices.mjs > THIRD-PARTY-NOTICES

import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

function cargo(...args) {
  const cwd = fileURLToPath(new URL("..", import.meta.url));
  return execFileSync("cargo", [...args, "--locked"], { cwd, maxBuffer: 1 << 28 }).toString();
}

// `metadata` says where each crate is, but turns on the features of the command line tool too.
const { packages } = JSON.parse(cargo("metadata", "--format-version=1"));
const target = ["--target", "wasm32-unknown-unknown"];
const only = ["--edges", "normal,no-proc-macro", "--prefix", "none", "--no-dedupe"];
const tree = cargo("tree", "--package", "strata-wasm", ...target, ...only, "--format", "{p}");
const linked = [...new Set(tree.trim().split("\n"))].map((line) => {
  const [, name, version] = /^(\S+) v(\S+)/.exec(line);
  return packages.find((p) => p.name === name && p.version === version);
});

/** The MIT text where a crate offers a choice, else all it has. */
function texts({ name, manifest_path }) {
  const dir = dirname(manifest_path);
  const files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|unlicense|notice)/i.test(f));
  const mit = files.filter((f) => /mit/i.test(f));
  if (!files.length) throw new Error(`${name} has no license file`);
  return (mit.length ? mit : files).map((f) => readFileSync(join(dir, f), "utf8").trim());
}

const users = new Map();
for (const crate of linked) {
  if (crate.source === null) continue; // strata itself
  for (const text of texts(crate))
    users.set(text, [...(users.get(text) ?? []), `${crate.name} ${crate.version}`]);
}

console.log("strata.wasm contains the Rust standard library (MIT or Apache-2.0,");
console.log("https://github.com/rust-lang/rust) and the crates below.");
for (const [text, crates] of users)
  console.log(`\n${"=".repeat(80)}\n${crates.sort().join(", ")}\n\n${text}`);
