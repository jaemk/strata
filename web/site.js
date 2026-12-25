// The hosted page: which repo to draw, and signing in with GitHub to draw your
// own. The examples in `data/` need no server but one for files. The rest is
// there when the server answers `api/me` (mono's `crates/strata`).

import { SECTIONS } from "./strata.js";

const $ = (id) => document.getElementById(id);
const number = new Intl.NumberFormat("en-US");

/** The section of the repo the address asks for. */
export async function load() {
  const [examples, me] = await Promise.all([json("data/index.json"), whoIs()]);
  const repos = me?.login ? await yours(me) : [];
  const asked = new URLSearchParams(location.search).get("repo");
  const name = asked || repos[0]?.name || examples[0];
  listRepos(name, repos, examples);
  showAccount(me, repos);
  placeSource();
  if (examples.includes(name)) return json(`data/${encodeURIComponent(name)}.json`);
  if (!/^[\w.-]+\/[\w.-]+$/.test(name)) return trouble(`There is no repo here named ${name}.`);
  if (!me?.login) return trouble(`Sign in to draw ${name}.`);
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

/** Your repos. Without an answer the examples still show. */
async function yours(me) {
  const response = await fetch("api/repos").catch(() => null);
  if (response?.ok) return response.json();
  // The session was over, or access was taken away at GitHub.
  if (response?.status === 401) delete me.login;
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
  select.addEventListener("change", () => {
    location.search = new URLSearchParams({ repo: select.value });
  });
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
      "Draw your own repos. They are read here in your browser, and the server keeps nothing of them.",
    );
    if (me.wider)
      account.append(
        " To choose none and reach all of them, ",
        signInLink("oauth", "sign in with OAuth"),
        ". GitHub offers that only with write access, which this site does not use.",
      );
    return;
  }
  account.append(`Signed in as ${me.login}. `);
  if (!me.wide && me.install) {
    if (!repos.length) account.append("The GitHub App cannot read any of your repos yet. ");
    account.append(link(me.install, repos.length ? "Choose repos" : "Choose which it can"), " ");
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
      out.textContent = "Signing out failed. Try again";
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

/** Has the worker fetch and read a repo, saying how far it is. */
function dig(name) {
  $("wait-name").textContent = name.split("/")[1];
  $("wait-for").textContent = "Asking GitHub for it";
  $("wait").hidden = false;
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
    worker.onerror = () => fail("This browser could not read the repo.");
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
    $("wait-for").textContent = `Fetching its history: ${(done / 1e6).toFixed(1)} MB`;
    return;
  }
  bar.max = Math.max(1, of);
  bar.value = done;
  $("wait-for").textContent =
    stage === "objects"
      ? `Unpacking ${number.format(done)} of ${number.format(of)} objects`
      : `Following every line through ${number.format(done)} of ${number.format(of)} commits`;
}
