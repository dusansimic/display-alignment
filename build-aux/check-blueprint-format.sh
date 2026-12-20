#!/usr/bin/env bash
# SPDX-License-Identifier: BSD-2-Clause
# Fail when a Blueprint file is not formatted (exit code of `blueprint-compiler format`).
# Fix with: blueprint-compiler format -f src/ui/*.blp
set -euo pipefail
cd "$(dirname "$0")/.."
blueprint-compiler format --no-diff src/ui/*.blp
