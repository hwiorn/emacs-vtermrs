# Multi-vterm Support Plan

## Overview

Add multi-vterm functionality similar to [multi-vterm.el](https://github.com/suonlight/multi-vterm) package, providing convenient management of multiple terminal buffers.

## Goals

1. **Multiple terminal management**: Easy creation and switching between terminal buffers
2. **Project-based terminals**: Dedicated terminals per project directory
3. **Named terminals**: User-defined terminal names for organization
4. **Buffer lifecycle management**: Automatic cleanup, rename on directory change
5. **Integration with existing vtermrs features**: Session management, backend selection

## Design

### Core Features

| Feature | Priority | Description |
|---------|----------|-------------|
| `vtermrs-multi-create` | High | Create new terminal with optional name |
| `vtermrs-multi-next` | High | Switch to next terminal buffer |
| `vtermrs-multi-prev` | High | Switch to previous terminal buffer |
| `vtermrs-multi-toggle` | High | Toggle between terminal and last buffer |
| `vtermrs-multi-project` | High | Create/switch to project-specific terminal |
| `vtermrs-multi-rename` | Medium | Rename current terminal buffer |
| `vtermrs-multi-dedicated-toggle` | Medium | Toggle dedicated terminal window |
| Buffer auto-naming | Medium | Auto-rename based on directory/shell |
| Terminal list UI | Low | Interactive terminal selector |

### Implementation Strategy

#### Phase 1: Basic Multi-terminal (2-4 hours)

**File**: `vtermrs-multi.el`

```elisp
(defcustom vtermrs-multi-buffer-name "vtermrs"
  "Base name for vtermrs buffers."
  :type 'string
  :group 'vtermrs)

(defvar vtermrs-multi--buffer-list nil
  "List of active vtermrs buffers.")

(defun vtermrs-multi-create (&optional name)
  "Create a new vtermrs terminal with optional NAME."
  (interactive)
  (let* ((buffer-name (vtermrs-multi--generate-buffer-name name))
         (buffer (generate-new-buffer buffer-name)))
    (with-current-buffer buffer
      (vtermrs-mode)
      (push buffer vtermrs-multi--buffer-list))
    (switch-to-buffer buffer)))

(defun vtermrs-multi-next ()
  "Switch to next vtermrs buffer."
  (interactive)
  (vtermrs-multi--switch-buffer 'next))

(defun vtermrs-multi-prev ()
  "Switch to previous vtermrs buffer."
  (interactive)
  (vtermrs-multi--switch-buffer 'prev))
```

**Tasks:**
- [ ] Implement buffer list tracking
- [ ] Add buffer creation with auto-numbering
- [ ] Implement next/prev switching
- [ ] Add buffer cleanup on kill
- [ ] Add keybindings (C-c t n/p/c)

#### Phase 2: Project Integration (2-3 hours)

**Integration with `project.el` (Emacs 28+) and `projectile`:**

```elisp
(defun vtermrs-multi-project ()
  "Create or switch to project-specific terminal."
  (interactive)
  (let* ((project-root (vtermrs-multi--project-root))
         (buffer-name (format "*vtermrs:%s*" 
                             (file-name-nondirectory 
                              (directory-file-name project-root))))
         (existing-buffer (get-buffer buffer-name)))
    (if existing-buffer
        (switch-to-buffer existing-buffer)
      (let ((default-directory project-root))
        (vtermrs-multi-create buffer-name)))))

(defun vtermrs-multi--project-root ()
  "Get project root directory."
  (or (and (fboundp 'project-root)
           (when-let ((project (project-current)))
             (project-root project)))
      (and (fboundp 'projectile-project-root)
           (projectile-project-root))
      default-directory))
```

**Tasks:**
- [ ] Implement project root detection
- [ ] Add project-specific buffer naming
- [ ] Cache project terminals
- [ ] Add project terminal cleanup on project close

#### Phase 3: Dedicated Terminal Window (2-3 hours)

**Popup terminal similar to `vterm-toggle`:**

```elisp
(defcustom vtermrs-multi-dedicated-window-height 30
  "Height of dedicated terminal window."
  :type 'integer
  :group 'vtermrs)

(defvar vtermrs-multi--dedicated-buffer nil
  "Dedicated terminal buffer.")

(defun vtermrs-multi-dedicated-toggle ()
  "Toggle dedicated terminal window at bottom."
  (interactive)
  (if-let ((window (vtermrs-multi--dedicated-window)))
      (delete-window window)
    (vtermrs-multi--show-dedicated)))

(defun vtermrs-multi--show-dedicated ()
  "Show dedicated terminal window."
  (let ((buffer (or vtermrs-multi--dedicated-buffer
                    (vtermrs-multi-create "*vtermrs-dedicated*"))))
    (display-buffer-in-side-window 
     buffer
     `((side . bottom)
       (window-height . ,vtermrs-multi-dedicated-window-height)
       (dedicated . t)))))
```

**Tasks:**
- [ ] Implement dedicated window management
- [ ] Add window height configuration
- [ ] Add toggle keybinding (C-c t t)
- [ ] Persist dedicated buffer across toggles

#### Phase 4: Advanced Features (3-4 hours)

**Auto-naming based on directory:**

```elisp
(defcustom vtermrs-multi-auto-rename t
  "Automatically rename buffer based on current directory."
  :type 'boolean
  :group 'vtermrs)

(defun vtermrs-multi--auto-rename ()
  "Rename buffer based on current directory."
  (when vtermrs-multi-auto-rename
    (let ((new-name (format "*vtermrs:%s*" 
                           (file-name-nondirectory 
                            (directory-file-name default-directory)))))
      (unless (string= (buffer-name) new-name)
        (rename-buffer new-name t)))))

;; Hook into directory tracking (OSC 7)
(add-hook 'vtermrs-directory-change-hook #'vtermrs-multi--auto-rename)
```

**Interactive terminal selector:**

```elisp
(defun vtermrs-multi-select ()
  "Select terminal from list using completing-read."
  (interactive)
  (let* ((buffers (vtermrs-multi--list-buffers))
         (buffer-names (mapcar #'buffer-name buffers))
         (selected (completing-read "Select terminal: " buffer-names)))
    (switch-to-buffer selected)))
```

**Tasks:**
- [ ] Implement auto-rename on directory change
- [ ] Add interactive terminal selector
- [ ] Add terminal grouping by project
- [ ] Add terminal session persistence

### Configuration Example

```elisp
(require 'vtermrs-multi)

;; Keybindings
(global-set-key (kbd "C-c t c") #'vtermrs-multi-create)
(global-set-key (kbd "C-c t n") #'vtermrs-multi-next)
(global-set-key (kbd "C-c t p") #'vtermrs-multi-prev)
(global-set-key (kbd "C-c t t") #'vtermrs-multi-dedicated-toggle)
(global-set-key (kbd "C-c t j") #'vtermrs-multi-project)
(global-set-key (kbd "C-c t s") #'vtermrs-multi-select)

;; Auto-rename based on directory
(setq vtermrs-multi-auto-rename t)

;; Dedicated window height
(setq vtermrs-multi-dedicated-window-height 25)
```

## Integration Points

### With Existing vtermrs Features

| Feature | Integration |
|---------|-------------|
| Session management | Each multi-vterm buffer can have its own session |
| Backend selection | Inherit from `vtermrs-backend` or allow per-buffer override |
| Directory tracking | Use OSC 7 for auto-rename |
| Shell integration | Use OSC 133 for prompt detection |

### With External Packages

| Package | Integration |
|---------|-------------|
| `project.el` | Project-specific terminals |
| `projectile` | Fallback for project detection |
| `perspective.el` | Per-perspective terminal lists |
| `tab-bar-mode` | Per-tab terminal lists |

## Testing Plan

### Unit Tests

```elisp
(ert-deftest vtermrs-multi-test-create ()
  "Test terminal creation."
  (let ((buffer (vtermrs-multi-create "test")))
    (should (buffer-live-p buffer))
    (should (string-match-p "test" (buffer-name buffer)))
    (kill-buffer buffer)))

(ert-deftest vtermrs-multi-test-switch ()
  "Test terminal switching."
  (let ((buf1 (vtermrs-multi-create "test1"))
        (buf2 (vtermrs-multi-create "test2")))
    (vtermrs-multi-prev)
    (should (eq (current-buffer) buf1))
    (kill-buffer buf1)
    (kill-buffer buf2)))
```

### Manual Tests

- [ ] Create multiple terminals and switch between them
- [ ] Test project-specific terminals in different projects
- [ ] Test dedicated window toggle
- [ ] Test auto-rename on directory change
- [ ] Test buffer cleanup on kill

## Timeline

| Phase | Effort | Dependencies |
|-------|--------|--------------|
| Phase 1: Basic multi-terminal | 2-4 hours | None |
| Phase 2: Project integration | 2-3 hours | Phase 1 |
| Phase 3: Dedicated window | 2-3 hours | Phase 1 |
| Phase 4: Advanced features | 3-4 hours | Phase 1, 2 |
| **Total** | **9-14 hours** | |

## Open Questions

1. **Buffer naming strategy**: Should we use `*vtermrs*<N>` or `*vtermrs:name*`?
   - **Recommendation**: `*vtermrs:name*` for better identification

2. **Session integration**: Should each multi-vterm buffer create a separate session?
   - **Recommendation**: Optional, controlled by `vtermrs-multi-use-sessions`

3. **Dedicated window behavior**: Should it be per-frame or global?
   - **Recommendation**: Per-frame for multi-monitor setups

4. **Auto-rename conflicts**: What if multiple terminals have the same directory?
   - **Recommendation**: Append counter: `*vtermrs:dir*<2>`

## References

- [multi-vterm.el](https://github.com/suonlight/multi-vterm) - Original implementation for vterm
- [vterm-toggle.el](https://github.com/jixiuf/vterm-toggle) - Dedicated window toggle
- [project.el](https://www.gnu.org/software/emacs/manual/html_node/emacs/Projects.html) - Emacs built-in project management

## Next Steps

1. Create `vtermrs-multi.el` skeleton
2. Implement Phase 1 (basic multi-terminal)
3. Add tests
4. Gather user feedback
5. Implement remaining phases based on priority
