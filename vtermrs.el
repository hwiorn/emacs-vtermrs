;;; vtermrs.el --- Rust-based terminal emulator for Emacs -*- lexical-binding: t; -*-

;; Author: emacs-vtermrs contributors
;; Version: 0.1.0
;; Package-Requires: ((emacs "27.1"))
;; Keywords: terminals
;; URL: https://github.com/user/emacs-vtermrs

;;; Commentary:

;; vtermrs is a Rust-based terminal emulator for Emacs.
;; It provides its own API (vtermrs--*) and can coexist with the original
;; C-based vterm package.
;;
;; Usage:
;;   (require 'vtermrs)
;;   (vtermrs)  ; or M-x vtermrs
;;
;; For drop-in replacement of vterm.el, use vtermrs-compat.el:
;;   (require 'vtermrs-compat)
;;
;; The two packages can coexist:
;;   - vterm uses vterm-module.so (C) with vterm--* functions
;;   - vtermrs uses vtermrs-module.so (Rust) with vtermrs--* functions

;;; Code:

(require 'cl-lib)
(require 'subr-x)
(require 'json)
(require 'url)

;;; ============================================================
;;; Module Loading and Installation
;;; ============================================================

(defconst vtermrs-module-name "vtermrs-module"
  "Name of the vtermrs dynamic module.")

(defconst vtermrs-github-repo "user/emacs-vtermrs"
  "GitHub repository for vtermrs releases.")

(defconst vtermrs-version "0.1.0"
  "Current vtermrs version.")

(defvar vtermrs--module-loaded nil
  "Non-nil if the vtermrs module has been loaded.")

(defvar vtermrs--source-dir
  (file-name-directory (or load-file-name buffer-file-name default-directory))
  "Directory containing vtermrs source files.")

(defcustom vtermrs-install-dir
  (expand-file-name "vtermrs" user-emacs-directory)
  "Directory for vtermrs module and server binary installation."
  :type 'directory
  :group 'vtermrs)

(defcustom vtermrs-server-install-dir
  (expand-file-name "bin" (or (getenv "XDG_DATA_HOME")
                              (expand-file-name ".local" "~")))
  "Directory for vtermrs server binary installation.
Used for both local and remote installations."
  :type 'directory
  :group 'vtermrs)

(defcustom vtermrs-compile-features
  '("backend-libvtermrs" "backend-wezterm" "backend-alacritty")
  "Cargo features to enable when compiling vtermrs module."
  :type '(repeat string)
  :group 'vtermrs)

(defcustom vtermrs-term-name "xterm-256color"
  "Value for the TERM environment variable in the terminal process."
  :type 'string
  :group 'vtermrs)

(defun vtermrs--system-info ()
  "Return system info as (OS . ARCH) for download selection."
  (let ((os (pcase system-type
              ('darwin "macos")
              ('gnu/linux "linux")
              ('windows-nt "windows")
              (_ nil)))
        (arch (pcase (car (split-string system-configuration "-"))
                ((or "x86_64" "amd64") "x86_64")
                ((or "aarch64" "arm64") "aarch64")
                (_ nil))))
    (cons os arch)))

(defun vtermrs--module-extension ()
  "Return the dynamic module extension for current OS."
  (pcase system-type
    ('darwin ".dylib")
    ('windows-nt ".dll")
    (_ ".so")))

(defun vtermrs--find-module ()
  "Find the vtermrs dynamic module file.
Returns the path to the module or nil if not found."
  (let* ((ext (vtermrs--module-extension))
         (candidates (list
                      ;; Installed location
                      (expand-file-name (concat "vtermrs-module" ext) vtermrs-install-dir)
                      ;; Development: symlink or direct dylib/so in source dir
                      (expand-file-name "vtermrs-module.so" vtermrs--source-dir)
                      (expand-file-name "vtermrs-module.dylib" vtermrs--source-dir)
                      ;; Build output in source dir
                      (expand-file-name (concat "target/release/libemacs_vtermrs" ext) vtermrs--source-dir)
                      (expand-file-name (concat "target/debug/libemacs_vtermrs" ext) vtermrs--source-dir))))
    (cl-find-if #'file-exists-p candidates)))

(defun vtermrs--download-url (artifact)
  "Return download URL for ARTIFACT (module or server)."
  (let* ((info (vtermrs--system-info))
         (os (car info))
         (arch (cdr info)))
    (unless (and os arch)
      (error "Unsupported system: %s" system-configuration))
    (format "https://github.com/%s/releases/download/v%s/%s-%s-%s%s"
            vtermrs-github-repo
            vtermrs-version
            artifact
            os
            arch
            (if (string= artifact "vtermrs-module")
                (vtermrs--module-extension)
              ""))))

(defun vtermrs--download-file (url dest &optional callback)
  "Download file from URL to DEST.
If CALLBACK is provided, call it with (success . message) when done."
  (make-directory (file-name-directory dest) t)
  (let ((temp-file (make-temp-file "vtermrs-download")))
    (url-copy-file url temp-file t)
    (rename-file temp-file dest t)
    (when (string-suffix-p ".so" dest)
      (set-file-modes dest #o755))
    (when callback
      (funcall callback (cons t (format "Downloaded to %s" dest))))))

(defun vtermrs--compile-module ()
  "Compile vtermrs module using Cargo."
  (interactive)
  (unless (executable-find "cargo")
    (error "Cargo not found. Please install Rust: https://rustup.rs"))
  (let* ((default-directory vtermrs--source-dir)
         (features (mapconcat #'identity vtermrs-compile-features ","))
         (cmd (format "cargo build --release --no-default-features --features \"%s\"" features))
         (buffer (get-buffer-create "*vtermrs-compile*")))
    (with-current-buffer buffer
      (erase-buffer)
      (insert (format "Compiling vtermrs module...\n\n$ %s\n\n" cmd)))
    (display-buffer buffer)
    (let ((proc (start-process-shell-command "vtermrs-compile" buffer cmd)))
      (set-process-sentinel
       proc
       (lambda (p _event)
         (when (eq (process-status p) 'exit)
           (if (= (process-exit-status p) 0)
               (progn
                 (with-current-buffer buffer
                   (goto-char (point-max))
                   (insert "\n\nCompilation successful!\n")
                   (insert "Installing module...\n"))
                 (vtermrs--install-compiled-module)
                 (message "vtermrs: Module compiled and installed successfully"))
             (with-current-buffer buffer
               (goto-char (point-max))
               (insert "\n\nCompilation FAILED.\n"))
             (message "vtermrs: Compilation failed. See *vtermrs-compile* buffer"))))))))

(defun vtermrs--install-compiled-module ()
  "Install compiled module to `vtermrs-install-dir'."
  (let* ((ext (vtermrs--module-extension))
         (src (expand-file-name (concat "target/release/libemacs_vtermrs" ext) vtermrs--source-dir))
         (dest (expand-file-name (concat "vtermrs-module" ext) vtermrs-install-dir)))
    (when (file-exists-p src)
      (make-directory vtermrs-install-dir t)
      (copy-file src dest t)
      (set-file-modes dest #o755))))

(defun vtermrs--prompt-install-module ()
  "Prompt user to download or compile the vtermrs module."
  (let ((choice (read-char-choice
                 "vtermrs module not found. [d]ownload prebuilt, [c]ompile from source, [q]uit? "
                 '(?d ?c ?q))))
    (pcase choice
      (?d (vtermrs-download-module))
      (?c (vtermrs--compile-module))
      (?q (error "vtermrs: Module installation cancelled")))))

;;;###autoload
(defun vtermrs-download-module ()
  "Download prebuilt vtermrs module from GitHub releases."
  (interactive)
  (let* ((url (vtermrs--download-url "vtermrs-module"))
         (dest (expand-file-name (concat "vtermrs-module" (vtermrs--module-extension))
                                 vtermrs-install-dir)))
    (message "vtermrs: Downloading module from %s..." url)
    (condition-case err
        (progn
          (vtermrs--download-file url dest)
          (message "vtermrs: Module downloaded to %s" dest))
      (error
       (message "vtermrs: Download failed: %s" (error-message-string err))
       (when (yes-or-no-p "Download failed. Try compiling from source? ")
         (vtermrs--compile-module))))))

;;;###autoload
(defun vtermrs-compile-module ()
  "Compile vtermrs module from source."
  (interactive)
  (vtermrs--compile-module))

(defun vtermrs--load-module ()
  "Load the vtermrs dynamic module.
If module is not found, prompt user to download or compile it."
  (unless vtermrs--module-loaded
    (let ((module-path (vtermrs--find-module)))
      (unless module-path
        (vtermrs--prompt-install-module)
        (setq module-path (vtermrs--find-module)))
      (unless module-path
        (error "vtermrs: Cannot find dynamic module after installation attempt"))
      (message "vtermrs: Loading module from %s" module-path)
      (module-load module-path)
      (setq vtermrs--module-loaded t))))

;; Load module immediately
(vtermrs--load-module)

;;; ============================================================
;;; Server Binary Installation
;;; ============================================================

(defun vtermrs--server-binary-name ()
  "Return the server binary name for current OS."
  (if (eq system-type 'windows-nt)
      "vtermrs.exe"
    "vtermrs"))

(defun vtermrs--find-server-binary (&optional remote)
  "Find vtermrs server binary.
If REMOTE is non-nil, search on the remote host via TRAMP."
  (let* ((binary-name (vtermrs--server-binary-name))
         (search-paths (list
                        (expand-file-name binary-name vtermrs-server-install-dir)
                        (expand-file-name (concat ".local/bin/" binary-name) "~")
                        (expand-file-name (concat ".config/bin/" binary-name) "~")
                        (expand-file-name (concat "bin/" binary-name) "~"))))
    (if remote
        ;; Search on remote host
        (let ((tramp-prefix (file-remote-p default-directory)))
          (cl-find-if (lambda (path)
                        (file-exists-p (concat tramp-prefix path)))
                      search-paths))
      ;; Search locally, also check PATH
      (or (cl-find-if #'file-exists-p search-paths)
          (executable-find "vtermrs")))))

(defun vtermrs--remote-system-info ()
  "Get system info from remote host via TRAMP.
Returns (OS . ARCH) or nil if detection fails."
  (when (vtermrs--tramp-remote-p)
    (let* ((tramp-prefix (file-remote-p default-directory))
           (uname-s (string-trim
                     (shell-command-to-string
                      (format "TERM=dumb %s uname -s 2>/dev/null" 
                              (if tramp-prefix (concat "ssh " (vtermrs--tramp-get-host)) "")))))
           (uname-m (string-trim
                     (shell-command-to-string
                      (format "TERM=dumb %s uname -m 2>/dev/null"
                              (if tramp-prefix (concat "ssh " (vtermrs--tramp-get-host)) "")))))
           (os (pcase uname-s
                 ("Darwin" "macos")
                 ("Linux" "linux")
                 (_ nil)))
           (arch (pcase uname-m
                   ((or "x86_64" "amd64") "x86_64")
                   ((or "aarch64" "arm64") "aarch64")
                   (_ nil))))
      (when (and os arch)
        (cons os arch)))))

(defun vtermrs--server-download-url (&optional remote)
  "Return download URL for vtermrs server binary.
If REMOTE is non-nil, detect remote system info."
  (let* ((info (if remote
                   (vtermrs--remote-system-info)
                 (vtermrs--system-info)))
         (os (car info))
         (arch (cdr info)))
    (unless (and os arch)
      (error "Cannot detect system type%s" (if remote " on remote host" "")))
    (format "https://github.com/%s/releases/download/v%s/vtermrs-%s-%s"
            vtermrs-github-repo
            vtermrs-version
            os
            arch)))

;;;###autoload
(defun vtermrs-install-server (&optional remote-dir)
  "Download and install vtermrs server binary.
If called from a TRAMP buffer or with REMOTE-DIR, install on remote host.
Otherwise, install locally."
  (interactive
   (list (when (vtermrs--tramp-remote-p)
           (read-directory-name "Install directory on remote: "
                                (concat (file-remote-p default-directory)
                                        (expand-file-name ".local/bin" "~"))))))
  (let* ((remote (or remote-dir (vtermrs--tramp-remote-p)))
         (install-dir (cond
                       (remote-dir remote-dir)
                       (remote (concat (file-remote-p default-directory)
                                       (expand-file-name ".local/bin" "~")))
                       (t vtermrs-server-install-dir)))
         (binary-name (vtermrs--server-binary-name))
         (dest (expand-file-name binary-name install-dir))
         (url (vtermrs--server-download-url remote)))
    (message "vtermrs: Downloading server from %s..." url)
    (condition-case err
        (if remote
            ;; Remote installation via curl/wget
            (vtermrs--install-server-remote url dest)
          ;; Local installation
          (vtermrs--download-file url dest)
          (set-file-modes dest #o755)
          (message "vtermrs: Server installed to %s" dest))
      (error
       (message "vtermrs: Server installation failed: %s" (error-message-string err))))))

(defun vtermrs--install-server-remote (url dest)
  "Install server binary on remote host.
Downloads URL to DEST using curl or wget on the remote host."
  (let* ((tramp-prefix (file-remote-p dest))
         (local-path (file-remote-p dest 'localname))
         (dir (file-name-directory local-path))
         (host (vtermrs--tramp-get-host))
         (user (vtermrs--tramp-get-user))
         (ssh-target (if user (format "%s@%s" user host) host)))
    ;; Create directory
    (make-directory (file-name-directory dest) t)
    ;; Download using curl or wget
    (let* ((cmd (format "ssh %s 'mkdir -p %s && curl -fsSL -o %s %s && chmod +x %s'"
                        ssh-target dir local-path url local-path))
           (result (shell-command-to-string cmd)))
      (if (file-exists-p dest)
          (message "vtermrs: Server installed to %s" dest)
        ;; Try wget if curl failed
        (let ((cmd2 (format "ssh %s 'wget -q -O %s %s && chmod +x %s'"
                            ssh-target local-path url local-path)))
          (shell-command-to-string cmd2)
          (if (file-exists-p dest)
              (message "vtermrs: Server installed to %s" dest)
            (error "Failed to download server binary")))))))

;;;###autoload
(defun vtermrs-start-server ()
  "Start vtermrs server locally.
Downloads and installs the server if not found."
  (interactive)
  (let ((binary (vtermrs--find-server-binary)))
    (unless binary
      (if (yes-or-no-p "vtermrs server not found. Download and install? ")
          (progn
            (vtermrs-install-server)
            (setq binary (vtermrs--find-server-binary)))
        (error "vtermrs server not available")))
    (when binary
      (let ((proc (start-process "vtermrs-server" nil binary "-d")))
        (set-process-query-on-exit-flag proc nil)
        (sleep-for 0.5)
        (if (vtermrs--session-server-running-p)
            (message "vtermrs: Server started")
          (message "vtermrs: Server may have failed to start"))))))

;;;###autoload
(defun vtermrs-start-remote-server ()
  "Start vtermrs server on remote host.
Downloads and installs the server if not found."
  (interactive)
  (unless (vtermrs--tramp-remote-p)
    (user-error "Not in a TRAMP remote directory"))
  (let* ((binary (vtermrs--find-server-binary t))
         (host (vtermrs--tramp-get-host))
         (user (vtermrs--tramp-get-user))
         (ssh-target (if user (format "%s@%s" user host) host)))
    (unless binary
      (if (yes-or-no-p (format "vtermrs server not found on %s. Download and install? " host))
          (progn
            (vtermrs-install-server)
            (setq binary (vtermrs--find-server-binary t)))
        (error "vtermrs server not available on %s" host)))
    (when binary
      ;; Start server on remote host
      (let ((cmd (format "ssh %s 'nohup %s -d >/dev/null 2>&1 &'" ssh-target binary)))
        (shell-command cmd)
        (sleep-for 1)
        (if (vtermrs--tramp-check-remote-server)
            (message "vtermrs: Server started on %s" host)
          (message "vtermrs: Server may have failed to start on %s" host))))))

;;; ============================================================
;;; Module Function Declarations
;;; ============================================================

(declare-function vtermrs--new "vtermrs-module")
(declare-function vtermrs--write-input "vtermrs-module")
(declare-function vtermrs--send-string "vtermrs-module")
(declare-function vtermrs--update "vtermrs-module")
(declare-function vtermrs--redraw "vtermrs-module")
(declare-function vtermrs--redraw-diff "vtermrs-module")
(declare-function vtermrs--redraw-char-diff "vtermrs-module")
(declare-function vtermrs--redraw-force "vtermrs-module")
(declare-function vtermrs--set-size "vtermrs-module")
(declare-function vtermrs--set-channel "vtermrs-module")
(declare-function vtermrs--get-prerendered-frame "vtermrs-module")
(declare-function vtermrs--get-scrollback-slice "vtermrs-module")
(declare-function vtermrs--get-scrollback-len "vtermrs-module")
(declare-function vtermrs--sync-scrollback-offset "vtermrs-module")
(declare-function vtermrs--poll-events "vtermrs-module")
(declare-function vtermrs--encode-mouse-event "vtermrs-module")
(declare-function vtermrs--get-mouse-mode "vtermrs-module")
(declare-function vtermrs--set-mouse-mode "vtermrs-module")
(declare-function vtermrs--encode-clipboard-response "vtermrs-module")
(declare-function vtermrs--available-backends "vtermrs-module")
(declare-function vtermrs--current-os "vtermrs-module")
(declare-function vtermrs--default-backend "vtermrs-module")

;;; ============================================================
;;; Customization
;;; ============================================================

(defgroup vtermrs nil
  "Rust-based terminal emulator."
  :group 'terminals)

(defcustom vtermrs-shell (or (getenv "SHELL") "/bin/sh")
  "Shell to use for vtermrs."
  :type 'string
  :group 'vtermrs)

(defcustom vtermrs-max-scrollback 1000
  "Maximum number of scrollback lines."
  :type 'integer
  :group 'vtermrs)

(defcustom vtermrs-frame-rate 144
  "Maximum frame rate for terminal rendering.
Higher values give smoother updates but use more CPU.
Set to 0 to disable frame coalescing."
  :type 'integer
  :group 'vtermrs)

(defcustom vtermrs-use-async-channel t
  "Use async channel for event notification on Emacs 28+.
When non-nil and running on Emacs 28+, use `open_channel' for
instant event notification instead of timer polling.
This reduces CPU usage and improves responsiveness."
  :type 'boolean
  :group 'vtermrs)

(defcustom vtermrs-log-mouse-mode-changes nil
  "When non-nil, log mouse mode enable/disable events.
These events can happen frequently in interactive shells."
  :type 'boolean
  :group 'vtermrs)

(defcustom vtermrs-render-method 'char-diff
  "Rendering method to use.
- `normal': Full redraw (most compatible)
- `row-diff': Row-level diff (faster)
- `char-diff': Character-level diff (fastest for small changes)"
  :type '(choice (const :tag "Normal (full redraw)" normal)
                 (const :tag "Row diff" row-diff)
                 (const :tag "Character diff" char-diff))
  :group 'vtermrs)

(defcustom vtermrs-buffer-name-format "*vtermrs*<%d>"
  "Format for vtermrs buffer names."
  :type 'string
  :group 'vtermrs)

(defcustom vtermrs-backend nil
  "Backend to use for terminal emulation.
When nil, automatically selects the best available backend for the OS:
- Unix (Linux/macOS): libvtermrs (if available), otherwise wezterm
- Windows: wezterm (if available), otherwise alacritty

Available backends depend on compile-time features:
- libvtermrs: Pure Rust port of libvterm (Unix/Windows)
- wezterm: Pure Rust, good performance (Unix/Windows)
- ghostty: Zig-based, fastest (Unix only)
- alacritty: Pure Rust, good compatibility (Unix/Windows)
- libvterm: Original C library (Unix only)"
  :type '(choice (const :tag "Auto-detect (recommended)" nil)
                 (const :tag "libvtermrs (Rust)" libvtermrs)
                 (const :tag "wezterm (Rust)" wezterm)
                 (const :tag "ghostty (Zig, Unix only)" ghostty)
                 (const :tag "alacritty (Rust)" alacritty)
                 (const :tag "libvterm (C, Unix only)" libvterm))
  :group 'vtermrs)

(defun vtermrs-available-backends ()
  "Return list of available backends compiled into the module."
  (vtermrs--available-backends))

(defun vtermrs-current-os ()
  "Return the current operating system as a symbol.
Possible values: linux, macos, windows, unix, unknown."
  (vtermrs--current-os))

(defun vtermrs-default-backend ()
  "Return the default backend for the current OS."
  (vtermrs--default-backend))

(defun vtermrs--effective-backend ()
  "Return the effective backend to use.
If `vtermrs-backend' is nil, returns the default backend for the OS.
Otherwise validates that the requested backend is available."
  (let ((requested (or vtermrs-backend (vtermrs-default-backend)))
        (available (vtermrs-available-backends)))
    (if (memq requested available)
        requested
      (let ((fallback (car available)))
        (message "vtermrs: Backend '%s' not available, using '%s'" requested fallback)
        fallback))))

(defcustom vtermrs-enable-session-management nil
  "Enable session management via vtermrs server.
When non-nil, terminals are managed by a separate server process
that survives Emacs crashes. Requires vtermrs server to be running."
  :type 'boolean
  :group 'vtermrs)

(defcustom vtermrs-session-on-shell-exit 'keep-for-review
  "What to do when shell exits in session mode.
- `destroy': Immediate cleanup
- `keep-for-review': Keep session for N seconds (see `vtermrs-session-review-timeout')
- `keep-until-detach': Keep until client detaches"
  :type '(choice (const :tag "Destroy immediately" destroy)
                 (const :tag "Keep for review" keep-for-review)
                 (const :tag "Keep until detach" keep-until-detach))
  :group 'vtermrs)

(defcustom vtermrs-session-review-timeout 30
  "Seconds to keep dead session for review when `vtermrs-session-on-shell-exit' is `keep-for-review'."
  :type 'integer
  :group 'vtermrs)

(defcustom vtermrs-buffer-name-function #'vtermrs--default-buffer-name
  "Function to generate buffer names for vtermrs terminals.
The function receives a plist with :shell, :cwd, and :title keys
and should return a string for the buffer name."
  :type 'function
  :group 'vtermrs)

(defcustom vtermrs-confirm-kill-processes t
  "Ask before killing running processes on Emacs exit.
When non-nil, prompt user if processes are running.
When nil with session management enabled, sessions are preserved.
When nil without session management, processes are killed silently."
  :type 'boolean
  :group 'vtermrs)

(defcustom vtermrs-auto-reattach 'last
  "Auto-reattach behavior when vtermrs server is running.
- `last': Reattach to most recently used session
- `ask': Prompt user to select session
- nil: Always create new session"
  :type '(choice (const :tag "Reattach to last session" last)
                 (const :tag "Ask user" ask)
                 (const :tag "Always create new" nil))
  :group 'vtermrs)

(defcustom vtermrs-session-backend 'auto
  "Auto-reattach behavior when vtermrs server is running.

Possible values:
- `auto': Automatically detect (vtermrs server > tmux > zellij > none)
- `server': Use vtermrs server
- `tmux': Use tmux
- `zellij': Use Zellij
- `none': Disable session management"
  :type '(choice (const :tag "Auto-detect" auto)
                 (const :tag "vtermrs server" server)
                 (const :tag "tmux" tmux)
                 (const :tag "Zellij" zellij)
                 (const :tag "None" none))
  :group 'vtermrs)

(defcustom vtermrs-tmux-session-prefix "emacs"
  "Prefix for tmux session names created by vtermrs."
  :type 'string
  :group 'vtermrs)

(defcustom vtermrs-zellij-session-prefix "emacs"
  "Prefix for Zellij session names created by vtermrs."
  :type 'string
  :group 'vtermrs)

(defcustom vtermrs-session-server-path "vtermrs"
  "Path to vtermrs server executable."
  :type 'string
  :group 'vtermrs)

(defcustom vtermrs-tramp-enable t
  "Enable TRAMP integration for remote vtermrs servers.
When non-nil and `default-directory' is a TRAMP path, vtermrs will
attempt to connect to a vtermrs server on the remote host via SSH tunnel."
  :type 'boolean
  :group 'vtermrs)

(defcustom vtermrs-tramp-fallback-to-direct t
  "Fall back to Direct mode if remote vtermrs server is unavailable.
When non-nil, if the remote vtermrs server cannot be reached,
vtermrs will start a Direct mode terminal on the remote host instead."
  :type 'boolean
  :group 'vtermrs)

(defcustom vtermrs-tramp-tunnel-port-range '(10000 . 20000)
  "Port range for SSH tunnel local ports.
A cons cell (MIN . MAX) specifying the range of ports to try."
  :type '(cons integer integer)
  :group 'vtermrs)

(defvar vtermrs-exit-functions nil
  "Hook run when vtermrs process exits.")

(defvar-local vtermrs--tramp-tunnel-process nil
  "SSH tunnel process for remote vtermrs server connection.")

(defvar-local vtermrs--tramp-tunnel-port nil
  "Local port for SSH tunnel to remote vtermrs server.")

;;; ============================================================
;;; Faces
;;; ============================================================

(defface vtermrs-color-black
  '((t :foreground "#3F3F3F" :background "#2B2B2B"))
  "Face for black color in vtermrs."
  :group 'vtermrs)

(defface vtermrs-color-red
  '((t :foreground "#E00000" :background "#E00000"))
  "Face for red color in vtermrs."
  :group 'vtermrs)

(defface vtermrs-color-green
  '((t :foreground "#00E000" :background "#00E000"))
  "Face for green color in vtermrs."
  :group 'vtermrs)

(defface vtermrs-color-yellow
  '((t :foreground "#E0E000" :background "#E0E000"))
  "Face for yellow color in vtermrs."
  :group 'vtermrs)

(defface vtermrs-color-blue
  '((t :foreground "#0000E0" :background "#0000E0"))
  "Face for blue color in vtermrs."
  :group 'vtermrs)

(defface vtermrs-color-magenta
  '((t :foreground "#E000E0" :background "#E000E0"))
  "Face for magenta color in vtermrs."
  :group 'vtermrs)

(defface vtermrs-color-cyan
  '((t :foreground "#00E0E0" :background "#00E0E0"))
  "Face for cyan color in vtermrs."
  :group 'vtermrs)

(defface vtermrs-color-white
  '((t :foreground "#F0F0F0" :background "#F0F0F0"))
  "Face for white color in vtermrs."
  :group 'vtermrs)

;;; ============================================================
;;; Internal Variables
;;; ============================================================

(defvar-local vtermrs--term nil
  "The vtermrs terminal object.")

(defvar-local vtermrs--process nil
  "The shell process.")

(defvar-local vtermrs--pipe-process nil
  "Pipe process for async notifications from Rust module.")

(defvar-local vtermrs--use-channel nil
  "Non-nil if using async channel instead of timer polling.")

(defvar-local vtermrs--render-timer nil
  "Timer for coalesced rendering.")

(defvar-local vtermrs--render-pending nil
  "Non-nil when a render is pending.")

(defvar-local vtermrs--last-render-time 0
  "Time of last render.")

(defvar vtermrs--buffer-counter 0
  "Counter for unique buffer names.")

;;; ============================================================
;;; Session Management State
;;; ============================================================

(defvar-local vtermrs--session-id nil
  "Session ID when connected to vtermrs server.
Format: \"vtermrs-<uuid>\".")

(defvar vtermrs--session-list nil
  "Cached list of available sessions from vtermrs server.")

(defvar-local vtermrs--server-process nil
  "Network process connected to vtermrs server for Server mode.")

(defvar-local vtermrs--server-mode nil
  "Non-nil when buffer is in Server mode (PTY owned by server).")

(defvar-local vtermrs--last-activity-time nil
  "Time of last process activity (for detecting running commands).")

;;; ============================================================
;;; Virtual Scrollback State
;;; ============================================================

;; Virtual scrollback window state
(defvar-local vtermrs--sb-window-start 0)
(defvar-local vtermrs--sb-window-limit 0)
(defvar-local vtermrs--sb-max-buffer-lines 3000)
(defvar-local vtermrs--sb-chunk-size 400)
(defvar-local vtermrs--sb-scroll-guard 80)
(defvar-local vtermrs--sb-pending-op nil) ; (:action load/trim :arg N)
(defvar-local vtermrs--sb-debounce-timer nil)
(defvar-local vtermrs--render-in-progress nil
  "Non-nil when a render cycle is in progress, prevents virtual scroll interference.")

;;; ============================================================
;;; Color Support
;;; ============================================================

(defconst vtermrs--default-colors
  ["#2B2B2B" "#E00000" "#00E000" "#E0E000"
   "#0000E0" "#E000E0" "#00E0E0" "#F0F0F0"
   "#5F5F5F" "#FF5F5F" "#5FFF5F" "#FFFF5F"
   "#5F5FFF" "#FF5FFF" "#5FFFFF" "#FFFFFF"]
  "Default 16-color palette for vtermrs.")

(defun vtermrs--default-color (index)
  "Compute default color string for palette INDEX (0-255)."
  (cond
   ((< index 16)
    (aref vtermrs--default-colors index))
   ((< index 232)
    (let* ((idx (- index 16))
           (r (/ idx 36))
           (g (/ (mod idx 36) 6))
           (b (mod idx 6)))
      (format "#%02X%02X%02X"
              (if (= r 0) 0 (+ 55 (* r 40)))
              (if (= g 0) 0 (+ 55 (* g 40)))
              (if (= b 0) 0 (+ 55 (* b 40))))))
   (t
    (let ((gray (+ 8 (* (- index 232) 10))))
      (format "#%02X%02X%02X" gray gray gray)))))

(defun vtermrs--get-color (index &optional args)
  "Get color string for INDEX.
Check buffer-local palette (OSC 4 overrides) first, then fall back to defaults.
ARGS is ignored (for compatibility)."
  (ignore args)
  (or (and (boundp 'vtermrs--color-palette)
           (vectorp vtermrs--color-palette)
           (< index (length vtermrs--color-palette))
           (aref vtermrs--color-palette index))
      (vtermrs--default-color index)))

;;; ============================================================
;;; Functions called by Rust module
;;; ============================================================

(defun vtermrs--flush-output (output)
  "Send OUTPUT to the shell process."
  (when (and vtermrs--process (process-live-p vtermrs--process))
    (process-send-string vtermrs--process output)))

(defun vtermrs--invalidate ()
  "Schedule a redraw of the terminal."
  (vtermrs--schedule-render))

(defun vtermrs--remove-overlays (&optional beg end name val)
  "Remove overlays in BEG..END, preserving kitty image overlays.
When NAME and VAL are given, only remove overlays where NAME equals VAL.
Called from the Rust renderer instead of bare `remove-overlays'."
  (let ((b (or beg (point-min)))
        (e (or end (point-max))))
    (dolist (ov (overlays-in b e))
      (unless (overlay-get ov 'vtermrs-kitty-image)
        (when (or (null name)
                  (equal (overlay-get ov name) val))
          (delete-overlay ov))))))

(defun vtermrs--adjust-kitty-placements (delta)
  "Adjust stored line numbers in kitty placements by DELTA.
Called from Rust when sb_current changes during full buffer resync."
  (when (and vtermrs--kitty-image-placements (/= delta 0))
    (setq vtermrs--kitty-image-placements
          (mapcar (lambda (p)
                    (let ((stored-line (nth 2 p)))
                      (list (nth 0 p) (nth 1 p)
                            (if (and stored-line (> stored-line 0))
                                (max 1 (+ stored-line delta))
                              stored-line)
                            (nth 3 p))))
                  vtermrs--kitty-image-placements))))

(defun vtermrs--get-kitty-protected-rows (screen-start-line)
  "Return list of screen rows (0-based) covered by kitty image overlays.
SCREEN-START-LINE is the buffer line number where the screen area starts."
  (let ((rows nil))
    (dolist (ov (overlays-in (point-min) (point-max)))
      (when (and (overlay-get ov 'vtermrs-kitty-image)
                 (> (overlay-end ov) (overlay-start ov)))
        (let ((ov-start-line (line-number-at-pos (overlay-start ov)))
              (ov-end-line (line-number-at-pos (overlay-end ov))))
          (let ((r (- ov-start-line screen-start-line)))
            (while (<= r (- ov-end-line screen-start-line))
              (when (>= r 0)
                (push r rows))
              (setq r (1+ r)))))))
    rows))

(defun vtermrs--scan-blank-blocks ()
  "Scan buffer for blank blocks (>= 2 consecutive blank lines).
Returns list of (start-line height) for use by Rust renderer."
  (let ((blocks nil))
    (save-excursion
      (goto-char (point-min))
      (while (< (point) (point-max))
        (if (looking-at-p "^[[:space:]]*$")
            (let ((s (line-number-at-pos)) (n 0))
              (while (and (< (point) (point-max))
                          (looking-at-p "^[[:space:]]*$"))
                (setq n (1+ n))
                (forward-line 1))
              (when (>= n 2)
                (push (list s n) blocks)))
          (forward-line 1))))
    (nreverse blocks)))

(defun vtermrs--remove-all-kitty-overlays ()
  "Remove all kitty image overlays from the buffer.
Called from Rust renderer before recreating placements at updated positions."
  (dolist (ov (overlays-in (point-min) (point-max)))
    (when (overlay-get ov 'vtermrs-kitty-image)
      (delete-overlay ov))))

(defun vtermrs--create-kitty-overlay (file-path buffer-line height uid)
  "Create a kitty image overlay at BUFFER-LINE with HEIGHT rows.
FILE-PATH is the image file path.  UID is the unique placement ID.
Called from Rust renderer after each render pass."
  (let ((inhibit-read-only t)
        (total-lines (count-lines (point-min) (point-max)))
        (max-w (window-body-width nil t))
        (max-h (window-body-height nil t)))
    (when (and (> buffer-line 0) (<= buffer-line total-lines))
      (save-excursion
        (goto-char (point-min))
        (forward-line (1- buffer-line))
        (let* ((ov-start (point))
               (available-lines 0))
          ;; Count consecutive BLANK lines starting from ov-start
          (save-excursion
            (while (and (< (point) (point-max))
                        (< available-lines height)
                        (looking-at-p "^[[:space:]]*$"))
              (setq available-lines (1+ available-lines))
              (forward-line 1)))
          (when (>= available-lines 2)
            (let* ((ov-lines available-lines)  ;; cover ALL blank lines (they grow during resize)
                   (ov-end (save-excursion
                             (goto-char ov-start)
                             (forward-line ov-lines)
                             (max ov-start (1- (point)))))
                   (img (ignore-errors
                          (create-image file-path nil nil
                                        :max-width max-w :max-height max-h
                                        :scale 1.0)))
                   (ov (when img (make-overlay ov-start ov-end nil t nil))))
              (when ov
                (overlay-put ov 'display img)
                (overlay-put ov 'vtermrs-kitty-image uid)
                (overlay-put ov 'priority 200)))))))))

(defvar-local vtermrs--saved-kitty-overlays nil
  "Temporarily saved kitty overlays during resize screen rebuild.")

(defun vtermrs--detach-kitty-overlays (beg end)
  "Save kitty overlays in BEG..END and delete them before delete-region.
Returns saved overlay info as list of (LINE-NUMBER ID DISPLAY IMAGE-HEIGHT)."
  (setq vtermrs--saved-kitty-overlays nil)
  (dolist (ov (overlays-in beg end))
    (when (overlay-get ov 'vtermrs-kitty-image)
      (let ((start-line (line-number-at-pos (overlay-start ov)))
            (id (overlay-get ov 'vtermrs-kitty-image))
            (display (overlay-get ov 'display))
            (nlines (count-lines (overlay-start ov) (max (overlay-start ov) (overlay-end ov)))))
        (push (list start-line id display nlines) vtermrs--saved-kitty-overlays)
        (delete-overlay ov)))))

(defun vtermrs--reattach-kitty-overlays ()
  "Recreate saved kitty overlays at their original line positions.
Called after screen area rebuild during resize."
  (let ((max-w (window-body-width nil t))
        (max-h (window-body-height nil t)))
    (dolist (entry vtermrs--saved-kitty-overlays)
      (let* ((target-line (nth 0 entry))
             (id (nth 1 entry))
             (old-display (nth 2 entry))
             (nlines (max 1 (nth 3 entry)))
             ;; Recreate image with current window dimensions
             (display (if (and (consp old-display) (eq (car old-display) 'image))
                         (let ((file (plist-get (cdr old-display) :file))
                               (data (plist-get (cdr old-display) :data)))
                           (cond
                            (file (create-image file nil nil
                                                :max-width max-w :max-height max-h :scale 1.0))
                            (data (create-image data nil t
                                                :max-width max-w :max-height max-h :scale 1.0))
                            (t old-display)))
                       old-display)))
        (save-excursion
          (goto-char (point-min))
          (forward-line (1- target-line))
          (let ((ov-start (point)))
            (forward-line nlines)
            (let ((ov-end (max ov-start (1- (point)))))
              (when (and (< ov-start (point-max)) (> ov-end ov-start))
                (let ((ov (make-overlay ov-start ov-end nil t nil)))
                  (overlay-put ov 'display display)
                  (overlay-put ov 'vtermrs-kitty-image id)
                  (overlay-put ov 'priority 200)))))))))
  (setq vtermrs--saved-kitty-overlays nil))

;;; ============================================================
;;; Async Channel (Emacs 28+)
;;; ============================================================

(defun vtermrs--async-channel-available-p ()
  "Return non-nil if async channel is available (Emacs 28+)."
  (and vtermrs-use-async-channel
       (>= emacs-major-version 28)))

(defun vtermrs--pipe-filter (_proc output)
  "Process filter for pipe process notifications.
OUTPUT is ignored; we just use this as a signal to render."
  (ignore output)
  (when (and vtermrs--term (buffer-live-p (current-buffer)))
    (vtermrs--schedule-render)))

(defun vtermrs--setup-async-channel ()
  "Set up async channel for event notification.
Returns non-nil if successful."
  (when (vtermrs--async-channel-available-p)
    (condition-case err
        (let ((pipe (make-pipe-process
                     :name "vtermrs-pipe"
                     :buffer nil
                     :filter #'vtermrs--pipe-filter
                     :noquery t)))
          (vtermrs--set-channel vtermrs--term pipe)
          (setq vtermrs--pipe-process pipe
                vtermrs--use-channel t)
          t)
      (error
       (message "vtermrs: async channel setup failed: %s" (error-message-string err))
       nil))))

;;; ============================================================
;;; Frame Coalescing
;;; ============================================================

(defun vtermrs--frame-interval ()
  "Return frame interval in seconds, or nil if disabled."
  (when (> vtermrs-frame-rate 0)
    (/ 1.0 vtermrs-frame-rate)))

(defun vtermrs--schedule-virtual-scroll ()
  "Debounce virtual scrollback operations."
  (when vtermrs--sb-debounce-timer
    (cancel-timer vtermrs--sb-debounce-timer)
    (setq vtermrs--sb-debounce-timer nil))
  (when vtermrs--sb-pending-op
    (let ((buf (current-buffer)))
      (setq vtermrs--sb-debounce-timer
            (run-at-time 0.02 nil
                         (lambda ()
                           (when (buffer-live-p buf)
                             (with-current-buffer buf
                               (vtermrs--run-virtual-scroll-op)))))))))

(defun vtermrs--run-virtual-scroll-op ()
  "Execute pending virtual scrollback op (load/trim)."
  (if vtermrs--render-in-progress
      ;; Reschedule if a render is in progress to avoid race conditions
      (vtermrs--schedule-virtual-scroll)
    (let ((op vtermrs--sb-pending-op))
      (setq vtermrs--sb-pending-op nil)
      (pcase op
        (`(:action load :arg ,n) (vtermrs--load-scrollback-chunk n))
        (`(:action trim :arg ,n) (vtermrs--trim-old-lines n))
        (_ nil)))))

(defun vtermrs--sb-total-lines ()
  (count-lines (point-min) (point-max)))

(defun vtermrs--sb-window-range ()
  (let ((win (get-buffer-window (current-buffer))))
    (when win
      (cons (line-number-at-pos (window-start win))
            (line-number-at-pos (window-end win t))))))

(defun vtermrs--load-scrollback-chunk (n)
  "Load previous N lines from Rust scrollback into buffer start."
  (let* ((sb-len (vtermrs--get-scrollback-len vtermrs--term))
         (want (min n vtermrs--sb-window-start)))
    (when (> want 0)
      (let* ((start (max 0 (- vtermrs--sb-window-start want)))
             (vec (vtermrs--get-scrollback-slice vtermrs--term start want))
             (lines (append vec nil)))
        (when lines
          (save-excursion
            (let ((inhibit-read-only t))
              (goto-char (point-min))
              (dolist (entry lines)
                (let* ((text (aref entry 0))
                       (spans (aref entry 1))
                       (start-pos (point)))
                  (insert text)
                  (insert "\n")
                  (dotimes (i (length spans))
                    (let* ((span (aref spans i))
                           (s (aref span 0))
                           (e (aref span 1))
                           (face (aref span 2)))
                      (let ((ov (make-overlay (+ start-pos s) (+ start-pos e))))
                        (overlay-put ov 'face face)
                        (overlay-put ov 'vtermrs t)))))))))
          (setq vtermrs--sb-window-start start)
          (setq vtermrs--sb-window-limit (min sb-len (+ vtermrs--sb-window-limit (length lines))))
          ;; Sync scrollback state with Rust side
          (when vtermrs--term
            (vtermrs--sync-scrollback-offset vtermrs--term (length lines))))
        (let ((win (get-buffer-window (current-buffer))))
          (when win
            (set-window-start win (point-min))
            (set-window-point win (point-min)))))))



(defun vtermrs--trim-old-lines (n)
  "Trim N lines from buffer start to enforce max buffer size."
  (when (> n 0)
    (save-excursion
      (let ((inhibit-read-only t))
        (goto-char (point-min))
        (forward-line n)
        (let ((del-start (point-min))
              (del-end (point)))
          ;; Remove overlays BEFORE deleting the region to avoid stale references
          (remove-overlays del-start del-end 'vtermrs t)
          (delete-region del-start del-end)
          (setq vtermrs--sb-window-start (+ vtermrs--sb-window-start n))
          (setq vtermrs--sb-window-limit (max vtermrs--sb-window-start (- vtermrs--sb-window-limit n)))
          ;; Sync scrollback state with Rust side
          (when vtermrs--term
            (vtermrs--sync-scrollback-offset vtermrs--term (- n))))))))

(defun vtermrs--setup-virtual-scrollback ()
  "Initialize virtual scrollback window tracking."
  (setq vtermrs--sb-window-start 0
        vtermrs--sb-window-limit 0
        vtermrs--sb-pending-op nil)
  (add-hook 'window-scroll-functions #'vtermrs--on-window-scroll nil t)
  (vtermrs--schedule-virtual-scroll))

(defun vtermrs--teardown-virtual-scrollback ()
  "Cleanup virtual scrollback hooks/timers."
  (remove-hook 'window-scroll-functions #'vtermrs--on-window-scroll t)
  (when vtermrs--sb-debounce-timer
    (cancel-timer vtermrs--sb-debounce-timer)
    (setq vtermrs--sb-debounce-timer nil))
  (setq vtermrs--sb-pending-op nil))

(defun vtermrs--on-window-scroll (_win _start)
  "Handle window scroll to trigger lazy load/trim."
  (vtermrs--maybe-trigger-virtual-scroll)
  (vtermrs--schedule-virtual-scroll))

(defun vtermrs--do-render ()
  "Execute pending render."
  (setq vtermrs--render-timer nil)
  (when (and vtermrs--render-pending
             vtermrs--term
             (buffer-live-p (current-buffer)))
    (setq vtermrs--render-pending nil
          vtermrs--last-render-time (float-time))
    (let ((inhibit-read-only t)
          (inhibit-redisplay t)
          (vtermrs--render-in-progress t))
      ;; Poll and handle intercepted events (clipboard, mouse mode, etc.)
      (let ((events (vtermrs--poll-events vtermrs--term)))
        (vtermrs--handle-events events))
      ;; Render the terminal. Kitty image overlays are placed by Rust's
      ;; place_kitty_overlays at the end of each render method.
      (pcase vtermrs-render-method
        ('normal (vtermrs--redraw vtermrs--term))
        ('row-diff (vtermrs--redraw-diff vtermrs--term))
        ('char-diff (vtermrs--redraw-char-diff vtermrs--term)))
      ;; Place pending Kitty/Sixel images after render (buffer now matches grid)
      (vtermrs--place-pending-kitty-images)
      ;; Save cursor position set by Rust adjust_cursor
      (setq vtermrs--last-cursor-pos (point)))
    ;; Redisplay first, then force window to show terminal cursor.
    ;; (redisplay t) can override window-point/window-start, so we must
    ;; set them AFTER redisplay to ensure the prompt area stays visible.
    (redisplay t)
    (let ((win (get-buffer-window (current-buffer))))
      (when (and win (window-live-p win)
                 (boundp 'vtermrs--last-cursor-pos)
                 vtermrs--last-cursor-pos)
        (set-window-point win vtermrs--last-cursor-pos)))
    (vtermrs--maybe-trigger-virtual-scroll)))

(defun vtermrs--schedule-render ()
  "Schedule a render with frame coalescing."
  (setq vtermrs--render-pending t)
  (let ((interval (vtermrs--frame-interval)))
    (cond
     ((null interval)
      (vtermrs--do-render))
     (vtermrs--render-timer
      nil)
     (t
      (let* ((elapsed (- (float-time) vtermrs--last-render-time))
             (delay (max 0 (- interval elapsed))))
        (if (<= delay 0)
            ;; Enough time has elapsed — render immediately (no timer overhead).
            (vtermrs--do-render)
          ;; Still within frame budget — defer to timer.
          (let ((buf (current-buffer)))
            (setq vtermrs--render-timer
                  (run-at-time delay nil
                               (lambda ()
                                 (when (buffer-live-p buf)
                                   (with-current-buffer buf
                                     (vtermrs--do-render))))))))))))
  (vtermrs--schedule-virtual-scroll))


(defun vtermrs--cancel-render-timer ()
  "Cancel pending render timer."
  (when vtermrs--render-timer
    (cancel-timer vtermrs--render-timer)
    (setq vtermrs--render-timer nil)))

(defun vtermrs--maybe-trigger-virtual-scroll ()
  "Trigger lazy load or trim around window position."
  (when (and vtermrs--term (not vtermrs--render-pending))
    (let* ((win (get-buffer-window (current-buffer)))
           (start-line (when win (line-number-at-pos (window-start win))))
           (end-line (when win (line-number-at-pos (window-end win t))))
           (total-lines (count-lines (point-min) (point-max))))
      (when (and start-line end-line)
        (let ((need-load (and (> vtermrs--sb-window-start 0)
                              (<= start-line (max 1 vtermrs--sb-scroll-guard))))
              (need-trim (and (> end-line (- total-lines vtermrs--sb-scroll-guard))
                              (> total-lines vtermrs--sb-max-buffer-lines))))
          (cond
           (need-load (setq vtermrs--sb-pending-op `(:action load :arg ,vtermrs--sb-chunk-size)))
           (need-trim (setq vtermrs--sb-pending-op
                            `(:action trim :arg ,(- total-lines vtermrs--sb-max-buffer-lines)))))
          (when vtermrs--sb-pending-op
            (vtermrs--schedule-virtual-scroll)))))))

;;; ============================================================
;;; Process Filter
;;; ============================================================

(defconst vtermrs-control-seq-regexp
  "\e\\[\\??[0-9;]*[a-zA-Z]\\|\e][0-9]*;[^\a\e]*\\(\a\\|\e\\\\\\)\\|\e[()][AB012]\\|\e[>=]\\|\e[78DMHcn]\\|\e%[@G]\\|\e#[0-9]\\|\C-g\\|\C-h\\|\C-n\\|\C-o"
  "Regexp matching terminal control sequences.")

(defconst vtermrs-control-seq-prefix-regexp
  "\e\\[\\??[0-9;]*\\|\e][0-9]*;?[^\a\e]*\\|\e[()#%]?\\|\e$"
  "Regexp matching incomplete control sequences.")

(defvar-local vtermrs--undecoded-bytes nil
  "Undecoded bytes from previous filter call.")

(defvar-local vtermrs--last-width 0 "Last known terminal width.")
(defvar-local vtermrs--last-height 0 "Last known terminal height.")

(defun vtermrs--check-size-change ()
  "Detect window size change and resize backend if needed.
Fallback for PGTK where window-size-change-functions may not fire."
  (let ((w (window-body-width))
        (h (window-body-height)))
    (when (and vtermrs--term
               (or (/= w vtermrs--last-width) (/= h vtermrs--last-height)))
      (setq vtermrs--last-width w vtermrs--last-height h)
      (vtermrs--resize-to-window))))

(defun vtermrs--filter (process input)
  "Process filter for vtermrs."
  (when-let ((buf (process-buffer process)))
    (when (buffer-live-p buf)
      (with-current-buffer buf
        (when vtermrs--term
          (let ((inhibit-read-only t)
                (inhibit-redisplay t))
            (vtermrs--check-size-change)
            (vtermrs--update-activity-time)
            (vtermrs--write-input vtermrs--term input)
            (vtermrs--update vtermrs--term)
            (vtermrs--schedule-render)))))))

;;; ============================================================
;;; Key Handling
;;; ============================================================

(defun vtermrs--key-to-bytes (key &optional shift meta ctrl)
  "Convert KEY with modifiers to terminal byte sequence.
Returns a string suitable for sending to the terminal."
  (let ((result nil))
    (cond
     ;; Special keys
     ((string= key "RET") (setq result "\r"))
     ((string= key "TAB") (setq result "\t"))
     ((string= key "ESC") (setq result "\e"))
     ((string= key "DEL") (setq result "\177"))
     ((string= key "backspace") (setq result "\177"))
     ((string= key "SPC") (setq result " "))
     ;; Arrow keys
     ((string= key "up") (setq result "\e[A"))
     ((string= key "down") (setq result "\e[B"))
     ((string= key "right") (setq result "\e[C"))
     ((string= key "left") (setq result "\e[D"))
     ((string= key "home") (setq result "\e[H"))
     ((string= key "end") (setq result "\e[F"))
     ((string= key "prior") (setq result "\e[5~"))  ; Page Up
     ((string= key "next") (setq result "\e[6~"))   ; Page Down
     ((string= key "insert") (setq result "\e[2~"))
     ((string= key "delete") (setq result "\e[3~"))
     ;; Function keys
     ((string-match "^f\\([0-9]+\\)$" key)
      (let ((n (string-to-number (match-string 1 key))))
        (setq result (pcase n
                       (1 "\eOP") (2 "\eOQ") (3 "\eOR") (4 "\eOS")
                       (5 "\e[15~") (6 "\e[17~") (7 "\e[18~") (8 "\e[19~")
                       (9 "\e[20~") (10 "\e[21~") (11 "\e[23~") (12 "\e[24~")
                       (_ nil)))))
     ;; Single character
     ((= (length key) 1)
      (let ((char (aref key 0)))
        (cond
         ;; Ctrl modifier
         (ctrl
          (if (and (>= char ?a) (<= char ?z))
              (setq result (string (- char 96)))  ; Ctrl-a = 1, etc.
            (if (and (>= char ?A) (<= char ?Z))
                (setq result (string (- char 64))))))
         ;; Meta modifier
         (meta
          (setq result (concat "\e" key)))
         ;; Plain character
         (t
          (setq result key)))))
     ;; Multi-character key name - try to use as-is
     (t
      (setq result key)))
    result))

(defun vtermrs-send-key (key &optional shift meta ctrl)
  "Send KEY to the terminal."
  (interactive "sKey: ")
  (if (bound-and-true-p vtermrs--server-mode)
      ;; Server mode: send key directly to server (no local VT processing)
      (let ((key-bytes (vtermrs--key-to-bytes key shift meta ctrl)))
        (when key-bytes
          (vtermrs--server-send-input key-bytes)))
    ;; Direct mode: process through local VT backend
    (when vtermrs--term
      (let ((inhibit-read-only t))
        (let ((output (vtermrs--update vtermrs--term key shift meta ctrl)))
          (when (and output (stringp output))
            (when vtermrs--process
              (process-send-string vtermrs--process output))))
        (when vtermrs--process
          (accept-process-output vtermrs--process 0 nil t))
        (vtermrs--schedule-render)))))

(defun vtermrs-send-string (string)
  "Send STRING to the terminal."
  (if (bound-and-true-p vtermrs--server-mode)
      (vtermrs--server-send-input string)
    (when vtermrs--process
      (process-send-string vtermrs--process string))))

(defun vtermrs-send-return ()
  "Send return key."
  (interactive)
  (vtermrs-send-key "RET"))

(defun vtermrs-self-insert ()
  "Send the last input character."
  (interactive)
  (let ((char (this-command-keys)))
    (vtermrs-send-key char)))

;;; ============================================================
;;; Mode Definition
;;; ============================================================

(defun vtermrs--translate-event-to-args (event &optional meta)
  "Translate EVENT as list of args for `vtermrs-send-key'.
Returns a list like: ((\"m\" shift meta ctrl))."
  (let* ((modifiers (event-modifiers event))
         (shift (memq 'shift modifiers))
         (meta (or meta (memq 'meta modifiers)))
         (ctrl (memq 'control modifiers))
         (raw-key (event-basic-type event))
         keys)
    (when-let ((key (key-description (vector raw-key))))
      (when (and (not (symbolp event)) shift (not meta) (not ctrl))
        (setq key (upcase key)))
      (setq keys (list (list key shift meta ctrl))))
    keys))

(defun vtermrs--self-insert ()
  "Send invoking key to terminal."
  (interactive)
  (when vtermrs--term
    (dolist (key (vtermrs--translate-event-to-args last-command-event))
      (apply #'vtermrs-send-key key))))

(defun vtermrs--self-insert-meta ()
  "Send invoking key with meta to terminal."
  (interactive)
  (when vtermrs--term
    (dolist (key (vtermrs--translate-event-to-args last-command-event :meta))
      (apply #'vtermrs-send-key key))))

(defun vtermrs--exclude-keys (map exceptions)
  "Setup key bindings in MAP, excluding EXCEPTIONS."
  ;; Bind function keys F1-F12
  (dolist (n (number-sequence 1 12))
    (let ((key (format "<f%d>" n)))
      (unless (member key exceptions)
        (define-key map (kbd key) #'vtermrs--self-insert))))
  ;; Bind all printable characters and control sequences
  (let ((esc-map (lookup-key map "\e")))
    (unless esc-map (setq esc-map (make-keymap)))
    (dotimes (i 128)
      (let ((key (make-string 1 i)))
        (unless (member (key-description key) exceptions)
          (define-key map key #'vtermrs--self-insert))
        ;; Avoid O and [ which are used in escape sequences
        (unless (or (eq i ?O) (eq i 91))
          (unless (member (key-description key "\e") exceptions)
            (define-key esc-map key #'vtermrs--self-insert-meta)))))
    (define-key map "\e" esc-map)))

(defcustom vtermrs-keymap-exceptions
  '("C-c" "C-x" "C-g" "C-h" "C-u" "M-x" "M-o" "C-y" "M-y")
  "Exceptions for keymap bindings.
These keys will not be sent to the terminal."
  :type '(repeat string)
  :group 'vtermrs)

(defvar vtermrs-mode-map
  (let ((map (make-sparse-keymap)))
    (vtermrs--exclude-keys map vtermrs-keymap-exceptions)
    ;; Special keys
    (define-key map [tab]                       #'vtermrs-send-tab)
    (define-key map (kbd "TAB")                 #'vtermrs-send-tab)
    (define-key map [backtab]                   #'vtermrs--self-insert)
    (define-key map [backspace]                 #'vtermrs-send-backspace)
    (define-key map (kbd "DEL")                 #'vtermrs-send-backspace)
    (define-key map [delete]                    #'vtermrs-send-delete)
    (define-key map [M-backspace]               #'vtermrs-send-meta-backspace)
    (define-key map (kbd "M-DEL")               #'vtermrs-send-meta-backspace)
    (define-key map [C-backspace]               #'vtermrs-send-meta-backspace)
    (define-key map [return]                    #'vtermrs-send-return)
    (define-key map (kbd "RET")                 #'vtermrs-send-return)
    ;; Arrow keys with modifiers
    (define-key map [C-left]                    #'vtermrs--self-insert)
    (define-key map [M-left]                    #'vtermrs--self-insert)
    (define-key map [C-right]                   #'vtermrs--self-insert)
    (define-key map [M-right]                   #'vtermrs--self-insert)
    (define-key map [C-up]                      #'vtermrs--self-insert)
    (define-key map [C-down]                    #'vtermrs--self-insert)
    (define-key map [M-up]                      #'vtermrs--self-insert)
    (define-key map [M-down]                    #'vtermrs--self-insert)
    ;; Arrow keys
    (define-key map [left]                      #'vtermrs--self-insert)
    (define-key map [right]                     #'vtermrs--self-insert)
    (define-key map [up]                        #'vtermrs--self-insert)
    (define-key map [down]                      #'vtermrs--self-insert)
    ;; Navigation keys
    (define-key map [prior]                     #'vtermrs--self-insert)
    (define-key map [S-prior]                   #'scroll-down-command)
    (define-key map [next]                      #'vtermrs--self-insert)
    (define-key map [S-next]                    #'scroll-up-command)
    (define-key map [home]                      #'vtermrs--self-insert)
    (define-key map [end]                       #'vtermrs--self-insert)
    (define-key map [C-home]                    #'vtermrs--self-insert)
    (define-key map [C-end]                     #'vtermrs--self-insert)
    (define-key map [insert]                    #'vtermrs--self-insert)
    (define-key map [escape]                    #'vtermrs--self-insert)
    ;; Remap commands
    (define-key map [remap self-insert-command] #'vtermrs--self-insert)
    (define-key map [remap yank]                #'vtermrs-yank)
    ;; Special control keys
    (define-key map (kbd "C-]")                 #'vtermrs--self-insert)
    (define-key map (kbd "M-<")                 #'vtermrs--self-insert)
    (define-key map (kbd "M->")                 #'vtermrs--self-insert)
    (define-key map (kbd "C-SPC")               #'vtermrs--self-insert)
    (define-key map (kbd "S-SPC")               #'vtermrs-send-space)
    (define-key map (kbd "C-_")                 #'vtermrs--self-insert)
    (define-key map (kbd "M-.")                 #'vtermrs--self-insert)
    (define-key map (kbd "M-,")                 #'vtermrs--self-insert)
    (define-key map (kbd "C-\\")                #'vtermrs--self-insert)
    ;; C-c prefix commands
    (define-key map (kbd "C-c C-c")             #'vtermrs--self-insert)
    (define-key map (kbd "C-c C-y")             #'vtermrs--self-insert)
    (define-key map (kbd "C-c C-g")             #'vtermrs--self-insert)
    (define-key map (kbd "C-c C-u")             #'vtermrs--self-insert)
    (define-key map (kbd "C-c C-l")             #'vtermrs-clear-scrollback)
    (define-key map (kbd "C-l")                 #'vtermrs-clear)
    ;; Mouse events
    (define-key map [mouse-1]                   #'vtermrs-mouse-down)
    (define-key map [mouse-2]                   #'vtermrs-mouse-down)
    (define-key map [mouse-3]                   #'vtermrs-mouse-down)
    (define-key map [down-mouse-1]              #'vtermrs-mouse-down)
    (define-key map [down-mouse-2]              #'vtermrs-mouse-down)
    (define-key map [down-mouse-3]              #'vtermrs-mouse-down)
    (define-key map [drag-mouse-1]              #'vtermrs-mouse-drag)
    (define-key map [drag-mouse-2]              #'vtermrs-mouse-drag)
    (define-key map [drag-mouse-3]              #'vtermrs-mouse-drag)
    (define-key map [wheel-up]                  #'vtermrs-wheel-up)
    (define-key map [wheel-down]                #'vtermrs-wheel-down)
    (define-key map [mouse-4]                   #'vtermrs-wheel-up)
    (define-key map [mouse-5]                   #'vtermrs-wheel-down)
    map)
  "Keymap for vtermrs-mode.")

(defun vtermrs-send-tab ()
  "Send tab to the terminal."
  (interactive)
  (vtermrs-send-key "<tab>"))

(defun vtermrs-send-backspace ()
  "Send backspace to the terminal."
  (interactive)
  (vtermrs-send-key "<backspace>"))

(defun vtermrs-send-delete ()
  "Send delete to the terminal."
  (interactive)
  (vtermrs-send-key "<delete>"))

(defun vtermrs-send-meta-backspace ()
  "Send M-backspace to the terminal."
  (interactive)
  (vtermrs-send-key "<backspace>" nil t))

(defun vtermrs-send-space ()
  "Send space to the terminal."
  (interactive)
  (vtermrs-send-key " "))

(defun vtermrs-clear-scrollback ()
  "Clear scrollback buffer."
  (interactive)
  (vtermrs-send-key "<clear_scrollback>"))

(defun vtermrs-clear ()
  "Clear the terminal screen."
  (interactive)
  (vtermrs-send-key "l" nil nil t))

(defun vtermrs-yank ()
  "Yank text into the terminal."
  (interactive)
  (let ((text (current-kill 0)))
    (when text
      (vtermrs-send-key "<start_paste>")
      (let ((output (vtermrs--send-string vtermrs--term text)))
        (when (and output (stringp output) vtermrs--process)
          (process-send-string vtermrs--process output)))
      (vtermrs-send-key "<end_paste>"))))

(define-derived-mode vtermrs-mode fundamental-mode "VTermRS"
  "Major mode for vtermrs terminal emulator."
  :group 'vtermrs
  (buffer-disable-undo)
  (setq buffer-read-only t)
  (setq-local scroll-conservatively 101)
  (setq-local scroll-margin 0)
  (setq-local hscroll-margin 0)
  (setq-local hscroll-step 1)
  (setq-local truncate-lines t)
  ;; Disable automatic fontification
  (setq-local font-lock-defaults '(nil t))
  ;; Set display table to show space instead of $ for truncated lines
  (let ((display-table (or buffer-display-table (make-display-table))))
    (set-display-table-slot display-table 'truncation 32)
    (setq buffer-display-table display-table))
  ;; Session management: mode-line indicator
  (setq mode-line-process '(:eval (vtermrs--mode-line-indicator)))
  ;; Virtual scrollback
  (vtermrs--setup-virtual-scrollback)
  ;; Cleanup hooks
  (add-hook 'kill-buffer-query-functions #'vtermrs--query-kill-buffer nil t)
  (add-hook 'kill-buffer-hook #'vtermrs--cleanup nil t))

;;; ============================================================
;;; Session Management Functions
;;; ============================================================

(defun vtermrs--process-running-p ()
  "Check if the shell process is actively running a command.
Returns nil if just idle at prompt.
Works in both direct mode (vtermrs--process) and server mode
\(vtermrs--server-process)."
  (when (or (and vtermrs--process (process-live-p vtermrs--process))
            (and vtermrs--server-process (process-live-p vtermrs--server-process)))
    ;; Use shell integration markers if available
    (or vtermrs--command-start-marker
        ;; Fallback: assume running if recent activity
        (and vtermrs--last-activity-time
             (< (- (float-time) vtermrs--last-activity-time) 2.0)))))

(defun vtermrs--update-activity-time ()
  "Update last activity timestamp."
  (setq vtermrs--last-activity-time (float-time)))

(defun vtermrs--query-kill-buffer ()
  "Query user before killing buffer with running process.
Returns t to proceed with kill, nil to abort."
  (if (not (vtermrs--process-running-p))
      t  ; No running process, safe to kill
    (if vtermrs-enable-session-management
        ;; Session management: offer to detach
        (yes-or-no-p
         (format "Process running in %s. Detach session (keeps running)? "
                 (buffer-name)))
      ;; No session management: warn about killing
      (yes-or-no-p
       (format "Process running in %s. Kill anyway? "
               (buffer-name))))))

(defun vtermrs--query-kill-emacs ()
  "Query before exiting Emacs if vtermrs processes are running.
Returns t to proceed, nil to abort exit."
  (let ((running-buffers
         (cl-remove-if-not
          (lambda (buf)
            (with-current-buffer buf
              (and (derived-mode-p 'vtermrs-mode)
                   (vtermrs--process-running-p))))
          (buffer-list))))
    
    (if (null running-buffers)
        t  ; No running processes
      
      (if vtermrs-enable-session-management
          ;; Session management: inform about detach
          (yes-or-no-p
           (format "%d vtermrs session(s) running. Detach and exit? "
                   (length running-buffers)))
        
        ;; No session management: warn about kill
        (if vtermrs-confirm-kill-processes
            (yes-or-no-p
             (format "%d vtermrs process(es) running. Kill and exit? "
                     (length running-buffers)))
          t)))))  ; No confirmation needed

(defun vtermrs--mode-line-indicator ()
  "Return mode-line indicator for session status."
  (cond
   ((and vtermrs-enable-session-management vtermrs--session-id)
    (if (vtermrs--process-running-p)
        (propertize " [session:running]" 'face 'success)
      (propertize " [session:idle]" 'face 'warning)))
   
   ((vtermrs--process-running-p)
    (propertize " [running]" 'face 'success))
   
   (t "")))

(defun vtermrs--default-buffer-name (session-info)
  "Generate default buffer name from SESSION-INFO.
SESSION-INFO is a plist with :shell, :cwd, :title."
  (let* ((title (plist-get session-info :title))
         (cwd (plist-get session-info :cwd))
         (shell (plist-get session-info :shell))
         (base-name (cond
                     (title (format "*vtermrs:%s*" title))
                     (cwd (format "*vtermrs:%s*" (file-name-nondirectory 
                                                   (directory-file-name cwd))))
                     (t (format "*vtermrs:%s*" (file-name-nondirectory shell))))))
    (generate-new-buffer-name base-name)))

(defun vtermrs--update-buffer-name ()
  "Update buffer name based on current session state."
  (when vtermrs--term
    (let* ((title (ignore-errors (vtermrs--get-title vtermrs--term)))
           (new-name (funcall vtermrs-buffer-name-function
                              (list :title title
                                    :cwd default-directory
                                    :shell vtermrs-shell))))
      (when (and new-name (not (string= (buffer-name) new-name)))
        (rename-buffer new-name t)))))

;;; ============================================================
;;; Session Backend Detection
;;; ============================================================

(defun vtermrs--detect-session-backend ()
  "Detect available session management backend.
Returns one of: `server', `tmux', `zellij', or `none'."
  (cond
   ((and (eq vtermrs-session-backend 'server)
         (vtermrs--session-server-running-p))
    'server)
   ((and (eq vtermrs-session-backend 'tmux)
         (executable-find "tmux"))
    'tmux)
   ((and (eq vtermrs-session-backend 'zellij)
         (executable-find "zellij"))
    'zellij)
   ((eq vtermrs-session-backend 'auto)
    (cond
     ((vtermrs--session-server-running-p) 'server)
     ((executable-find "tmux") 'tmux)
     ((executable-find "zellij") 'zellij)
     (t 'none)))
   (t 'none)))

(defun vtermrs--get-session-backend ()
  "Get current session backend.
Returns the backend symbol or nil if session management is disabled."
  (when vtermrs-enable-session-management
    (vtermrs--detect-session-backend)))

;;; ============================================================
;;; TRAMP Integration
;;; ============================================================

(defun vtermrs--tramp-remote-p ()
  "Check if `default-directory' is a TRAMP remote path."
  (and vtermrs-tramp-enable
       (file-remote-p default-directory)))

(defun vtermrs--tramp-get-host ()
  "Get the remote host from `default-directory'.
Returns nil if not a TRAMP path."
  (when (vtermrs--tramp-remote-p)
    (let ((vec (tramp-dissect-file-name default-directory)))
      (tramp-file-name-host vec))))

(defun vtermrs--tramp-get-user ()
  "Get the remote user from `default-directory'.
Returns nil if not a TRAMP path or no user specified."
  (when (vtermrs--tramp-remote-p)
    (let ((vec (tramp-dissect-file-name default-directory)))
      (tramp-file-name-user vec))))

(defun vtermrs--tramp-get-method ()
  "Get the TRAMP method from `default-directory'.
Returns nil if not a TRAMP path."
  (when (vtermrs--tramp-remote-p)
    (let ((vec (tramp-dissect-file-name default-directory)))
      (tramp-file-name-method vec))))

(defun vtermrs--tramp-find-free-port ()
  "Find a free local port for SSH tunnel."
  (let ((min-port (car vtermrs-tramp-tunnel-port-range))
        (max-port (cdr vtermrs-tramp-tunnel-port-range)))
    (cl-loop for port from min-port to max-port
             when (condition-case nil
                      (let ((proc (make-network-process
                                   :name "vtermrs-port-test"
                                   :host "127.0.0.1"
                                   :service port
                                   :server t
                                   :family 'ipv4)))
                        (delete-process proc)
                        t)
                    (error nil))
             return port)))

(defun vtermrs--tramp-remote-socket-path ()
  "Get the vtermrs socket path on the remote host."
  (let* ((user (or (vtermrs--tramp-get-user) (getenv "USER") "unknown"))
         (remote-user (if (vtermrs--tramp-remote-p)
                          ;; Get remote username via TRAMP
                          (let ((default-directory (file-remote-p default-directory)))
                            (string-trim (shell-command-to-string "whoami")))
                        user)))
    (format "/tmp/vtermrs-%s.sock" remote-user)))

(defun vtermrs--tramp-check-remote-server ()
  "Check if vtermrs server is running on the remote host.
Returns t if the server socket exists on the remote host."
  (when (vtermrs--tramp-remote-p)
    (let ((remote-socket (vtermrs--tramp-remote-socket-path)))
      (file-exists-p (concat (file-remote-p default-directory) remote-socket)))))

(defun vtermrs--tramp-start-tunnel ()
  "Start SSH tunnel to remote vtermrs server.
Returns the local port number on success, nil on failure."
  (when (vtermrs--tramp-remote-p)
    (let* ((host (vtermrs--tramp-get-host))
           (user (vtermrs--tramp-get-user))
           (method (vtermrs--tramp-get-method))
           (local-port (vtermrs--tramp-find-free-port))
           (remote-socket (vtermrs--tramp-remote-socket-path)))
      (when local-port
        (let* ((ssh-target (if user (format "%s@%s" user host) host))
               (ssh-args (list "-N" "-L"
                               (format "%d:%s" local-port remote-socket)
                               ssh-target))
               (proc (apply #'start-process
                            "vtermrs-ssh-tunnel"
                            nil
                            "ssh"
                            ssh-args)))
          (when (process-live-p proc)
            ;; Wait a bit for tunnel to establish
            (sleep-for 0.5)
            (if (process-live-p proc)
                (progn
                  (setq vtermrs--tramp-tunnel-process proc)
                  (setq vtermrs--tramp-tunnel-port local-port)
                  local-port)
              nil)))))))

(defun vtermrs--tramp-stop-tunnel ()
  "Stop the SSH tunnel for remote vtermrs server."
  (when (and vtermrs--tramp-tunnel-process
             (process-live-p vtermrs--tramp-tunnel-process))
    (delete-process vtermrs--tramp-tunnel-process))
  (setq vtermrs--tramp-tunnel-process nil)
  (setq vtermrs--tramp-tunnel-port nil))

(defun vtermrs--tramp-tunnel-socket-path ()
  "Get the local socket path for the SSH tunnel.
This is a TCP connection to localhost:port, not a Unix socket."
  (when vtermrs--tramp-tunnel-port
    (format "127.0.0.1:%d" vtermrs--tramp-tunnel-port)))

(defun vtermrs--tramp-server-send-message (message)
  "Send MESSAGE to remote vtermrs server via SSH tunnel.
Returns parsed JSON response or nil on error."
  (unless vtermrs--tramp-tunnel-port
    (error "SSH tunnel not established"))
  (with-temp-buffer
    (let ((proc (make-network-process
                 :name "vtermrs-tramp-client"
                 :buffer (current-buffer)
                 :host "127.0.0.1"
                 :service vtermrs--tramp-tunnel-port
                 :family 'ipv4
                 :coding 'utf-8-unix)))
      (unwind-protect
          (progn
            (process-send-string proc (concat (json-encode message) "\n"))
            (accept-process-output proc 5)
            (goto-char (point-min))
            (when (> (buffer-size) 0)
              (condition-case nil
                  (json-read)
                (error nil))))
        (when (process-live-p proc)
          (delete-process proc))))))

;;; ============================================================
;;; tmux Integration
;;; ============================================================

(defun vtermrs--tmux-running-p ()
  "Check if tmux is available."
  (executable-find "tmux"))

(defun vtermrs--tmux-list-sessions ()
  "List tmux sessions.
Returns a list of plists with session information."
  (when (vtermrs--tmux-running-p)
    (let* ((output (shell-command-to-string "tmux list-sessions -F '#{session_name}|#{session_windows}|#{session_attached}|#{session_created}' 2>/dev/null"))
           (lines (split-string output "\n" t)))
      (mapcar
       (lambda (line)
         (let ((parts (split-string line "|")))
           (list :id (nth 0 parts)
                 :shell "tmux"
                 :cwd ""
                 :title (nth 0 parts)
                 :alive t
                 :attached-clients (string-to-number (or (nth 2 parts) "0"))
                 :created (nth 3 parts))))
       lines))))

(defun vtermrs--tmux-session-name ()
  "Generate unique tmux session name."
  (format "%s-%d" vtermrs-tmux-session-prefix (emacs-pid)))

(defun vtermrs--tmux-create-session (session-name)
  "Create a new tmux session with SESSION-NAME."
  (let ((cmd (format "tmux new-session -d -s %s" (shell-quote-argument session-name))))
    (= 0 (shell-command cmd))))

(defun vtermrs--tmux-attach-session (session-name)
  "Attach to tmux session SESSION-NAME in current vtermrs buffer."
  (when vtermrs--process
    (let ((cmd (format "tmux attach-session -t %s\n" (shell-quote-argument session-name))))
      (vtermrs-send-string cmd))))

(defun vtermrs--tmux-kill-session (session-name)
  "Kill tmux session SESSION-NAME."
  (let ((cmd (format "tmux kill-session -t %s" (shell-quote-argument session-name))))
    (shell-command cmd)))

(defun vtermrs--tmux-has-session-p (session-name)
  "Check if tmux session SESSION-NAME exists."
  (= 0 (shell-command (format "tmux has-session -t %s 2>/dev/null" 
                              (shell-quote-argument session-name)))))

;;; ============================================================
;;; Zellij Integration
;;; ============================================================

(defun vtermrs--zellij-running-p ()
  "Check if Zellij is available."
  (executable-find "zellij"))

(defun vtermrs--zellij-list-sessions ()
  "List Zellij sessions.
Returns a list of plists with session information."
  (when (vtermrs--zellij-running-p)
    (let* ((output (shell-command-to-string "zellij list-sessions 2>/dev/null"))
           (lines (split-string output "\n" t)))
      (mapcar
       (lambda (line)
         (when (string-match "^\\([^ ]+\\)" line)
           (let ((name (match-string 1 line)))
             (list :id name
                   :shell "zellij"
                   :cwd ""
                   :title name
                   :alive t
                   :attached-clients 0))))
       (cl-remove-if-not #'identity lines)))))

(defun vtermrs--zellij-session-name ()
  "Generate unique Zellij session name."
  (format "%s-%d" vtermrs-zellij-session-prefix (emacs-pid)))

(defun vtermrs--zellij-create-session (session-name)
  "Create a new Zellij session with SESSION-NAME."
  (let ((cmd (format "zellij --session %s" (shell-quote-argument session-name))))
    (= 0 (shell-command cmd))))

(defun vtermrs--zellij-attach-session (session-name)
  "Attach to Zellij session SESSION-NAME in current vtermrs buffer."
  (when vtermrs--process
    (let ((cmd (format "zellij attach %s\n" (shell-quote-argument session-name))))
      (vtermrs-send-string cmd))))

(defun vtermrs--zellij-kill-session (session-name)
  "Kill Zellij session SESSION-NAME."
  (let ((cmd (format "zellij delete-session %s" (shell-quote-argument session-name))))
    (shell-command cmd)))

;;; ============================================================
;;; vtermrs Server Communication

(defun vtermrs--session-socket-path ()
  "Get Unix socket path for vtermrs server."
  (let ((username (or (getenv "USER") "unknown")))
    (expand-file-name (format "vtermrs-%s.sock" username) "/tmp")))

(defun vtermrs--session-server-send-message (message)
  "Send MESSAGE to vtermrs server and return response.
MESSAGE should be a JSON-encodable alist.
Returns parsed JSON response or nil on error."
  (let ((socket-path (vtermrs--session-socket-path)))
    (unless (file-exists-p socket-path)
      (error "vtermrs server not running (socket not found: %s)" socket-path))
    
    (with-temp-buffer
      (let ((proc (make-network-process
                   :name "vtermrs-session-client"
                   :buffer (current-buffer)
                   :family 'local
                   :service socket-path
                   :coding 'utf-8-unix)))
        (unwind-protect
            (progn
              (process-send-string proc (concat (json-encode message) "\n"))
              (accept-process-output proc 5)
              (goto-char (point-min))
              (when (> (buffer-size) 0)
                (json-read)))
          (delete-process proc))))))

(defalias 'vtermrs--session-send 'vtermrs--session-server-send-message)

(defun vtermrs--session-server-running-p ()
  "Check if vtermrs server is actually running.
Tries to connect to the Unix socket. If the socket file exists but
the server is dead, deletes the stale socket and returns nil."
  (let ((socket-path (vtermrs--session-socket-path)))
    (when (file-exists-p socket-path)
      (condition-case nil
          (let ((proc (make-network-process
                       :name "vtermrs-server-check"
                       :buffer nil
                       :family 'local
                       :service socket-path
                       :noquery t)))
            (delete-process proc)
            t)
        (error
         ;; Socket exists but can't connect — server is dead
         (delete-file socket-path)
         (message "vtermrs: Removed stale server socket %s" socket-path)
         nil)))))

(defun vtermrs--session-server-list-sessions ()
  "List available sessions from vtermrs server."
  (condition-case err
      (let* ((response (vtermrs--session-server-send-message '((type . "List"))))
             (sessions (let ((s (cdr (assoc 'sessions response))))
                         (if (vectorp s) (append s nil) s))))
        (mapcar (lambda (session)
                  (list :id (cdr (assoc 'id session))
                        :shell (cdr (assoc 'shell session))
                        :cwd (cdr (assoc 'cwd session))
                        :title (cdr (assoc 'title session))
                        :alive (eq (cdr (assoc 'alive session)) t)))
                sessions))
    (error
     (message "vtermrs: Failed to list sessions: %s" (error-message-string err))
     nil)))

;; Alias for backward compatibility
(defalias 'vtermrs--session-list-sessions 'vtermrs--session-server-list-sessions)

(defun vtermrs--session-server-kill-session (session-id)
  "Kill session SESSION-ID on vtermrs server."
  (condition-case err
      (let ((response (vtermrs--session-server-send-message
                       `((type . "Kill")
                         (session_id . ,session-id)))))
        (if (equal (cdr (assoc 'type response)) "Ok")
            t
          (error "Server returned error: %s" (cdr (assoc 'message response)))))
    (error
     (message "vtermrs: Failed to kill session: %s" (error-message-string err))
     nil)))

(defun vtermrs--session-server-create-session (shell args cwd env rows cols)
  "Create a new session on vtermrs server.
SHELL is the shell to run.
ARGS is a list of arguments (can be nil for empty).
CWD is the working directory.
ENV is an alist of environment variables (can be nil for empty).
ROWS and COLS are the terminal dimensions."
  (condition-case err
      (let ((response (vtermrs--session-server-send-message
                       `((type . "Create")
                         (shell . ,shell)
                         (args . ,(or (vconcat args) []))
                         (cwd . ,cwd)
                         (env . ,(or env (make-hash-table)))
                         (rows . ,rows)
                         (cols . ,cols)))))
        (if (equal (cdr (assoc 'type response)) "Created")
            (cdr (assoc 'session_id response))
          (error "Server returned error: %s" (cdr (assoc 'message response)))))
    (error
     (message "vtermrs: Failed to create session: %s" (error-message-string err))
     nil)))

(defun vtermrs--attach-to-session (session-id)
  "Attach to existing session SESSION-ID."
  (condition-case err
      (let ((response (vtermrs--session-server-send-message
                       `((type . "Attach")
                         (session_id . ,session-id)
                         (force . :json-false)))))
        (if (equal (cdr (assoc 'type response)) "Attached")
            response
          (error "Server returned error: %s" (cdr (assoc 'message response)))))
    (error
     (message "vtermrs: Failed to attach to session: %s" (error-message-string err))
     nil)))

(defun vtermrs--detach-session (session-id)
  "Detach from session SESSION-ID without killing it."
  (condition-case err
      (let ((response (vtermrs--session-server-send-message
                       `((type . "Detach")
                         (session_id . ,session-id)))))
        (if (equal (cdr (assoc 'type response)) "Ok")
            t
          (error "Server returned error: %s" (cdr (assoc 'message response)))))
    (error
     (message "vtermrs: Failed to detach from session: %s" (error-message-string err))
     nil)))

;;; ============================================================
;;; Unified Session Management API
;;; ============================================================

(defun vtermrs-list-all-sessions ()
  "List all sessions from current backend.
Returns a list of plists with session information."
  (let ((backend (vtermrs--get-session-backend)))
    (pcase backend
      ('server (vtermrs--session-server-list-sessions))
      ('tmux (vtermrs--tmux-list-sessions))
      ('zellij (vtermrs--zellij-list-sessions))
      (_ nil))))

(defun vtermrs--server-create-session ()
  "Create a new session on vtermrs server with default settings.
Returns the session ID on success, nil on failure."
  (let* ((shell (or vtermrs-shell (getenv "SHELL") "/bin/sh"))
         (cwd (or default-directory (expand-file-name "~")))
         (rows (max 24 (window-body-height)))
         (cols (max 80 (window-body-width))))
    (vtermrs--session-server-create-session shell nil cwd nil rows cols)))

(defun vtermrs-create-session (&optional session-name)
  "Create a new session with optional SESSION-NAME.
Uses the configured session backend."
  (interactive)
  (let ((backend (vtermrs--get-session-backend)))
    (pcase backend
      ('server
       (let ((session-id (vtermrs--server-create-session)))
         (if session-id
             (progn
               (message "Created vtermrs server session: %s" session-id)
               session-id)
           (error "Failed to create vtermrs server session"))))
      ('tmux
       (let ((name (or session-name (vtermrs--tmux-session-name))))
         (if (vtermrs--tmux-create-session name)
             (progn
               (message "Created tmux session: %s" name)
               name)
           (error "Failed to create tmux session"))))
      ('zellij
       (let ((name (or session-name (vtermrs--zellij-session-name))))
         (if (vtermrs--zellij-create-session name)
             (progn
               (message "Created Zellij session: %s" name)
               name)
           (error "Failed to create Zellij session"))))
      (_ 
       (error "No session backend available")))))

(defun vtermrs-attach-session (session-id)
  "Attach to session SESSION-ID.
Uses the configured session backend."
  (interactive
   (list (completing-read "Session: "
                          (mapcar (lambda (s) (plist-get s :id))
                                  (vtermrs-list-all-sessions)))))
  (let ((backend (vtermrs--get-session-backend)))
    (pcase backend
      ('server (vtermrs--attach-to-session session-id))
      ('tmux (vtermrs--tmux-attach-session session-id))
      ('zellij (vtermrs--zellij-attach-session session-id))
      (_ (error "No session backend available")))))

(defun vtermrs-kill-session (session-id)
  "Kill session SESSION-ID.
Uses the configured session backend."
  (interactive
   (list (completing-read "Kill session: "
                          (mapcar (lambda (s) (plist-get s :id))
                                  (vtermrs-list-all-sessions)))))
  (when (yes-or-no-p (format "Kill session %s? " session-id))
    (let ((backend (vtermrs--get-session-backend)))
      (pcase backend
        ('server (vtermrs--session-server-kill-session session-id))
        ('tmux (vtermrs--tmux-kill-session session-id))
        ('zellij (vtermrs--zellij-kill-session session-id))
        (_ (error "No session backend available")))
      (message "Killed session: %s" session-id))))

;;; ============================================================
;;; High-level Session Commands
;;; ============================================================

(defun vtermrs-with-session (&optional session-name)
  "Start vtermrs with session management.
If SESSION-NAME is provided, attach to or create that session.
Otherwise, auto-detect and attach to existing session or create new one."
  (interactive)
  (let ((backend (vtermrs--get-session-backend)))
    (if (eq backend 'none)
        (progn
          (message "No session backend available, starting regular vtermrs")
          (vtermrs))
      (pcase backend
        ('server
         ;; Server mode: Create session on server, then connect with Server mode buffer
         (let* ((sessions (vtermrs-list-all-sessions))
                (session-id (or session-name
                               (and sessions
                                    (eq vtermrs-auto-reattach 'last)
                                    (plist-get (car sessions) :id))
                               (and sessions
                                    (eq vtermrs-auto-reattach 'ask)
                                    (let ((choice (completing-read "Session (empty for new): "
                                                                   (mapcar (lambda (s) (plist-get s :id))
                                                                          sessions)
                                                                   nil nil nil nil "")))
                                      (if (string-empty-p choice) nil choice)))
                               ;; Create new session on server
                               (vtermrs--server-create-session))))
           (when session-id
             (vtermrs--server-mode-create session-id))))
        (_
         ;; tmux/zellij: Use Direct mode terminal + attach
         (let* ((sessions (vtermrs-list-all-sessions))
                (session-id (or session-name
                               (and sessions
                                    (eq vtermrs-auto-reattach 'last)
                                    (plist-get (car sessions) :id))
                               (and sessions
                                    (eq vtermrs-auto-reattach 'ask)
                                    (completing-read "Session (empty for new): "
                                                    (mapcar (lambda (s) (plist-get s :id))
                                                           sessions)
                                                    nil nil nil nil ""))
                               (vtermrs-create-session))))
           (vtermrs)
           (vtermrs-attach-session session-id)))))))

(defun vtermrs-tmux ()
  "Start vtermrs with tmux session management."
  (interactive)
  (let ((vtermrs-session-backend 'tmux)
        (vtermrs-enable-session-management t))
    (vtermrs-with-session)))

(defun vtermrs-zellij ()
  "Start vtermrs with Zellij session management."
  (interactive)
  (let ((vtermrs-session-backend 'zellij)
        (vtermrs-enable-session-management t))
    (vtermrs-with-session)))

(defun vtermrs-session-server ()
  "Start vtermrs with vtermrs server session management."
  (interactive)
  (let ((vtermrs-session-backend 'server)
        (vtermrs-enable-session-management t))
    (vtermrs-with-session)))

(defun vtermrs-remote ()
  "Start vtermrs on a remote host via TRAMP.
If a vtermrs server is running on the remote host, connect to it.
Otherwise, fall back to Direct mode if `vtermrs-tramp-fallback-to-direct' is non-nil."
  (interactive)
  (unless (vtermrs--tramp-remote-p)
    (user-error "Not in a TRAMP remote directory"))
  (if (vtermrs--tramp-check-remote-server)
      ;; Remote server is running, connect via SSH tunnel
      (vtermrs--tramp-with-session)
    ;; No remote server
    (if vtermrs-tramp-fallback-to-direct
        (progn
          (message "Remote vtermrs server not running, using Direct mode")
          (vtermrs))
      (user-error "Remote vtermrs server not running on %s"
                  (vtermrs--tramp-get-host)))))

(defun vtermrs--tramp-with-session (&optional session-name)
  "Start vtermrs connected to remote server via SSH tunnel.
SESSION-NAME optionally specifies which session to attach to."
  (let ((local-port (vtermrs--tramp-start-tunnel)))
    (unless local-port
      (error "Failed to establish SSH tunnel to remote vtermrs server"))
    ;; List remote sessions
    (let* ((sessions (vtermrs--tramp-list-sessions))
           (session-id (or session-name
                          (and sessions
                               (eq vtermrs-auto-reattach 'last)
                               (plist-get (car sessions) :id))
                          (and sessions
                               (eq vtermrs-auto-reattach 'ask)
                               (let ((choice (completing-read "Remote session (empty for new): "
                                                              (mapcar (lambda (s) (plist-get s :id))
                                                                     sessions)
                                                              nil nil nil nil "")))
                                 (if (string-empty-p choice) nil choice)))
                          ;; Create new session on remote server
                          (vtermrs--tramp-create-session))))
      (when session-id
        (vtermrs--tramp-mode-create session-id)))))

(defun vtermrs--tramp-list-sessions ()
  "List sessions on remote vtermrs server."
  (condition-case err
      (let* ((response (vtermrs--tramp-server-send-message '((type . "List"))))
             (sessions (cdr (assoc 'sessions response))))
        (mapcar (lambda (session)
                  (list :id (cdr (assoc 'id session))
                        :shell (cdr (assoc 'shell session))
                        :cwd (cdr (assoc 'cwd session))
                        :title (cdr (assoc 'title session))
                        :alive (eq (cdr (assoc 'alive session)) t)))
                sessions))
    (error
     (message "vtermrs: Failed to list remote sessions: %s" (error-message-string err))
     nil)))

(defun vtermrs--tramp-create-session ()
  "Create a new session on remote vtermrs server."
  (let* ((shell (or vtermrs-shell "/bin/sh"))
         (cwd (or (file-remote-p default-directory 'localname)
                  (expand-file-name "~")))
         (rows (max 24 (window-body-height)))
         (cols (max 80 (window-body-width))))
    (condition-case err
        (let ((response (vtermrs--tramp-server-send-message
                         `((type . "Create")
                           (shell . ,shell)
                           (args . [])
                           (cwd . ,cwd)
                           (env . ,(make-hash-table))
                           (rows . ,rows)
                           (cols . ,cols)))))
          (if (equal (cdr (assoc 'type response)) "Created")
              (cdr (assoc 'session_id response))
            (error "Server returned error: %s" (cdr (assoc 'message response)))))
      (error
       (message "vtermrs: Failed to create remote session: %s" (error-message-string err))
       nil))))

(defun vtermrs--tramp-mode-create (session-id)
  "Create a TRAMP Server mode terminal buffer connected to remote SESSION-ID."
  (let* ((host (vtermrs--tramp-get-host))
         (buf-name (format "*vtermrs-remote:%s@%s*" session-id host))
         (buf (get-buffer-create buf-name)))
    (with-current-buffer buf
      (vtermrs-mode)
      (setq vtermrs--server-mode t)
      (setq vtermrs--session-id session-id)
      (setq vtermrs--term nil)
      ;; Store tunnel info
      (setq vtermrs--tramp-tunnel-port vtermrs--tramp-tunnel-port)
      (setq vtermrs--tramp-tunnel-process vtermrs--tramp-tunnel-process)
      ;; Connect to remote server via tunnel
      (vtermrs--tramp-connect session-id))
    (switch-to-buffer buf)
    buf))

(defun vtermrs--tramp-connect (session-id)
  "Connect to remote vtermrs server for SESSION-ID via SSH tunnel."
  (unless vtermrs--tramp-tunnel-port
    (error "SSH tunnel not established"))
  (let ((proc (make-network-process
               :name (format "vtermrs-tramp-%s" session-id)
               :buffer (current-buffer)
               :host "127.0.0.1"
               :service vtermrs--tramp-tunnel-port
               :family 'ipv4
               :coding 'utf-8-unix
               :filter #'vtermrs--server-filter
               :sentinel #'vtermrs--tramp-sentinel)))
    (setq vtermrs--server-process proc)
    (process-send-string proc
                         (concat (json-encode `((type . "Attach")
                                                (session_id . ,session-id)
                                                (force . :json-false)))
                                 "\n"))))

(defun vtermrs--tramp-sentinel (proc event)
  "Sentinel for TRAMP server connection.
PROC is the network process, EVENT describes what happened."
  (when-let ((buf (process-buffer proc)))
    (when (buffer-live-p buf)
      (with-current-buffer buf
        (message "vtermrs: Remote server connection %s" (string-trim event))
        (setq vtermrs--server-process nil)
        ;; Clean up SSH tunnel
        (vtermrs--tramp-stop-tunnel)))))



;;; ============================================================
;;; Server Mode Implementation
;;; ============================================================

(defun vtermrs--server-mode-create (session-id)
  "Create a Server mode terminal buffer connected to SESSION-ID.
In Server mode, VT parsing happens on the server, so we don't need
a local Rust term handle. The buffer receives pre-rendered Frame data."
  (let* ((buf-name (format "*vtermrs-server:%s*" session-id))
         (buf (get-buffer-create buf-name)))
    (with-current-buffer buf
      (vtermrs-mode)
      (setq vtermrs--server-mode t)
      (setq vtermrs--session-id session-id)
      ;; Server mode doesn't need a local term handle - VT parsing is on server
      (setq vtermrs--term nil)
      (vtermrs--server-connect session-id))
    (switch-to-buffer buf)
    buf))

(defun vtermrs--server-connect (session-id)
  "Connect to vtermrs server for SESSION-ID and start receiving frames."
  (let ((socket-path (vtermrs--session-socket-path)))
    (unless (file-exists-p socket-path)
      (error "vtermrs server not running"))
    (let ((proc (make-network-process
                 :name (format "vtermrs-server-%s" session-id)
                 :buffer (current-buffer)
                 :family 'local
                 :service socket-path
                 :coding 'utf-8-unix
                 :filter #'vtermrs--server-filter
                 :sentinel #'vtermrs--server-sentinel)))
      (setq vtermrs--server-process proc)
      (process-send-string proc
                           (concat (json-encode `((type . "Attach")
                                                  (session_id . ,session-id)
                                                  (force . :json-false)))
                                   "\n")))))

(defvar-local vtermrs--server-filter-buffer ""
  "Buffer for partial messages from server socket.")

(defun vtermrs--server-filter (proc output)
  "Process filter for server connection.
PROC is the network process, OUTPUT is the received data.
Handles partial messages by buffering incomplete lines across calls."
  (when-let ((buf (process-buffer proc)))
    (when (buffer-live-p buf)
      (with-current-buffer buf
        (setq vtermrs--server-filter-buffer
              (concat vtermrs--server-filter-buffer output))
        (let ((remaining vtermrs--server-filter-buffer))
          (while (let ((newline-pos (cl-position ?\n remaining)))
                   (when newline-pos
                     (let ((line (substring remaining 0 newline-pos)))
                       (setq remaining (substring remaining (1+ newline-pos)))
                       (when (> (length line) 0)
                         (condition-case err
                             (let ((msg (json-read-from-string line)))
                               (vtermrs--server-handle-message msg))
                           (error
                            (message "vtermrs: Failed to parse server message: %s"
                                     (error-message-string err)))))
                       t)))
            ;; loop body is empty, condition does the work
            )
          (setq vtermrs--server-filter-buffer remaining))))))

(defun vtermrs--server-handle-message (msg)
  "Handle a message MSG from the vtermrs server."
  (let ((type (cdr (assoc 'type msg))))
    (pcase type
      ("Attached"
       (message "vtermrs: Attached to session %s" (cdr (assoc 'session_id msg))))
      ("Output"
       (let ((data (cdr (assoc 'data msg))))
         (when (and vtermrs--term data)
           (let ((bytes (apply #'unibyte-string (append data nil))))
             (vtermrs--write-input vtermrs--term bytes)
             (let ((inhibit-read-only t))
               (vtermrs--update vtermrs--term nil))))))
      ("Frame"
       (vtermrs--server-render-frame (cdr (assoc 'frame msg))
                                     (cdr (assoc 'events msg))))
      ("SessionExit"
       (message "vtermrs: Session exited")
       (when vtermrs--server-process
         (delete-process vtermrs--server-process)
         (setq vtermrs--server-process nil)))
      ("Error"
       (message "vtermrs: Server error [%s]: %s"
                (cdr (assoc 'code msg))
                (cdr (assoc 'message msg))))
      (_
       nil))))

(defun vtermrs--server-color-to-face-spec (color type)
  "Convert server COLOR to Emacs face spec.
TYPE is either :foreground or :background.
Handles both old format (type/Rgb/Indexed) and new compact format (t/R/I)."
  (let ((color-type (or (cdr (assoc 't color)) (cdr (assoc 'type color)))))
    (pcase color-type
      ((or "Rgb" "R")
       (let ((r (cdr (assoc 'r color)))
             (g (cdr (assoc 'g color)))
             (b (cdr (assoc 'b color))))
         (list type (format "#%02x%02x%02x" r g b))))
      ((or "Indexed" "I")
       (let ((index (or (cdr (assoc 'i color)) (cdr (assoc 'index color)))))
         (list type (vtermrs--indexed-color-to-hex index))))
      (_ nil))))

(defun vtermrs--indexed-color-to-hex (index)
  "Convert terminal color INDEX to hex color string."
  (cond
   ;; Standard 16 colors
   ((< index 8)
    (nth index '("#000000" "#cd0000" "#00cd00" "#cdcd00"
                 "#0000ee" "#cd00cd" "#00cdcd" "#e5e5e5")))
   ((< index 16)
    (nth (- index 8) '("#7f7f7f" "#ff0000" "#00ff00" "#ffff00"
                       "#5c5cff" "#ff00ff" "#00ffff" "#ffffff")))
   ;; 216 color cube (16-231)
   ((< index 232)
    (let* ((n (- index 16))
           (b (% n 6))
           (g (% (/ n 6) 6))
           (r (/ n 36)))
      (format "#%02x%02x%02x"
              (if (= r 0) 0 (+ 55 (* r 40)))
              (if (= g 0) 0 (+ 55 (* g 40)))
              (if (= b 0) 0 (+ 55 (* b 40))))))
   ;; Grayscale (232-255)
   (t
    (let ((gray (+ 8 (* (- index 232) 10))))
      (format "#%02x%02x%02x" gray gray gray)))))

(defun vtermrs--server-cell-to-face (cell)
  "Convert server CELL to Emacs face properties.
Handles both old format (fg/bg/attrs) and new compact format (f/b/a)."
  (let ((fg (or (cdr (assoc 'f cell)) (cdr (assoc 'fg cell))))
        (bg (or (cdr (assoc 'b cell)) (cdr (assoc 'bg cell))))
        (attrs (or (cdr (assoc 'a cell)) (cdr (assoc 'attrs cell))))
        (face-props nil))
    (when-let ((fg-spec (vtermrs--server-color-to-face-spec fg :foreground)))
      (push fg-spec face-props))
    (when-let ((bg-spec (vtermrs--server-color-to-face-spec bg :background)))
      (push bg-spec face-props))
    (when (eq (or (cdr (assoc 'B attrs)) (cdr (assoc 'bold attrs))) t)
      (push '(:weight bold) face-props))
    (when (eq (or (cdr (assoc 'I attrs)) (cdr (assoc 'italic attrs))) t)
      (push '(:slant italic) face-props))
    (when (eq (or (cdr (assoc 'U attrs)) (cdr (assoc 'underline attrs))) t)
      (push '(:underline t) face-props))
    (when (eq (or (cdr (assoc 'S attrs)) (cdr (assoc 'strikethrough attrs))) t)
      (push '(:strike-through t) face-props))
    (when (eq (or (cdr (assoc 'R attrs)) (cdr (assoc 'reverse attrs))) t)
      (let ((new-props nil))
        (dolist (prop face-props)
          (cond
           ((eq (car prop) :foreground)
            (push (cons :background (cdr prop)) new-props))
           ((eq (car prop) :background)
            (push (cons :foreground (cdr prop)) new-props))
           (t (push prop new-props))))
        (setq face-props new-props)))
    (apply #'append face-props)))

(defun vtermrs--server-render-row (row-cells)
  "Render ROW-CELLS to a propertized string.
Handles both old format (char) and new compact format (c).
ROW-CELLS can be a vector (from JSON) or a list."
  (let ((result "")
        (current-text "")
        (current-face nil)
        (row-cells (if (vectorp row-cells) (append row-cells nil) row-cells)))
    (dolist (cell row-cells)
      (let ((char (or (cdr (assoc 'c cell)) (cdr (assoc 'char cell))))
            (face (vtermrs--server-cell-to-face cell)))
        (when (and current-text (not (equal face current-face)))
          (when (> (length current-text) 0)
            (setq result (concat result
                                 (if current-face
                                     (propertize current-text 'face current-face)
                                   current-text))))
          (setq current-text "")
          (setq current-face face))
        (setq current-text (concat current-text (or char " ")))
        (setq current-face face)))
    (when (> (length current-text) 0)
      (setq result (concat result
                           (if current-face
                               (propertize current-text 'face current-face)
                             current-text))))
    result))

(defvar-local vtermrs--server-row-cache nil
  "Cache of rendered rows for diff-based updates.")

(defun vtermrs--server-render-frame (frame events)
  "Render FRAME data and process EVENTS from server.
Supports diff-based updates: only changed rows are sent."
  (when frame
    (let ((rows (or (cdr (assoc 'r frame)) (cdr (assoc 'rows frame))))
          (cursor-row (or (cdr (assoc 'cr frame)) (cdr (assoc 'cursor_row frame))))
          (cursor-col (or (cdr (assoc 'cc frame)) (cdr (assoc 'cursor_col frame))))
          (cursor-visible (or (cdr (assoc 'cv frame)) (cdr (assoc 'cursor_visible frame))))
          (title (or (cdr (assoc 't frame)) (cdr (assoc 'title frame))))
          (num-rows (or (cdr (assoc 'nr frame)) (cdr (assoc 'num_rows frame))))
          (num-cols (or (cdr (assoc 'nc frame)) (cdr (assoc 'num_cols frame))))
          (is-full-frame (cdr (assoc 'full frame)))
          (inhibit-read-only t))
      (when title
        (rename-buffer (format "*vtermrs:%s*" title) t))
      (when rows
        (unless vtermrs--server-row-cache
          (setq vtermrs--server-row-cache (make-hash-table :test 'eql)))
        (if (or is-full-frame
                (and (vectorp rows) (> (length rows) 0)
                     (not (cdr (assoc 'i (aref rows 0))))))
            (progn
              (clrhash vtermrs--server-row-cache)
              (erase-buffer)
              (let ((row-idx 0)
                    (total-rows (length rows)))
                (dotimes (i total-rows)
                  (let* ((row-data (if (vectorp rows) (aref rows i) (nth i rows)))
                         (cells (or (cdr (assoc 'c row-data)) row-data))
                         (rendered (vtermrs--server-render-row cells)))
                    (puthash i rendered vtermrs--server-row-cache)
                    (insert rendered)
                    (when (< i (1- total-rows))
                      (insert "\n"))))))
          (let ((total-rows (or num-rows 24)))
            (when (= (hash-table-count vtermrs--server-row-cache) 0)
              (erase-buffer)
              (dotimes (i total-rows)
                (puthash i (make-string (or num-cols 80) ?\s) vtermrs--server-row-cache)
                (insert (make-string (or num-cols 80) ?\s))
                (when (< i (1- total-rows))
                  (insert "\n"))))
            (let ((rows-list (if (vectorp rows) (append rows nil) rows)))
              (dolist (row-data rows-list)
                (let* ((row-idx (cdr (assoc 'i row-data)))
                       (cells (cdr (assoc 'c row-data)))
                       (rendered (vtermrs--server-render-row cells)))
                  (when row-idx
                    (puthash row-idx rendered vtermrs--server-row-cache)
                    (save-excursion
                      (goto-char (point-min))
                      (forward-line row-idx)
                      (let ((line-start (point))
                            (line-end (line-end-position)))
                        (delete-region line-start line-end)
                        (insert rendered)))))))))
        (when (and cursor-row cursor-col cursor-visible)
          (goto-char (point-min))
          (forward-line cursor-row)
          (move-to-column cursor-col)))))
  (when events
    (let ((events-list (if (vectorp events) (append events nil) events)))
      (dolist (event events-list)
        (let ((event-type (cdr (assoc 'event_type event))))
        (pcase event-type
          ("Bell" (ding))
          ("TitleChanged"
           (let ((new-title (cdr (assoc 'title event))))
             (when new-title
               (rename-buffer (format "*vtermrs:%s*" new-title) t))))
          ("DirectoryChanged"
           (let ((path (cdr (assoc 'path event))))
             (when path
               (setq default-directory path))))
          ("ClipboardSet"
           (let ((data (cdr (assoc 'data event))))
             (when data
               (kill-new data))))))))))

(defun vtermrs--server-sentinel (proc event)
  "Sentinel for server connection.
PROC is the network process, EVENT describes what happened."
  (when-let ((buf (process-buffer proc)))
    (when (buffer-live-p buf)
      (with-current-buffer buf
        (message "vtermrs: Server connection %s" (string-trim event))
        (setq vtermrs--server-process nil)))))

(defun vtermrs--server-send-input (data)
  "Send input DATA to the server.
DATA can be a string or a list of bytes."
  (when (and vtermrs--server-process vtermrs--session-id)
    (let ((bytes (if (stringp data)
                     ;; Convert string to list of byte values
                     (mapcar #'identity (encode-coding-string data 'utf-8))
                   ;; Already a list
                   data)))
      (process-send-string
       vtermrs--server-process
       (concat (json-encode `((type . "Input")
                              (session_id . ,vtermrs--session-id)
                              (data . ,(vconcat bytes))))
               "\n")))))

(defun vtermrs--server-send-resize (rows cols)
  "Send resize request to server with ROWS and COLS."
  (when (and vtermrs--server-process vtermrs--session-id)
    (process-send-string
     vtermrs--server-process
     (concat (json-encode `((type . "Resize")
                            (session_id . ,vtermrs--session-id)
                            (rows . ,rows)
                            (cols . ,cols)))
             "\n"))))

;;; ============================================================
;;; Session List UI
;;; ============================================================

(defun vtermrs-list-sessions ()
  "Show available sessions in a buffer."
  (interactive)
  (if (not vtermrs-enable-session-management)
      (user-error "Session management not enabled. Set `vtermrs-enable-session-management' to t")
    
    (let ((sessions (vtermrs--session-server-list-sessions)))
      (if (null sessions)
          (message "No sessions available")
        
        (with-current-buffer (get-buffer-create "*vtermrs-sessions*")
          (vtermrs-session-list-mode)
          (setq tabulated-list-entries
                (mapcar #'vtermrs--session-to-entry sessions))
          (tabulated-list-print t)
          (switch-to-buffer (current-buffer)))))))

(defun vtermrs--session-to-entry (session)
  "Convert SESSION plist to tabulated-list entry."
  (list (plist-get session :id)
        (vector
         (plist-get session :id)
         (or (plist-get session :shell) "")
         (or (plist-get session :cwd) "")
         (or (plist-get session :title) "")
         (if (plist-get session :alive) "alive" "dead")
         (number-to-string (or (plist-get session :attached-clients) 0)))))

(defun vtermrs-session-attach ()
  "Attach to session at point."
  (interactive)
  (let ((session-id (tabulated-list-get-id)))
    (when session-id
      (vtermrs--attach-to-session session-id))))

(defun vtermrs-session-kill ()
  "Kill session at point."
  (interactive)
  (let ((session-id (tabulated-list-get-id)))
    (when (and session-id
               (yes-or-no-p (format "Kill session %s? " session-id)))
      (vtermrs--server-kill-session session-id)
      (vtermrs-list-sessions))))

(define-derived-mode vtermrs-session-list-mode tabulated-list-mode "VTermRS Sessions"
  "Major mode for listing vtermrs sessions."
  (setq tabulated-list-format
        [("ID" 10 t)
         ("Shell" 15 t)
         ("Directory" 30 t)
         ("Title" 30 t)
         ("Status" 10 t)
         ("Clients" 8 t)])
  (setq tabulated-list-padding 2)
  (setq tabulated-list-sort-key (cons "ID" nil))
  (tabulated-list-init-header)
  
  ;; Keybindings
  (define-key vtermrs-session-list-mode-map (kbd "RET") #'vtermrs-session-attach)
  (define-key vtermrs-session-list-mode-map (kbd "d") #'vtermrs-session-kill)
  (define-key vtermrs-session-list-mode-map (kbd "n") #'vtermrs)
  (define-key vtermrs-session-list-mode-map (kbd "g") #'vtermrs-list-sessions))

;;; ============================================================
;;; Terminal Creation
;;; ============================================================

(defun vtermrs--cleanup ()
  "Clean up vtermrs resources."
  (vtermrs--cancel-render-timer)
  (vtermrs--teardown-virtual-scrollback)
  (vtermrs--cleanup-temp-images)
  
  (cond
   ;; Session management mode
   ((and vtermrs-enable-session-management vtermrs--session-id)
    (if (vtermrs--process-running-p)
        ;; Running command: detach to keep session alive
        (vtermrs--detach-session vtermrs--session-id)
      ;; Idle prompt: kill the session (clean up)
      (vtermrs--session-server-kill-session vtermrs--session-id))
    (when (and vtermrs--pipe-process (process-live-p vtermrs--pipe-process))
      (delete-process vtermrs--pipe-process))
    (when (and vtermrs--server-process (process-live-p vtermrs--server-process))
      (delete-process vtermrs--server-process)))

   ;; Direct mode: kill processes
   (t
    (when (and vtermrs--pipe-process (process-live-p vtermrs--pipe-process))
      (delete-process vtermrs--pipe-process))
    (when (and vtermrs--process (process-live-p vtermrs--process))
      (delete-process vtermrs--process)))))

(defun vtermrs--cleanup-temp-images ()
  "Clean up temporary image files stored in vtermrs--kitty-images."
  (when (hash-table-p vtermrs--kitty-images)
    (maphash
     (lambda (_id stored)
       (when (and (stringp stored)
                  (file-exists-p stored)
                  (string-prefix-p (temporary-file-directory) stored))
         (ignore-errors (delete-file stored))))
     vtermrs--kitty-images)
    (clrhash vtermrs--kitty-images)))

(defun vtermrs--sentinel (process event)
  "Sentinel for vtermrs shell process."
  (let ((buf (process-buffer process)))
    (when (buffer-live-p buf)
      (with-current-buffer buf
        (let ((inhibit-read-only t))
          (goto-char (point-max))
          (insert (format "\n\nProcess %s\n" event)))))))

;;;###autoload
(defun vtermrs (&optional arg)
  "Create a new vtermrs terminal buffer.
With prefix ARG, prompt for shell command.

This function uses DWIM (Do What I Mean) logic:
1. If in a TRAMP remote directory and remote vtermrs server is running,
   connect to the remote server via SSH tunnel.
2. If local vtermrs server is running, use Server mode.
3. Otherwise, fall back to Direct mode (local PTY + Rust module).

To force a specific mode, use:
- `vtermrs-direct' for Direct mode only
- `vtermrs-session-server' for Server mode only
- `vtermrs-remote' for remote server only"
  (interactive "P")
  (cond
   ;; Case 1: TRAMP remote directory
   ((vtermrs--tramp-remote-p)
    (if (vtermrs--tramp-check-remote-server)
        ;; Remote server available - use it
        (vtermrs--tramp-with-session)
      ;; No remote server - fall back to Direct mode
      (if vtermrs-tramp-fallback-to-direct
          (progn
            (message "vtermrs: Remote server not running, using Direct mode")
            (vtermrs-direct arg))
        (user-error "Remote vtermrs server not running on %s (set vtermrs-tramp-fallback-to-direct to t to use Direct mode)"
                    (vtermrs--tramp-get-host)))))
   ;; Case 2: Local vtermrs server running
   ((vtermrs--session-server-running-p)
    (vtermrs--dwim-server-mode))
   ;; Case 3: Direct mode (default)
   (t
    (vtermrs-direct arg))))

(defun vtermrs--dwim-server-mode ()
  "Start vtermrs in Server mode with DWIM session selection.
Reattaches to existing session or creates new one based on `vtermrs-auto-reattach'."
  (let* ((sessions (vtermrs--session-server-list-sessions))
         (session-id (cond
                      ;; Reattach to last session
                      ((and sessions (eq vtermrs-auto-reattach 'last))
                       (plist-get (car sessions) :id))
                      ;; Ask user
                      ((and sessions (eq vtermrs-auto-reattach 'ask))
                       (let ((choice (completing-read "Session (empty for new): "
                                                      (mapcar (lambda (s) (plist-get s :id))
                                                             sessions)
                                                      nil nil nil nil "")))
                         (if (string-empty-p choice) nil choice)))
                      ;; Always create new
                      (t nil))))
    ;; Create new session if needed
    (unless session-id
      (setq session-id (vtermrs--server-create-session)))
    (when session-id
      (vtermrs--server-mode-create session-id))))

(defun vtermrs-direct (&optional arg)
  "Create a new vtermrs terminal in Direct mode (local PTY).
With prefix ARG, prompt for shell command.
This bypasses server detection and always uses the Rust module directly."
  (interactive "P")
  (let* ((shell (if arg
                    (read-string "Shell: " vtermrs-shell)
                  vtermrs-shell))
         (buf-name (format vtermrs-buffer-name-format
                           (cl-incf vtermrs--buffer-counter)))
         (buf (get-buffer-create buf-name)))
    (with-current-buffer buf
      (vtermrs-mode))
    (switch-to-buffer buf)
    (let* ((width (window-body-width))
           (height (window-body-height))
           ;; stty options: sane sets reasonable defaults including onlcr
           ;; (translate LF to CR-LF on output), which is essential for
           ;; proper newline handling in the terminal.
           ;; iutf8 is for UTF-8 input handling (not available on BSD).
           (stty-iutf8 (if (eq system-type 'berkeley-unix) "" "iutf8"))
           (shell-command (format "stty -nl sane %s erase ^? rows %d columns %d >/dev/null && exec %s"
                                  stty-iutf8 height width shell)))
      (message "vtermrs: Creating terminal %dx%d (Direct mode)" width height)
      (let ((term (vtermrs--new height width vtermrs-max-scrollback nil nil nil nil nil)))
        (setq vtermrs--term term)
        ;; Set up async channel for Emacs 28+ (before starting shell process)
        (when (vtermrs--setup-async-channel)
          (message "vtermrs: Using async channel for event notification"))
        (let* ((backend (vtermrs--effective-backend))
               (term-program (pcase backend
                               ('ghostty "ghostty")
                               ('wezterm "WezTerm")
                               ('alacritty "Alacritty")
                               (_ "vtermrs")))
               (process-environment
                (append (list (format "TERM=%s" vtermrs-term-name)
                              (format "TERM_PROGRAM=%s" term-program))
                        process-environment))
               (proc (make-process
                      :name "vtermrs"
                      :buffer buf
                      :command (list "/bin/sh" "-c" shell-command)
                      :filter #'vtermrs--filter
                      :sentinel #'vtermrs--sentinel
                      :connection-type 'pty)))
          (setq vtermrs--process proc)
          (set-process-query-on-exit-flag proc nil)
          (set-process-window-size proc height width))))
    buf))

(defun vtermrs--resize-to-window ()
  "Resize terminal to current window size."
  (when vtermrs--term
    (let ((height (max (window-body-height) 1))
          (width (max (window-body-width) 1)))
      ;; Update tracked size to prevent vtermrs--check-size-change
      ;; from triggering a redundant second resize in the next filter call.
      (setq vtermrs--last-width width vtermrs--last-height height)
      (if (bound-and-true-p vtermrs--server-mode)
          (progn
            (vtermrs--set-size vtermrs--term height width)
            (vtermrs--server-send-resize height width))
        (when (and vtermrs--process (process-live-p vtermrs--process))
          ;; Resize backend FIRST so resize_pending is set before
          ;; SIGWINCH response arrives in the next filter call.
          (vtermrs--set-size vtermrs--term height width)
          (set-process-window-size vtermrs--process height width)
          ;; Don't force full redraw (erase-buffer) on resize.
          ;; Let the normal render cycle handle it via char-diff
          ;; to avoid scrollback duplication from repeated full resyncs.
          (vtermrs--schedule-render))))))

(defun vtermrs--refresh-kitty-overlays ()
  "Recreate kitty image display properties with current window dimensions.
After resize, cached image objects may have stale :max-width/:max-height.
Recreate them with current window body dimensions."
  (let ((max-w (window-body-width nil t))
        (max-h (window-body-height nil t)))
    (dolist (ov (overlays-in (point-min) (point-max)))
      (when (overlay-get ov 'vtermrs-kitty-image)
        (let ((img (overlay-get ov 'display)))
          (when (and img (consp img) (eq (car img) 'image))
            (let* ((file (plist-get (cdr img) :file))
                   (data (plist-get (cdr img) :data))
                   (new-img (cond
                             (file (create-image file nil nil
                                                 :max-width max-w
                                                 :max-height max-h
                                                 :scale 1.0))
                             (data (create-image data nil t
                                                 :max-width max-w
                                                 :max-height max-h
                                                 :scale 1.0)))))
              (when new-img
                (overlay-put ov 'display new-img)))))))))

(defvar-local vtermrs--resize-timer nil
  "Timer for debounced resize handling.")

(defun vtermrs--window-size-change (frame)
  "Resize backend immediately on window size change."
  (dolist (win (window-list frame))
    (with-selected-window win
      (let ((buf (window-buffer win)))
        (when (buffer-live-p buf)
          (with-current-buffer buf
            (when (and (derived-mode-p 'vtermrs-mode) vtermrs--term)
              ;; Guard against same-size resizes to prevent infinite render
              ;; loops when image overlays trigger spurious callbacks.
              (let ((w (window-body-width))
                    (h (window-body-height)))
                (when (or (/= w vtermrs--last-width) (/= h vtermrs--last-height))
                  (vtermrs--resize-to-window)
                  (when vtermrs--resize-timer
                    (cancel-timer vtermrs--resize-timer))
                  (let ((b buf))
                    (setq vtermrs--resize-timer
                          (run-at-time 0.3 nil
                            (lambda ()
                              (when (buffer-live-p b)
                                (with-current-buffer b
                                  (setq vtermrs--resize-timer nil)
                                  (vtermrs--refresh-kitty-overlays))))))))))))))))


(unless (memq 'vtermrs--window-size-change window-size-change-functions)
  (push 'vtermrs--window-size-change window-size-change-functions))

;;; ============================================================
;;; Public API
;;; ============================================================

(defun vtermrs-set-render-method (method)
  "Set rendering method to METHOD.
METHOD should be one of: `normal', `row-diff', `char-diff'."
  (interactive
   (list (intern (completing-read "Render method: "
                                  '("normal" "row-diff" "char-diff")
                                  nil t))))
  (setq vtermrs-render-method method)
  (message "vtermrs render method set to: %s" method))

(defun vtermrs-set-frame-rate (fps)
  "Set frame rate to FPS."
  (interactive "nFrame rate (0 to disable): ")
  (setq vtermrs-frame-rate fps)
  (message "vtermrs frame rate set to: %d" fps))

(defun vtermrs-version ()
  "Return vtermrs version string."
  (interactive)
  (message "vtermrs 0.1.0 (Rust-based terminal emulator)"))

;;; ============================================================
;;; Event Handlers (OSC/CSI intercepted events)
;;; ============================================================

(defvar vtermrs-enable-osc52-clipboard t
  "When non-nil, allow terminal applications to access the clipboard via OSC 52.")

(defvar vtermrs-osc52-clipboard-selection 'clipboard
  "Which selection to use for OSC 52 clipboard operations.
Can be `clipboard', `primary', or `both'.")

(defvar vtermrs-hyperlink-handler #'browse-url
  "Function to call when a hyperlink is activated.
The function receives the URL as its argument.")

(defvar-local vtermrs--current-hyperlink nil
  "Current hyperlink being rendered (id . uri).")

(defvar-local vtermrs--hyperlink-overlays nil
  "List of hyperlink overlays in the buffer.")

(defun vtermrs--handle-events (events)
  "Handle EVENTS returned from `vtermrs--poll-events'."
  (when (and events (listp events))
    (dolist (event events)
      (when (listp event)
        (pcase (car event)
          ('clipboard-set
           (vtermrs--handle-clipboard-set (nth 1 event) (nth 2 event)))
          ('clipboard-query
           (vtermrs--handle-clipboard-query (nth 1 event)))
          ('hyperlink-start
           (vtermrs--handle-hyperlink-start (nth 1 event) (nth 2 event)))
          ('hyperlink-end
           (vtermrs--handle-hyperlink-end))
          ('mouse-mode-changed
           (vtermrs--handle-mouse-mode-changed (nth 1 event) (nth 2 event)))
          ('notification
           (vtermrs--handle-notification (nth 1 event) (nth 2 event)))
          ('directory-changed
           (vtermrs--handle-directory-changed (nth 1 event)))
          ('title-changed
           (vtermrs--handle-title-changed (nth 1 event)))
          ('badge-changed
           (vtermrs--handle-badge-changed (nth 1 event)))
          ('user-var-changed
           (vtermrs--handle-user-var-changed (nth 1 event) (nth 2 event)))
          ('attention-request
           (vtermrs--handle-attention-request (nth 1 event)))
          ('inline-image
           (vtermrs--handle-inline-image (nth 1 event) (nth 2 event) (nth 3 event)
                                         (nth 4 event) (nth 5 event) (nth 6 event)))
          ('file-transfer
           (vtermrs--handle-file-transfer (nth 1 event) (nth 2 event)
                                          (nth 3 event) (nth 4 event)))
          ('audio-data
           (vtermrs--handle-audio-data (nth 1 event) (nth 2 event) (nth 3 event)))
          ('kitty-image
           (vtermrs--handle-kitty-image (nth 1 event) (nth 2 event) (nth 3 event)
                                        (nth 4 event) (nth 5 event) (nth 6 event)
                                        (nth 7 event) (nth 8 event)
                                        (nth 9 event) (nth 10 event)))
          ('icon-name-changed
           (vtermrs--handle-icon-name-changed (nth 1 event)))
          ('window-title-changed
           (vtermrs--handle-window-title-changed (nth 1 event)))
          ('color-changed
           (vtermrs--handle-color-changed (nth 1 event) (nth 2 event) (nth 3 event)))
          ('color-query
           (vtermrs--handle-color-query (nth 1 event) (nth 2 event)))
          ('cursor-shape-changed
           (vtermrs--handle-cursor-shape-changed (nth 1 event)))
          ('shell-integration
           (vtermrs--handle-shell-integration (nth 1 event) (nth 2 event)))
          ('context-start
           (vtermrs--handle-context-start (nth 1 event) (nth 2 event) (nth 3 event)
                                          (nth 4 event) (nth 5 event) (nth 6 event)))
          ('context-end
           (vtermrs--handle-context-end (nth 1 event) (nth 2 event) (nth 3 event)))
          ('move-screen-to-scrollback
           (vtermrs--handle-move-screen-to-scrollback))
          ('unscroll
           (vtermrs--handle-unscroll (nth 1 event)))
          ('cursor-visibility-changed
           (vtermrs--handle-cursor-visibility-changed (nth 1 event)))
          ('reverse-video-changed
           (vtermrs--handle-reverse-video-changed (nth 1 event)))
          ('sixel-image
           (vtermrs--handle-sixel-image (nth 1 event) (nth 2 event) (nth 3 event)))
          ('emacs-shell-command
           (vtermrs--handle-emacs-shell-command (nth 1 event) (nth 2 event)))
          ('color-stack-push
           (vtermrs--handle-color-stack-push (nth 1 event)))
          ('color-stack-pop
           (vtermrs--handle-color-stack-pop (nth 1 event)))
          ('termprop
           (vtermrs--handle-termprop (nth 1 event) (nth 2 event)))
          ('font-size-changed
           (vtermrs--handle-font-size-changed (nth 1 event)))
          ('window-size-query
           (vtermrs--handle-window-size-query)))))))

(defun vtermrs--handle-move-screen-to-scrollback ()
  "Handle CSI 22 J - move current screen content to scrollback.
This clears the screen and moves its content to scrollback history."
  (when vtermrs--term
    (let ((inhibit-read-only t))
      (save-excursion
        (goto-char (point-min))
        (let ((screen-content (buffer-substring-no-properties
                               (point-min) (point-max))))
          (erase-buffer)
          (vtermrs--invalidate))))))

(defun vtermrs--handle-unscroll (lines)
  "Handle CSI n +T - restore LINES from scrollback to screen.
This is the reverse of move-screen-to-scrollback."
  (when (and vtermrs--term (> lines 0))
    (vtermrs--invalidate)))

(defun vtermrs--handle-cursor-visibility-changed (visible)
  "Handle cursor visibility change to VISIBLE (t or nil)."
  (if visible
      (internal-show-cursor (selected-window) t)
    (internal-show-cursor (selected-window) nil)))

(defun vtermrs--handle-reverse-video-changed (active)
  "Handle reverse video mode change to ACTIVE (t or nil)."
  (if active
      (buffer-face-set '(:inverse-video t))
    (buffer-face-set nil)))

(defvar vtermrs-enable-shell-eval nil
  "When non-nil, allow terminal programs to execute Emacs commands.
This enables `find-file', `eval', and other commands sent via OSC 7770.
WARNING: enabling this allows any program in the terminal to execute
arbitrary Elisp code.  Only enable if you trust the terminal contents.")

(defun vtermrs--handle-emacs-shell-command (command args)
  "Handle emacs shell COMMAND with ARGS.
This allows shell scripts to invoke Emacs functions via OSC 7770.
Requires `vtermrs-enable-shell-eval' to be non-nil for security."
  (if (not vtermrs-enable-shell-eval)
      (message "vtermrs: shell command '%s' blocked (set vtermrs-enable-shell-eval to enable)" command)
    (pcase command
      ("find-file" (when (car args) (find-file (car args))))
      ("message" (message "%s" (or (car args) "")))
      ("eval" (when (car args) (eval (read (car args)))))
      (_ (message "vtermrs: unknown shell command: %s" command)))))

(defvar-local vtermrs--color-stack-cookies nil
  "Stack of face-remap cookies from color-stack-push.
Each entry is a list of cookies for one push level.")

(defun vtermrs--handle-color-stack-push (colors)
  "Handle color stack push with COLORS alist."
  (let (cookies)
    (dolist (entry colors)
      (when (consp entry)
        (let ((target (car entry))
              (color (cdr entry)))
          (when (and color (not (string-empty-p color)))
            (pcase target
              ('foreground
               (push (face-remap-add-relative 'default :foreground color) cookies))
              ('background
               (push (face-remap-add-relative 'default :background color) cookies))
              ('cursor (setq vtermrs--cursor-color color)))))))
    (push cookies vtermrs--color-stack-cookies)))

(defun vtermrs--handle-color-stack-pop (count)
  "Handle color stack pop by COUNT levels."
  (dotimes (_ (or count 1))
    (when vtermrs--color-stack-cookies
      (let ((cookies (pop vtermrs--color-stack-cookies)))
        (dolist (cookie cookies)
          (face-remap-remove-relative cookie))))))

(defun vtermrs--handle-termprop (name value)
  "Handle terminal property NAME set to VALUE."
  (run-hook-with-args 'vtermrs-termprop-functions name value))

(defvar vtermrs-termprop-functions nil
  "Hook called when a terminal property changes.
Each function receives NAME and VALUE as arguments.")

(defun vtermrs--handle-font-size-changed (size)
  "Handle font SIZE change request from terminal."
  (ignore size))

(defun vtermrs--handle-window-size-query ()
  "Handle window size query from terminal.
Reports current window dimensions back to the terminal."
  (when (and vtermrs--term vtermrs--process)
    (let* ((win (get-buffer-window (current-buffer)))
           (width (if win (window-body-width win) 80))
           (height (if win (window-body-height win) 24)))
      (process-send-string vtermrs--process
                           (format "\e[8;%d;%dt" height width)))))

(defun vtermrs--handle-clipboard-set (selection data)
  "Handle clipboard set event for SELECTION with DATA."
  (when vtermrs-enable-osc52-clipboard
    (pcase selection
      ('clipboard (gui-set-selection 'CLIPBOARD data))
      ('primary (gui-set-selection 'PRIMARY data))
      ('both
       (gui-set-selection 'CLIPBOARD data)
       (gui-set-selection 'PRIMARY data)))
    (kill-new data)))

(defun vtermrs--handle-clipboard-query (selection)
  "Handle clipboard query event for SELECTION.
Sends the clipboard content back to the terminal."
  (when (and vtermrs-enable-osc52-clipboard vtermrs--term vtermrs--process)
    (let* ((data (pcase selection
                   ('clipboard (gui-get-selection 'CLIPBOARD 'UTF8_STRING))
                   ('primary (gui-get-selection 'PRIMARY 'UTF8_STRING))
                   (_ (car kill-ring))))
           (response (when data
                       (vtermrs--encode-clipboard-response
                        vtermrs--term
                        (symbol-name selection)
                        (if (stringp data) data (format "%s" data))))))
      (when response
        (process-send-string vtermrs--process response)))))

(defun vtermrs--handle-hyperlink-start (id uri)
  "Handle hyperlink start with ID and URI."
  (setq vtermrs--current-hyperlink (cons id uri)))

(defun vtermrs--handle-hyperlink-end ()
  "Handle hyperlink end."
  (setq vtermrs--current-hyperlink nil))

(defun vtermrs--handle-mouse-mode-changed (mode enabled)
  "Handle mouse mode change: MODE is the DEC mode number, ENABLED is t or nil."
  (when vtermrs-log-mouse-mode-changes
    (message "vtermrs: Mouse mode %d %s" mode (if enabled "enabled" "disabled"))))

(defun vtermrs--handle-notification (title body)
  "Handle desktop notification with TITLE and BODY."
  (if (fboundp 'notifications-notify)
      (notifications-notify :title (or title "vtermrs")
                            :body body
                            :urgency 'normal)
    (message "vtermrs notification: %s - %s" (or title "") body)))

(defun vtermrs--handle-directory-changed (dir)
  "Handle directory change to DIR."
  (when (and dir (file-directory-p dir))
    (setq default-directory dir)))

(defun vtermrs--handle-title-changed (title)
  "Handle title change to TITLE."
  (when title
    (vtermrs--update-buffer-name)))

(defun vtermrs--handle-badge-changed (badge)
  "Handle badge change to BADGE."
  (when badge
    (setq mode-line-process (format " [%s]" badge))))

(defun vtermrs--handle-user-var-changed (name value)
  "Handle user variable change: NAME = VALUE."
  (run-hook-with-args 'vtermrs-user-var-hook name value))

(defun vtermrs--handle-attention-request (urgent)
  "Handle attention request. URGENT is t for urgent requests."
  (when urgent
    (ding)))

(defun vtermrs--handle-icon-name-changed (name)
  "Handle icon name change to NAME."
  (when name
    (setq-local frame-title-format name)))

(defun vtermrs--handle-window-title-changed (title)
  "Handle window title change to TITLE (OSC 2)."
  (when title
    (rename-buffer (format "*vtermrs: %s*" title) t)))

(defvar-local vtermrs--color-palette (make-vector 256 nil)
  "Local color palette for the terminal.")

(defvar-local vtermrs--foreground-color nil
  "Terminal foreground color.")

(defvar-local vtermrs--background-color nil
  "Terminal background color.")

(defvar-local vtermrs--cursor-color nil
  "Terminal cursor color.")

(defun vtermrs--handle-color-changed (target index color)
  "Handle color change for TARGET (palette INDEX if applicable) to COLOR."
  (pcase target
    ('palette
     (when (and index (>= index 0) (< index 256))
       (aset vtermrs--color-palette index color)))
    ('foreground
     (setq vtermrs--foreground-color color)
     (when color
       (face-remap-add-relative 'default :foreground color)))
    ('background
     (setq vtermrs--background-color color)
     (when color
       (face-remap-add-relative 'default :background color)))
    ('cursor
     (setq vtermrs--cursor-color color)
     (when color
       (set-cursor-color color)))))

(defun vtermrs--handle-color-query (target index)
  "Handle color query for TARGET (palette INDEX if applicable).
Sends the current color back to the terminal."
  (when (and vtermrs--term vtermrs--process)
    (let ((color (pcase target
                   ('palette (and index (aref vtermrs--color-palette index)))
                   ('foreground vtermrs--foreground-color)
                   ('background vtermrs--background-color)
                   ('cursor vtermrs--cursor-color))))
      (when color
        (let ((response (vtermrs--encode-color-response target index color)))
          (when response
            (process-send-string vtermrs--process response)))))))

(defun vtermrs--encode-color-response (target index color)
  "Encode color response for TARGET (INDEX if palette) with COLOR."
  (when color
    (let* ((rgb (color-values color))
           (r (/ (nth 0 rgb) 256))
           (g (/ (nth 1 rgb) 256))
           (b (/ (nth 2 rgb) 256))
           (color-str (format "rgb:%02x/%02x/%02x" r g b)))
      (pcase target
        ('palette (format "\e]4;%d;%s\e\\" index color-str))
        ('foreground (format "\e]10;%s\e\\" color-str))
        ('background (format "\e]11;%s\e\\" color-str))
        ('cursor (format "\e]12;%s\e\\" color-str))))))

(defvar-local vtermrs--cursor-shape 'box
  "Current cursor shape: box, bar, or hbar.")

(defun vtermrs--handle-cursor-shape-changed (shape)
  "Handle cursor shape change to SHAPE."
  (setq vtermrs--cursor-shape
        (pcase shape
          ('block 'box)
          ('underline 'hbar)
          ('bar 'bar)
          (_ 'box)))
  (setq-local cursor-type vtermrs--cursor-shape))

(defvar vtermrs-shell-integration-hook nil
  "Hook called on shell integration events.
Functions receive MARK and optional EXIT-CODE as arguments.
MARK is one of: prompt-start, prompt-end, command-start, command-finished.")

(defvar-local vtermrs--prompt-start-marker nil
  "Marker for the start of the current prompt.")

(defvar-local vtermrs--command-start-marker nil
  "Marker for the start of the current command.")

(defvar-local vtermrs--last-command-exit-code nil
  "Exit code of the last command.")

(defun vtermrs--handle-shell-integration (mark &optional exit-code)
  "Handle shell integration MARK with optional EXIT-CODE."
  (pcase mark
    ('prompt-start
     (setq vtermrs--prompt-start-marker (point-marker)))
    ('prompt-end
     nil)
    ('command-start
     (setq vtermrs--command-start-marker (point-marker)))
    ('command-finished
     (setq vtermrs--command-start-marker nil)  ; Clear marker when command finishes
     (setq vtermrs--last-command-exit-code exit-code)
     (when (and exit-code (not (zerop exit-code)))
       (message "vtermrs: Command exited with code %d" exit-code))))
  (run-hook-with-args 'vtermrs-shell-integration-hook mark exit-code))

(defvar vtermrs-context-hook nil
  "Hook called on systemd context events.
Functions receive TYPE, ID, and METADATA plist as arguments.
TYPE is either 'start or 'end.")

(defvar-local vtermrs--context-stack nil
  "Stack of active contexts (systemd OSC 3008).")

(defun vtermrs--handle-context-start (id type user hostname cwd cmdline)
  "Handle context start with ID, TYPE, USER, HOSTNAME, CWD, CMDLINE."
  (let ((ctx (list :id id :type type :user user :hostname hostname :cwd cwd :cmdline cmdline)))
    (push ctx vtermrs--context-stack)
    (when cwd
      (setq default-directory cwd))
    (run-hook-with-args 'vtermrs-context-hook 'start id ctx)))

(defun vtermrs--handle-context-end (id exit-status exit-code)
  "Handle context end with ID, EXIT-STATUS, EXIT-CODE."
  (let ((ctx (pop vtermrs--context-stack)))
    (when ctx
      (plist-put ctx :exit-status exit-status)
      (plist-put ctx :exit-code exit-code)
      (run-hook-with-args 'vtermrs-context-hook 'end id ctx))))

(defvar vtermrs-user-var-hook nil
  "Hook called when a user variable is set via OSC 1337.
Each function receives NAME and VALUE as arguments.")

;;; ============================================================
;;; Image/File/Audio Support
;;; ============================================================

(defvar vtermrs-image-directory (expand-file-name "vtermrs-images" temporary-file-directory)
  "Directory to store downloaded images and files.")

(defvar vtermrs-audio-directory (expand-file-name "vtermrs-audio" temporary-file-directory)
  "Directory to store downloaded audio files.")

(defvar vtermrs-enable-inline-images t
  "When non-nil, display inline images in the terminal buffer.")

(defvar vtermrs-enable-file-transfer t
  "When non-nil, allow file transfers from terminal applications.")

(defvar vtermrs-enable-audio nil
  "When non-nil, allow audio playback from terminal applications.")

(defvar vtermrs-audio-player (or (executable-find "afplay")
                                  (executable-find "paplay")
                                  (executable-find "aplay"))
  "External audio player command.")

(defun vtermrs--ensure-directory (dir)
  "Ensure DIR exists."
  (unless (file-directory-p dir)
    (make-directory dir t)))

(defun vtermrs--parse-image-dimension (dim-str)
  "Parse image dimension string DIM-STR.
Returns pixel value or nil. Supports: Cells(N), Pixels(N), N, Npx, N%, auto."
  (when (and dim-str (not (string-empty-p dim-str)))
    (cond
     ((string-match "^Cells(\\([0-9]+\\))$" dim-str)
      ;; Terminal cells → convert to pixels
      (* (string-to-number (match-string 1 dim-str)) (default-line-height)))
     ((string-match "^Pixels(\\([0-9]+\\))$" dim-str)
      (string-to-number (match-string 1 dim-str)))
     ((string-match "^\\([0-9]+\\)px$" dim-str)
      (string-to-number (match-string 1 dim-str)))
     ((string-match "^\\([0-9]+\\)%$" dim-str)
      (let ((pct (string-to-number (match-string 1 dim-str))))
        (/ (* (window-body-width nil t) pct) 100)))
     ((string-match "^\\([0-9]+\\)$" dim-str)
      (string-to-number dim-str))
     ((string-equal dim-str "auto") nil)
     (t nil))))

(defun vtermrs--handle-inline-image (name source-type source-data width height preserve-aspect)
  "Handle inline image with NAME, SOURCE-TYPE, SOURCE-DATA, WIDTH, HEIGHT, PRESERVE-ASPECT.
SOURCE-TYPE is one of: \"inline\" (base64 data), \"file\" (file path),
\"shm\" (shared memory name), \"rejected\" (error reason)."
  (when vtermrs-enable-inline-images
    (condition-case err
        (let* ((data (pcase source-type
                       ("inline" (base64-decode-string source-data))
                       ("file" nil)
                       (_ nil)))
               (file-path (when (string= source-type "file") source-data))
               (parsed-width (vtermrs--parse-image-dimension width))
               (parsed-height (vtermrs--parse-image-dimension height))
               (max-w (or parsed-width (window-body-width nil t)))
               (max-h (or parsed-height (/ (window-body-height nil t) 2)))
               (image (cond
                       (data (create-image data nil t
                                           :max-width max-w
                                           :max-height max-h
                                           :scale 1.0))
                       (file-path (create-image file-path nil nil
                                                :max-width max-w
                                                :max-height max-h
                                                :scale 1.0))
                       ((string= source-type "rejected")
                        (message "vtermrs: Image rejected: %s" source-data)
                        nil))))
          (when image
            ;; Use the same overlay mechanism as kitty images.
            ;; The interceptor already injected cursor-down newlines,
            ;; so we place the overlay on those whitespace lines.
            (let ((drows (pcase parsed-height
                           ((and (pred numberp) h) (/ h (default-line-height)))
                           (_ nil))))
              (push (list image nil drows) vtermrs--pending-kitty-images))))
      (error (message "vtermrs: Failed to display image: %s" (error-message-string err))))))

(defun vtermrs--handle-file-transfer (name data-b64 size inline)
  "Handle file transfer with NAME, DATA-B64, SIZE, INLINE flag."
  (when vtermrs-enable-file-transfer
    (condition-case err
        (let* ((data (base64-decode-string data-b64))
               (dir vtermrs-image-directory)
               (file-path (expand-file-name (or name "download") dir)))
          (vtermrs--ensure-directory dir)
          (with-temp-file file-path
            (set-buffer-multibyte nil)
            (insert data))
          (if inline
              (vtermrs--handle-inline-image name "file" file-path nil nil nil)
            (message "vtermrs: File saved to %s" file-path)))
      (error (message "vtermrs: Failed to save file: %s" (error-message-string err))))))

(defun vtermrs--handle-audio-data (name data-b64 mime-type)
  "Handle audio data with NAME, DATA-B64, MIME-TYPE."
  (when vtermrs-enable-audio
    (condition-case err
        (let* ((data (base64-decode-string data-b64))
               (ext (pcase mime-type
                      ("audio/mpeg" ".mp3")
                      ("audio/wav" ".wav")
                      ("audio/ogg" ".ogg")
                      (_ ".audio")))
               (dir vtermrs-audio-directory)
               (file-path (expand-file-name
                           (concat (or name "audio") ext) dir)))
          (vtermrs--ensure-directory dir)
          (with-temp-file file-path
            (set-buffer-multibyte nil)
            (insert data))
          (let ((inhibit-read-only t))
            (goto-char (point-max))
            (insert-text-button
             (format "[Play: %s]" (or name "audio"))
             'action (lambda (_) (vtermrs--play-audio file-path))
             'follow-link t)
            (insert "\n"))
          (message "vtermrs: Audio saved to %s" file-path))
      (error (message "vtermrs: Failed to save audio: %s" (error-message-string err))))))

(defun vtermrs--play-audio (file-path)
  "Play audio FILE-PATH using external player."
  (if vtermrs-audio-player
      (start-process "vtermrs-audio" nil vtermrs-audio-player file-path)
    (message "vtermrs: No audio player found")))

(defvar-local vtermrs--pending-kitty-images nil
  "List of (IMAGE ID) pending placement after render.")

(defvar-local vtermrs--kitty-image-placements nil
  "List of (IMAGE UID LINES-FROM-END-START OVERLAY-HEIGHT) for active images.
UID is a unique placement ID (not the Kitty image ID, which can repeat).
Stores placement info so images can be restored after full buffer resyncs.")

(defvar vtermrs--kitty-uid-counter 0
  "Counter for generating unique kitty image placement IDs.")

(defun vtermrs--place-pending-kitty-images ()
  "Place pending Kitty images using block scanning.
Scans entire buffer for whitespace blocks, assigns the LAST (newest)
unoccupied block to each pending image.  This is independent of cursor
position, avoiding timing issues with partial renders."
  (when vtermrs--pending-kitty-images
    (let ((inhibit-read-only t)
          (deferred-images nil))
      ;; Find all whitespace blocks >= 3 lines
      (let ((blocks nil))
        (save-excursion
          (goto-char (point-min))
          (while (< (point) (point-max))
            (if (looking-at-p "^[[:space:]]*$")
                (let ((bs (point)) (n 0))
                  (while (and (< (point) (point-max))
                              (looking-at-p "^[[:space:]]*$"))
                    (setq n (1+ n))
                    (forward-line 1))
                  (when (>= n 3)
                    (push (list bs (point) n) blocks)))
              (forward-line 1))))
        (setq blocks (nreverse blocks))
        ;; Collect occupied block ranges (existing kitty overlays)
        (let ((occupied nil))
          (dolist (ov (overlays-in (point-min) (point-max)))
            (when (and (overlay-get ov 'vtermrs-kitty-image)
                       (> (overlay-end ov) (overlay-start ov)))
              (push (cons (overlay-start ov) (overlay-end ov)) occupied)))
          ;; Filter out occupied blocks
          (let ((free-blocks
                 (seq-filter
                  (lambda (blk)
                    (let ((bs (nth 0 blk)) (be (nth 1 blk)))
                      (not (seq-find (lambda (r) (and (<= (car r) bs) (>= (cdr r) be)))
                                     occupied))))
                  blocks)))
            ;; Assign LAST free block to each pending image (newest = bottom)
            (dolist (entry (nreverse vtermrs--pending-kitty-images))
              (let* ((image (car entry))
                     (id (cadr entry))
                     (block (car (last free-blocks))))
                (if block
                    (let* ((bs (nth 0 block))
                           (be (nth 1 block))
                           (bl (nth 2 block))
                           ;; Clamp overlay to image height (from drows),
                           ;; never cover more lines than the image needs
                           (max-lines (or (and (nth 2 entry) (> (nth 2 entry) 0)
                                               (nth 2 entry))
                                          bl))
                           (clamped-end (save-excursion
                                          (goto-char bs)
                                          (forward-line (min bl max-lines))
                                          (point)))
                           (ov-end (max bs (1- (min be clamped-end))))
                           (uid (setq vtermrs--kitty-uid-counter
                                      (1+ vtermrs--kitty-uid-counter)))
                           (ov (make-overlay bs ov-end nil t nil)))
                      (overlay-put ov 'display image)
                      (overlay-put ov 'vtermrs-kitty-image uid)
                      (overlay-put ov 'priority 200)
                      (push (list image uid (line-number-at-pos bs) (min bl max-lines))
                            vtermrs--kitty-image-placements)
                      (setq free-blocks (butlast free-blocks)))
                  ;; No free block — defer to next render
                  (push entry deferred-images)))))))
      (setq vtermrs--pending-kitty-images deferred-images))))

(defun vtermrs--restore-kitty-image-placements ()
  "Recreate kitty image overlays at their stored line positions.
Called after each render pass.  Char-diff's delete-region/insert destroys
or narrows overlays, so this unconditionally recreates them using small
overlays at stored positions.  Like Kitty terminal, images persist at
their original positions regardless of underlying text changes."
  (when vtermrs--kitty-image-placements
    (let ((inhibit-read-only t)
          (total-lines (count-lines (point-min) (point-max)))
          (existing-ids nil))
      ;; Step 1: Keep valid overlays (>= 2 lines), remove narrowed/stale ones
      (dolist (ov (overlays-in (point-min) (point-max)))
        (when (overlay-get ov 'vtermrs-kitty-image)
          (if (< (count-lines (overlay-start ov)
                              (max (overlay-start ov) (overlay-end ov)))
                 2)
              (delete-overlay ov)
            (push (overlay-get ov 'vtermrs-kitty-image) existing-ids))))
      ;; Step 2: Recreate only missing/narrowed overlays at stored positions
      (dolist (placement vtermrs--kitty-image-placements)
        (let* ((image (nth 0 placement))
               (id (nth 1 placement))
               (stored-line (nth 2 placement))
               (img-height (or (nth 3 placement) 3)))
          (unless (member id existing-ids)
          (when (and stored-line (> stored-line 0) (<= stored-line total-lines))
            (save-excursion
              (goto-char (point-min))
              (forward-line (1- stored-line))
              ;; Only place image if the line is still blank (whitespace only).
              ;; After resize, shell may have overwritten the blank area with prompts.
              ;; Placing on non-blank lines would hide actual content.
              (when (looking-at-p "^[[:space:]]*$")
                ;; Walk backwards to find the START of this blank block
                ;; (sb_current adjustment may land in the middle)
                (while (and (> (line-number-at-pos) 1)
                            (save-excursion
                              (forward-line -1)
                              (looking-at-p "^[[:space:]]*$")))
                  (forward-line -1))
                ;; Scan forward for full block size
                (let* ((ov-start (point))
                       (blank-lines 0))
                  (while (and (< (point) (point-max))
                              (looking-at-p "^[[:space:]]*$"))
                    (setq blank-lines (1+ blank-lines))
                    (forward-line 1))
                  (let* ((ov-lines blank-lines)
                         (ov-end (save-excursion
                                   (goto-char ov-start)
                                   (forward-line ov-lines)
                                   (max ov-start (1- (point)))))
                         (ov (make-overlay ov-start ov-end nil t nil)))
                    (overlay-put ov 'display image)
                    (overlay-put ov 'vtermrs-kitty-image id)
                    (overlay-put ov 'priority 200)
                    ;; Update stored line to actual overlay position
                    (setcar (nthcdr 2 placement) (line-number-at-pos ov-start)))))))))))))

(defvar-local vtermrs--kitty-images (make-hash-table :test 'equal)
  "Hash table of Kitty images by ID.")

(defun vtermrs--handle-kitty-image (action format source-type source-data width height id quiet
                                          &optional display-rows display-cols)
  "Handle Kitty graphics protocol image.
DISPLAY-ROWS and DISPLAY-COLS are the terminal cell dimensions for display.
ACTION is the action type, FORMAT is the image format,
SOURCE-TYPE is \"inline\", \"file\", \"shm\", or \"rejected\",
SOURCE-DATA is base64 data, file path, shm name, or error reason,
WIDTH and HEIGHT are dimensions, ID is image id, QUIET is suppression level.
Note: The Kitty protocol OK response is sent immediately from Rust via
vtermrs--flush-output during write-input, so no response is sent here."
  (when vtermrs-enable-inline-images
    (cond
     ((string= source-type "rejected")
      (message "vtermrs: Kitty image rejected: %s" source-data))
     (t
      (let* ((data (pcase source-type
                     ("inline" (condition-case nil
                                   (base64-decode-string source-data)
                                 (error nil)))
                     (_ nil)))
             (file-path (when (string= source-type "file") source-data))
             ;; Use display-rows (from Kitty r= param) to calculate max height.
             ;; This ensures the Emacs image fits exactly within the terminal
             ;; rows allocated for it, preventing overflow that hides the prompt.
             (drows (and display-rows (> display-rows 0) display-rows))
             (max-w (window-body-width nil t))
             (max-h (if drows
                        (* drows (default-line-height))
                      (/ (window-body-height nil t) 2))))
        (pcase action
          ("Transmit"
           (when (or data file-path)
             (puthash (or id 0) (or data file-path) vtermrs--kitty-images)))
          ("TransmitAndDisplay"
           (vtermrs--kitty-display-image data file-path max-w max-h id t drows))
          ("Display"
           (let ((stored (gethash (or id 0) vtermrs--kitty-images)))
             (when stored
               (if (stringp stored)
                   (vtermrs--kitty-display-image nil stored max-w max-h id nil drows)
                 (vtermrs--kitty-display-image stored nil max-w max-h id nil drows)))))
          ("Delete"
           (let ((stored (gethash (or id 0) vtermrs--kitty-images)))
             (when (and stored (stringp stored) (file-exists-p stored)
                        (string-prefix-p (temporary-file-directory) stored))
               (delete-file stored))
             (remhash (or id 0) vtermrs--kitty-images)))
          ("Query" nil)
          (_
           (vtermrs--kitty-display-image data file-path max-w max-h id nil drows))))))))

(defun vtermrs--kitty-display-image (data file-path max-w max-h id store-p
                                         &optional display-rows)
  "Display a Kitty image with DATA or FILE-PATH.
MAX-W and MAX-H are maximum dimensions, ID is image id.
DISPLAY-ROWS is the number of terminal rows the image occupies (from Kitty r= param).
If STORE-P is non-nil, store the image data in the hash table.
Uses an overlay with display property to avoid disrupting the terminal grid."
  (when (and (display-graphic-p) (or data file-path))
    (condition-case err
        (let ((image (cond
                      (data (create-image data nil t
                                          :max-width max-w
                                          :max-height max-h
                                          :scale 1.0))
                      (file-path (create-image file-path nil nil
                                               :max-width max-w
                                               :max-height max-h
                                               :scale 1.0)))))
          (when image
            (when store-p
              (puthash (or id 0) (or data file-path) vtermrs--kitty-images))
            ;; Defer image display to after the next render pass completes.
            ;; During event processing, (point) doesn't reflect the correct
            ;; buffer position.  Store the image and place it in the post-render
            ;; hook where the buffer content matches the terminal grid.
            ;; Include display-rows so the placement code knows the exact
            ;; overlay height (matching the LFs injected by the interceptor).
            (push (list image id display-rows) vtermrs--pending-kitty-images)))
      (error (message "vtermrs: Failed to display Kitty image: %s" (error-message-string err))))))

(defun vtermrs--handle-sixel-image (file-path width height)
  "Handle a sixel image event.
FILE-PATH is the PPM file, WIDTH and HEIGHT are pixel dimensions."
  (when (and vtermrs-enable-inline-images (display-graphic-p) file-path
             (file-exists-p file-path))
    (condition-case err
        (let* ((drows (and height (> height 0)
                          (ceiling height (default-line-height))))
               (max-w (window-body-width nil t))
               (max-h (if drows
                          (* drows (default-line-height))
                        (/ (window-body-height nil t) 2)))
               (image (create-image file-path nil nil
                                    :max-width max-w
                                    :max-height max-h
                                    :scale 1.0)))
          (when image
            (push (list image nil drows) vtermrs--pending-kitty-images)
            ;; Clean up temp file after creating the image object
            (when (string-prefix-p (temporary-file-directory) file-path)
              (delete-file file-path))))
      (error (message "vtermrs: Failed to display sixel image: %s"
                      (error-message-string err))))))

;;; ============================================================
;;; Mouse Support
;;; ============================================================

(defvar-local vtermrs--mouse-mode nil
  "Current mouse mode flags as a list of symbols.")

(defun vtermrs-mouse-enabled-p ()
  "Return non-nil if mouse tracking is enabled."
  (and vtermrs--term
       (let ((mode (vtermrs--get-mouse-mode vtermrs--term)))
         (and mode (not (null mode))))))

(defun vtermrs--mouse-event-to-terminal (event)
  "Convert Emacs mouse EVENT to terminal escape sequence and send it."
  (interactive "e")
  (when (and vtermrs--term vtermrs--process (vtermrs-mouse-enabled-p))
    (let* ((pos (event-start event))
           (window (posn-window pos))
           (area (posn-area pos))
           (col-row (posn-col-row pos))
           (col (car col-row))
           (row (cdr col-row))
           (button (event-basic-type event))
           (modifiers (event-modifiers event))
           (button-num (pcase button
                         ('mouse-1 1)
                         ('mouse-2 2)
                         ('mouse-3 3)
                         ('wheel-up 4)
                         ('wheel-down 5)
                         ('wheel-left 6)
                         ('wheel-right 7)
                         (_ 1)))
           (event-type (cond
                        ((memq 'down modifiers) 0)   ; button press
                        ((memq 'drag modifiers) 2)   ; motion while pressed
                        ((memq 'click modifiers) 1)  ; button release
                        (t 1)))
           (shift (if (memq 'shift modifiers) t nil))
           (meta (if (memq 'meta modifiers) t nil))
           (ctrl (if (memq 'control modifiers) t nil))
           (encoded (vtermrs--encode-mouse-event
                     vtermrs--term
                     button-num event-type row col
                     shift meta ctrl)))
      (when encoded
        (process-send-string vtermrs--process encoded)))))

(defun vtermrs-mouse-down (event)
  "Handle mouse down EVENT."
  (interactive "e")
  (vtermrs--mouse-event-to-terminal event))

(defun vtermrs-mouse-drag (event)
  "Handle mouse drag EVENT."
  (interactive "e")
  (vtermrs--mouse-event-to-terminal event))

(defun vtermrs-mouse-up (event)
  "Handle mouse up EVENT."
  (interactive "e")
  (vtermrs--mouse-event-to-terminal event))

(defun vtermrs-wheel-up (event)
  "Handle wheel up EVENT."
  (interactive "e")
  (if (vtermrs-mouse-enabled-p)
      (vtermrs--mouse-event-to-terminal event)
    (scroll-down 3)))

(defun vtermrs-wheel-down (event)
  "Handle wheel down EVENT."
  (interactive "e")
  (if (vtermrs-mouse-enabled-p)
      (vtermrs--mouse-event-to-terminal event)
    (scroll-up 3)))

;;; ============================================================
;;; Global Hooks
;;; ============================================================

;; Register global exit hook for session management
(add-hook 'kill-emacs-query-functions #'vtermrs--query-kill-emacs)

(provide 'vtermrs)
;;; vtermrs.el ends here
