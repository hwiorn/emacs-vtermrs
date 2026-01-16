# Scrollback Synchronization Fix

## Problem

User reported scrollback buffer issues across all backends:
- **wezterm/ghostty**: After `ls -lah`, scrolling up/down shows partial scrolling, buffer content gets mixed up
- **libvterm**: After `ls -lah` with buffer overflow, all text disappears leaving only prompt at bottom
- Issue occurs especially after resize or when scrollback lines are fetched and then scrolling back down

## Root Cause

The renderer tracked scrollback state (`sb_current`) based on `ScrollbackPush` events, but this could get out of sync with the backend's actual scrollback buffer size. Possible causes:
1. Events missed during processing
2. Event count mismatch with actual scrollback growth
3. State desync after resize or alt screen changes

## Solution

Added **synchronization check** in `refresh_scrollback()` (src/renderer.rs:164-220):

```rust
// Synchronize with backend scrollback state
let backend_sb_len = backend.scrollback_len() as i64;

// If backend scrollback differs from our tracking, we need to resync
if backend_sb_len != self.sb_current {
    eprintln!(
        "[vtermrs] Scrollback desync detected: backend={}, renderer={}, pending={}",
        backend_sb_len, self.sb_current, self.sb_pending
    );
    
    // Adjust sb_pending to match the actual difference
    let actual_new_lines = backend_sb_len - self.sb_current;
    if actual_new_lines > 0 {
        self.sb_pending = actual_new_lines;
    } else {
        // Backend scrollback shrank (shouldn't happen normally)
        self.sb_current = backend_sb_len;
        self.sb_pending = 0;
        return Ok(());
    }
}
```

### How It Works

1. **Before rendering scrollback**, check `backend.scrollback_len()`
2. **Compare** with renderer's `sb_current` tracking
3. **If mismatch detected**:
   - Log desync message to stderr
   - Adjust `sb_pending` to match actual difference
   - Continue with corrected value
4. **If backend shrank** (edge case):
   - Force resync
   - Skip rendering (will trigger full redraw next time)

### Why This Works

- **Self-correcting**: Even if events are missed, the next render will detect and fix the desync
- **Minimal overhead**: Only one extra call to `scrollback_len()` per render
- **Diagnostic**: Desync messages help identify if event system has bugs
- **Graceful**: Handles edge cases like scrollback clearing

## Backend Support

All backends implement `scrollback_len()`:

| Backend | Implementation | Location |
|---------|---------------|----------|
| libvterm | `state.scrollback.len()` | src/backend/libvterm.rs:631 |
| wezterm | `prev_scrollback_len` (tracked) | src/backend/wezterm.rs:453 |
| ghostty | `terminal.scrollback_len()` | src/backend/ghostty.rs:430 |

## Testing

### Unit Tests
All 39 scrollback tests pass:
- 21 backend consistency tests (scrollback_consistency.rs)
- 15 renderer state tests (renderer_scrollback.rs)
- 3 ring buffer tests

```bash
ZIG=~/.local/share/mise/installs/zig/0.14.1/bin/zig \
  cargo test --release --features "backend-libvterm,backend-wezterm,backend-ghostty" scrollback
```

### Manual Testing

See `SCROLLBACK_TEST.md` for detailed test procedures:
1. Large output (50+ lines)
2. ls -lah in /usr/bin
3. Resize during scrollback

**Expected behavior**:
- No desync messages if events work correctly
- If desync occurs, one-time correction message appears
- Buffer content remains stable
- Scrolling works smoothly

## Diagnostic Output

When desync is detected, stderr shows:
```
[vtermrs] Scrollback desync detected: backend=25, renderer=20, pending=0
```

**Interpretation**:
- `backend=25`: Backend has 25 scrollback lines
- `renderer=20`: Renderer thought there were 20
- `pending=0`: No pending lines to render

**One-time correction** = Expected (fix working)
**Repeated corrections** = Bug in event system (needs investigation)

## Files Modified

1. `src/renderer.rs` - Added synchronization in `refresh_scrollback()`
2. `src/tests/mod.rs` - Registered renderer_scrollback module
3. `src/tests/renderer_scrollback.rs` - Created (15 tests)
4. `src/tests/scrollback_consistency.rs` - Created (21 tests)
5. `src/lib.rs` - Added `#[cfg(test)] mod tests;`

## Next Steps

1. **Manual testing** with real terminal usage (see SCROLLBACK_TEST.md)
2. **Monitor** for desync messages during normal use
3. **If repeated desyncs occur**:
   - Investigate event generation in backends
   - Check event processing in `do_redraw_impl()`
   - Verify scrollback_len() accuracy

## Performance Impact

**Negligible**: One extra `scrollback_len()` call per render cycle
- libvterm: O(1) - just returns vec.len()
- wezterm: O(1) - returns cached value
- ghostty: O(1) - FFI call to Zig function

## Commit Message

```
fix(renderer): add scrollback synchronization to prevent buffer desync

Renderer now checks backend.scrollback_len() before rendering scrollback
to detect and correct any mismatch between event-based tracking and
actual backend state.

Fixes scrollback buffer corruption issues where:
- Text gets mixed up after scrolling
- Content disappears after buffer overflow
- Partial scrolling shows incomplete data

All 39 scrollback tests pass.
```
