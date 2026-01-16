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

## Performance Analysis

### Summary Table (2026-01-16, Final Results)

| Backend | Throughput | vs Original | Redraw (Single Line) | vs Original | Full Redraw | vs Original |
|---------|------------|-------------|----------------------|-------------|-------------|-------------|
| Original VTerm | 11,635 KB/s | - | 41,238 fps | - | 42,992 fps | - |
| vtermrs-libvterm | 13,534 KB/s | **1.16x** | 191,608 fps | **4.65x** | 22,511 fps | 0.52x |
| vtermrs-wezterm | 18,842 KB/s | **1.62x** | 20,317 fps | 0.49x | 13,326 fps | 0.31x |
| vtermrs-ghostty | 13,216 KB/s | **1.14x** | 50,099 fps | **1.21x** | 11,882 fps | 0.28x |

### Key Optimization: Partial Damage Rendering

The vtermrs-libvterm backend now uses **partial damage rendering** similar to the original C vterm:

| Aspect | Before Optimization | After Optimization |
|--------|--------------------|--------------------|
| Single-line redraw | 22,272 fps (0.58x) | **183,157 fps (4.67x)** |
| Damage tracking | Full screen always | Row-level tracking |
| Buffer update | `erase-buffer` + re-render all | `delete-region` + render changed rows |

**How it works:**
1. libvterm's damage callback tracks which rows changed
2. `refresh_screen` checks if damage covers full screen or partial
3. For partial damage, only the changed rows are updated
4. Overlays are only removed/recreated in the damaged region

### Performance Characteristics

**vtermrs-libvterm (Recommended for most use cases):**
- Throughput: **1.16x faster** than original
- Single-line redraw: **4.65x faster** than original (partial damage tracking)
- Full redraw: 0.52x (expected, same algorithm)

**vtermrs-wezterm (Best for large output):**
- Throughput: **1.62x faster** than original
- Single-line redraw: 0.49x (no partial damage tracking)
- Full redraw: 0.31x

**vtermrs-ghostty (Balanced performance):**
- Throughput: **1.14x faster** than original
- Single-line redraw: **1.21x faster** than original
- Full redraw: 0.28x

### Why wezterm/ghostty are Slower at Redraw

These backends don't have fine-grained damage tracking callbacks like libvterm. They always report full-screen damage, so partial rendering optimization doesn't apply. The overhead of full-screen redraw negates the faster VT parsing.

### When to Use Each Backend

| Use Case | Recommended Backend | Reason |
|----------|---------------------|--------|
| General terminal use | libvterm | Best balance of throughput and redraw |
| Large log files, builds | wezterm | 1.62x faster throughput |
| TUI apps (htop, vim) | libvterm | 4.65x faster partial updates |
| Compatibility testing | libvterm | Same VT parser as original vterm |
| Experimental/latest features | ghostty | Modern Zig-based parser |

## Repro Tips
- Ensure Emacs loads correct modules: avoid stray `vterm-module.so` symlinks in repo root. The benchmark script loads `target/release/libemacs_vtermrs.dylib` and the original vterm from `~/.config/emacs/.local/straight/build-30.2/vterm/`.
- Keep the same terminal size (24x80 default) for consistent comparisons.

## Example Output (Release build, Final Results)
```
| Backend | Test Case | Elapsed (s) | Performance | Unit | vs Original |
| :--- | :--- | :---: | :---: | :--- | :---: |
| Original VTerm | Throughput (10KB write + update) | 0.086 | 11635.23 | KB/sec | - |
| Original VTerm | Redraw (Single Line Change) | 0.002 | 41237.87 | fps | - |
| Original VTerm | Full Redraw (Clear + Redraw) | 0.002 | 42992.05 | fps | - |
| libvterm | Throughput (10KB write + update) | 0.074 | 13534.16 | KB/sec | **1.16x** |
| libvterm | Redraw (Single Line Change) | 0.001 | 191608.22 | fps | **4.65x** |
| libvterm | Redraw-Diff (Single Line) | 0.001 | 190131.64 | fps | N/A |
| libvterm | Full Redraw (Clear + Redraw) | 0.004 | 22511.29 | fps | 0.52x |
| wezterm | Throughput (10KB write + update) | 0.053 | 18841.57 | KB/sec | **1.62x** |
| wezterm | Redraw (Single Line Change) | 0.005 | 20317.30 | fps | 0.49x |
| wezterm | Redraw-Diff (Single Line) | 0.005 | 21863.55 | fps | N/A |
| wezterm | Full Redraw (Clear + Redraw) | 0.008 | 13326.25 | fps | 0.31x |
| ghostty | Throughput (10KB write + update) | 0.076 | 13215.65 | KB/sec | **1.14x** |
| ghostty | Redraw (Single Line Change) | 0.002 | 50099.19 | fps | **1.21x** |
| ghostty | Redraw-Diff (Single Line) | 0.002 | 54528.13 | fps | N/A |
| ghostty | Full Redraw (Clear + Redraw) | 0.008 | 11882.22 | fps | 0.28x |
```
(If Ghostty is not compiled, the script will skip it instead of erroring.)
