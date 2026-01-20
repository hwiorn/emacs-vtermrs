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

;;; ============================================================
;;; Module Loading
;;; ============================================================

(defconst vtermrs-module-name "vtermrs-module"
  "Name of the vtermrs dynamic module.")

(defvar vtermrs--module-loaded nil
  "Non-nil if the vtermrs module has been loaded.")

(defun vtermrs--find-module ()
  "Find the vtermrs dynamic module file.
Returns the path to the module or nil if not found."
  (let* ((module-dir
          (or (when (or load-file-name buffer-file-name)
                (file-name-directory (or load-file-name buffer-file-name)))
              default-directory
              (expand-file-name ".")))
         (candidates (list
                      ;; Development: symlink or direct dylib/so
                      (expand-file-name "vtermrs-module.so" module-dir)
                      (expand-file-name "vtermrs-module.dylib" module-dir)
                      ;; Build output
                      (expand-file-name "target/release/libemacs_vtermrs.dylib" module-dir)
                      (expand-file-name "target/debug/libemacs_vtermrs.dylib" module-dir)
                      (expand-file-name "target/release/libemacs_vtermrs.so" module-dir)
                      (expand-file-name "target/debug/libemacs_vtermrs.dylib" module-dir)
                      (expand-file-name "target/debug/libemacs_vtermrs.so" module-dir))))
    (cl-find-if #'file-exists-p candidates)))

(defun vtermrs--load-module ()
  "Load the vtermrs dynamic module."
  (unless vtermrs--module-loaded
    (let ((module-path (vtermrs--find-module)))
      (unless module-path
        (error "vtermrs: Cannot find dynamic module. Run `cargo build` first"))
      (message "vtermrs: Loading module from %s" module-path)
      (module-load module-path)
      (setq vtermrs--module-loaded t))))

;; Load module immediately
(vtermrs--load-module)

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
(declare-function vtermrs--poll-events "vtermrs-module")
(declare-function vtermrs--encode-mouse-event "vtermrs-module")
(declare-function vtermrs--get-mouse-mode "vtermrs-module")
(declare-function vtermrs--set-mouse-mode "vtermrs-module")
(declare-function vtermrs--encode-clipboard-response "vtermrs-module")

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

(defcustom vtermrs-backend 'libvterm
  "Backend to use for terminal emulation.
Currently only libvterm is fully supported."
  :type '(choice (const :tag "libvterm (default)" libvterm)
                 (const :tag "termwiz (experimental)" termwiz)
                 (const :tag "ghostty (experimental)" ghostty)
                 (const :tag "wezterm (experimental)" wezterm))
  :group 'vtermrs)

(defvar vtermrs-exit-functions nil
  "Hook run when vtermrs process exits.")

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

;; Virtual scrollback window state
(defvar-local vtermrs--sb-window-start 0)
(defvar-local vtermrs--sb-window-limit 0)
(defvar-local vtermrs--sb-max-buffer-lines 3000)
(defvar-local vtermrs--sb-chunk-size 400)
(defvar-local vtermrs--sb-scroll-guard 80)
(defvar-local vtermrs--sb-pending-op nil) ; (:action load/trim :arg N)
(defvar-local vtermrs--sb-debounce-timer nil)

;;; ============================================================
;;; Color Support
;;; ============================================================

(defconst vtermrs--color-palette
  ["#2B2B2B" "#E00000" "#00E000" "#E0E000"
   "#0000E0" "#E000E0" "#00E0E0" "#F0F0F0"
   "#5F5F5F" "#FF5F5F" "#5FFF5F" "#FFFF5F"
   "#5F5FFF" "#FF5FFF" "#5FFFFF" "#FFFFFF"]
  "16-color palette for vtermrs.")

(defun vtermrs--get-color (index &optional args)
  "Get color string for INDEX.
ARGS is ignored (for compatibility)."
  (ignore args)
  (cond
   ((< index 16)
    (aref vtermrs--color-palette index))
   ((< index 232)
    ;; 216 color cube (6x6x6)
    (let* ((idx (- index 16))
           (r (/ idx 36))
           (g (/ (mod idx 36) 6))
           (b (mod idx 6)))
      (format "#%02X%02X%02X"
              (if (= r 0) 0 (+ 55 (* r 40)))
              (if (= g 0) 0 (+ 55 (* g 40)))
              (if (= b 0) 0 (+ 55 (* b 40))))))
   (t
    ;; 24 grayscale
    (let ((gray (+ 8 (* (- index 232) 10))))
      (format "#%02X%02X%02X" gray gray gray)))))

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
  (let ((op vtermrs--sb-pending-op))
    (setq vtermrs--sb-pending-op nil)
    (pcase op
      (`(:action load :arg ,n) (vtermrs--load-scrollback-chunk n))
      (`(:action trim :arg ,n) (vtermrs--trim-old-lines n))
      (_ nil))))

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
          (setq vtermrs--sb-window-limit (min sb-len (+ vtermrs--sb-window-limit (length lines)))))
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
          (delete-region del-start del-end)
          (remove-overlays del-start del-end)
          (setq vtermrs--sb-window-start (+ vtermrs--sb-window-start n))
          (setq vtermrs--sb-window-limit (max vtermrs--sb-window-start (- vtermrs--sb-window-limit n))))))))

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
    (let ((inhibit-read-only t))
      ;; Poll and handle intercepted events (clipboard, mouse mode, etc.)
      (let ((events (vtermrs--poll-events vtermrs--term)))
        (vtermrs--handle-events events))
      ;; Render the terminal
      (pcase vtermrs-render-method
        ('normal (vtermrs--redraw vtermrs--term))
        ('row-diff (vtermrs--redraw-diff vtermrs--term))
        ('char-diff (vtermrs--redraw-char-diff vtermrs--term))))
    (redisplay t)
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
             (delay (max 0 (- interval elapsed)))
             (buf (current-buffer)))  ; Capture buffer at schedule time
        (setq vtermrs--render-timer
              (run-at-time delay nil
                           (lambda ()
                             (when (buffer-live-p buf)
                               (with-current-buffer buf
                                 (vtermrs--do-render))))))))))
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

(defun vtermrs--filter (process input)
  "Process filter for vtermrs."
  (when-let ((buf (process-buffer process)))
    (when (buffer-live-p buf)
      (with-current-buffer buf
        (when vtermrs--term
          (let ((inhibit-read-only t))
            (vtermrs--write-input vtermrs--term input)
            (vtermrs--update vtermrs--term)
            (vtermrs--schedule-render)))))))

;;; ============================================================
;;; Key Handling
;;; ============================================================

(defun vtermrs-send-key (key &optional shift meta ctrl)
  "Send KEY to the terminal."
  (interactive "sKey: ")
  (when vtermrs--term
    (let ((inhibit-read-only t))
      (let ((output (vtermrs--update vtermrs--term key shift meta ctrl)))
        (when (and output (stringp output) vtermrs--process)
          (process-send-string vtermrs--process output)))
      (when vtermrs--process
        (accept-process-output vtermrs--process 0 nil t))
      (vtermrs--schedule-render))))

(defun vtermrs-send-string (string)
  "Send STRING to the terminal."
  (when vtermrs--process
    (process-send-string vtermrs--process string)))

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
  (vtermrs--setup-virtual-scrollback)
  (add-hook 'kill-buffer-hook #'vtermrs--cleanup nil t))

;;; ============================================================
;;; Terminal Creation
;;; ============================================================

(defun vtermrs--cleanup ()
  "Clean up vtermrs resources."
  (vtermrs--cancel-render-timer)
  (vtermrs--teardown-virtual-scrollback)
  (vtermrs--cleanup-temp-images)
  (when (and vtermrs--pipe-process (process-live-p vtermrs--pipe-process))
    (delete-process vtermrs--pipe-process))
  (when (and vtermrs--process (process-live-p vtermrs--process))
    (delete-process vtermrs--process)))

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
With prefix ARG, prompt for shell command."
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
      (message "vtermrs: Creating terminal %dx%d" width height)
      (let ((term (vtermrs--new height width vtermrs-max-scrollback nil nil nil nil nil)))
        (setq vtermrs--term term)
        ;; Set up async channel for Emacs 28+ (before starting shell process)
        (when (vtermrs--setup-async-channel)
          (message "vtermrs: Using async channel for event notification"))
        (let ((proc (make-process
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
  (when (and vtermrs--term vtermrs--process (process-live-p vtermrs--process))
    (let ((height (max (window-body-height) 1))
          (width (max (window-body-width) 1)))
      (set-process-window-size vtermrs--process height width)
      (vtermrs--set-size vtermrs--term height width)
      (let ((inhibit-read-only t))
        (vtermrs--redraw-force vtermrs--term)))))

(defun vtermrs--window-size-change (frame)
  "Handle window size changes in FRAME."
  (dolist (win (window-list frame))
    (with-selected-window win
      (let ((buf (window-buffer win)))
        (when (buffer-live-p buf)
          (with-current-buffer buf
            (when (derived-mode-p 'vtermrs-mode)
              (vtermrs--resize-to-window))))))))

(add-hook 'window-size-change-functions #'vtermrs--window-size-change)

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
                                        (nth 7 event)))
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
           (vtermrs--handle-unscroll (nth 1 event))))))))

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
  (message "vtermrs: Mouse mode %d %s" mode (if enabled "enabled" "disabled")))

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
    (rename-buffer (format "*vtermrs: %s*" title) t)))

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
Returns pixel value or nil. Supports: N (pixels), Npx, N%, Nauto."
  (when (and dim-str (not (string-empty-p dim-str)))
    (cond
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
            (let ((inhibit-read-only t))
              (goto-char (point-max))
              (insert-image image (or name "[image]"))
              (insert "\n")
              (when file-path
                (put-text-property (1- (point)) (point)
                                   'vtermrs-image-file file-path)))))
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

(defvar-local vtermrs--kitty-images (make-hash-table :test 'equal)
  "Hash table of Kitty images by ID.")

(defun vtermrs--handle-kitty-image (action format source-type source-data width height id)
  "Handle Kitty graphics protocol image.
ACTION is the action type, FORMAT is the image format,
SOURCE-TYPE is \"inline\", \"file\", \"shm\", or \"rejected\",
SOURCE-DATA is base64 data, file path, shm name, or error reason,
WIDTH and HEIGHT are dimensions, ID is image id."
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
             (max-w (or width (window-body-width nil t)))
             (max-h (or height (/ (window-body-height nil t) 2))))
        (pcase action
          ("Transmit"
           (when (or data file-path)
             (puthash (or id 0) (or data file-path) vtermrs--kitty-images)))
          ("TransmitAndDisplay"
           (vtermrs--kitty-display-image data file-path max-w max-h id t))
          ("Display"
           (let ((stored (gethash (or id 0) vtermrs--kitty-images)))
             (when stored
               (if (stringp stored)
                   (vtermrs--kitty-display-image nil stored max-w max-h id nil)
                 (vtermrs--kitty-display-image stored nil max-w max-h id nil)))))
          ("Delete"
           (let ((stored (gethash (or id 0) vtermrs--kitty-images)))
             (when (and stored (stringp stored) (file-exists-p stored)
                        (string-prefix-p (temporary-file-directory) stored))
               (delete-file stored))
             (remhash (or id 0) vtermrs--kitty-images)))
          (_
           (vtermrs--kitty-display-image data file-path max-w max-h id nil))))))))

(defun vtermrs--kitty-display-image (data file-path max-w max-h id store-p)
  "Display a Kitty image with DATA or FILE-PATH.
MAX-W and MAX-H are maximum dimensions, ID is image id.
If STORE-P is non-nil, store the image data in the hash table."
  (when (or data file-path)
    (condition-case err
        (let ((image (cond
                      (data (create-image data nil t
                                          :max-width max-w
                                          :max-height max-h))
                      (file-path (create-image file-path nil nil
                                               :max-width max-w
                                               :max-height max-h)))))
          (when image
            (when store-p
              (puthash (or id 0) (or data file-path) vtermrs--kitty-images))
            (let ((inhibit-read-only t))
              (goto-char (point-max))
              (insert-image image (format "[kitty:%d]" (or id 0)))
              (insert "\n")
              (when file-path
                (put-text-property (1- (point)) (point)
                                   'vtermrs-image-file file-path)))))
      (error (message "vtermrs: Failed to display Kitty image: %s" (error-message-string err))))))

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
                        ((memq 'click modifiers) 0)
                        ((memq 'drag modifiers) 2)
                        ((memq 'down modifiers) 0)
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

(provide 'vtermrs)
;;; vtermrs.el ends here
