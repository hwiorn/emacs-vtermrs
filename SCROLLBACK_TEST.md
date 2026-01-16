# Scrollback Synchronization Test

## What Was Fixed

Added synchronization between renderer's `sb_current` tracking and backend's actual `scrollback_len()`. 

**Problem**: Renderer tracked scrollback via events, but could get out of sync if events were missed or processed incorrectly.

**Solution**: In `refresh_scrollback()`, we now check `backend.scrollback_len()` and adjust `sb_pending` if there's a mismatch.

## Manual Test Procedure

### Test 1: Large Output (50+ lines)

1. Start Emacs: `emacs -Q -L . -l vtermrs.el`
2. Run: `M-x vtermrs`
3. In terminal, run: `for i in {1..50}; do echo "Line $i: $(date)"; done`
4. Wait for output to complete
5. **Scroll up** with `S-<prior>` (Shift+PageUp) or mouse wheel
6. **Scroll down** with `S-<next>` (Shift+PageDown) or mouse wheel
7. Check terminal window for stderr output with `[vtermrs]` prefix

**Expected**: 
- No desync messages if events are working correctly
- If desync occurs, you'll see: `[vtermrs] Scrollback desync detected: backend=X, renderer=Y, pending=Z`
- Buffer content should remain stable (no mixed-up text)

### Test 2: ls -lah in /usr/bin

1. Start Emacs: `emacs -Q -L . -l vtermrs.el`
2. Run: `M-x vtermrs`
3. In terminal, run: `cd /usr/bin && ls -lah`
4. Wait for output (should overflow screen)
5. **Scroll up** to see earlier entries
6. **Scroll down** back to prompt
7. Check for desync messages

**Expected**:
- Scrollback should work smoothly
- Text should not disappear or get mixed up
- Prompt should remain at bottom after scrolling down

### Test 3: Resize During Scrollback

1. Start Emacs: `emacs -Q -L . -l vtermrs.el`
2. Run: `M-x vtermrs`
3. Generate scrollback: `seq 1 100`
4. **Resize window** (drag Emacs window border)
5. **Scroll up and down**
6. Check for desync messages

**Expected**:
- Scrollback should remain consistent after resize
- No text corruption

## Checking for Desync Messages

Run Emacs from terminal to see stderr:

```bash
cd /Users/gglee/emacs-vtermrs
emacs -Q -L . -l vtermrs.el 2>&1 | grep vtermrs
```

Look for lines like:
```
[vtermrs] Scrollback desync detected: backend=25, renderer=20, pending=0
```

## Backend-Specific Testing

Test with each backend:

```elisp
;; Test libvterm (default)
(setq vtermrs-backend 'libvterm)
(vtermrs)

;; Test wezterm
(setq vtermrs-backend 'wezterm)
(vtermrs)

;; Test ghostty
(setq vtermrs-backend 'ghostty)
(vtermrs)
```

## What to Look For

### Good Signs ✅
- No desync messages in stderr
- Scrollback works smoothly
- Text remains stable when scrolling
- Prompt stays at bottom after scrolling down

### Bad Signs ❌
- Desync messages appear frequently
- Text gets mixed up or disappears
- Scrolling shows partial content
- Prompt moves to wrong position

## Debugging

If desync messages appear:

1. Note the values: `backend=X, renderer=Y, pending=Z`
2. Check if it's a one-time correction or repeated
3. One-time correction = **expected** (fix working)
4. Repeated corrections = **bug** (events not working)

## Next Steps

If desync messages appear repeatedly:
1. Check event generation in backends (ScrollbackPush events)
2. Check event processing in `do_redraw_impl()`
3. Verify scrollback_len() implementations in each backend
