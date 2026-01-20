<p align="center">
  <img src="docs/logo.webp" alt="emacs-vtermrs logo" width="128" height="128">
</p>

<h1 align="center">emacs-vtermrs</h1>

<p align="center">
  <em>Pronounced: "vee-term-ers" or "vee-term-R-S"</em>
</p>

<p align="center">
  <strong>High-performance terminal emulator for Emacs, written in Rust</strong>
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> •
  <a href="#features">Features</a> •
  <a href="#installation">Installation</a> •
  <a href="#usage">Usage</a> •
  <a href="#backends">Backends</a> •
  <a href="#benchmarks">Benchmarks</a> •
  <a href="#contributing">Contributing</a>
</p>

---

## Quick Start

```bash
# 1. Build (no Zig required)
cargo build --release --no-default-features --features "backend-libvtermrs,backend-wezterm,backend-alacritty"

# 2. Add to Emacs config
echo '(add-to-list '\''load-path "/path/to/emacs-vtermrs")' >> ~/.emacs.d/init.el
echo '(require '\''vtermrs)' >> ~/.emacs.d/init.el

# 3. Run in Emacs
# M-x vtermrs
```

## Overview

**emacs-vtermrs** is a Rust rewrite of [emacs-libvterm](https://github.com/akermu/emacs-libvterm)'s C module, featuring:

- **Multiple VT backends**: libvterm(C), libvtermrs(Rust), wezterm, ghostty, alacritty (swappable at runtime)
- **SIMD-accelerated processing**: base64-simd, faster-hex for image/file protocols
- **O(1) ring buffer scrollback**: No more O(n) memmove operations
- **Modern terminal protocols**: OSC 52 (clipboard), OSC 8 (hyperlinks), iTerm2/Kitty image protocols, shell integration

## Why vtermrs over emacs-libvterm?

### Performance Improvements

| Aspect | emacs-libvterm | vtermrs | Improvement |
|--------|----------------|---------|-------------|
| **Scrollback push** | O(n) memmove | O(1) ring buffer | 10-100x faster for large scrollback |
| **Input processing** | 82K ops/s | 744K ops/s (ghostty) | **9.1x faster** |
| **Large output** | 11 MB/s | 51.7 MB/s (ghostty) | **4.7x faster** |
| **Unicode/Korean** | 5.6 MB/s | 32.7 MB/s (ghostty) | **5.9x faster** |
| **Base64 decode** | ~2 GB/s | 8-9 GB/s (SIMD) | **4x faster** |
| **Resize** | 47K ops/s | 289K ops/s (wezterm) | **6.2x faster** |

The original emacs-libvterm uses `memmove()` to shift the entire scrollback buffer on every new line, resulting in O(n) complexity. vtermrs uses a ring buffer with O(1) push/pop operations, eliminating this bottleneck entirely.

See [docs/OPTIMIZATION.md](docs/OPTIMIZATION.md) and [docs/BACKEND_OPTIMIZATION_SUMMARY.md](docs/BACKEND_OPTIMIZATION_SUMMARY.md) for detailed benchmarks.

### Stability Improvements

| Issue | emacs-libvterm | vtermrs |
|-------|----------------|---------|
| **Memory safety** | Manual C memory management | Rust ownership system, no use-after-free |
| **Thread safety** | Single-threaded, blocking I/O | Thread-safe state with `parking_lot::Mutex` |
| **Unicode handling** | Basic UTF-8 | Full Unicode normalization, proper wide char handling |
| **Error handling** | C-style error codes | Rust `Result<T, E>` with proper propagation |
| **Panic recovery** | Crashes Emacs | Caught at FFI boundary, graceful degradation |

Rust's ownership system prevents entire classes of bugs common in C code:
- No buffer overflows
- No use-after-free
- No double-free
- No data races

See [docs/SCROLLBACK_FIX.md](docs/SCROLLBACK_FIX.md) for details on the scrollback stability improvements.

### Feature Improvements

| Feature | emacs-libvterm | vtermrs |
|---------|----------------|---------|
| **Image protocols** | ❌ None | ✅ iTerm2 + Kitty Graphics |
| **Shell integration** | ❌ None | ✅ OSC 133 (prompt detection) |
| **Hyperlinks** | ❌ None | ✅ OSC 8 |
| **Clipboard** | Basic | ✅ OSC 52 (query + set) |
| **Backend choice** | libvterm only | libvterm, wezterm, ghostty |
| **Kitty keyboard** | ❌ None | ✅ Enhanced keyboard protocol |

## Features

### Terminal Protocols

| Protocol | Status | Description |
|----------|--------|-------------|
| OSC 0/1/2 | ✅ | Window title, icon name |
| OSC 4/10-12 | ✅ | Color palette queries/sets |
| OSC 7 | ✅ | Directory change (file:// URL) |
| OSC 8 | ✅ | Hyperlinks |
| OSC 52 | ✅ | Clipboard (set/query) |
| OSC 133 | ✅ | Shell integration (FinalTerm/iTerm2) |
| OSC 1337 | ✅ | iTerm2 (images, files, badges) |
| Kitty Graphics | ✅ | APC G sequences (chunked transfer) |
| Kitty Keyboard | ✅ | Enhanced keyboard protocol |
| Mouse Modes | ✅ | DEC 1000/1002/1003/1006 |

### Performance Optimizations

- **Ring buffer scrollback**: O(1) push/pop vs O(n) memmove
- **Batch rendering**: Row-diff, char-diff, pre-rendering strategies
- **SIMD base64**: 8-9 GB/sec decode performance
- **Frame coalescing**: Configurable max frame rate (default 144fps)

## Installation

### Requirements

- Emacs 27+ (Emacs 28+ recommended for `open_channel` support)
- Rust 1.70+
- Optional: Zig 0.15.2 (for ghostty backend)

### Building

```bash
# Recommended (libvtermrs + wezterm + alacritty, no Zig required)
cargo build --release --no-default-features --features "backend-libvtermrs,backend-wezterm,backend-alacritty"

# With ghostty backend (requires Zig 0.15.2)
ZIG=/path/to/zig cargo build --release --features "backend-ghostty"

# Build session server binary
cargo build --release --bin vtermrs --no-default-features --features "backend-libvtermrs,backend-wezterm"

# Cross-compile for all platforms
./scripts/build-cross.sh
```

### Emacs Configuration

```elisp
;; Add to load-path
(add-to-list 'load-path "/path/to/emacs-vtermrs")

;; Load the module
(require 'vtermrs)

;; Optional: Select backend (default: auto-detect)
(setq vtermrs-backend nil)  ; Auto-detect (recommended)
;; Or specify explicitly:
;; (setq vtermrs-backend 'libvtermrs)  ; or 'wezterm, 'ghostty, 'alacritty

;; Query available backends
(vtermrs-available-backends)  ; => (libvtermrs wezterm alacritty)
```

## Usage

```elisp
;; Create a new terminal
M-x vtermrs

;; With prefix arg, prompt for shell
C-u M-x vtermrs
```

### Migrating from emacs-libvterm

If you're already using `emacs-libvterm`, you can use the compatibility layer for a gradual migration:

```elisp
;; Load vtermrs with compatibility layer
(require 'vtermrs-compat)

;; Now M-x vterm uses vtermrs backend
M-x vterm
```

The `vtermrs-compat.el` package provides:
- `vterm` command that uses vtermrs backend
- Aliases for common functions: `vterm-mode`, `vterm-send-key`, `vterm-send-string`, `vterm-send-return`
- Compatibility bindings for `vterm--*` internal helpers used by existing configurations

This allows you to keep your existing keybindings and configurations while using the faster Rust backend.

### Key Bindings

| Key | Action |
|-----|--------|
| `C-c C-t` | Toggle copy mode |
| `C-c C-k` | Send C-k |
| `C-c C-c` | Send C-c |

### Session Management

vtermrs includes a standalone session server (`vtermrs`) that manages terminal sessions independently of Emacs, similar to tmux/screen:

```bash
# Build the session server
cargo build --bin vtermrs --release --no-default-features --features "backend-libvtermrs,backend-wezterm"

# Run the server
./target/release/vtermrs

# In Emacs, enable session management
(setq vtermrs-enable-session-management t)
(setq vtermrs-session-backend 'server)  ; or 'auto to detect
```

**Features:**
- Sessions survive Emacs crashes
- Attach/detach from sessions
- PTY management via `portable-pty`
- Unix socket IPC (JSON protocol)

See [docs/SESSION_MANAGEMENT.md](docs/SESSION_MANAGEMENT.md) for detailed documentation.

## Backends

| Backend | Performance | Stability | Notes |
|---------|-------------|-----------|-------|
| **libvtermrs(Rust)** | **Fastest process_input** | ✅ Production | Pure Rust port of libvterm, O(1) scroll |
| **wezterm** | Best prerender_frame | ✅ Production | Pure Rust, efficient VT parser |
| **ghostty** | Best large_output | ✅ Production | Zig 0.15.2, fastest VT parsing |
| **alacritty** | Best large_output (no Zig) | ✅ Production | Pure Rust, alacritty_terminal 0.25 |
| **libvterm(C)** | Baseline | ✅ Production | Original C library, requires C build toolchain |

### Platform Support

| Backend | Linux | macOS | Windows | Notes |
|---------|:-----:|:-----:|:-------:|-------|
| **libvtermrs** | ✅ | ✅ | ⚠️ | C FFI, not verified on Windows |
| **wezterm** | ✅ | ✅ | ✅ | Pure Rust, recommended for Windows |
| **alacritty** | ✅ | ✅ | ✅ | Pure Rust |
| **ghostty** | ✅ | ✅ | ❌ | Requires Zig 0.15.2, Unix only |
| **libvterm** | ✅ | ✅ | ❌ | C library, Unix only |

**Default Backend:**
- **Unix (Linux/macOS)**: `libvtermrs` → `wezterm` → `ghostty` → `alacritty`
- **Windows**: `wezterm` → `alacritty` (pure Rust only)

The backend is auto-selected at runtime. Set `vtermrs-backend` to `nil` (default) for automatic selection.

**Why libvtermrs(Rust) over libvterm(C)?** libvtermrs is the default backend on Unix because it eliminates C build dependencies, provides memory safety guarantees through Rust's ownership system, and includes O(1) scroll optimization that outperforms the original C implementation.

**Note**: `backend-libvterm` and `backend-libvtermrs` cannot be enabled simultaneously due to FFI symbol conflicts. See [AGENTS.md](AGENTS.md#why-libvtermc-and-libvtermrsrust-cannot-coexist) for details.

### Backend Selection

```elisp
;; Auto-detect (recommended)
(setq vtermrs-backend nil)

;; Or specify explicitly
(setq vtermrs-backend 'wezterm)

;; Query available backends
(vtermrs-available-backends)  ; => (libvtermrs wezterm alacritty)
```

## Benchmarks

### VT Backend Performance

| Metric | libvtermrs (Rust) | wezterm | alacritty |
|--------|-------------------|---------|-----------|
| process_input | **518K ops/s** | 380K ops/s | 238K ops/s |
| large_output | 18.7 MB/s | 17.7 MB/s | **23.3 MB/s** |
| resize | **53.6M ops/s** | 304K ops/s | 2.3K ops/s |
| get_rows_batch | 25.4K ops/s | **56.3K ops/s** | 36.2K ops/s |
| korean_output | **31.5 MB/s** | 18.6 MB/s | 13.6 MB/s |
| prerender_frame | 7.1K ops/s | **9.7K ops/s** | 7.9K ops/s |

**Note**: libvtermrs(Rust) is the default backend on Unix after O(1) scroll optimization. ghostty backend requires Zig 0.15.2.

### OSC Interceptor Performance

| Protocol | Throughput |
|----------|------------|
| Plain text passthrough | 273 MB/sec |
| Large TUI output | 547 MB/sec |
| OSC sequences | 2.0-2.9M ops/sec |
| iTerm2 image (64KB) | 901 MB/sec |
| Kitty graphics (64KB) | 895 MB/sec |
| Base64 SIMD decode | 8-9 GB/sec |

## Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                        Emacs (elisp)                            │
├─────────────────────────────────────────────────────────────────┤
│                    vtermrs-module (Rust)                        │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                   Emacs Interface Layer                   │   │
│  │  (emacs crate, #[defun] functions, Value conversion)      │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                    Core Terminal Layer                    │   │
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────────┐   │   │
│  │  │TermState    │  │ RingScroll  │  │ Renderer        │   │   │
│  │  │(thread-safe)│  │ back O(1)   │  │ (strategies)    │   │   │
│  │  └─────────────┘  └─────────────┘  └─────────────────┘   │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                   VT Backend Trait                        │   │
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────────┐   │   │
│  │  │ libvterm    │  │ wezterm     │  │ ghostty         │   │   │
│  │  └─────────────┘  └─────────────┘  └─────────────────┘   │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │              OSC Interceptor (SIMD-accelerated)           │   │
│  │  • Clipboard, Hyperlinks, Images, Shell Integration       │   │
│  └──────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────┘
```

## Contributing

Contributions are welcome! Here's how to get started:

### Development Setup

```bash
# Clone the repository
git clone https://github.com/yourusername/emacs-vtermrs.git
cd emacs-vtermrs

# Build with all backends
cargo build --release --no-default-features --features "backend-libvtermrs,backend-wezterm,backend-alacritty"

# Run tests
cargo test --no-default-features --features "backend-libvtermrs,backend-wezterm,backend-alacritty" --lib
./run_test.sh  # ERT tests

# Run benchmarks
cargo build --release --bin backend_bench
./target/release/backend_bench
```

### Documentation

- **[AGENTS.md](AGENTS.md)**: Detailed architecture, implementation status, and development guide
- **[docs/OPTIMIZATION.md](docs/OPTIMIZATION.md)**: Rendering optimization details
- **[docs/SESSION_MANAGEMENT.md](docs/SESSION_MANAGEMENT.md)**: Session management implementation
- **[docs/SCROLLBACK_FIX.md](docs/SCROLLBACK_FIX.md)**: Scrollback implementation details
- **[docs/MULTI_VTERM_PLAN.md](docs/MULTI_VTERM_PLAN.md)**: Multi-vterm support roadmap

### Adding Features

See [AGENTS.md](AGENTS.md) for:
- Adding a new VT backend
- Adding a new terminal protocol (OSC/APC/DCS)
- Performance optimization guidelines

## License

GPL-3.0 (compatible with Emacs)

## Acknowledgments

- [emacs-libvterm](https://github.com/akermu/emacs-libvterm) - Original C implementation
- [emacs-module-rs](https://github.com/ubolonton/emacs-module-rs) - Rust Emacs module bindings
- [wezterm](https://github.com/wez/wezterm) - tattoy-wezterm-term crate
- [ghostty](https://github.com/ghostty-org/ghostty) - ghostty_vt crate
