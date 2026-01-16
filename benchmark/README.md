# Benchmark Guide

This guide explains how to run backend performance benchmarks comparing:
- Original `emacs-libvterm` (C module)
- `vtermrs` backends: `libvterm`, `wezterm`, `ghostty`

Benchmarks measure end-to-end behavior (write + parse + redraw) via Elisp, reflecting real editor integration rather than isolated FFI calls.

## Prerequisites
- Rust toolchain
- Emacs (batch mode usable)
- Zig **0.14.1** (required for the vendored `ghostty` dependency chain; Zig 0.15.2 currently breaks on `ziglyph` build.zig/build.zig.zon API changes)

Install Zig 0.14.1 (example with mise):
```bash
mise use zig@0.14.1
export ZIG=$(mise which zig)
```

## Build

Release build with all available backends:
```bash
# With ghostty enabled (requires Zig 0.14.1). If it fails, stop and fix Zig; do not silently fall back.
ZIG=${ZIG:-zig} cargo build --release --features "backend-libvterm,backend-wezterm,backend-ghostty"

# Temporary workaround (only if you intentionally exclude ghostty):
ZIG=${ZIG:-zig} cargo build --release --features "backend-libvterm,backend-wezterm"
```
Note: The benchmark script will now error if `backend-ghostty` was requested but not compiled; no silent fallback.

## Run Benchmarks
```bash
emacs -Q --batch -L . -L test -l test/vterm-bench-compare.el
```
The script runs three scenarios per backend:
- `Throughput (10KB write + update)` — KB/sec
- `Redraw (Single Line Change)` — fps
- `Full Redraw (Clear + Redraw)` — fps

Output appears as a Markdown table on stdout and in buffer `*VTerm Benchmark Report*`.

## Ghostty Notes
- Uses vendored `ghostty` + `ziglyph`; build currently requires Zig 0.14.1. With Zig 0.15.2 you’ll see errors like `expected enum literal` or missing `root_source_file` because upstream build APIs changed.
- If building with `backend-ghostty`, ensure Zig 0.14.1; otherwise the build will fail (no silent fallback in the benchmark script).

## Why Original vterm Can Look Faster in These Numbers
- The benchmark measures full Elisp → module call overhead and buffer updates. The C module (original vterm) has lower per-call overhead inside Emacs, so redraw FPS can appear higher despite similar backend capabilities.
- Throughput (write+update) better reflects backend parsing speed; here `vtermrs` backends (wezterm/libvterm) often show higher KB/sec.
- Real-world TUI performance depends on workload: large continuous output may favor Rust backends; tiny frequent redraws can highlight Emacs Lisp call overhead.

## Repro Tips
- Ensure Emacs loads correct modules: avoid stray `vterm-module.so` symlinks in repo root. The benchmark script loads `target/release/libemacs_vtermrs.dylib` and the original vterm from `~/.config/emacs/.local/straight/build-30.2/vterm/`.
- Keep the same terminal size (24x80 default) for consistent comparisons.

## Example Output (Release build)
```
| Backend | Test Case | Elapsed (s) | Performance | Unit |
| Original VTerm | Throughput (10KB write + update) | 0.087 | 11446.37 | KB/sec |
| Original VTerm | Redraw (Single Line Change) | 0.003 | 39602.53 | fps |
| Original VTerm | Full Redraw (Clear + Redraw) | 0.002 | 43142.40 | fps |
| libvterm | Throughput (10KB write + update) | 0.074 | 13550.64 | KB/sec |
| libvterm | Redraw (Single Line Change) | 0.005 | 21940.18 | fps |
| libvterm | Full Redraw (Clear + Redraw) | 0.005 | 21491.62 | fps |
| wezterm | Throughput (10KB write + update) | 0.054 | 18576.95 | KB/sec |
| wezterm | Redraw (Single Line Change) | 0.018 | 5553.75 | fps |
| wezterm | Full Redraw (Clear + Redraw) | 0.007 | 13392.20 | fps |
| ghostty | Throughput (10KB write + update) | 0.061 | 16503.26 | KB/sec |
| ghostty | Redraw (Single Line Change) | 0.015 | 6504.51 | fps |
| ghostty | Full Redraw (Clear + Redraw) | 0.005 | 20509.04 | fps |
```
(If Ghostty is not compiled, the script will now error instead of silently falling back.)
