#!/bin/bash
set -e

# 1. Detect OS
UNAME_S=$(uname -s)
if [ "$UNAME_S" = "Darwin" ]; then
	EXT="dylib"
else
	EXT="so"
fi

MODULE_NAME="vterm-module.so"
TARGET_LIB="target/debug/libemacs_vtermrs.$EXT"

echo "Building for $UNAME_S..."

# 2. Build
cargo build

# 3. Copy module
echo "Copying $TARGET_LIB to $MODULE_NAME..."
cp "$TARGET_LIB" "$MODULE_NAME"

# 4. Test with Emacs
echo "Testing module loading in Emacs..."
# We use --batch to run without GUI
# We check if 'vterm feature can be required and if vterm--new is defined
emacs -Q -L . --batch \
	--eval "(condition-case err \
                (progn \
                  (require 'vterm) \
                  (message \"vterm loaded successfully!\") \
                  (if (fboundp 'vterm--new) \
                      (message \"vterm--new is bound correctly\") \
                    (error \"vterm--new is NOT bound\"))) \
              (error (message \"Error loading vterm: %s\" err) (kill-emacs 1)))"

echo "Build and Test Successful."
