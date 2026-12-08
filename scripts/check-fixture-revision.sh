#!/usr/bin/env bash
set -euo pipefail

probe="$PWD/scripts/probe-plugin-fixture.py"
git fetch --depth=1 --no-tags https://github.com/VenturiVideo/Venturi refs/pull/133/head
head=$(git rev-parse FETCH_HEAD)
test "$head" = 18b3ccdbfe14cfab878137bd761c22ddde34cb56
git worktree add --detach "$RUNNER_TEMP/plugin-fixture-probe" "$head"
cd "$RUNNER_TEMP/plugin-fixture-probe"
available=$(sysctl -n hw.logicalcpu)
export CARGO_BUILD_JOBS=$((available > 2 ? available - 2 : 1))
export CARGO_TARGET_DIR="$RUNNER_TEMP/plugin-fixture-target"
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
python3 -u "$probe"
