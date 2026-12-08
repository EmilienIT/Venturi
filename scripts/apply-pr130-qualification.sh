#!/usr/bin/env bash
set -euo pipefail

git fetch --depth=2 --no-tags https://github.com/VenturiVideo/Venturi refs/pull/130/head
head=$(git rev-parse FETCH_HEAD)
test "$head" = 81db20f292efe3d501ca60bb0416aea596bf9c47
git cherry-pick --no-commit "$head"
git diff --cached --check
echo "Test source includes PR #130 at $head"
