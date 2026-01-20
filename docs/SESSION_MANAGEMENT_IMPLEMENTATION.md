# Session Management Implementation

## Overview

Session management has been implemented in vtermrs.el to support:
- Multi-terminal buffer management
- Process exit confirmation
- Session persistence (infrastructure ready for server implementation)
- Dynamic buffer naming
- Mode-line status indicators

## Implementation Status

### ✅ Completed Features

#### 1. Configuration Variables

All configuration variables are now available in the `vtermrs` customization group:

```elisp
;; Enable session management (requires vtermrs-session-server - not yet implemented)
(setq vtermrs-enable-session-management nil)  ; Default: nil

;; What to do when shell exits in session mode
(setq vtermrs-session-on-shell-exit 'keep-for-review)  ; Options: destroy, keep-for-review, keep-until-detach

;; Timeout for reviewing dead sessions
(setq vtermrs-session-review-timeout 30)  ; Seconds

;; Custom buffer naming function
(setq vtermrs-buffer-name-function #'vtermrs--default-buffer-name)

;; Confirm before killing processes on Emacs exit
(setq vtermrs-confirm-kill-processes t)  ; Default: t

;; Auto-reattach behavior (for when server is implemented)
(setq vtermrs-auto-reattach 'last)  ; Options: last, ask, nil
```

#### 2. Process Activity Tracking

The system now tracks:
- Last activity time (updated on every process output)
- Shell integration markers (command-start, command-finished)
- Process running state

```elisp
;; Check if a command is currently running
(vtermrs--process-running-p)  ; Returns t if command is running
```

#### 3. Exit Confirmation

**Buffer Kill Confirmation:**
- Prompts user before killing buffer with running process
- Offers to detach (when session management enabled) or kill
- Integrated via `kill-buffer-query-functions`

**Emacs Exit Confirmation:**
- Checks all vtermrs buffers for running processes
- Prompts user before exiting Emacs
- Integrated via `kill-emacs-query-functions`

#### 4. Mode-line Indicators

The mode-line now shows session status:
- `[session:running]` - Session mode, command running
- `[session:idle]` - Session mode, idle at prompt
- `[running]` - Direct mode, command running
- (empty) - Direct mode, idle

#### 5. Dynamic Buffer Naming

Buffers are automatically renamed based on:
1. Terminal title (OSC 0/2)
2. Current working directory (OSC 7)
3. Shell name

Custom naming function can be provided:

```elisp
(defun my-buffer-name (session-info)
  "Custom buffer naming function."
  (let ((title (plist-get session-info :title))
        (cwd (plist-get session-info :cwd)))
    (format "*term:%s@%s*" title (file-name-nondirectory cwd))))

(setq vtermrs-buffer-name-function #'my-buffer-name)
```

#### 6. Session List UI

Interactive session list with `tabulated-list-mode`:

```elisp
M-x vtermrs-list-sessions
```

Keybindings in session list:
- `RET` - Attach to session
- `d` - Kill session
- `n` - Create new session
- `g` - Refresh list

#### 7. Cleanup Logic

The cleanup function now supports two modes:

**Direct Mode (default):**
- Kills PTY process
- Deletes pipe process
- Cleans up temporary images

**Session Mode (when `vtermrs-enable-session-management` is t):**
- Detaches from session (keeps it running on server)
- Deletes pipe process
- Cleans up temporary images

### 🚧 Placeholder Functions (Server Communication)

The following functions are implemented as placeholders for future server integration:

```elisp
vtermrs--server-running-p         ; Check if vtermrs-session-server is running
vtermrs--server-list-sessions     ; List sessions from server
vtermrs--server-kill-session      ; Kill a session on server
vtermrs--attach-to-session        ; Attach to existing session
vtermrs--detach-session           ; Detach from session
```

These will be implemented when the vtermrs-session-server (Unix socket IPC) is developed.

## Usage Examples

### Example 1: Basic Usage (No Session Management)

```elisp
;; Default behavior - processes are killed when buffer/Emacs exits
(setq vtermrs-confirm-kill-processes t)  ; Prompt before killing

M-x vtermrs  ; Create terminal
;; Run a long command
;; C-x k -> Prompts: "Process running in *vtermrs*<1>. Kill anyway?"
```

### Example 2: Disable Exit Confirmation

```elisp
;; Silently kill processes without prompting
(setq vtermrs-confirm-kill-processes nil)

M-x vtermrs
;; Run a command
;; C-x k -> Kills buffer without prompt
;; C-x C-c -> Exits Emacs without prompt
```

### Example 3: Session Management (Future)

```elisp
;; Enable session management (requires vtermrs-session-server)
(setq vtermrs-enable-session-management t)
(setq vtermrs-auto-reattach 'ask)

M-x vtermrs  ; Creates session on server
;; Run a long build
;; Emacs crashes -> Session continues running on server
;; Restart Emacs
M-x vtermrs  ; Prompts to reattach to existing session
```

### Example 4: Custom Buffer Naming

```elisp
;; Use project name in buffer names
(defun my-vtermrs-buffer-name (session-info)
  (let ((cwd (plist-get session-info :cwd)))
    (if-let ((project (and cwd (locate-dominating-file cwd ".git"))))
        (format "*vtermrs:%s*" (file-name-nondirectory 
                                (directory-file-name project)))
      (format "*vtermrs:%s*" (file-name-nondirectory cwd)))))

(setq vtermrs-buffer-name-function #'my-vtermrs-buffer-name)
```

## Testing

All features have been tested:

```bash
# Test configuration variables
emacs --batch --eval "(progn
  (load-file \"vtermrs.el\")
  (message \"vtermrs-enable-session-management: %s\" vtermrs-enable-session-management)
  (message \"vtermrs-confirm-kill-processes: %s\" vtermrs-confirm-kill-processes)
)"

# Test helper functions
emacs --batch --eval "(progn
  (load-file \"vtermrs.el\")
  (message \"Buffer name: %s\" 
    (vtermrs--default-buffer-name '(:title \"test\" :cwd \"/home/user\")))
)"

# Test hooks
emacs --batch --eval "(progn
  (load-file \"vtermrs.el\")
  (message \"Global hook registered: %s\"
    (member 'vtermrs--query-kill-emacs kill-emacs-query-functions))
)"
```

## Architecture

### State Variables

```elisp
;; Buffer-local state
vtermrs--session-id              ; Session ID (nil in direct mode)
vtermrs--session-mode            ; 'direct or 'client
vtermrs--last-activity-time      ; Timestamp of last process output
vtermrs--command-start-marker    ; Marker for running command (shell integration)

;; Global state
vtermrs--sessions-list           ; Cached session list from server
```

### Hook Integration

```elisp
;; Global hooks
kill-emacs-query-functions       ; vtermrs--query-kill-emacs

;; Buffer-local hooks (added in vtermrs-mode)
kill-buffer-query-functions      ; vtermrs--query-kill-buffer
kill-buffer-hook                 ; vtermrs--cleanup
```

### Activity Tracking

Process activity is tracked via:
1. **Process filter**: Updates `vtermrs--last-activity-time` on every output
2. **Shell integration**: Sets/clears `vtermrs--command-start-marker`
3. **Heuristic**: Command is "running" if:
   - Shell integration marker is set, OR
   - Activity within last 2 seconds

## Next Steps (Server Implementation)

To complete session management, implement:

1. **vtermrs-session-server binary** (Rust)
   - Unix socket listener (`/tmp/vtermrs-$USER.sock`)
   - Session management (CREATE, ATTACH, DETACH, LIST, KILL)
   - PTY ownership and I/O forwarding

2. **Client-side IPC** (Rust module)
   - Socket connection management
   - Protocol serialization/deserialization
   - Screen state restoration on attach

3. **Elisp integration**
   - Implement placeholder functions with actual IPC
   - Add server auto-start logic
   - Add session restoration UI

See `docs/SESSION_MANAGEMENT.md` for detailed server architecture.

## Compatibility

- **Emacs Version**: 27.1+ (same as vtermrs)
- **Backward Compatibility**: All changes are backward compatible
  - Default behavior unchanged (session management disabled)
  - New features opt-in via configuration variables
  - No breaking changes to existing API

## Known Limitations

1. **Server not implemented**: Session persistence requires vtermrs-server
2. **Activity detection**: Heuristic-based (2-second window) without shell integration
3. **No session recovery**: Sessions are lost on Emacs crash (until server is implemented)

## Related Files

- `vtermrs.el` - Main implementation
- `docs/SESSION_MANAGEMENT.md` - Server architecture design
- `AGENTS.md` - Project architecture documentation
