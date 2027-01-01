// The hosted page: which repo to draw, and signing in with GitHub to draw your
// own. The examples in `data/` need no server but one for files. The rest is
// there when the server answers `api/me` (mono's `crates/strata`).

import { SECTIONS } from "./strata.js";

const $ = (id) => document.getElementById(id);
const number = new Intl.NumberFormat("en-US");

/** The section of the repo the address asks for. */
export async function load() {
  const [examples, me] = await Promise.all([json("data/index.json"), whoIs()]);
  const asked = new URLSearchParams(location.search).get("repo");
  if (me?.login) wait(asked ?? "Your repos");
  const found = me?.login ? await yours(me) : [];
  const repos = found ?? [];
  const name = asked || repos[0]?.name || examples[0];
  listRepos(name, repos, examples);
  showAccount(me, found);
  placeSource();
  if (examples.includes(name)) return json(`data/${encodeURIComponent(name)}.json`);
  if (!/^[\w.-]+\/[\w.-]+$/.test(name)) return trouble(`There's no example called ${name}.`);
  if (!me?.login) return trouble(`Sign in to see ${name}.`);
  return dig(name);
}

async function json(path) {
  const response = await fetch(path);
  if (!response.ok) throw new Error(`${path}: ${response.status}`);
  return response.json();
}

/** Who is signed in (without a `login` if nobody is), or null where nobody can. */
async function whoIs() {
  const response = await fetch("api/me").catch(() => null);
  const answers = response?.headers.get("content-type")?.startsWith("application/json");
  return answers && response.ok ? response.json() : null;
}

/** Your repos, or null without an answer. The examples still show then. */
async function yours(me) {
  const response = await fetch("api/repos").catch(() => null);
  if (response?.ok) return response.json().catch(() => null);
  if (response?.status !== 401) return null;
  // The session was over, or access was taken away at GitHub.
  delete me.login;
  return [];
}

function listRepos(name, repos, examples) {
  const select = $("repo");
  const group = (label, options) => {
    if (!options.length) return;
    const group = document.createElement("optgroup");
    group.label = label;
    group.append(...options);
    select.append(group);
  };
  const option = (value, text = value) => new Option(text, value, false, value === name);
  if (![...repos.map((repo) => repo.name), ...examples].includes(name)) select.append(option(name));
  group(
    "Your repos",
    repos.map((repo) => option(repo.name, repo.private ? `${repo.name} (private)` : repo.name)),
  );
  group("Examples", examples.map((name) => option(name)));
  const go = () => (location.search = new URLSearchParams({ repo: select.value }));
  // Each arrow key changes the choice, so with the keyboard a button goes to it.
  let keys = false;
  select.addEventListener("keydown", () => (keys = true));
  select.addEventListener("pointerdown", () => (keys = false));
  select.addEventListener("change", () => {
    if (keys) $("go").hidden = select.value === name;
    else go();
  });
  $("go").addEventListener("click", go);
  $("source").hidden = select.length < 2 && !$("account").hasChildNodes();
}

function showAccount(me, repos) {
  if (!me) return;
  const account = $("account");
  $("source").hidden = false;
  if (!me.login) {
    const main = signInLink("app", "Sign in with GitHub");
    main.className = "sign-in";
    account.append(
      main,
      "See your own repos. Your code is processed in your browser and never stored on the server.",
    );
    if (me.wider)
      account.append(
        " You choose which repos to share. To share all of them at once, ",
        signInLink("oauth", "sign in with OAuth"),
        ". GitHub includes write access with that, but strata never changes anything.",
      );
    return;
  }
  account.append(`Signed in as ${me.login}. `);
  if (!repos)
    account.append("Your repos didn't load. ", link(location.href, "Try again"), " ");
  else if (!me.wide && me.install) {
    if (!repos.length) account.append("You haven't shared any repos with strata yet. ");
    account.append(link(me.install, "Choose repos"), " ");
  }
  const out = document.createElement("button");
  out.textContent = "Sign out";
  out.addEventListener("click", async () => {
    out.disabled = true;
    await globalThis.caches?.delete(SECTIONS).catch(() => {});
    const response = await fetch("logout", { method: "POST" }).catch(() => null);
    if (response?.ok) location.assign("./");
    else {
      out.disabled = false;
      out.textContent = "Couldn't sign out. Try again";
    }
  });
  account.append(out);
}

/** On a narrow page the panel is below the rock, and this goes above it. */
function placeSource() {
  const narrow = matchMedia("(max-width: 60rem)");
  const place = () => {
    if ($("trouble").hidden)
      (narrow.matches ? $("sheet") : document.querySelector("aside")).prepend($("source"));
  };
  narrow.addEventListener("change", place);
  place();
}

function link(to, text) {
  const node = document.createElement("a");
  node.href = to;
  node.textContent = text;
  return node;
}

function signInLink(way, text) {
  const next = location.pathname + location.search;
  return link(`login?${new URLSearchParams({ with: way, next })}`, text);
}

/** Says what is wrong in place of the section, over the choice of another. */
function trouble(said, way) {
  $("trouble").append(said);
  if (way) $("trouble").append(" ", way);
  $("trouble").after($("source"));
  throw new Error(said);
}

/** Says that GitHub is asked for `what`, a repo or something else. */
function wait(what) {
  $("wait-name").textContent = what.split("/").pop();
  $("wait-for").textContent = "Waiting for GitHub";
  $("wait").hidden = false;
}

/** Has the worker fetch and read a repo, saying how far it is. */
function dig(name) {
  wait(name);
  const worker = new Worker(new URL("dig.js", import.meta.url), { type: "module" });
  return new Promise((done, failed) => {
    const fail = (said, way) => {
      worker.terminate();
      try {
        trouble(said, way);
      } catch (error) {
        failed(error);
      }
    };
    worker.onerror = () => fail("Your browser couldn't read this repo.");
    worker.onmessage = ({ data }) => {
      if (data.section) {
        worker.terminate();
        done(data.section);
      } else if (data.trouble) {
        const signedOut = data.kind === "signed_out";
        fail(data.trouble, signedOut ? link(location.href, "Sign in again") : null);
      } else showProgress(data);
    };
    worker.postMessage(name);
  });
}

function showProgress({ stage, done, of }) {
  const bar = $("wait-bar");
  if (stage === "fetch") {
    bar.removeAttribute("value");
    $("wait-for").textContent = `Downloading the history: ${(done / 1e6).toFixed(1)} MB`;
    return;
  }
  bar.max = Math.max(1, of);
  bar.value = done;
  $("wait-for").textContent =
    stage === "objects"
      ? `Unpacking: ${number.format(done)} of ${number.format(of)} objects`
      : `Reading the history: ${number.format(done)} of ${number.format(of)} commits`;
}
