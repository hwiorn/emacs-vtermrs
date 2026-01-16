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
  (let* ((module-dir (file-name-directory (or load-file-name buffer-file-name)))
         (candidates (list
                      ;; Development: symlink or direct dylib/so
                      (expand-file-name "vtermrs-module.so" module-dir)
                      (expand-file-name "vtermrs-module.dylib" module-dir)
                      ;; Build output
                      (expand-file-name "target/release/libemacs_vtermrs.dylib" module-dir)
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
(declare-function vtermrs--update "vtermrs-module")
(declare-function vtermrs--redraw "vtermrs-module")
(declare-function vtermrs--redraw-diff "vtermrs-module")
(declare-function vtermrs--redraw-char-diff "vtermrs-module")
(declare-function vtermrs--redraw-force "vtermrs-module")
(declare-function vtermrs--set-size "vtermrs-module")
(declare-function vtermrs--set-channel "vtermrs-module")
(declare-function vtermrs--get-prerendered-frame "vtermrs-module")
(declare-function vtermrs--poll-events "vtermrs-module")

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
                 (const :tag "ghostty (experimental)" ghostty))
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
  "Pipe process for async notifications.")

(defvar-local vtermrs--render-timer nil
  "Timer for coalesced rendering.")

(defvar-local vtermrs--render-pending nil
  "Non-nil when a render is pending.")

(defvar-local vtermrs--last-render-time 0
  "Time of last render.")

(defvar vtermrs--buffer-counter 0
  "Counter for unique buffer names.")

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
;;; Frame Coalescing
;;; ============================================================

(defun vtermrs--frame-interval ()
  "Return frame interval in seconds, or nil if disabled."
  (when (> vtermrs-frame-rate 0)
    (/ 1.0 vtermrs-frame-rate)))

(defun vtermrs--do-render ()
  "Execute pending render."
  (setq vtermrs--render-timer nil)
  (when (and vtermrs--render-pending
             vtermrs--term
             (buffer-live-p (current-buffer)))
    (setq vtermrs--render-pending nil
          vtermrs--last-render-time (float-time))
    (let ((inhibit-read-only t))
      (pcase vtermrs-render-method
        ('normal (vtermrs--redraw vtermrs--term))
        ('row-diff (vtermrs--redraw-diff vtermrs--term))
        ('char-diff (vtermrs--redraw-char-diff vtermrs--term))))))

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
        (setq vtermrs--render-timer
              (run-at-time delay nil
                           (lambda ()
                             (when (buffer-live-p (current-buffer))
                               (with-current-buffer (current-buffer)
                                 (vtermrs--do-render)))))))))))

(defun vtermrs--cancel-render-timer ()
  "Cancel pending render timer."
  (when vtermrs--render-timer
    (cancel-timer vtermrs--render-timer)
    (setq vtermrs--render-timer nil)))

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
  (let ((inhibit-redisplay t)
        (inhibit-eol-conversion t)
        (inhibit-read-only t)
        (buf (process-buffer process))
        (i 0)
        (str-length (length input))
        decoded-substring
        funny)
    (when (buffer-live-p buf)
      (with-current-buffer buf
        (when vtermrs--undecoded-bytes
          (setq input (concat vtermrs--undecoded-bytes input))
          (setq vtermrs--undecoded-bytes nil)
          (setq str-length (length input)))
        (while (< i str-length)
          (setq funny (string-match vtermrs-control-seq-regexp input i))
          (let ((ctl-end (if funny (match-end 0)
                           (setq funny (string-match vtermrs-control-seq-prefix-regexp input i))
                           (if funny
                               (setq vtermrs--undecoded-bytes
                                     (substring input funny))
                             (setq funny str-length))
                           (1+ str-length))))
            (when (> funny i)
              (setq decoded-substring
                    (decode-coding-string
                     (substring input i funny)
                     locale-coding-system t))
              (when (= funny str-length)
                (let ((partial 0)
                      (count (length decoded-substring)))
                  (while (and (< partial count)
                              (eq (char-charset (aref decoded-substring
                                                      (- count 1 partial)))
                                  'eight-bit))
                    (cl-incf partial))
                  (when (> (1+ count) partial 0)
                    (setq vtermrs--undecoded-bytes
                          (substring decoded-substring (- partial)))
                    (setq decoded-substring
                          (substring decoded-substring 0 (- partial)))
                    (cl-decf str-length partial)
                    (cl-decf funny partial))))
              (ignore-errors (vtermrs--write-input vtermrs--term decoded-substring))
              (setq i funny))
            (when (<= ctl-end str-length)
              (ignore-errors (vtermrs--write-input vtermrs--term (substring input i ctl-end))))
            (setq i ctl-end)))
        (vtermrs--update vtermrs--term)
        (vtermrs--schedule-render)))))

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

(defvar vtermrs-mode-map
  (let ((map (make-sparse-keymap)))
    (define-key map [remap self-insert-command] #'vtermrs-self-insert)
    (define-key map (kbd "RET") #'vtermrs-send-return)
    (define-key map (kbd "C-c C-c") (lambda () (interactive) (vtermrs-send-key "C-c" nil nil t)))
    (define-key map (kbd "C-c C-z") (lambda () (interactive) (vtermrs-send-key "C-z" nil nil t)))
    (define-key map (kbd "C-c C-\\") (lambda () (interactive) (vtermrs-send-key "C-\\" nil nil t)))
    map)
  "Keymap for vtermrs-mode.")

(define-derived-mode vtermrs-mode fundamental-mode "VTermRS"
  "Major mode for vtermrs terminal emulator."
  :group 'vtermrs
  (setq buffer-read-only t)
  (setq-local truncate-lines t)
  (setq-local scroll-conservatively 101)
  (setq-local scroll-margin 0)
  (add-hook 'kill-buffer-hook #'vtermrs--cleanup nil t))

;;; ============================================================
;;; Terminal Creation
;;; ============================================================

(defun vtermrs--cleanup ()
  "Clean up vtermrs resources."
  (vtermrs--cancel-render-timer)
  (when (and vtermrs--pipe-process (process-live-p vtermrs--pipe-process))
    (delete-process vtermrs--pipe-process))
  (when (and vtermrs--process (process-live-p vtermrs--process))
    (delete-process vtermrs--process)))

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
    (let* ((width (max (window-body-width) 80))
           (height (max (window-body-height) 24))
           (term (vtermrs--new height width vtermrs-max-scrollback nil nil nil nil nil)))
      (setq vtermrs--term term)
      (let ((proc (make-process
                   :name "vtermrs"
                   :buffer buf
                   :command (list shell)
                   :filter #'vtermrs--filter
                   :sentinel #'vtermrs--sentinel
                   :connection-type 'pty)))
        (setq vtermrs--process proc)
        (set-process-query-on-exit-flag proc nil)
        (set-process-window-size proc height width)))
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

(provide 'vtermrs)
;;; vtermrs.el ends here
