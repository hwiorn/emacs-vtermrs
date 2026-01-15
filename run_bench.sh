#!/bin/bash
set -e

PROJECT_ROOT="$(cd "$(dirname "$0")" && pwd)"

RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m'

echo -e "${BLUE}╔════════════════════════════════════════════════════════════════╗${NC}"
echo -e "${BLUE}║           VTERM RENDERING BENCHMARK SUITE                      ║${NC}"
echo -e "${BLUE}╚════════════════════════════════════════════════════════════════╝${NC}"
echo ""

if [ "$(uname)" == "Darwin" ]; then
	EXT="dylib"
else
	EXT="so"
fi

VTERMRS_RELEASE="$PROJECT_ROOT/target/release/libemacs_vtermrs.$EXT"
VTERMRS_DEBUG="$PROJECT_ROOT/target/debug/libemacs_vtermrs.$EXT"

if [ -f "$VTERMRS_RELEASE" ]; then
	BUILD_TYPE="release"
	VTERMRS_ARTIFACT="$VTERMRS_RELEASE"
elif [ -f "$VTERMRS_DEBUG" ]; then
	echo -e "${YELLOW}[WARN] Using debug build. Run 'cargo build --release' for accurate benchmarks.${NC}"
	BUILD_TYPE="debug"
	VTERMRS_ARTIFACT="$VTERMRS_DEBUG"
else
	echo -e "${RED}[ERROR] No vtermrs artifact found. Run 'cargo build' first.${NC}"
	exit 1
fi

echo -e "${GREEN}[INFO] Using $BUILD_TYPE build${NC}"
echo ""

pushd "$PROJECT_ROOT/target/$BUILD_TYPE" >/dev/null
ln -sf "libemacs_vtermrs.$EXT" vterm-module.so
popd >/dev/null

LIBVTERM_PATH=""
if [ -d "$HOME/.emacs.d/straight/build/vterm" ]; then
	LIBVTERM_PATH="$HOME/.emacs.d/straight/build/vterm"
elif [ -d "$HOME/.emacs.d/elpa/vterm-"* ]; then
	LIBVTERM_PATH=$(ls -d "$HOME/.emacs.d/elpa/vterm-"* 2>/dev/null | head -1)
fi

if [ -n "$LIBVTERM_PATH" ] && [ -f "$LIBVTERM_PATH/vterm-module.so" ]; then
	echo -e "${GREEN}[INFO] Found emacs-libvterm at: $LIBVTERM_PATH${NC}"
	HAS_LIBVTERM=1
else
	echo -e "${YELLOW}[INFO] emacs-libvterm not found. Skipping comparison tests.${NC}"
	HAS_LIBVTERM=0
fi

echo ""
echo -e "${BLUE}═══════════════════════════════════════════════════════════════════${NC}"
echo -e "${BLUE}  Running Benchmarks                                                ${NC}"
echo -e "${BLUE}═══════════════════════════════════════════════════════════════════${NC}"
echo ""

emacs -Q \
	-L "$PROJECT_ROOT" \
	-L "$PROJECT_ROOT/target/$BUILD_TYPE" \
	-L "$PROJECT_ROOT/benchmark" \
	--batch \
	-l ert \
	-l vterm-bench.el \
	-f ert-run-tests-batch-and-exit

echo ""
echo -e "${GREEN}╔════════════════════════════════════════════════════════════════╗${NC}"
echo -e "${GREEN}║                    BENCHMARK COMPLETE                          ║${NC}"
echo -e "${GREEN}╚════════════════════════════════════════════════════════════════╝${NC}"
