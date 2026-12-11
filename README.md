<p align="center">
  <img src="docs/logo.webp" alt="emacs-vtermrs logo" width="128" height="128">
</p>

<h1 align="center">emacs-vtermrs</h1>

<p align="center">
  <em>Pronounced: "vee-term-ers" or "vee-term-R-S"</em>
</p>

<p align="center">
  <strong>High-performance multi-backend terminal emulator for Emacs, written in Rust</strong>
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> •
  <a href="#backends">Backends</a> •
  <a href="#features">Features</a> •
  <a href="#benchmarks">Benchmarks</a> •
  <a href="#installation">Installation</a> •
  <a href="#session-server--tramp">Session Server</a> •
  <a href="#testing">Testing</a>
</p>

---

## Overview

**emacs-vtermrs** is a fast, memory-safe Rust terminal emulator dynamic module and standalone session server for GNU Emacs, designed as a modern successor to [emacs-libvterm](https://github.com/akermu/emacs-libvterm) (with a drop-in compatibility layer in `vtermrs-compat.el`).

### Highlights

- **4 Production VT Backends (runtime-swappable)**:
  - **`libvtermrs`** — Pure Rust port of `libvterm` with ARM64 NEON / x86_64 SSE2 SIMD ASCII scanning
  - **`ghostty`** — Powered by official [`ghostty-vt`](https://crates.io/crates/ghostty-vt) (`libghostty-vt` 1.0 prebuilt static library, **no Zig required**)
  - **`wezterm`** — Pure Rust (`tattoy-wezterm-term`) with `SequenceNo` partial row damage tracking
  - **`alacritty`** — Pure Rust (`alacritty_terminal` 0.26) with `TermDamage` partial row tracking
- **Zero-Overlay Batched Emacs Renderer**:
  - 100% `put-text-property` (no `make-overlay` overhead) with batched single `delete-region` + `insert`
  - `xxh3_64` SIMD row hashing, 144fps PTY frame coalescing, and 0ms terminal query (`CPR`/`DA1`) flush
  - **2,970 – 5,260+ FPS** full 24×80 multi-color CJK + ASCII rendering and **44,500 – 56,200+ FPS** incremental 1-row typing in Emacs 31
- **O(1) Tiered Ring-Buffer & `zstd` Scrollback Compression**: Hot tier (1,024 recent lines uncompressed for O(1) access) + Cold tier (256-line `zstd` level-3 compressed blocks with O(1) head-offset eviction & 1-block decode cache — up to **94× / -98.9%** cold-tier memory reduction); full wide-char (CJK/Hangul/emoji) and color preservation
- **Modern Terminal Protocols**: OSC 0/1/2/4/7/8/10–12/52/133/1337, Kitty Graphics & Keyboard, Sixel, DEC Mouse 1000/1002/1003/1006
- **Persistent Session Server & TRAMP**: Sessions survive Emacs restarts/crashes via Unix socket IPC and SSH tunneling
- **Prebuilt Multi-Platform Releases**: Automated GitHub Actions builds for macOS (Apple Silicon / Intel), Linux (x86_64 / ARM64), and Windows (x86_64 / ARM64)

---

## Quick Start

### Option 1: Download Prebuilt Binary (Fastest)

```elisp
(add-to-list 'load-path "/path/to/emacs-vtermrs")
(require 'vtermrs)

;; Download both the prebuilt dynamic module and standalone session server binary
;; M-x vtermrs-download-module-and-server
;; (Or individually: M-x vtermrs-download-module / M-x vtermrs-install-server)

;; Start a terminal
;; M-x vtermrs
```

### Option 2: Build from Source

```bash
# Build all 4 backends (no Zig or C libvterm required)
cargo build --release --lib --bin vtermrs

# Add to ~/.emacs.d/init.el
echo '(add-to-list '\''load-path "/path/to/emacs-vtermrs")' >> ~/.emacs.d/init.el
echo '(require '\''vtermrs)' >> ~/.emacs.d/init.el
```

---

## Backends

Switch backends at any time via `vtermrs-backend` (`'libvtermrs`, `'ghostty`, `'wezterm`, `'alacritty`, or `'auto`):

```elisp
(setq vtermrs-backend 'ghostty)    ; Fastest bulk output (700+ MB/s)
(setq vtermrs-backend 'alacritty)  ; Fastest Emacs typing & full-frame FPS
(setq vtermrs-backend 'libvtermrs) ; Fastest small input & Korean parsing
(setq vtermrs-backend 'wezterm)    ; Fastest resize & pure Rust
```

### Platform Compatibility

| Backend | macOS (arm64/x64) | Linux (x64/arm64) | Windows (x64/arm64)¹ | Notes |
|---|:---:|:---:|:---:|---|
| **`libvtermrs`** | ✅ | ✅ | ✅ | Pure Rust port of libvterm (NEON/SSE2 SIMD) |
| **`ghostty`** | ✅ | ✅ | ✅ | Official `ghostty-vt` 0.9 (`libghostty-vt` 1.0 prebuilt) |
| **`wezterm`** | ✅ | ✅ | ✅ | Pure Rust (`tattoy-wezterm-term`) |
| **`alacritty`** | ✅ | ✅ | ✅ | Pure Rust (`alacritty_terminal` 0.26) |

> **¹ Windows note:** All 4 VT backends are compiled and bundled in the Windows (`x86_64` / `aarch64`) prebuilt dynamic module via CI. However, Windows interactive PTY (ConPTY) and Unix-socket session server IPC are still experimental compared to macOS/Linux.

---

## Benchmarks

Measured on Apple Silicon with `--release` (`./target/release/backend_bench` and GNU Emacs 31.1).

### Live Emacs 31.1 Buffer Rendering (24×80 Colored CJK + ASCII)

Measured via `vtermrs--redraw` with every row updated per frame (RGB + bold Korean `한글` + Japanese `日本語` + Chinese `中文测试` + ASCII):

| Backend | Full 24×80 Frame | Incremental Typing (1-Row Update) |
|---|---:|---:|
| **alacritty** | **5,269 FPS** (0.19 ms/frame) | **56,282 FPS** (0.02 ms/frame) |
| **wezterm** | **3,949 FPS** (0.25 ms/frame) | **52,247 FPS** (0.02 ms/frame) |
| **ghostty** | **3,902 FPS** (0.26 ms/frame) | **56,124 FPS** (0.02 ms/frame) |
| **libvtermrs** | **2,976 FPS** (0.34 ms/frame) | **44,525 FPS** (0.02 ms/frame) |

### Pure VT Backend Throughput (`--release`, `./target/release/backend_bench`)

| Metric | libvtermrs | ghostty | wezterm | alacritty |
|---|---:|---:|---:|---:|
| `process_input` (ops/s) | 638K | 826K | 829K | **1.37M** |
| `large_output` (MB/s) | 48.9 | **727.2** | 41.9 | 123.9 |
| `korean_output` (MB/s) | **72.4** | 64.3 | 43.2 | 63.0 |
| `ls_style_output` (MB/s) | 78.4 | **245.1** | 42.9 | 130.0 |
| `get_cell` (M cells/s) | **141.3M** | 48.6M | 121.8M | 116.6M |
| `get_rows_batch` (ops/s) | 51.6K | 23.0K | **129.2K** | 122.2K |
| `resize` (ops/s) | 104.9K | 52.6K | **561.6K** | 3.5K |
| `prerender_frame 24×80` (ops/s) | 24.0K | **43.3K** | 39.0K | 33.7K |
| `render_cells_to_hash` (ops/s) | 962K | 1.37M | **1.39M** | 1.35M |

### OSC Interceptor, SIMD & Scrollback Compression (`--release`)

| Component | Measured Result |
|---|---|
| Plain text passthrough (`memchr` SIMD) | **2,181.8 MB/s** (`large_passthrough`: **2,053.9 MB/s**) |
| OSC sequence parsing | **2.52M – 3.48M ops/s** (Kitty Keyboard: **10.72M ops/s**) |
| Image protocols (64 KB) | iTerm2: **525.5 MB/s** / Kitty chunked: **714.3 MB/s** |
| Base64 SIMD decode (`base64-simd`, 1 MB) | **9.55 GB/s** (`9,554 MB/s`) |
| `zstd` Cold-Tier Scrollback (3,000 colored 80-col lines, 7 cold blocks) | `1,603,868 B` → `17,034 B` (**94.2×**, **-98.9%** memory) |

---

## Features

### Terminal Protocols

| Protocol | Status | Description |
|---|:---:|---|
| OSC 0 / 1 / 2 | ✅ | Window title & icon name |
| OSC 4 / 10–12 | ✅ | Color palette queries & updates |
| OSC 7 | ✅ | Current working directory tracking (`file://`) |
| OSC 8 | ✅ | Clickable hyperlinks |
| OSC 52 | ✅ | Clipboard read/write |
| OSC 133 | ✅ | Shell integration (prompt jumping) |
| OSC 1337 | ✅ | iTerm2 inline images & file transfers |
| Kitty Graphics | ✅ | APC G chunked images, shared memory, animation, composition |
| Sixel Graphics | ✅ | DCS Pq palette images |
| Kitty Keyboard | ✅ | Enhanced keyboard protocol (`CSI > u` / `< u` / `? u`) |
| Mouse Modes | ✅ | DEC 1000 / 1002 / 1003 / 1006 (SGR) |
| Underline Styles | ✅ | Single, Double, Curly (wave), Dotted, Dashed + underline color |

---

## Installation & Configuration

### `use-package` Example

```elisp
(use-package vtermrs
  :load-path "/path/to/emacs-vtermrs"
  :commands (vtermrs vtermrs-direct vtermrs-session-server vtermrs-remote)
  :custom
  (vtermrs-backend 'auto)               ; or 'ghostty, 'alacritty, 'libvtermrs, 'wezterm
  (vtermrs-render-method 'normal)       ; 100% text-property batched renderer (recommended)
  (vtermrs-enable-frame-coalescing t)   ; 144fps coalescing
  (vtermrs-version "latest")            ; or pinned tag like "0.1.0"
  (vtermrs-max-scrollback 10000))
```

### Drop-in `vterm.el` Compatibility

```elisp
(require 'vtermrs-compat)
;; Existing packages expecting `vterm-mode` / `vterm-send-string` work seamlessly.
```

### Prebuilt Binary Commands

- `M-x vtermrs-download-module-and-server` — Download both prebuilt Emacs module and `vtermrs` server binary in one step
- `M-x vtermrs-download-module` — Download prebuilt Emacs module only from GitHub Releases
- `M-x vtermrs-compile-module` — Compile module locally with `cargo`
- `M-x vtermrs-install-server` — Download `vtermrs` server binary only (local or remote over TRAMP)
- `M-x vtermrs-start-server` / `M-x vtermrs-start-remote-server` — Start local or remote session daemon

---

## Session Server & TRAMP

The standalone `vtermrs` binary manages persistent PTY sessions independently of Emacs:

```bash
# Start the session daemon
vtermrs -b ghostty server

# Or let Emacs start and connect automatically
```

```elisp
(setq vtermrs-enable-session-management t)
(setq vtermrs-session-backend 'server)
```

`M-x vtermrs` automatically picks the best mode:
- **TRAMP buffer + remote `vtermrs` server** → Remote Server mode over SSH tunnel
- **Local + `vtermrs` server running** → Local Server mode (sessions survive Emacs crashes)
- **Otherwise** → Direct mode (Emacs-managed local PTY)

Explicit commands: `M-x vtermrs-direct`, `M-x vtermrs-session-server`, `M-x vtermrs-remote`.

---

## Testing

```bash
# Rust unit tests (1,181 passed, 0 failed — 4-backend conformance, scrollback edge cases, zstd compression)
cargo test --lib -- --test-threads=4

# Emacs ERT tests (228 passed — 25 TUI/render ref-tests, live PTY ls/find/htop, byte-compile audit)
./run_test.sh

# Release benchmarks
cargo build --release --bin backend_bench
./target/release/backend_bench
./target/release/backend_bench --interceptor
```

---

## Architecture

```
Emacs (vtermrs.el)
  ├── Direct Mode: PTY -> OscInterceptor -> VtBackend -> RingScrollback -> Batched Text-Property Renderer
  └── Server Mode: Unix Socket (JSON/rkyv) <-> vtermrs daemon (portable-pty + VtBackend)

VtBackend Trait:
  ├── LibvtermrsBackend (libvterm-rs, Pure Rust + NEON/SSE2 SIMD)
  ├── GhosttyBackend    (ghostty-vt 0.9 / libghostty-vt 1.0)
  ├── WeztermBackend    (tattoy-wezterm-term, Pure Rust)
  └── AlacrittyBackend  (alacritty_terminal 0.26, Pure Rust)
```

---

## License & Acknowledgments

- Inspired by [emacs-libvterm](https://github.com/akermu/emacs-libvterm), [ghostel](https://github.com/dakra/ghostel), and [emacs-libgterm](https://github.com/rwc9u/emacs-libgterm)
- Built with [emacs-module-rs](https://github.com/ubolonton/emacs-module-rs), [ghostty-vt](https://crates.io/crates/ghostty-vt), [alacritty_terminal](https://github.com/alacritty/alacritty), [tattoy-wezterm-term](https://crates.io/crates/tattoy-wezterm-term), and [libvterm-rs](https://github.com/hwiorn/libvterm-rs)
