#!/usr/bin/env bash
# SPDX-License-Identifier: BSD-2-Clause
# Create the next annotated release tag from Conventional Commits.
# The tag is the only version source. This script never pushes.
#
# Usage: scripts/tag.sh [vX.Y.Z | vX.Y.Z-rc.N]
#   no argument: next version from `git cliff --bumped-version`
set -euo pipefail

TAG_RE='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-rc\.(0|[1-9][0-9]*))?$'

tag="${1:-}"
if [ -z "$tag" ]; then
  tag="$(git cliff --bumped-version)"
fi

if ! [[ "$tag" =~ $TAG_RE ]]; then
  echo "error: '$tag' is not vX.Y.Z or vX.Y.Z-rc.N" >&2
  exit 1
fi
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "error: tag $tag already exists" >&2
  exit 1
fi

notes="$(mktemp)"
trap 'rm -f "$notes"' EXIT
{
  echo "# Release notes for $tag. Lines starting with # are removed."
  echo "# This text is shown to users in GNOME Software: write it for users."
  echo
  git cliff --unreleased --tag "$tag" --strip all || true
} > "$notes"

git tag -a "$tag" -e -F "$notes" --cleanup=strip
echo "Created annotated tag $tag. Push it with: git push origin $tag"
