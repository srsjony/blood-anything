#!/bin/sh
# Enable GitHub Actions CI for this repository.
#
# GitHub only accepts a workflow file from a token with the `workflow` scope.
# Run this once from a clone where `gh auth status` shows that scope:
#
#   gh auth refresh -h github.com -s workflow
#   sh ci/enable-ci.sh
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$root/.github/workflows"
cp "$root/ci/ci.yml.template" "$root/.github/workflows/ci.yml"
cd "$root"
git add .github/workflows/ci.yml
git commit -m "Add CI workflow: build, test, clippy, fmt, selftest"
git push
echo "CI enabled: .github/workflows/ci.yml"
