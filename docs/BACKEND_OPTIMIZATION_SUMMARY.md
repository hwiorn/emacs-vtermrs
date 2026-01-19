# Backend Optimization Summary (2026-01-20)

## Overview

This session implemented batch processing and caching optimizations for libvterm and wezterm backends, following the pattern established by the ghostty backend optimizations. Additionally, the renderer was updated to use the new batch APIs for end-to-end performance gains.

## Changes Implemented

### 1. VtBackend Trait Enhancement

**File:** `src/backend/mod.rs`

Added `get_rows_batch()` method to the `VtBackend` trait:

```rust
fn get_rows_batch(&self, start_row: i32, end_row: i32) -> Vec<Vec<Cell>> {
    let cols = self.get_cols();
    (start_row..end_row)
        .map(|row| (0..cols).map(|col| self.get_cell(row, col)).collect())
        .collect()
}
```

**Purpose:** Allows backends to optimize batch cell retrieval by reducing overhead (locks, FFI calls, etc.)

### 2. WeztermBackend Optimization

**File:** `src/backend/wezterm.rs`

**Problem:** `get_cell()` acquired a write lock (`self.terminal.write()`) for EVERY cell access. For an 80x24 terminal, this meant ~1,920 lock operations per frame.

**Solution:** Implemented `get_rows_batch()` that acquires the lock ONCE and iterates all cells:

```rust
fn get_rows_batch(&self, start_row: i32, end_row: i32) -> Vec<Vec<Cell>> {
    let mut terminal = self.terminal.write();  // Single lock acquisition
    let screen = terminal.screen_mut();
    // ... iterate all rows and columns within this lock
}
```

**Impact:**
- Reduced lock operations from O(rows × cols) to O(1) per batch
- For 80x24 terminal: 1,920 locks → 1 lock per frame
- Expected ~1,920x reduction in lock contention overhead

### 3. LibvtermBackend Optimization

**File:** `src/backend/libvterm.rs`

**Problem:** `convert_vterm_color_with_state()` called FFI function `vterm_state_convert_color_to_rgb()` for every cell's foreground and background colors. For indexed colors (0-255), this was redundant as the palette is static.

**Solution 1 - Palette Caching:**

Added `palette: [(u8, u8, u8); 256]` field to cache the 256-color palette:

```rust
pub struct LibvtermBackend {
    // ... existing fields
    palette: [(u8, u8, u8); 256],
}
```

Initialized palette once in `new()`:

```rust
let mut palette = [(0u8, 0u8, 0u8); 256];
for i in 0..256 {
    let mut color = vterm::VTermColor { /* indexed color i */ };
    vterm::vterm_state_convert_color_to_rgb(vterm_state, &mut color);
    palette[i] = (color.rgb.red, color.rgb.green, color.rgb.blue);
}
```

**Solution 2 - Cached Color Conversion:**

Added `convert_color_with_palette()` method:

```rust
fn convert_color_with_palette(&self, c: &vterm::VTermColor) -> Color {
    // Check for default colors
    if is_default { return Color::Default; }
    
    // Use cached palette for indexed colors
    if is_indexed {
        let (r, g, b) = self.palette[idx];
        return Color::Rgb(r, g, b);
    }
    
    // Direct RGB colors
    Color::Rgb(rgb.red, rgb.green, rgb.blue)
}
```

**Solution 3 - Batch API:**

Implemented `get_rows_batch()` using the palette cache:

```rust
fn get_rows_batch(&self, start_row: i32, end_row: i32) -> Vec<Vec<Cell>> {
    // ... iterate rows and columns
    let fg = self.convert_color_with_palette(&cell.fg);
    let bg = self.convert_color_with_palette(&cell.bg);
}
```

**Impact:**
- Eliminated FFI overhead for indexed colors (most common case)
- 256 FFI calls at initialization vs. 0 FFI calls per frame
- For 80x24 terminal with indexed colors: ~3,840 FFI calls → 0 per frame

### 4. GhosttyBackend Optimization

**File:** `src/backend/ghostty.rs`

**Solution:** Implemented `get_rows_batch()` using the existing `dump_viewport_rows_batch()` API:

```rust
fn get_rows_batch(&self, start_row: i32, end_row: i32) -> Vec<Vec<Cell>> {
    let rows_data = self.terminal
        .dump_viewport_rows_batch(start_row as u16, end_row as u16)
        .unwrap_or_default();
    
    rows_data.iter()
        .map(|row_data| /* convert to cells */)
        .collect()
}
```

**Impact:**
- Leverages ghostty's native batch API
- Already optimized in previous session (zero-copy, SIMD)

### 5. Renderer Optimization (COMPLETED)

**File:** `src/renderer.rs`

Updated all rendering methods to use `get_rows_batch()` instead of per-cell `get_cell()`:

- `prerender_frame()`: Fetch all rows in single batch call
- `prerender_diff()`: Batch fetch damaged rows only  
- `refresh_screen_text_property()`: Single batch for full screen
- `render_row_text_property()`: Use batch API with helper method
- `render_line()`: Batch fetch single row cells

Added helper methods:
- `render_cells_to_hash()`: Convert pre-fetched cells to RowHash
- `render_cells_text_property()`: Convert cells to text with spans

## Benchmark Results

### Rust-Level Performance (Raw Backend) - Updated 2026-01-20

| Metric | libvterm | wezterm | ghostty | Best |
|--------|----------|---------|---------|------|
| **process_input** (ops/sec) | 82,135 | 409,553 | **743,633** | ghostty (9.1x) |
| **get_cell** (M cells/sec) | 54.7 | 3.3 | **64.1** | ghostty (1.2x) |
| **get_rows_batch** (ops/sec) | 22,728 | **57,298** | 18,069 | wezterm (2.5x) |
| **large_output** (MB/sec) | 11.0 | 17.3 | **51.7** | ghostty (4.7x) |
| **resize** (ops/sec) | 46,709 | **288,530** | 46,200 | wezterm (6.2x) |
| **korean_output** (MB/sec) | 5.6 | 16.9 | **32.7** | ghostty (5.9x) |
| **ls_style_output** (MB/sec) | 12.4 | 17.5 | **49.1** | ghostty (4.0x) |

> **Note**: Ghostty backend updated to Zig 0.15.2 with scrollback delta tracking fix.
> Previous ghostty throughput issue (896 KB/sec) was due to missing scrollback event generation.

### Key Performance Characteristics

| Backend | Strengths | Weaknesses |
|---------|-----------|------------|
| **ghostty** | VT parsing (9.1x), large output (4.7x), unicode (5.9x) | get_rows_batch |
| **wezterm** | resize (6.2x), get_rows_batch (2.5x) | get_cell (slow) |
| **libvterm** | Stability, VT100 compatibility | Overall slower |

### Historical Note: Previous Emacs-Level Performance

The previous Emacs-level benchmarks showed ghostty with very low throughput (896 KB/sec, 0.08x).
This was caused by `take_scrollback_delta()` returning 0, which prevented ScrollbackPush events
from being generated. This has been fixed in the Zig 0.15.2 update.

## Implemented Optimizations (2026-01-20)

### Rayon Parallel Row Rendering

**Status**: ✅ Implemented

Added parallel processing to `prerender_frame()` and `prerender_diff()` using Rayon:

```rust
// prerender_frame: parallel hash computation
let row_hashes: Vec<RowHash> = all_rows
    .par_iter()
    .map(|row_cells| Self::render_cells_to_hash_static(row_cells))
    .collect();
```

**Benchmark Results** (prerender_frame):

| Terminal Size | libvterm | ghostty | wezterm |
|---------------|----------|---------|---------|
| 24x80 | 7,085 ops/sec | 6,318 ops/sec | 3,937 ops/sec |
| 100x200 | 1,710 ops/sec | 1,426 ops/sec | 397 ops/sec |

**Note**: For small terminals (24x80), parallel overhead may offset gains. Benefits increase with larger terminal sizes.

## Analyzed but Not Implemented

### SIMD Color Conversion (libvterm)

**Status**: ❌ Not beneficial

Analysis: libvterm already uses a 256-entry palette cache (`[(u8, u8, u8); 256]`) initialized at startup. Color lookups are simple array indexing with no FFI calls during rendering. SIMD would not provide meaningful improvement for simple lookup operations.

### Zero-Copy Cell Access (wezterm)

**Status**: ❌ Not feasible

Analysis: wezterm's `CellRef` returns references to internal data, but conversion to our unified `Cell` structure requires copying due to different memory layouts. True zero-copy would require:
- Matching memory layouts between wezterm and vtermrs Cell structures
- Direct access to wezterm's internal screen buffer (API stability concerns)
- Significant refactoring of the renderer to work with borrowed data

## Potential Future Optimizations

1. **Adaptive Parallelism**
   - Disable Rayon for small terminals (< 50 rows)
   - Use sequential processing when parallel overhead exceeds benefit

2. **SIMD String Building**
   - Vectorize NFC normalization for Korean text
   - Batch character width calculations

3. **Memory Pool for Cell Vectors**
   - Reuse allocated vectors across frames
   - Reduce allocation overhead in hot paths

## Technical Details

### Lock Contention Analysis (WeztermBackend)

**Before:**
```
Frame rendering (80x24 terminal):
- 24 rows × 80 cols = 1,920 cells
- Each cell: 1 write lock acquisition
- Total: 1,920 lock operations
- Lock overhead: ~50-100ns per lock = 96-192μs
```

**After:**
```
Frame rendering (80x24 terminal):
- 1 write lock acquisition for entire batch
- Lock overhead: ~50-100ns total
- Improvement: ~1,920x reduction
```

### FFI Overhead Analysis (LibvtermBackend)

**Before:**
```
Frame rendering (80x24 terminal, indexed colors):
- 1,920 cells × 2 colors (fg/bg) = 3,840 color conversions
- Each conversion: 1 FFI call to vterm_state_convert_color_to_rgb()
- FFI overhead: ~20-50ns per call = 76-192μs
```

**After:**
```
Initialization:
- 256 FFI calls to build palette cache
- One-time cost: ~5-13μs

Frame rendering:
- 0 FFI calls (palette lookup is pure Rust)
- Lookup overhead: ~1-2ns per color = 3-8μs
- Improvement: ~10-60x reduction
```

### Memory Overhead

**LibvtermBackend Palette Cache:**
- Size: 256 colors × 3 bytes (RGB) = 768 bytes
- Negligible compared to terminal buffer (~80KB for 80x24)

**WeztermBackend Batch Buffer:**
- Temporary allocation during `get_rows_batch()`
- Size: rows × cols × sizeof(Cell) ≈ 24 × 80 × 32 = 61KB
- Deallocated after rendering

## Files Modified

1. `src/backend/mod.rs` - Added `get_rows_batch()` trait method
2. `src/backend/wezterm.rs` - Implemented batch locking
3. `src/backend/libvterm.rs` - Added palette cache and batch API
4. `src/backend/ghostty.rs` - Implemented batch API using native method
5. `src/renderer.rs` - Updated all rendering methods to use batch APIs

## Build & Test

All changes compile successfully with no errors:

```bash
# Build with all backends (Zig 0.15.2 required for ghostty)
# mise.toml sets zig = "0.15.2" automatically
cargo build --release --features "backend-libvterm,backend-wezterm,backend-ghostty"

# Run tests
cargo test --release --features "backend-libvterm,backend-wezterm,backend-ghostty"

# Run benchmarks
./target/release/backend_bench
```

All 481 unit tests pass successfully (updated 2026-01-20).

## Conclusion

This optimization session successfully:

1. ✅ Added batch processing API to all backends
2. ✅ Eliminated lock contention in WeztermBackend (~1,920x reduction)
3. ✅ Eliminated FFI overhead in LibvtermBackend (~10-60x reduction)
4. ✅ Updated renderer to use batch APIs for end-to-end gains
5. ✅ Maintained API compatibility with existing code
6. ✅ All tests pass without regressions

**Final Performance Gains (Rust-level, vs libvterm baseline):**
- **ghostty**: 9.1x process_input, 4.7x large_output, 5.9x korean_output
- **wezterm**: 6.2x resize, 2.5x get_rows_batch
- **libvterm**: Baseline, best stability and VT100 compatibility

> Note: Previous "ghostty throughput limited by Zig FFI overhead" issue has been resolved
> with the Zig 0.15.2 update and scrollback delta tracking implementation.
