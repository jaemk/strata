#!/bin/bash

# Publish the @jaemk/strata package TARBALL as VERSION. A version already on
# npm is skipped, so a release can be run again. The release workflow signs in
# with npm's trusted publishing; no npm token is stored anywhere.
#
#   bin/npm-publish.sh VERSION TARBALL

set -euo pipefail

version=${1:?version}
tarball=${2:?package tarball}
# Absolute, so npm cannot read the path as a GitHub `user/repo` shorthand.
tarball="$(cd "$(dirname "$tarball")" && pwd)/$(basename "$tarball")"

if [ "$(npm view "@jaemk/strata@$version" version 2>/dev/null || true)" = "$version" ]; then
    echo "@jaemk/strata@$version is already on npm - nothing to publish."
    exit 0
fi
npm publish "$tarball" --access public
echo "Published @jaemk/strata@$version"
