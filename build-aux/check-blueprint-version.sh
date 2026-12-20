#!/usr/bin/env bash
# SPDX-License-Identifier: BSD-2-Clause
# Fail clearly when the blueprint-compiler on PATH is not the pinned version.
set -euo pipefail
got=$(blueprint-compiler --version 2>/dev/null || echo missing)
if [ "$got" != "${BLUEPRINT_COMPILER_VERSION:?run through mise}" ]; then
  echo "error: blueprint-compiler is '$got' but $BLUEPRINT_COMPILER_VERSION is pinned (mise.toml)." >&2
  echo "       Run: mise run tools:blueprint   (and use 'mise exec' / mise-activated shell)" >&2
  exit 1
fi

# The Flatpak manifest must pin the same tag and commit as mise.toml.
manifest="$(dirname "$0")/me.dusansimic.DisplayAlignment.Devel.json"
read -r tag commit < <(python3 -c '
import json, sys
m = json.load(open(sys.argv[1]))
s = next(mod for mod in m["modules"] if isinstance(mod, dict) and mod.get("name") == "blueprint-compiler")["sources"][0]
print(s["tag"], s["commit"])' "$manifest")
if [ "$tag" != "v$BLUEPRINT_COMPILER_VERSION" ] || [ "$commit" != "${BLUEPRINT_COMPILER_COMMIT:?run through mise}" ]; then
  echo "error: Flatpak manifest pins blueprint-compiler $tag ($commit)," >&2
  echo "       but mise.toml pins v$BLUEPRINT_COMPILER_VERSION ($BLUEPRINT_COMPILER_COMMIT)." >&2
  exit 1
fi
