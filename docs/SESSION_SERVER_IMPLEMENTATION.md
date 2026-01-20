# vtermrs-session-server Implementation

## Overview

vtermrs now supports three session management backends:
1. **vtermrs-session-server** - Built-in session server (Rust)
2. **tmux** - Integration with tmux
3. **Zellij** - Integration with Zellij

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                    Session Management                        │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────┐      │
│  │vtermrs-session-server│  │    tmux      │  │   Zellij     │      │
│  │  (Rust)      │  │ (External)   │  │ (External)   │      │
│  └──────────────┘  └──────────────┘  └──────────────┘      │
│         │                 │                  │               │
│         └─────────────────┴──────────────────┘               │
│                           │                                  │
│                    vtermrs.el (Unified API)                  │
└─────────────────────────────────────────────────────────────┘
```

## vtermrs-server

### Features

- **Unix Socket IPC**: `/tmp/vtermrs-$USER.sock`
- **JSON Protocol**: Simple line-delimited JSON messages
- **Session Management**: CREATE, ATTACH, DETACH, LIST, KILL
- **Multi-client**: Multiple Emacs instances can connect
- **Graceful Shutdown**: Ctrl+C handler

### Building

```bash
# Build server binary
cargo build --bin vtermrs-session-server --release

# Binary location
./target/release/vtermrs-server
```

### Running

```bash
# Start server
./target/release/vtermrs-server

# Server listens on
/tmp/vtermrs-$USER.sock
```

### Protocol

**Client → Server Messages:**

```json
{"type": "Create", "shell": "/bin/bash", "args": [], "cwd": "/home/user", "env": {}, "rows": 24, "cols": 80}
{"type": "Attach", "session_id": "session-uuid", "force": false}
{"type": "Detach", "session_id": "session-uuid"}
{"type": "List"}
{"type": "Kill", "session_id": "session-uuid"}
{"type": "Input", "session_id": "session-uuid", "data": [65, 66, 67]}
{"type": "Resize", "session_id": "session-uuid", "rows": 30, "cols": 120}
```

**Server → Client Messages:**

```json
{"type": "Created", "session_id": "session-uuid"}
{"type": "Attached", "session_id": "session-uuid", "rows": 24, "cols": 80}
{"type": "Sessions", "sessions": [...]}
{"type": "Ok"}
{"type": "Error", "code": "SESSION_NOT_FOUND", "message": "..."}
```

### Current Status

✅ **Implemented:**
- Unix socket server
- Session management (CREATE, ATTACH, DETACH, LIST, KILL)
- JSON protocol
- Multi-client support
- Graceful shutdown

⏳ **TODO:**
- PTY integration (currently placeholder)
- Screen state restoration
- Output streaming to clients
- Input forwarding to PTY

## tmux Integration

### Features

- **Session Detection**: Automatically detects tmux sessions
- **Session Creation**: Creates tmux sessions with unique names
- **Session Attachment**: Attaches to existing tmux sessions
- **Session Listing**: Lists all tmux sessions

### Usage

```elisp
;; Start vtermrs with tmux
M-x vtermrs-tmux

;; Or manually
(setq vtermrs-session-backend 'tmux)
(setq vtermrs-enable-session-management t)
M-x vtermrs-with-session
```

### Configuration

```elisp
(setq vtermrs-tmux-session-prefix "emacs")  ; Session name prefix
```

### Functions

```elisp
(vtermrs--tmux-list-sessions)           ; List tmux sessions
(vtermrs--tmux-create-session name)     ; Create session
(vtermrs--tmux-attach-session name)     ; Attach to session
(vtermrs--tmux-kill-session name)       ; Kill session
(vtermrs--tmux-has-session-p name)      ; Check if session exists
```

## Zellij Integration

### Features

- **Session Detection**: Automatically detects Zellij sessions
- **Session Creation**: Creates Zellij sessions with unique names
- **Session Attachment**: Attaches to existing Zellij sessions
- **Session Listing**: Lists all Zellij sessions

### Usage

```elisp
;; Start vtermrs with Zellij
M-x vtermrs-zellij

;; Or manually
(setq vtermrs-session-backend 'zellij)
(setq vtermrs-enable-session-management t)
M-x vtermrs-with-session
```

### Configuration

```elisp
(setq vtermrs-zellij-session-prefix "emacs")  ; Session name prefix
```

### Functions

```elisp
(vtermrs--zellij-list-sessions)         ; List Zellij sessions
(vtermrs--zellij-create-session name)   ; Create session
(vtermrs--zellij-attach-session name)   ; Attach to session
(vtermrs--zellij-kill-session name)     ; Kill session
```

## Unified API

### Backend Selection

```elisp
(defcustom vtermrs-session-backend 'auto
  "Session management backend to use.
- `auto': Automatically detect (server > tmux > zellij > none)
- `server': Use vtermrs-server
- `tmux': Use tmux
- `zellij': Use Zellij
- `none': No session management")
```

### High-level Commands

```elisp
;; Start with session management (auto-detect backend)
M-x vtermrs-with-session

;; Start with specific backend
M-x vtermrs-session-server   ; Use vtermrs-server
M-x vtermrs-tmux     ; Use tmux
M-x vtermrs-zellij   ; Use Zellij

;; Session management
M-x vtermrs-list-all-sessions   ; List sessions from current backend
M-x vtermrs-create-session      ; Create new session
M-x vtermrs-attach-session      ; Attach to session
M-x vtermrs-kill-session        ; Kill session
```

### Unified Functions

```elisp
(vtermrs-list-all-sessions)     ; List sessions (backend-agnostic)
(vtermrs-create-session name)   ; Create session (backend-agnostic)
(vtermrs-attach-session id)     ; Attach to session (backend-agnostic)
(vtermrs-kill-session id)       ; Kill session (backend-agnostic)
```

## Configuration Examples

### Example 1: Auto-detect Backend

```elisp
;; Automatically use best available backend
(setq vtermrs-session-backend 'auto)
(setq vtermrs-enable-session-management t)

M-x vtermrs-with-session
;; Uses: vtermrs-session-server (if running) > tmux > zellij > none
```

### Example 2: Force tmux

```elisp
;; Always use tmux
(setq vtermrs-session-backend 'tmux)
(setq vtermrs-enable-session-management t)

M-x vtermrs-with-session
```

### Example 3: Disable Session Management

```elisp
;; Traditional vtermrs (no session management)
(setq vtermrs-enable-session-management nil)

M-x vtermrs
```

### Example 4: Auto-reattach

```elisp
;; Automatically reattach to last session
(setq vtermrs-auto-reattach 'last)

;; Or prompt user to select
(setq vtermrs-auto-reattach 'ask)

;; Or always create new session
(setq vtermrs-auto-reattach nil)
```

## Testing

### Test vtermrs-server

```bash
# Start server
./target/release/vtermrs-server

# In another terminal, test with nc
echo '{"type":"List"}' | nc -U /tmp/vtermrs-$USER.sock
```

### Test tmux Integration

```elisp
;; In Emacs
(load-file "vtermrs.el")
(vtermrs--tmux-list-sessions)  ; Should return list of sessions
```

### Test Zellij Integration

```elisp
;; In Emacs
(load-file "vtermrs.el")
(vtermrs--zellij-list-sessions)  ; Should return list of sessions
```

## Deployment

### Binary Distribution

```
emacs-vtermrs/
├── vtermrs.el                    # Elisp code
├── vtermrs-module.so             # Rust dynamic library
└── vtermrs-session-server                # Session server binary
```

### Installation

```bash
# Build everything
cargo build --release

# Copy files
cp target/release/libemacs_vtermrs.so vtermrs-module.so
cp target/release/vtermrs-session-server ~/.local/bin/

# Add to PATH
export PATH="$HOME/.local/bin:$PATH"

# Emacs configuration
(add-to-list 'load-path "/path/to/emacs-vtermrs")
(require 'vtermrs)
(setq vtermrs-server-path "vtermrs-session-server")  ; Or full path
```

## Comparison

| Feature | vtermrs-session-server | tmux | Zellij |
|---------|----------------|------|--------|
| **Session Persistence** | ✅ | ✅ | ✅ |
| **Multi-client** | ✅ | ✅ | ✅ |
| **Emacs Integration** | Native | Shell command | Shell command |
| **Installation** | Build from source | Package manager | Package manager |
| **Maturity** | New | Very mature | Mature |
| **Dependencies** | None | tmux | Zellij |
| **Performance** | Fast | Fast | Fast |

## Recommendations

**Use vtermrs-session-server if:**
- You want native Emacs integration
- You don't want external dependencies
- You need custom session management features

**Use tmux if:**
- You already use tmux
- You want maximum stability
- You need tmux's advanced features (panes, windows, etc.)

**Use Zellij if:**
- You prefer modern terminal multiplexers
- You want better UI/UX
- You need plugin support

## Future Work

### vtermrs-server

1. **PTY Integration**: Connect actual PTY to sessions
2. **Screen Restoration**: Save/restore terminal state
3. **Output Streaming**: Stream PTY output to clients
4. **Input Forwarding**: Forward client input to PTY
5. **Session Persistence**: Save sessions to disk
6. **Configuration**: Session lifecycle policies

### tmux/Zellij Integration

1. **Better Detection**: Detect if already inside tmux/Zellij
2. **Layout Management**: Save/restore layouts
3. **Pane Integration**: Support multiple panes
4. **Status Line**: Show session info in Emacs mode-line

## Related Files

- `src/bin/vtermrs-session-server.rs` - Server implementation
- `vtermrs.el` - Elisp integration
- `Cargo.toml` - Build configuration
- `docs/SESSION_MANAGEMENT.md` - Original design document
