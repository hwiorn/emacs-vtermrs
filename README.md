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
  <a href="#features">Features</a> •
  <a href="#installation">Installation</a> •
  <a href="#usage">Usage</a> •
  <a href="#backends">Backends</a> •
  <a href="#benchmarks">Benchmarks</a>
</p>

---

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

- Emacs 28+ (for `open_channel` support)
- Rust 1.70+
- For ghostty backend: Zig 0.15.2

### Building

```bash
# Default (libvterm + wezterm + ghostty)
cargo build --release

# Specific backends only
cargo build --release --features "backend-libvterm,backend-wezterm"

# With ghostty (requires Zig)
ZIG=/path/to/zig cargo build --release --features "backend-ghostty"
```

### Emacs Configuration

```elisp
;; Add to load-path
(add-to-list 'load-path "/path/to/emacs-vtermrs")

;; Load the module
(require 'vtermrs)

;; Optional: Select backend (default: libvterm)
(setq vtermrs-backend 'wezterm)  ; or 'libvterm, 'ghostty
```

## Usage

```elisp
;; Create a new terminal
M-x vtermrs

;; With prefix arg, prompt for shell
C-u M-x vtermrs
```

### Key Bindings

| Key | Action |
|-----|--------|
| `C-c C-t` | Toggle copy mode |
| `C-c C-k` | Send C-k |
| `C-c C-c` | Send C-c |

## Backends

| Backend | Performance | Stability | Notes |
|---------|-------------|-----------|-------|
| **libvterm(C)** | Baseline | ✅ Production | C library, full VT100 support |
| **libvtermrs(Rust)** | 0.3x process_input | 🚧 Experimental | Pure Rust port of libvterm |
| **wezterm** | 3.5x process_input | ✅ Production | Pure Rust, efficient VT parser |
| **ghostty** | 4.9x process_input, 3.8x large_output | ✅ Production | Zig 0.15.2, fastest VT parsing |
| **alacritty** | 2.2x process_input | ✅ Production | Pure Rust, alacritty_terminal 0.25 |

**Note**: `backend-libvterm` and `backend-libvtermrs` cannot be enabled simultaneously due to FFI symbol conflicts. See [AGENTS.md](AGENTS.md#why-libvtermc-and-libvtermrsrust-cannot-coexist) for details.

### Backend Selection

```elisp
;; In your init.el
(setq vtermrs-backend 'wezterm)

;; Or dynamically
(vtermrs-set-backend 'ghostty)
```

## Benchmarks

### VT Backend Performance

| Metric | libvterm | wezterm | ghostty |
|--------|----------|---------|---------|
| process_input | 257K ops/s | **1.08M ops/s** | 1.19M ops/s |
| large_output | 26.7 MB/s | 42.9 MB/s | **115.6 MB/s** |
| resize | 80K ops/s | **418K ops/s** | - |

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

Contributions are welcome! Please see [AGENTS.md](AGENTS.md) for detailed architecture documentation and [TODO.md](TODO.md) for the roadmap.

## License

GPL-3.0 (compatible with Emacs)

## Acknowledgments

- [emacs-libvterm](https://github.com/akermu/emacs-libvterm) - Original C implementation
- [emacs-module-rs](https://github.com/ubolonton/emacs-module-rs) - Rust Emacs module bindings
- [wezterm](https://github.com/wez/wezterm) - tattoy-wezterm-term crate
- [ghostty](https://github.com/ghostty-org/ghostty) - ghostty_vt crate
