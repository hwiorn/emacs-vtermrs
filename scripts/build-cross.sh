#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
cd "$PROJECT_ROOT"

TARGETS=(
    "x86_64-unknown-linux-musl"
    "aarch64-unknown-linux-musl"
    "x86_64-apple-darwin"
    "aarch64-apple-darwin"
)

FEATURES="backend-libvtermrs,backend-wezterm"

usage() {
    cat <<EOF
Usage: $0 [OPTIONS]

Cross-compile emacs-vtermrs for multiple platforms.

OPTIONS:
    -t, --target TARGET     Build for specific target (default: all)
    -f, --features FEATURES Cargo features (default: $FEATURES)
    -r, --release           Build in release mode (default)
    -d, --debug             Build in debug mode
    -h, --help              Show this help message

TARGETS:
    ${TARGETS[@]}

EXAMPLES:
    $0                                          # Build all targets in release mode
    $0 --target x86_64-unknown-linux-musl      # Build specific target
    $0 --debug                                  # Build all targets in debug mode
    $0 --features backend-libvtermrs           # Build with specific features

EOF
}

BUILD_MODE="release"
SELECTED_TARGETS=("${TARGETS[@]}")

while [[ $# -gt 0 ]]; do
    case $1 in
        -t|--target)
            SELECTED_TARGETS=("$2")
            shift 2
            ;;
        -f|--features)
            FEATURES="$2"
            shift 2
            ;;
        -r|--release)
            BUILD_MODE="release"
            shift
            ;;
        -d|--debug)
            BUILD_MODE="debug"
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Unknown option: $1"
            usage
            exit 1
            ;;
    esac
done

install_rust_target() {
    local target=$1
    echo "==> Installing Rust target: $target"
    rustup target add "$target" || true
}

install_cross_tools() {
    local target=$1
    
    case "$target" in
        *-linux-musl)
            if ! command -v musl-gcc &> /dev/null; then
                echo "==> Installing musl cross-compilation tools"
                if [[ "$OSTYPE" == "linux-gnu"* ]]; then
                    if command -v apt-get &> /dev/null; then
                        sudo apt-get update
                        sudo apt-get install -y musl-tools musl-dev
                    elif command -v dnf &> /dev/null; then
                        sudo dnf install -y musl-gcc musl-libc-static
                    fi
                elif [[ "$OSTYPE" == "darwin"* ]]; then
                    if command -v brew &> /dev/null; then
                        brew install filosottile/musl-cross/musl-cross
                    fi
                fi
            fi
            ;;
        aarch64-*-linux-*)
            if ! command -v aarch64-linux-gnu-gcc &> /dev/null; then
                echo "==> Installing aarch64 cross-compilation tools"
                if [[ "$OSTYPE" == "linux-gnu"* ]]; then
                    if command -v apt-get &> /dev/null; then
                        sudo apt-get update
                        sudo apt-get install -y gcc-aarch64-linux-gnu
                    fi
                fi
            fi
            ;;
    esac
}

build_target() {
    local target=$1
    local mode=$2
    
    echo ""
    echo "=========================================="
    echo "Building for: $target ($mode)"
    echo "Features: $FEATURES"
    echo "=========================================="
    
    install_rust_target "$target"
    install_cross_tools "$target"
    
    local cargo_args=(
        "build"
        "--target" "$target"
        "--no-default-features"
        "--features" "$FEATURES"
    )
    
    if [[ "$mode" == "release" ]]; then
        cargo_args+=("--release")
    fi
    
    if [[ "$target" == *"-apple-darwin" ]] && [[ "$OSTYPE" != "darwin"* ]]; then
        echo "WARNING: Cannot cross-compile to macOS from non-macOS host"
        echo "Skipping $target"
        return 0
    fi
    
    cargo "${cargo_args[@]}"
    
    local binary_dir="target/$target/$mode"
    local output_dir="dist/$target"
    mkdir -p "$output_dir"
    
    if [[ -f "$binary_dir/libemacs_vtermrs.so" ]]; then
        cp "$binary_dir/libemacs_vtermrs.so" "$output_dir/"
        echo "==> Copied: $output_dir/libemacs_vtermrs.so"
    fi
    
    if [[ -f "$binary_dir/libemacs_vtermrs.dylib" ]]; then
        cp "$binary_dir/libemacs_vtermrs.dylib" "$output_dir/"
        echo "==> Copied: $output_dir/libemacs_vtermrs.dylib"
    fi
    
    if [[ -f "$binary_dir/vtermrs-session-server" ]]; then
        cp "$binary_dir/vtermrs-session-server" "$output_dir/"
        echo "==> Copied: $output_dir/vtermrs-session-server"
    fi
    
    echo "==> Build complete: $target"
}

main() {
    echo "Cross-compilation build script for emacs-vtermrs"
    echo "Project root: $PROJECT_ROOT"
    echo "Build mode: $BUILD_MODE"
    echo "Targets: ${SELECTED_TARGETS[*]}"
    echo ""
    
    for target in "${SELECTED_TARGETS[@]}"; do
        build_target "$target" "$BUILD_MODE"
    done
    
    echo ""
    echo "=========================================="
    echo "All builds complete!"
    echo "=========================================="
    echo ""
    echo "Artifacts:"
    ls -lh dist/*/
}

main
