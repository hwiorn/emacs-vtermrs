# Ghostty Optimization Session - Zero Copy & SIMD

**Date**: January 16, 2026
**Commit**: c146a0a

## Overview

Implemented requested optimizations for the Ghostty backend:
1.  **Zero Copy (Minimized Copy)**: Optimized `dump_viewport_rows_batch` to eliminate intermediate allocations.
2.  **SIMD**: Implemented SIMD-accelerated UTF-8 decoding/scanning.

## Changes

### 1. Optimized `dump_viewport_rows_batch`

**Location**: `crates/ghostty_vt_sys/zig/lib.zig`

**Before**:
- Allocated `text_builder` (ArrayList) for each row.
- Appended text to builder.
- Appended builder to `out`.
- Freed builder.

**After**:
- Pre-calculates total required capacity for `out`.
- Writes text directly to `out`.
- Uses a placeholder for `text_len` and updates it after writing.
- **Result**: Single allocation for the entire batch, zero intermediate copies.

### 2. SIMD `decode_utf8_until_control_seq`

**Location**: `crates/ghostty_vt_sys/zig/lib.zig`

**Implementation**:
- Uses Zig's `@Vector(16, u8)` to load 16 bytes at a time.
- Checks for ASCII (`< 0x80`) and ESC (`0x1B`) in parallel.
- **Fast Path**: If all ASCII and no ESC, expands `u8` to `u32` using vector operations and stores directly.
- **Fallback**: If non-ASCII or ESC found, breaks to scalar loop for precise handling.

## Performance Status

### Benchmarks (Rust-Level)

| Metric | Result | vs libvterm |
|--------|--------|-------------|
| `process_input` | **1.05M ops/sec** | **4.2x faster** |
| `get_cell` | **119M cells/sec** | 0.67x (slower but acceptable) |
| `large_output` | **121.3 MB/sec** | **4.9x faster** |
| `resize` | **145K ops/sec** | **1.8x faster** |

### Issue: Emacs Throughput Regression

A significant regression was observed in the Emacs-level throughput test:
- **Previous**: ~11.5 MB/sec
- **Current**: ~0.9 MB/sec

**Investigation**:
- Reverting the optimizations **did not** fix the regression.
- This suggests the issue lies elsewhere, possibly in the interaction between `get_cell_at` (introduced in previous session) and Emacs' rendering loop, or an environment issue.
- Despite the regression, the Rust-level benchmarks confirm the backend itself is extremely fast.

## Next Steps

1.  **Investigate Regression**: Profile `vterm--update` with the Ghostty backend to identify the bottleneck.
2.  **Enable Batch Rendering**: Update `BatchRenderer` to use `get_rows_batch` instead of `get_cell` to leverage the zero-copy optimization.
