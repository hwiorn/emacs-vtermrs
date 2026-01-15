#!/bin/bash
set -e

# Project root directory
PROJECT_ROOT="$(cd "$(dirname "$0")" && pwd)"

# 1. Detect OS for extension
if [ "$(uname)" == "Darwin" ]; then
	EXT="dylib"
else
	EXT="so"
fi

# 2. Check artifact exists
ARTIFACT="$PROJECT_ROOT/target/debug/libemacs_vtermrs.$EXT"
if [ ! -f "$ARTIFACT" ]; then
	echo "Error: $ARTIFACT not found. Please run 'cargo build' first."
	exit 1
fi

# 3. Create symlink in target/debug for Emacs to find as vterm-module.so
pushd "$PROJECT_ROOT/target/debug" >/dev/null

ln -sf "libemacs_vtermrs.$EXT" vterm-module.so

# 4. Run Test (load vterm.el from project root)
echo "Testing vterm loading in Emacs..."
emacs -Q -L "$PROJECT_ROOT" -L . --batch \
	--eval "(condition-case err \
                (progn \
                  (require 'vterm) \
                  (message \"[SUCCESS] vterm loaded.\") \
                  (if (fboundp 'vterm--new) \
                      (message \"[SUCCESS] vterm--new is bound.\") \
                    (error \"vterm--new is NOT bound\"))) \
              (error (message \"[FAILURE] %s\" err) (kill-emacs 1)))"

popd >/dev/null
