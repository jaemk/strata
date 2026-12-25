#!/bin/bash

# Build the @jaemk/strata npm package: wasm/npm/, the page in web/ with its
# built strata.wasm (`make wasm`), and the licenses. It is staged in
# OUT/package with the workspace's version, then packed to
# OUT/jaemk-strata-VERSION.tgz.
#
#   bin/npm-package.sh OUT

set -euo pipefail

out=${1:?output directory}
root=$(cd "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -n1)

mkdir -p "$out"
# Absolute: npm reads a bare relative path such as `npm-dist/package` as the
# GitHub repo `npm-dist/package`.
out=$(cd "$out" && pwd)
stage="$out/package"
rm -rf "$stage"
mkdir -p "$stage/web"

jq --arg v "$version" '.version = $v' "$root/wasm/npm/package.json" > "$stage/package.json"
node "$root/bin/notices.mjs" > "$stage/THIRD-PARTY-NOTICES"
install -m 644 "$root/wasm/npm/README.md" "$root/wasm/npm/strata.d.ts" "$root/LICENSE" "$stage/"
for file in "$root"/web/*; do
    case "$file" in
        *.test.mjs) ;;
        *) install -m 644 "$file" "$stage/web/" ;;
    esac
done
npm pack "$stage" --pack-destination "$out" --silent
