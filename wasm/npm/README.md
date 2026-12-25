# @jaemk/strata

[strata](https://github.com/jaemk/strata) compiled to WebAssembly: reads a repo's history from
the pack git sends, and gives its geologic cross-section. No dependencies.

```js
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { Reader } from "@jaemk/strata";

const wasm = readFileSync(fileURLToPath(import.meta.resolve("@jaemk/strata/strata.wasm")));
const reader = new Reader(await WebAssembly.compile(wasm));
for await (const piece of answer) reader.receive(piece);
const section = reader.draw({ name: "cached", url: null, head, tags: [] });
```

- `answer` is git's answer to a protocol v2 `fetch` of the commit `head`, with `ofs-delta`, such
  as the body of a `POST` to `<repo>/git-upload-pack`.
- `section` is what `strata data` writes. TypeScript types are included.
- It reads a large repo in seconds, so a page should call it from a worker.

## The page

`web/` is the whole page, to be served as static files:

- With `data/index.json` (`["cached"]`) and `data/cached.json` (from `strata data`) beside
  `index.html`, it shows those repos.
- With a server that answers the paths under
  [Hosting](https://github.com/jaemk/strata#hosting), visitors can sign in and draw their own.

MIT. The font is [Archivo](https://github.com/Omnibus-Type/Archivo), under the SIL Open Font
License (`web/OFL.txt`).
