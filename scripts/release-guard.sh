#!/usr/bin/env bash
# SPDX-License-Identifier: BSD-2-Clause
# Release tag guard, used by .github/workflows/release.yml (and testable locally).
#
# Usage: scripts/release-guard.sh <tag>
# Run inside a clone that has all tags and the main branch.
# Environment:
#   MAIN_REF         ref that the tagged commit must be on (default: origin/main)
#   GITHUB_OUTPUT    when set, "version", "prerelease" and "previous" are appended to it
#
# Rules:
#   1. The tag is vX.Y.Z or vX.Y.Z-rc.N (SemVer, no leading zeros).
#   2. The tag is annotated (its message is the user-facing release text).
#   3. The tagged commit is on main.
#   4. X.Y.Z is higher than the last stable tag.
set -euo pipefail

TAG_RE='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-rc\.(0|[1-9][0-9]*))?$'
STABLE_RE='^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
main_ref="${MAIN_REF:-origin/main}"

fail() {
  echo "::error title=Release guard::$*" >&2
  exit 1
}

tag="${1:?usage: release-guard.sh <tag>}"

# 1. Format.
[[ "$tag" =~ $TAG_RE ]] || fail "'$tag' is not vX.Y.Z or vX.Y.Z-rc.N (for example v1.2.3 or v1.2.3-rc.1)."

# 2. Annotated: the ref points to a tag object, not directly to a commit.
kind="$(git cat-file -t "refs/tags/$tag" 2>/dev/null || true)"
[ "$kind" = tag ] || fail "'$tag' is not an annotated tag (found: ${kind:-no such tag}). Create it with: git tag -a $tag"
[ -n "$(git tag -l --format='%(contents:subject)' "$tag")" ] || fail "'$tag' has an empty message. The message is the release text."

# 3. On main.
git rev-parse -q --verify "$main_ref^{commit}" >/dev/null || fail "'$main_ref' not found. Fetch the main branch first."
git merge-base --is-ancestor "$tag^{commit}" "$main_ref" || fail "The commit of '$tag' is not on main ($main_ref)."

# 4. Higher than the last stable tag (annotated stable tags on main).
core="${tag#v}"
core="${core%%-*}"
previous=""
while IFS= read -r t; do
  [ "$t" = "$tag" ] && continue
  [[ "$t" =~ $STABLE_RE ]] || continue
  # Only real releases count: annotated tags on main. A rejected tag on another branch is ignored.
  [ "$(git cat-file -t "refs/tags/$t")" = tag ] || continue
  git merge-base --is-ancestor "$t^{commit}" "$main_ref" || continue
  previous="$t"
done < <(git tag -l 'v*' | sort -V)
if [ -n "$previous" ]; then
  top="$(printf '%s\n%s\n' "${previous#v}" "$core" | sort -V | tail -n1)"
  if [ "$core" = "${previous#v}" ] || [ "$top" != "$core" ]; then
    fail "Version $core is not higher than the last stable tag $previous."
  fi
fi

version="${tag#v}"
if [[ "$tag" =~ $STABLE_RE ]]; then prerelease=false; else prerelease=true; fi

echo "Tag $tag OK: version=$version prerelease=$prerelease previous=${previous:-none}"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    echo "version=$version"
    echo "prerelease=$prerelease"
    echo "previous=$previous"
  } >> "$GITHUB_OUTPUT"
fi
