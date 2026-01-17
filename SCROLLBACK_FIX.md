# Scrollback Rendering Bug Fix

## Problem

When using the wezterm backend, scrollback lines were rendered in **reverse order** (newest first instead of oldest first), causing:
- Missing lines at the beginning of scrollback
- Duplicate content between scrollback and visible screen
- Incorrect line ordering in the Emacs buffer

## Root Cause

In `src/renderer.rs`, the `refresh_scrollback()` method was iterating through new scrollback lines in the wrong order:

```rust
// BEFORE (WRONG):
for i in (0..lines_to_render).rev() {
    if let Some(line) = self.scrollback.get(i) {
        // Renders: get(15), get(14), ..., get(0)
        // But get(0) = newest, get(15) = oldest
        // So this renders: newest → oldest (WRONG!)
    }
}
```

## Understanding the Data Flow

### 1. Wezterm Backend Pushes Lines (Oldest First)

When scrollback grows by `delta` lines, wezterm reads them from its internal scrollback:

```rust
// src/backend/wezterm.rs:244-291
for i in (0..delta).rev() {  // i = delta-1, ..., 1, 0
    let row_index = -(i + 1);  // row_index = -delta, ..., -2, -1
    // Reads: oldest → newest
    lines_to_send.push(line);
}
```

Example with `delta=16`:
- Iteration 1: `i=15`, `row_index=-16` (oldest line)
- Iteration 16: `i=0`, `row_index=-1` (newest line)

### 2. Renderer Receives Lines (Oldest First)

The renderer's `add_scrollback_line()` is called for each line in order:

```rust
// src/renderer.rs:112-131
pub fn add_scrollback_line(&mut self, line: ScrollbackLine) {
    self.scrollback.push(line);  // RingScrollback.push()
}
```

After pushing 16 lines:
- `scrollback.get(0)` = **newest** (line 16)
- `scrollback.get(1)` = line 15
- ...
- `scrollback.get(15)` = **oldest** (line 1)

This is because `RingScrollback.get(index)` returns the `index`-th most recent line:

```rust
// src/scrollback.rs:269-276
pub fn get(&self, index: usize) -> Option<&ScrollbackLine> {
    if index >= self.len {
        return None;
    }
    let actual_index = (self.head + self.capacity - 1 - index) % self.capacity;
    self.buffer[actual_index].as_ref()
}
```

### 3. Renderer Must Insert Oldest First

When rendering to Emacs buffer, we insert at `point-min` and append lines sequentially:

```elisp
(goto-char (point-min))
(insert line1 "\n")  ; First line in buffer
(insert line2 "\n")  ; Second line in buffer
...
```

So we need to insert **oldest first** to maintain chronological order.

## The Fix

Change the iteration to access scrollback indices in reverse:

```rust
// AFTER (CORRECT):
for i in (0..lines_to_render) {  // i = 0, 1, 2, ..., 15
    let sb_index = lines_to_render - 1 - i;  // sb_index = 15, 14, ..., 0
    if let Some(line) = self.scrollback.get(sb_index) {
        // Renders: get(15), get(14), ..., get(0)
        // Which is: oldest → newest (CORRECT!)
    }
}
```

## Verification

To test the fix:

1. Build with wezterm backend:
   ```bash
   cargo build --release --features "backend-libvterm,backend-wezterm"
   ```

2. In Emacs:
   ```elisp
   (setq vtermrs-backend 'wezterm)
   M-x vtermrs
   ```

3. Run a command with long output:
   ```bash
   ls -lah ~
   ```

4. Check that the buffer starts with the first line of output (e.g., "total ...") instead of a line from the middle.

## Files Modified

- `src/renderer.rs` (lines 265-267, 278): Fixed scrollback iteration order

## Related Code

- `src/backend/wezterm.rs` (lines 244-291): Scrollback line reading
- `src/scrollback.rs` (lines 227-298): RingScrollback implementation
- `src/lib.rs`: Event handling and renderer invocation
