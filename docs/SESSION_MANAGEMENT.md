# Session Management Design

## Problem Statement

When Emacs freezes under heavy load, the PTY and all running shell programs are terminated because Emacs owns the PTY. Users lose their work, long-running builds, SSH connections, etc.

**Goal**: Decouple PTY ownership from Emacs so shell processes survive Emacs crashes.

---

## Architecture: Built-in Session Server (Option B)

```
┌─────────────────────────────────────────┐
│  vtermrs-session-server (separate process)      │
│  ┌─────────────────────────────────────┐│
│  │ Session 1: PTY ←→ Shell             ││
│  │ Session 2: PTY ←→ Shell             ││
│  │ ...                                 ││
│  └─────────────────────────────────────┘│
│  Unix Socket: /tmp/vtermrs-$USER.sock   │
└─────────────────────────────────────────┘
          ↑
    Unix Socket IPC
          ↓
┌─────────────────────────────────────────┐
│  Emacs + vtermrs-module (client)        │
│  - Connect/reconnect                    │
│  - Rendering                            │
│  - Input forwarding                     │
└─────────────────────────────────────────┘
```

### Why Not tmux/abduco?

- Requires external dependency
- Potential keybinding conflicts
- Loses vtermrs features (OSC, images, scrollback)

### Why Not Internal Multiplexing (tmux-style windows)?

- Emacs already has powerful window/buffer management
- Redundant complexity
- Single session = single PTY is simpler and sufficient

---

## Design Decisions

### 1. Session Model: One Session = One PTY

```
vtermrs-server
├── session-1 (PTY 1) ←→ zsh
├── session-2 (PTY 2) ←→ zsh  
├── session-3 (PTY 3) ←→ python
└── session-4 (PTY 4) ←→ ssh remote

Emacs
├── *vtermrs-1* buffer → attached to session-1
├── *vtermrs-2* buffer → attached to session-2
└── *vtermrs-3* buffer → attached to session-3
```

Emacs manages windows/layouts. Server just manages PTY sessions.

### 2. Session Lifecycle Policy

| Event | Behavior |
|-------|----------|
| Shell exits normally (`exit`) | Destroy session |
| Shell killed (SIGKILL) | Destroy session |
| Emacs detaches (freeze/quit) | **Keep session alive** |
| Long idle (no client) | Configurable (timeout or permanent) |

```rust
struct SessionConfig {
    // On shell exit
    on_shell_exit: OnShellExit,
    
    // Idle timeout (None = permanent)
    idle_timeout: Option<Duration>,
    
    // Keep dead session output for review
    keep_dead_session_log: bool,
}

enum OnShellExit {
    DestroySession,           // Immediate cleanup
    KeepForReview(Duration),  // Keep N seconds for output review
    KeepUntilDetach,          // Keep until client detaches
}
```

**Defaults**:
- `on_shell_exit: KeepForReview(30s)` - Allow viewing exit message
- `idle_timeout: None` - Permanent (like tmux)

### 3. Multi-Client Policy

When multiple Emacs instances try to attach to the same session:

| Policy | Description |
|--------|-------------|
| **Exclusive** | Second client gets rejected or read-only |
| **Takeover** | Second client kicks first client |
| **Shared** | Both can read, one can write |

**Default**: Exclusive with option to takeover.

---

## Protocol Design

### Socket Path

```
/tmp/vtermrs-$USER.sock
```

### Client → Server Messages

```
CREATE {
  shell: "/bin/zsh",
  args: ["-l"],
  cwd: "/home/user/project",
  env: {"TERM": "xterm-256color"},
  rows: 24,
  cols: 80
}

ATTACH {
  session_id: "a1b2c3",
  force: false          // true = takeover existing connection
}

DETACH {
  session_id: "a1b2c3"
}

INPUT {
  session_id: "a1b2c3",
  data: [bytes]
}

RESIZE {
  session_id: "a1b2c3",
  rows: 30,
  cols: 120
}

LIST {}

KILL {
  session_id: "a1b2c3"
}
```

### Server → Client Messages

```
CREATED {
  session_id: "a1b2c3"
}

ATTACHED {
  session_id: "a1b2c3",
  rows: 24,
  cols: 80,
  screen: [...],        // Full screen state for restore
  scrollback: [...]     // Recent scrollback (limited)
}

OUTPUT {
  session_id: "a1b2c3",
  data: [bytes]
}

EVENT {
  session_id: "a1b2c3",
  event: TermEvent      // OSC, images, etc.
}

SESSIONS [
  {
    id: "a1b2c3",
    shell: "/bin/zsh",
    cwd: "/home/user/project",
    title: "vim main.rs",        // From OSC 0/2
    created: "2024-01-15T10:30:00",
    last_attached: "2024-01-15T14:20:00",
    attached_clients: 0,
    alive: true                  // Shell process alive
  },
  ...
]

ERROR {
  code: "SESSION_NOT_FOUND",
  message: "Session a1b2c3 does not exist"
}
```

---

## Emacs Integration

### Server Discovery

```elisp
(defun vtermrs-server-running-p ()
  "Check if vtermrs-session-server is running."
  (file-exists-p (vtermrs--socket-path)))

(defcustom vtermrs-auto-start-server t
  "Start vtermrs-session-server automatically if not running.")
```

### Session Selection UI

```elisp
;; Option A: Auto-reattach
(defcustom vtermrs-auto-reattach 'last
  "Auto-reattach behavior.
'last - Reattach to most recently used session
'ask  - Prompt user to select
nil   - Always create new session")

;; Option B: Interactive session list
(defun vtermrs-list-sessions ()
  "Show available sessions in a buffer."
  (interactive)
  ;; tabulated-list-mode with:
  ;; - RET: attach
  ;; - d: destroy
  ;; - n: new session
  )

;; Option C: completing-read
(defun vtermrs-attach ()
  "Attach to an existing session."
  (interactive)
  (let* ((sessions (vtermrs--list-sessions))
         (choice (completing-read "Session: " 
                   (mapcar #'vtermrs--format-session sessions))))
    (vtermrs--attach (vtermrs--session-id choice))))
```

### Visual Indicators

```elisp
;; Mode-line indicator
(defun vtermrs--mode-line-indicator ()
  (cond
    ((vtermrs--attached-p) 
     (propertize " [attached]" 'face 'success))
    ((vtermrs--session-exists-p)
     (propertize " [detached]" 'face 'warning))
    (t "")))

;; Buffer naming
;; *vtermrs:zsh@project* (attached)
;; *vtermrs:zsh@project* (detached - session alive)
```

---

## User Workflows

### Normal Usage

```
1. M-x vtermrs          → Auto-start server, create session, attach
2. Work...
3. C-x k (kill buffer)  → Detach (session stays alive)
4. M-x vtermrs          → "Existing session found. Reattach?" → Yes
```

### Emacs Freeze Recovery

```
1. Running long build in terminal
2. Emacs freezes → kill -9 emacs
3. Build continues (server owns PTY)
4. Restart Emacs
5. M-x vtermrs-list-sessions → Session visible
6. Attach → See build progress
```

### Multiple Emacs Instances

```
1. Emacs A: Attached to session-1 (read-write)
2. Emacs B: M-x vtermrs-attach "session-1"
   → "Session already attached. Read-only or takeover?"
   → Takeover: Emacs A gets detached, B takes control
```

---

## Implementation Plan

### Phase 1: Core Server/Client (MVP)

**Server (`vtermrs-session-server` binary)**:
- [ ] Unix socket listener
- [ ] Session struct (PTY, backend, scrollback)
- [ ] CREATE, ATTACH, DETACH, LIST, KILL commands
- [ ] INPUT forwarding, OUTPUT streaming

**Client (Emacs module)**:
- [ ] Socket connection management
- [ ] Protocol serialization/deserialization
- [ ] Basic attach/detach

**Elisp**:
- [ ] `vtermrs-server-start`, `vtermrs-server-stop`
- [ ] `vtermrs-create`, `vtermrs-attach`, `vtermrs-detach`
- [ ] `vtermrs-list-sessions`

**Estimated**: 8-10 hours

### Phase 2: Screen Restoration

- [ ] Server captures full screen state
- [ ] ATTACHED message includes screen + limited scrollback
- [ ] Client renders restored state on attach

**Estimated**: 4 hours

### Phase 3: Emacs UI Polish

- [ ] `vtermrs-list-sessions` with tabulated-list-mode
- [ ] Mode-line indicators
- [ ] Auto-reattach on startup
- [ ] Session naming/renaming

**Estimated**: 3 hours

### Phase 4: Multi-Client Handling

- [ ] Exclusive/takeover/shared policies
- [ ] Read-only attach mode
- [ ] Client disconnect notification

**Estimated**: 2 hours

### Phase 5: Lifecycle Policies

- [ ] Configurable on_shell_exit behavior
- [ ] Idle timeout with cleanup
- [ ] Dead session log preservation

**Estimated**: 2 hours

---

## Server Components (Rust)

### New Binary: `vtermrs-session-server`

```rust
// src/bin/vtermrs-session-server.rs

struct Session {
    id: String,
    config: SessionConfig,
    pty: PtyPair,
    backend: Box<dyn VtBackend>,
    scrollback: RingScrollback,
    osc_interceptor: OscInterceptor,
    screen_state: ScreenState,      // For restoration
    metadata: SessionMetadata,
}

struct SessionMetadata {
    shell: String,
    cwd: PathBuf,
    title: String,                  // From OSC 0/2
    created: DateTime<Utc>,
    last_attached: Option<DateTime<Utc>>,
    attached_client: Option<ClientId>,
}

struct Server {
    sessions: HashMap<String, Session>,
    socket: UnixListener,
    clients: HashMap<ClientId, Client>,
}

impl Server {
    fn handle_create(&mut self, req: CreateRequest) -> Result<String>;
    fn handle_attach(&mut self, client: ClientId, session_id: &str) -> Result<AttachResponse>;
    fn handle_detach(&mut self, client: ClientId, session_id: &str) -> Result<()>;
    fn handle_input(&mut self, session_id: &str, data: &[u8]) -> Result<()>;
    fn handle_resize(&mut self, session_id: &str, rows: u16, cols: u16) -> Result<()>;
    fn handle_list(&self) -> Vec<SessionInfo>;
    fn handle_kill(&mut self, session_id: &str) -> Result<()>;
}
```

### Module Changes

```rust
// src/lib.rs - Add client mode

enum TerminalMode {
    Direct(DirectTerminal),     // Current: Emacs owns PTY
    Client(ClientTerminal),     // New: Connect to server
}

struct ClientTerminal {
    socket: UnixStream,
    session_id: String,
}

// Existing defuns work with both modes
#[defun]
fn write_input(term: &Terminal, data: &str) -> Result<()> {
    match &term.mode {
        TerminalMode::Direct(t) => t.write_input(data),
        TerminalMode::Client(c) => c.send_input(data),
    }
}
```

---

## Open Questions

1. **Server startup**: Systemd/launchd service vs on-demand start?
2. **Scrollback sync**: How much scrollback to send on attach? (Memory concern)
3. **Image handling**: Re-send images on attach or reference by ID?
4. **Serialization format**: JSON, MessagePack, or custom binary?

---

## References

- [diss](https://github.com/yazgoo/diss) - Rust dtach implementation
- [dtach](https://github.com/crigler/dtach) - Original detach tool
- [abduco](https://github.com/martanne/abduco) - Session management
- [tmux](https://github.com/tmux/tmux) - Terminal multiplexer
