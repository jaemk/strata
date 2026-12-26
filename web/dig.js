// The worker of the hosted page: fetches a repo's history through the server
// and reads it here. What it drew is kept in the browser until the repo
// changes or its owner signs out.

import { Reader, SECTIONS } from "./strata.js";

/** The most that is fetched. The server stops there too. */
const MOST = 100e6;
const TOO_LARGE = "This repo is too large for the browser. You can still draw it with the strata command line tool.";

class Refusal extends Error {
  constructor(said, kind) {
    super(said);
    this.kind = kind;
  }
}

async function ask(path) {
  const response = await fetch(path);
  if (response.ok) return response;
  const { error, kind } = await response.json().catch(() => ({}));
  throw new Refusal(error ?? `Something went wrong on the server (error ${response.status}).`, kind);
}

async function dig(name) {
  const about = await (await ask(`api/repo/${name}`)).json();
  // There are no caches without https.
  const kept = await globalThis.caches?.open(SECTIONS);
  const address = `api/repo/${name}/section/${about.head}`;
  const before = await kept?.match(address);
  if (before) return before.json();

  // Begun together: most of the wait is GitHub packing the repo.
  const compiling = WebAssembly.compileStreaming(fetch("strata.wasm"));
  const [module, answer] = await Promise.all([compiling, ask(`api/pack/${about.repo}/${about.head}`)]);
  const stages = ["objects", "commits"];
  const reader = new Reader(module, (stage, done, of) =>
    postMessage({ stage: stages[stage], done, of }),
  );
  const pieces = answer.body.getReader();
  let got = 0;
  for (;;) {
    const { done, value } = await pieces.read();
    if (done) break;
    got += value.length;
    if (got > MOST) throw new Refusal(TOO_LARGE);
    reader.receive(value);
    postMessage({ stage: "fetch", done: got });
  }
  const section = reader.draw(about);

  // Only the latest of each repo.
  for (const old of (await kept?.keys()) ?? [])
    if (new URL(old.url).pathname.includes(`/api/repo/${name}/section/`)) await kept.delete(old);
  await kept?.put(address, Response.json(section)).catch(() => {});
  return section;
}

onmessage = async ({ data: name }) => {
  try {
    postMessage({ section: await dig(name) });
  } catch (error) {
    console.error(error);
    // It stops at once when there is no memory left.
    const said = error instanceof WebAssembly.RuntimeError ? TOO_LARGE : error.message;
    postMessage({ trouble: said, kind: error.kind });
  }
};
