# emacs-vtermrs - Architecture & Development Guide

## Project Overview

A Rust rewrite of emacs-libvterm's C module with multiple VT backend support, SIMD-accelerated protocols, and O(1) scrollback.

## Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                        Emacs (elisp)                            │
│  vtermrs.el: PTY management, process filter, key handling       │
├─────────────────────────────────────────────────────────────────┤
│                    vtermrs-module (Rust)                        │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │              OSC Interceptor (SIMD-accelerated)           │   │
│  │  Clipboard, Hyperlinks, Images, Shell Integration         │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                   VT Backend Trait                        │   │
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────────┐   │   │
│  │  │ libvterm    │  │ wezterm     │  │ ghostty         │   │   │
│  │  │ (C FFI)     │  │ (Pure Rust) │  │ (Zig)           │   │   │
│  │  └─────────────┘  └─────────────┘  └─────────────────┘   │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                    Core Components                        │   │
│  │  RingScrollback O(1) │ BatchRenderer │ ImageStorage      │   │
│  └──────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────┘
```

## File Structure

```
emacs-vtermrs/
├── src/
│   ├── lib.rs                 # Module entry, Emacs FFI (#[defun])
│   ├── backend/
│   │   ├── mod.rs             # VtBackend trait, Cell, Color types
│   │   ├── libvterm.rs        # libvterm C FFI wrapper
│   │   ├── wezterm.rs         # tattoy-wezterm-term backend
│   │   ├── ghostty.rs         # ghostty_vt backend
│   │   └── alacritty.rs       # Stub (API issues)
│   ├── renderer.rs            # Batch rendering strategies
│   ├── scrollback.rs          # O(1) ring buffer
│   ├── osc_interceptor.rs     # Terminal protocol handler
│   ├── image_storage.rs       # Large image handling
│   ├── event.rs               # TermEvent types
│   └── terminal_state.rs      # Thread-safe state wrapper
├── crates/
│   ├── ghostty_vt/            # Zig FFI bindings
│   └── ghostty_vt_sys/        # Raw Zig bindings
├── vtermrs.el                 # Main Emacs package
├── vtermrs-compat.el          # vterm.el compatibility layer
├── benches/backend_bench.rs   # Performance benchmarks
└── test/vterm-test.el         # ERT tests (117 cases)
```

---

## Implementation Status

### VT Backends

| Backend | Status | Performance | Notes |
|---------|--------|-------------|-------|
| **libvterm** | ✅ Production | Baseline | C FFI, full VT100 support |
| **wezterm** | ✅ Production | 4.2x process_input | Pure Rust, tattoy-wezterm-term |
| **ghostty** | ✅ Production | 4.3x large_output | Zig-based, requires Zig 0.15.2 |
| **alacritty** | 🚧 Stub | - | API compatibility issues |

### Terminal Protocols (OSC Interceptor)

| Protocol | Status | Description |
|----------|--------|-------------|
| OSC 0/1/2 | ✅ | Window title, icon name |
| OSC 4/10-12 | ✅ | Color palette |
| OSC 7 | ✅ | Directory change |
| OSC 8 | ✅ | Hyperlinks |
| OSC 52 | ✅ | Clipboard |
| OSC 133 | ✅ | Shell integration |
| OSC 1337 | ✅ | iTerm2 images/files |
| Kitty Graphics | ✅ Parsing | Elisp rendering TODO |
| Kitty Keyboard | ✅ | CSI > u, < u, ? u |
| Mouse Modes | ✅ | DEC 1000/1002/1003/1006 |

### Rendering

| Feature | Status | Notes |
|---------|--------|-------|
| Overlay rendering | ✅ | Full screen updates |
| Text-property rendering | ✅ | Partial updates |
| Row-diff rendering | ✅ | Hash-based change detection |
| Char-diff rendering | ✅ | similar crate |
| Pre-rendering | ✅ | Rust prepares frame data |
| Frame coalescing | ✅ | 144fps default |
| **Rayon parallel rendering** | ❌ TODO | Dependency added, not used |

### Other Features

| Feature | Status | Notes |
|---------|--------|-------|
| Ring buffer scrollback | ✅ | O(1) push/pop |
| Virtual scrollback | ✅ | Lazy load, sliding window |
| Image storage | ✅ | Chunked, FIFO eviction, 64KB threshold |
| SIMD base64 | ✅ | base64-simd, 8-9 GB/sec |
| SIMD hex | ✅ | faster-hex |

---

## TODO: Unimplemented Features

### High Priority

| Feature | Effort | Description |
|---------|--------|-------------|
| **Rayon parallel rendering** | 30min-1hr | `get_screen_rows_batch()` → `par_iter()` → `render_cells_to_hash()` |
| **Underline style rendering** | 1hr | Map `UnderlineStyle` to Emacs face `:underline (:style wave)` etc. |
| **Kitty image Elisp rendering** | 2hr | Display parsed images in Emacs buffer |

### Medium Priority

| Feature | Effort | Description |
|---------|--------|-------------|
| CSI 22 J / CSI +T handlers | 1hr | Move screen to scrollback, unscroll |
| Underline color rendering | 1hr | `:underline (:color "#RGB" :style ...)` |
| Alacritty backend | 4hr+ | API changed significantly, needs research |
| Emacs 27 support | 2hr | Timer polling fallback for `open_channel` |

### Low Priority

| Feature | Effort | Description |
|---------|--------|-------------|
| Windows support | 8hr+ | PTY alternatives needed |
| Kitty shared memory images | 4hr | Large image optimization |
| Kitty remote control | 8hr+ | Window/layout management |
| Sixel graphics | 4hr | Legacy image protocol |
| Session management (tmux-like) | 8hr+ | Detach/attach with `diss` crate |

---

## Development Guide

### Building

```bash
# Default (libvterm + wezterm + ghostty)
cargo build --release

# Without ghostty (no Zig needed)
cargo build --release --features "backend-libvterm,backend-wezterm"

# With ghostty
ZIG=/path/to/zig cargo build --release --features "backend-ghostty"
```

### Testing

```bash
# Rust tests
cargo test --features "backend-libvterm,backend-wezterm" --lib

# ERT tests
./run_test.sh

# Benchmarks
cargo build --release --bin backend_bench --features "backend-libvterm,backend-wezterm"
./target/release/backend_bench              # Backend benchmarks
./target/release/backend_bench --interceptor # OSC interceptor benchmarks
```

### Adding a New Backend

1. Create `src/backend/mybackend.rs`
2. Implement `VtBackend` trait
3. Add feature flag in `Cargo.toml`
4. Register in `src/lib.rs` backend selection

### Adding a New Protocol

1. Add parsing in `src/osc_interceptor.rs`
2. Define event in `src/event.rs`
3. Handle in `src/lib.rs` `drain_events()`
4. Add Elisp handler in `vtermrs.el`

---

## Benchmarks

### Backend Performance

| Metric | libvterm | wezterm | ghostty |
|--------|----------|---------|---------|
| process_input | 257K ops/s | **1.08M ops/s** | 1.19M ops/s |
| large_output | 26.7 MB/s | 42.9 MB/s | **115.6 MB/s** |
| resize | 80K ops/s | **418K ops/s** | - |

### OSC Interceptor Performance

| Protocol | Throughput |
|----------|------------|
| Plain text | 273 MB/sec |
| Large TUI | 547 MB/sec |
| OSC sequences | 2.0-2.9M ops/sec |
| iTerm2 image (64KB) | 901 MB/sec |
| Base64 SIMD | 8-9 GB/sec |

---

## Key Design Decisions

### PTY Management: Emacs-side

PTY is managed by Emacs (`make-process`), not Rust. This maintains compatibility with existing vterm.el patterns.

```
Shell stdout → Emacs process filter → vtermrs--write-input → VT parser → Screen state
Key press → vtermrs--update → VT keyboard → output_read() → Emacs → Shell stdin
```

### Unified Scrollback Layer

All backends convert to unified `Cell` structure → `RingScrollback` → single `Renderer`. This avoids N renderers for N backends.

### OSC Interceptor Before Backend

Terminal protocols (OSC, APC) are intercepted before reaching the VT backend. This makes protocol support backend-agnostic.

```
PTY Output → OscInterceptor → Backend (libvterm/wezterm/ghostty)
                   │
                   ▼
            TermEvent → Elisp Handler
```

---

## References

- [emacs-libvterm](https://github.com/akermu/emacs-libvterm) - Original C implementation
- [emacs-module-rs](https://github.com/ubolonton/emacs-module-rs) - Rust Emacs bindings
- [tattoy-wezterm-term](https://crates.io/crates/tattoy-wezterm-term) - WezTerm fork
- [ghostty](https://github.com/ghostty-org/ghostty) - Zig terminal

See also:
- [docs/OPTIMIZATION.md](docs/OPTIMIZATION.md) - Rendering optimization details
- [docs/BACKEND_OPTIMIZATION_SUMMARY.md](docs/BACKEND_OPTIMIZATION_SUMMARY.md) - Backend benchmarks
- [docs/SCROLLBACK_FIX.md](docs/SCROLLBACK_FIX.md) - Scrollback implementation
