#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

pushd "$PROJECT_ROOT" >/dev/null

# Ensure target exists
if [ ! -f "$PROJECT_ROOT/target/release/libemacs_vtermrs.dylib" ] && [ ! -f "$PROJECT_ROOT/target/debug/libemacs_vtermrs.dylib" ]; then
	echo "[ERROR] Build artifacts not found. Run cargo build --release first." >&2
	popd >/dev/null
	exit 1
fi

# Run Elisp benchmark (backend comparison)
emacs -Q --batch \
	-L "$PROJECT_ROOT" \
	-L "$PROJECT_ROOT/test" \
	-l test/vterm-bench-compare.el

popd >/dev/null
