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
│  │  ┌─────────────┐                                         │   │
│  │  │ alacritty   │                                         │   │
│  │  │ (Pure Rust) │                                         │   │
│  │  └─────────────┘                                         │   │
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
│   │   ├── libvtermrs.rs      # libvterm-rs Pure Rust backend
│   │   ├── wezterm.rs         # tattoy-wezterm-term backend
│   │   ├── ghostty.rs         # ghostty_vt backend
│   │   └── alacritty.rs       # alacritty_terminal 0.25 backend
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
| **libvtermrs(Rust)** | ✅ Production | **Fastest process_input** | Pure Rust port of libvterm, O(1) scroll |
| **wezterm** | ✅ Production | Best prerender_frame | Pure Rust, tattoy-wezterm-term |
| **ghostty** | ✅ Production | Best large_output | Zig-based, requires Zig 0.15.2 |
| **alacritty** | ✅ Production | Best large_output (no Zig) | Pure Rust, alacritty_terminal 0.25 |

**Note**: `backend-libvterm` and `backend-libvtermrs` cannot be enabled simultaneously due to FFI symbol conflicts.

#### Why libvterm(C) and libvtermrs(Rust) Cannot Coexist

Both backends export the same C FFI symbols (e.g., `vterm_new`, `vterm_free`, `vterm_lookup_encoding`, etc.) with `#[no_mangle]` attribute. When both are linked into the same binary:

1. **Symbol collision**: The linker sees duplicate definitions of the same symbols
2. **Version script conflict**: Rust's linker generates a version script expecting these symbols, but only one implementation can provide them
3. **Runtime ambiguity**: Even if linking succeeded, the wrong implementation might be called

**Solution**: Use `--no-default-features` and enable only ONE of `backend-libvterm` or `backend-libvtermrs`:

```bash
# Use libvterm (C) - production ready
cargo build --no-default-features --features "backend-libvterm,backend-wezterm"

# Use libvtermrs (Rust) - experimental
cargo build --no-default-features --features "backend-libvtermrs,backend-wezterm"
```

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
| Kitty Graphics | ✅ | APC G sequences, chunked transfer, shared memory (t=s), animation (a=f), composition (a=c) |
| Sixel Graphics | ✅ | DCS Pq sequences, palette support |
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
| Rayon parallel rendering | ✅ | `prerender_frame()`, `prerender_diff()` |
| Underline style rendering | ✅ | Single, Double, Curly (wave), Dotted, Dashed |
| Underline color rendering | ✅ | `:underline (:color "#RGB" :style ...)` |

### Other Features

| Feature | Status | Notes |
|---------|--------|-------|
| Ring buffer scrollback | ✅ | O(1) push/pop |
| Virtual scrollback | ✅ | Lazy load, sliding window |
| Image storage | ✅ | Chunked, FIFO eviction, 64KB threshold |
| SIMD base64 | ✅ | base64-simd, 8-9 GB/sec |
| LUT hex parsing | ✅ | LUT-based, 33333M ops/sec for color parsing |
| Async event channel | ✅ | Emacs 27+ (timer polling), Emacs 28+ (`open_channel`) |
| Session management | 🟡 | tmux/Zellij ✅, vtermrs-session-server (PTY pending) |

---

## Unimplemented Features

### Code-level TODOs

**Rust (`src/bin/vtermrs-session-server.rs`):**
- Line 100: Add PTY and backend integration
- Line 125: Check actual process state (currently hardcoded `alive: true`)
- Line 212: Get rows/cols from actual PTY (currently hardcoded 24x80)
- Line 257: Forward input to PTY
- Line 270: Resize PTY

**Rust (`src/backend/libvtermrs.rs`):**
- Line 76: Implement default color setting for libvtermrs backend

**Elisp (`vtermrs.el`):**
- Lines 1098, 1104, 1110, 1116: Implement actual Unix socket IPC for vtermrs-session-server

### Feature Priorities

#### Medium Priority (11-17hr total)

| Feature | Effort | Status | Description |
|---------|--------|--------|-------------|
| vtermrs-session-server PTY | 8-12hr | 🟡 | PTY integration for native session server (server binary exists, needs PTY) |
| libvtermrs default colors | 1-2hr | ⏳ | Default fg/bg color setting |
| resize callback | 2-3hr | ⏳ | Terminal resize callback handling |

#### Low Priority (10-20hr total)

| Feature | Effort | Status | Description |
|---------|--------|--------|-------------|
| Windows support | 8-16hr | ⏳ | PTY alternatives (ConPTY), Named pipes, PostMessage |
| Session naming/grouping | 2-4hr | ⏳ | Advanced session management features |

#### Not Applicable

| Feature | Reason |
|---------|--------|
| Kitty remote control | Protocol for controlling Kitty app externally, not a terminal emulator feature |

### Implementation Roadmap

**Phase 1: Session Management Completion (2 weeks)**
1. vtermrs-session-server PTY integration (8-12hr)
   - Integrate `portable-pty` crate
   - Create VT backend instances per session
   - Implement PTY ↔ Backend data flow
   - Add session state restoration (screen, scrollback)
2. Elisp Unix socket IPC (4-6hr)
   - Implement JSON protocol client
   - Connect session list/attach/detach to server

**Phase 2: Backend Polish (1 week)**
3. libvtermrs default colors (1-2hr)
4. resize callback (2-3hr)

**Phase 3: Platform Expansion (optional)**
5. Windows support (8-16hr)
6. Session naming/grouping (2-4hr)

**Total estimated effort:** 23-40 hours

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

| Metric | libvtermrs(Rust) | wezterm | alacritty |
|--------|------------------|---------|-----------|
| process_input | **447K ops/s** | 398K ops/s | 236K ops/s |
| large_output | 21.6 MB/s | 19.5 MB/s | **25.6 MB/s** |
| resize | **42.5M ops/s** | 323K ops/s | 2.7K ops/s |
| get_rows_batch | 33.8K ops/s | **56.4K ops/s** | 35.6K ops/s |
| korean_output | **31.4 MB/s** | 20.0 MB/s | 16.3 MB/s |
| prerender_frame (24x80) | 6.8K ops/s | **9.7K ops/s** | 8.8K ops/s |

**Note**: libvtermrs(Rust) now outperforms wezterm in process_input after O(1) scroll optimization. ghostty backend requires Zig 0.15.2 and is not included in this benchmark.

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
PTY Output → OscInterceptor → Backend (libvterm/wezterm/ghostty/alacritty)
                   │
                   ▼
            TermEvent → Elisp Handler
```

---

## Backend Limitations

### Alacritty Backend

The alacritty backend uses `alacritty_terminal 0.25` crate. Some terminal escape sequences behave differently:

| Sequence | Expected | Alacritty Behavior | Test Status |
|----------|----------|-------------------|-------------|
| CSI ?1048 h/l | Save/restore cursor position | Does not restore cursor position correctly | Skipped |

**CSI ?1048 h/l (DECSET/DECRST 1048)**: This sequence should save cursor position on `h` and restore on `l`. Alacritty's implementation does not restore the cursor to the saved position. This is a known behavioral difference in alacritty_terminal. The test `test_cursor_save_1048` is skipped for alacritty backend.

### Performance Characteristics

- **Resize**: Alacritty has significantly slower resize performance (2.2K ops/s vs 309K ops/s for wezterm, **140x slower**) due to its full grid reflow algorithm that recalculates line wrapping for all rows including history
- **Process Input**: Moderate performance (253K ops/s), 2.4x faster than libvterm
- **Large Output**: Good throughput (24.3 MB/s), 2.3x faster than libvterm
- **Recommended for**: Fixed-size terminals, pure Rust preference (no Zig/C dependencies)
- **Not recommended for**: Frequent window resizing, tmux/screen usage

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
