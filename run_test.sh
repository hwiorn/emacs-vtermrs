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

# 3. Create symlink for vtermrs-module.so
ln -sf "$ARTIFACT" "$PROJECT_ROOT/vtermrs-module.so"

# 4. Run Test - vtermrs standalone
echo "Testing vtermrs loading in Emacs..."
emacs -Q -L "$PROJECT_ROOT" --batch \
	--eval "(condition-case err \
                (progn \
                  (require 'vtermrs) \
                  (message \"[SUCCESS] vtermrs loaded.\") \
                  (if (fboundp 'vtermrs--new) \
                      (message \"[SUCCESS] vtermrs--new is bound.\") \
                    (error \"vtermrs--new is NOT bound\"))) \
              (error (message \"[FAILURE] %s\" err) (kill-emacs 1)))"

# 5. Test vtermrs-compat (vterm compatibility layer)
echo ""
echo "Testing vtermrs-compat (vterm compatibility)..."
emacs -Q -L "$PROJECT_ROOT" --batch \
	--eval "(condition-case err
                (progn
                  (require 'vtermrs-compat)
                  (message \"[SUCCESS] vtermrs-compat loaded\")
                  (if (featurep 'vterm-module)
                      (message \"[SUCCESS] vterm-module feature provided\")
                    (error \"vterm-module feature NOT provided\"))
                  (if (fboundp 'vterm--new)
                      (message \"[SUCCESS] vterm--new is bound\")
                    (error \"vterm--new is NOT bound\"))
                  (if (fboundp 'vterm--update)
                      (message \"[SUCCESS] vterm--update is bound\")
                    (error \"vterm--update is NOT bound\"))
                  (if (fboundp 'vterm--redraw)
                      (message \"[SUCCESS] vterm--redraw is bound\")
                    (error \"vterm--redraw is NOT bound\"))
                  (if (fboundp 'vterm--write-input)
                      (message \"[SUCCESS] vterm--write-input is bound\")
                    (error \"vterm--write-input is NOT bound\"))
                  (if (fboundp 'vterm--set-size)
                      (message \"[SUCCESS] vterm--set-size is bound\")
                    (error \"vterm--set-size is NOT bound\"))
                  (message \"[SUCCESS] All vterm compatibility bindings verified!\"))
              (error (message \"[FAILURE] %s\" err) (kill-emacs 1)))"

# 6. Test vterm.el loads with vtermrs-compat
echo ""
echo "Testing vterm.el with vtermrs backend..."
emacs -Q -L "$PROJECT_ROOT" --batch \
	--eval "(condition-case err
                (progn
                  ;; Load compat first to provide vterm-module feature
                  (require 'vtermrs-compat)
                  ;; Now load vterm.el - it should use vtermrs backend
                  (require 'vterm)
                  (message \"[SUCCESS] vterm.el loaded with vtermrs backend\")
                  (if (fboundp 'vterm)
                      (message \"[SUCCESS] vterm command available\")
                    (error \"vterm command NOT available\")))
              (error (message \"[FAILURE] %s\" err) (kill-emacs 1)))"

# 7. Run ERT tests with vtermrs-compat
echo ""
echo "Running ERT tests..."
emacs -Q -L "$PROJECT_ROOT" -L "$PROJECT_ROOT/test" --batch \
	-l vtermrs-compat \
	-l ert \
	-l vterm-test.el \
	-f ert-run-tests-batch-and-exit
