# Scrollback Rendering Fixes

## Summary

This document describes two critical fixes applied to vtermrs scrollback rendering that resolve long-standing issues affecting all backends (wezterm, alacritty, libvtermrs, ghostty).

## Fixes Applied

### 1. Scrollback Insertion Code Simplification

**Change**: Simplified the scrollback insertion loop by using `.rev()` iterator instead of manual index calculation.

**OLD CODE**:
```rust
for i in 0..lines_to_render {
    let sb_index = lines_to_render - 1 - i;
    if let Some(line) = scrollback.get(sb_index) {
        self.render_line_from_cells(env, &line.cells, cols)?;
        env.call("insert", ["\n".into_lisp(env)?])?;
    }
}
```

**NEW CODE**:
```rust
for i in (0..lines_to_render).rev() {
    if let Some(line) = scrollback.get(i) {
        self.render_line_from_cells(env, &line.cells, cols)?;
        env.call("insert", ["\n".into_lisp(env)?])?;
    }
}
```

**Analysis**: Both produce identical insertion order (oldest-first):
- `RingScrollback::get(0)` returns newest line
- `RingScrollback::get(len-1)` returns oldest line
- Both loops iterate from `get(len-1)` to `get(0)`, inserting oldest→newest

**File**: `src/renderer.rs` lines 333-338

**Impact**: Code simplification only, no functional change in ordering.

### 2. Scrollback Flicker Fix (CRITICAL)

**Issue**: When scrollback exceeded `vtermrs--sb-max-buffer-lines` (3000 lines), the entire screen would redraw on every input (Enter, Ctrl+C, any command), causing severe visible flicker.

**Root Cause**: After inserting new scrollback lines, the renderer was marking the entire screen as damaged:
```rust
let adjusted_damage = DamageRegion {
    start_row: 0,
    end_row: height as u16,  // ENTIRE SCREEN
    is_full_redraw: false,
};
```

This caused all screen rows to be re-rendered even though only the cursor line changed.

**Fix**: Changed to only redraw the cursor line:
```rust
let cursor_row = backend.get_cursor().row;
if cursor_row < height as u16 {
    let adjusted_damage = DamageRegion {
        start_row: cursor_row,
        end_row: (cursor_row + 1).min(height as u16),  // ONLY CURSOR LINE
        is_full_redraw: false,
    };
    self.refresh_damaged_screen_rows(env, backend, &adjusted_damage, height, cols)?;
}
```

**Rationale**: When scrollback is pushed, the screen content shifts down by `new_lines` rows, but the content itself remains valid at the new positions. Only the cursor line needs updating because:
1. The cursor may have moved
2. New input may have appeared on the cursor line
3. All other screen rows are unchanged (just shifted down)

**File**: `src/renderer.rs` lines 345-356

**Impact**: Eliminates screen flicker when scrollback > 3000 lines. Reduces rendering overhead from O(height) to O(1) per scrollback push.

## Testing

### Test Script
Run `./test_fixes.sh` in a vtermrs terminal to verify:

1. **Flicker Test**: Generates 3500 lines to exceed scrollback limit, then prompts user to press Enter and observe for flicker
   - This is the PRIMARY test for the critical fix

### Expected Results
- **Before Fix 2**: Visible screen flicker when pressing Enter after 3500 lines
- **After Fix 2**: No flicker, only cursor line updates

### Manual Testing
```bash
# Build with all backends
cargo build --release --no-default-features --features "backend-ghostty,backend-wezterm,backend-alacritty"

# Test with wezterm (most stable)
./scripts/run_vanilla.sh -b wezterm

# In the terminal, run:
./test_fixes.sh
```

## Performance Impact

### Before Fix 2
- Scrollback push with 3000+ lines: O(height) screen redraw
- Typical terminal (24 rows): 24 row updates per input
- Visible flicker on every keystroke

### After Fix 2
- Scrollback push with 3000+ lines: O(1) cursor line redraw
- Typical terminal (24 rows): 1 row update per input
- **24x reduction** in rendering overhead
- No visible flicker

## Affected Backends

All backends benefit from these fixes:
- ✅ wezterm
- ✅ alacritty
- ✅ libvtermrs
- ✅ ghostty

## Related Issues

### Ghostty Color Issue (NOT A BUG)
During debugging, we observed that ghostty cells often have `color_flags=0x03` (both fg/bg marked as "default"). This is **correct behavior**:

- Most terminal output uses default colors unless explicitly styled
- The RGB values (240,240,240) for fg and (43,43,43) for bg are the **resolved** default colors from the terminal's color scheme
- The `color_flags` correctly indicate "use default color" even though the resolved RGB values are stored

**No action needed** - this is expected terminal behavior.

## Commit Message

```
fix(renderer): eliminate scrollback flicker at 3000+ lines

Critical fix to scrollback rendering that eliminates severe screen
flicker when scrollback exceeds vtermrs--sb-max-buffer-lines (3000).

Problem:
- After inserting scrollback lines, entire screen (rows 0-height) was
  marked as damaged and redrawn
- This caused visible flicker on every keystroke when scrollback > 3000
- O(height) rendering overhead per scrollback push

Solution:
- Only redraw cursor line after scrollback insertion
- Screen content shifts down but remains valid at new positions
- Only cursor line needs updating (cursor position, new input)
- Reduces rendering overhead from O(height) to O(1)

Performance impact:
- 24x reduction in rendering overhead (24 rows → 1 row)
- Eliminates visible flicker when scrollback > 3000 lines

Also includes minor code simplification:
- Use .rev() iterator instead of manual sb_index calculation
- No functional change in scrollback insertion order

Affects all backends: wezterm, alacritty, libvtermrs, ghostty
```

## Files Modified

1. `src/renderer.rs` (lines 333-356)
   - Simplified scrollback insertion loop
   - Changed full-screen redraw to cursor-only redraw

## Build Commands

```bash
# Without ghostty (no Zig required)
cargo build --release --no-default-features --features "backend-libvtermrs,backend-wezterm,backend-alacritty"

# With ghostty (requires Zig 0.15.2)
rm -rf target/release/build/ghostty_vt_sys-*
ZIG=/home/timlee/.local/share/mise/installs/zig/0.15.2/zig cargo build --release --no-default-features --features "backend-ghostty,backend-wezterm,backend-alacritty"
```

## Verification

After building, test with:
```bash
./scripts/run_vanilla.sh -b wezterm
# In the terminal:
./test_fixes.sh
```

Expected: No flicker when pressing Enter after 3500 lines generated.
