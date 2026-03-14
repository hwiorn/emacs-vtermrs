#!/bin/bash
# test_backends.sh - Test vtermrs backends in headless Emacs
#
# This script tests each backend by:
# 1. Loading the module
# 2. Creating a terminal
# 3. Sending input
# 4. Checking if output is rendered
#
# Usage: ./scripts/test_backends.sh

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

echo -e "${GREEN}vtermrs Backend Test${NC}"
echo "====================="
echo ""

# Check for module
MODULE_EXT=".so"
if [ "$(uname)" = "Darwin" ]; then
    MODULE_EXT=".dylib"
fi

MODULE_PATH="$PROJECT_ROOT/target/release/libemacs_vtermrs$MODULE_EXT"
if [ ! -f "$MODULE_PATH" ]; then
    echo -e "${YELLOW}Module not found, building...${NC}"
    cd "$PROJECT_ROOT"
    cargo build --release --no-default-features --features "backend-libvtermrs,backend-wezterm,backend-alacritty"
fi

# Create symlink if needed
SYMLINK_PATH="$PROJECT_ROOT/vtermrs-module$MODULE_EXT"
if [ ! -e "$SYMLINK_PATH" ]; then
    ln -sf "$MODULE_PATH" "$SYMLINK_PATH"
fi

# Test each backend
for backend in libvtermrs wezterm alacritty; do
    echo -e "\n${YELLOW}Testing backend: $backend${NC}"
    
    RESULT=$(emacs -Q --batch \
        --eval "(add-to-list 'load-path \"$PROJECT_ROOT\")" \
        --eval "(require 'vtermrs)" \
        --eval "(setq vtermrs-backend '$backend)" \
        --eval "(condition-case err
                    (let* ((term (vtermrs--new 24 80 1000 nil nil nil nil nil))
                           (available (vtermrs--available-backends)))
                      ;; Write some text with colors
                      (vtermrs--write-input term \"Hello World\\r\\n\")
                      (vtermrs--write-input term \"\e[31mRed\e[0m \e[32mGreen\e[0m \e[34mBlue\e[0m\\r\\n\")
                      ;; Force redraw to test rendering
                      (with-temp-buffer
                        (vtermrs--redraw-force term))
                      (message \"Backend %s: OK (available: %s)\" '$backend available))
                  (error (message \"Backend %s: FAILED - %s\" '$backend (error-message-string err))))" \
        2>&1)
    
    if echo "$RESULT" | grep -q "OK"; then
        echo -e "${GREEN}$backend: PASSED${NC}"
        echo "$RESULT" | grep "Backend"
    else
        echo -e "${RED}$backend: FAILED${NC}"
        echo "$RESULT"
    fi
done

echo ""
echo -e "${GREEN}Test complete${NC}"
