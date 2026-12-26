# strata

Draws a git repo's history as a geologic cross-section, in the terminal or as an
interactive page.

The repo's top-level directories run left to right, and time runs from bottom to top. Each
commit on the main branch is a layer, as thick as the number of its lines that are still in
the code. Layers get thinner as later commits change or remove those lines.

```
cargo install git-strata
```

It needs `git`. The command is `strata`:

```
strata                          # draw the repo in the current directory
strata ../cached --at 2020-01-01
strata fossils -n 40            # the oldest lines still in the code
strata page -o strata.html      # the interactive page, one file, no server needed
strata data -o strata.json      # the same data as JSON
```

## Reading a section

- Color and pattern: the age of a layer, in the colors of the geologic time scale. An age is
  a day, week, month, quarter, or year, whichever gives at most 11 of them.
- Dotted lines: releases, read from the version in `Cargo.toml`, `package.json`, or
  `pyproject.toml`, or from tags if there isn't one.
- Wavy lines: big cleanups, where one commit removed at least 10% of the lines. Geologists
  call these unconformities.
- Shells (page only): a line of that age that is still in the code.
- Thickness: the square root of the number of lines, so small old layers stay visible.
  `--to-scale` (or the checkbox on the page) uses the number of lines instead.

The slopes between two parts are interpolated. The flat middle of each part is exact.

## What counts as the same line

A line keeps its age when its context is unchanged, when it is only re-indented or
re-wrapped (a trailing comma does not matter), when a block of it moves within or between
files, and when its file is renamed. Any change to its words makes a new line. `--plain`
turns the first of these rules into the only one, apart from renames, which is what
`git blame` does. Read that way, 99.6% of the 116,797 lines compared in `cached` get the
commit `git blame` gives them.

Lock files, minified files, SVGs, and vendored code are left out unless `--all` is given.
`--exclude GLOB` leaves out more.

## Sharing a page

`page` and `data` include up to 4 surviving lines per commit as examples. `--no-lines`
leaves them out. Commit subjects, directory names, and a link to the repo (for GitHub,
GitLab, and Codeberg origins) are always in there.

## In JavaScript

[`@jaemk/strata`](wasm/npm/README.md) on npm is the `strata-wasm` crate (`wasm/`) with a small
loader. It reads a repo from the pack git sends, in Node or a browser, and has the page to host.

## Hosting

Serve the npm package's `web/` as static files with a `data/` directory next to `index.html`:

```
data/index.json     # ["cached", "self_update"]
data/cached.json    # strata data ../cached -o data/cached.json
```

The page shows the first one, or the one named by `?repo=`.

With a server that answers these, visitors can also sign in with GitHub and draw their own
repos (`?repo=owner/name`). They are read in the browser, by `strata.wasm`:

| Path | Answer |
|------|--------|
| `api/me` | `{ login, wide, install }` signed in, `{ wider }` signed out, `null` for no sign in |
| `api/repos` | `[{ name, private }]`, the names as `owner/name` |
| `api/repo/<owner>/<name>` | `{ repo, name, url, head, tags: [[commit, tag]] }` |
| `api/pack/<owner>/<name>/<head>` | git's answer to a protocol v2 `fetch` of `head`, with `ofs-delta` |
| `login?with=&next=`, `logout` (`POST`) | a cookie, and its end |

- `wide` is a sign in with OAuth, `wider` offers one, and `install` is where the GitHub App is
  given repos.
- A refusal is `{ error, kind }`. The page shows `error`, and for the kind `signed_out` a link
  to sign in again.
- A pack may leave files out (`filter blob:limit=`), which are then not drawn. The page reads up
  to 100 MB of one.
- A content security policy needs `script-src 'self' 'wasm-unsafe-eval'`.

## Development

`make ci` formats, lints, and runs the Rust, page, and package tests. The tests build their own
repos and need `git`, `node`, `jq`, and `rustup target add wasm32-unknown-unknown`, no network.
`make crate` packs the crate and builds it from what it packed, and `make npm` builds the npm
package as `target/npm/jaemk-strata-VERSION.tgz`.

Merging a new `version` in `Cargo.toml` to `main` releases it: `.github/workflows/release.yml`
runs `make ci`, then publishes `git-strata` to crates.io and `@jaemk/strata` to npm after approval
in the `release` environment. The trusted publisher of both is GitHub Actions, `jaemk/strata`,
`release.yml`, environment `release`. A version that is already published is skipped.

The font is [Archivo](https://github.com/Omnibus-Type/Archivo), under the SIL Open Font
License (`web/OFL.txt`).
