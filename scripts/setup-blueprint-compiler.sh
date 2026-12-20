#!/usr/bin/env bash
# SPDX-License-Identifier: BSD-2-Clause
# Provision the pinned blueprint-compiler into _tools/ (idempotent) and expose it as
# _tools/bin/blueprint-compiler. The pin lives in mise.toml ([env]) and must match the
# Flatpak manifest. It needs system python3-gobject (PyGObject) plus GTK4/libadwaita typelibs.
set -euo pipefail
cd "$(dirname "$0")/.."

: "${BLUEPRINT_COMPILER_VERSION:?run through mise (pin is in mise.toml)}"
: "${BLUEPRINT_COMPILER_COMMIT:?run through mise (pin is in mise.toml)}"

dir=_tools/blueprint-compiler
bin=_tools/bin/blueprint-compiler
url=https://gitlab.gnome.org/GNOME/blueprint-compiler.git

if [ ! -d "$dir/.git" ]; then
  mkdir -p _tools
  git init -q "$dir"
  git -C "$dir" remote add origin "$url"
fi
if [ "$(git -C "$dir" rev-parse -q --verify HEAD 2>/dev/null || true)" != "$BLUEPRINT_COMPILER_COMMIT" ]; then
  git -C "$dir" fetch -q --depth 1 origin "$BLUEPRINT_COMPILER_COMMIT"
  git -C "$dir" checkout -q --detach FETCH_HEAD
fi
head=$(git -C "$dir" rev-parse HEAD)
if [ "$head" != "$BLUEPRINT_COMPILER_COMMIT" ]; then
  echo "error: blueprint-compiler checkout is $head, expected $BLUEPRINT_COMPILER_COMMIT" >&2
  exit 1
fi

# Wrapper: always use the system python3, which is where PyGObject lives (a mise-managed
# python would not have it). A git checkout reports "uninstalled" for --version (the number is
# substituted by Meson at install time), so the wrapper answers --version with the pinned
# version; the checkout was just verified against the pinned commit.
mkdir -p _tools/bin
cat > "$bin" <<WRAP
#!/bin/sh
[ "\${1:-}" = "--version" ] && { echo "$BLUEPRINT_COMPILER_VERSION"; exit 0; }
py=/usr/bin/python3
[ -x "\$py" ] || py=python3
exec "\$py" "$PWD/$dir/blueprint-compiler.py" "\$@"
WRAP
chmod +x "$bin"

"$bin" --help >/dev/null  # smoke test: PyGObject and typelibs load
echo "blueprint-compiler $BLUEPRINT_COMPILER_VERSION ($head)"
