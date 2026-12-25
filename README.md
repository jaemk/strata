# strata

Draws a git repo's history as a geologic cross-section, in the terminal or as an
interactive page.

Left to right are the parts of the repo (its top-level directories), bottom to top is
time. Each commit on the main line lays a bed as thick as the lines of it that are left.
Later commits wear the older beds away.

```
strata                          # draw the repo in the current directory
strata ../cached --at 2020-01-01
strata fossils -n 40            # the oldest lines still in the code
strata page -o strata.html      # the interactive page, one file, no server needed
strata data -o strata.json      # the same data as JSON
```

## Reading a section

- Color and pattern: the age of a bed, in the colors of the geologic time scale. An age is
  a day, week, month, quarter, or year, whichever gives at most 11 of them.
- Dotted lines: releases, read from the version in `Cargo.toml`, `package.json`, or
  `pyproject.toml`, else from tags.
- Wavy lines: unconformities. One commit removed at least 10% of the lines there were.
- Shells (page only): a line of that age that is still in the code.
- Thickness is the square root of the number of lines, so that small old beds still show.
  `--to-scale` (or the checkbox on the page) draws the lines themselves.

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

## Hosting

Serve `web/` as static files with a `data/` directory next to `index.html`:

```
data/index.json     # ["cached", "self_update"]
data/cached.json    # strata data ../cached -o data/cached.json
```

The page shows the first one, or the one named by `?repo=`.

## Development

`make ci` formats, lints, and runs the Rust and page tests. The tests build their own repos
and need `git` and `node`, no network.

The font is [Archivo](https://github.com/Omnibus-Type/Archivo), under the SIL Open Font
License (`web/OFL.txt`).
