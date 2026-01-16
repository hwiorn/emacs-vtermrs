;;; vterm-ext.el --- Extensions for Rust-based vterm module -*- lexical-binding: t; -*-

;; This file provides extensions and overrides for the Rust vterm module.
;; Load this after vterm.el: (require 'vterm-ext)

(require 'vterm)

(declare-function vterm--set-channel "vterm-module")
(declare-function vterm--redraw-force "vterm-module")

;;; ============================================================
;;; Configuration
;;; ============================================================

(defcustom vterm-ext-frame-rate 144
  "Maximum frame rate for terminal rendering.
Higher values give smoother updates but use more CPU.
Common values:
  - 144: High refresh rate monitors (default)
  - 60: Standard monitors
  - 30: Battery saving mode
  - 0: Disable frame coalescing (render immediately, not recommended)"
  :type 'integer
  :group 'vterm)

(defcustom vterm-ext-use-color-white-and-black nil
  "If non-nil, use vterm-color-black/white for buffer default colors.
When enabled, the vterm buffer uses vterm-color-black as background
and vterm-color-white as foreground, matching traditional terminal appearance.
When nil, uses Emacs default face colors."
  :type 'boolean
  :group 'vterm)

(defcustom vterm-ext-backend 'libvterm
  "Backend to use for terminal emulation.
Available backends:
  - `libvterm': Default backend using libvterm C library (most stable)
  - `termwiz': Pure Rust backend from WezTerm (experimental)
  - `ghostty': Ghostty-based backend (experimental, requires Zig)

Changing this variable only affects newly created vterm buffers.
Existing buffers will continue using their original backend."
  :type '(choice (const :tag "libvterm (default)" libvterm)
                 (const :tag "termwiz (experimental)" termwiz)
                 (const :tag "ghostty (experimental)" ghostty))
  :group 'vterm)

;;; ============================================================
;;; Internal Variables
;;; ============================================================

(defvar-local vterm-ext--pipe-process nil
  "Pipe process for receiving async notifications from Rust module.")

(defvar-local vterm-ext--render-timer nil
  "Timer for coalesced rendering.")

(defvar-local vterm-ext--render-pending nil
  "Non-nil when a render is pending.")

(defvar-local vterm-ext--last-render-time 0
  "Time of last render (float-time).")

;;; ============================================================
;;; Frame Coalescing - Batch rapid renders into single frame
;;; ============================================================

(defun vterm-ext--frame-interval ()
  "Return frame interval in seconds, or nil if coalescing disabled."
  (when (> vterm-ext-frame-rate 0)
    (/ 1.0 vterm-ext-frame-rate)))

(defun vterm-ext--do-render ()
  "Execute pending render."
  (setq vterm-ext--render-timer nil)
  (when (and vterm-ext--render-pending
             vterm--term
             (buffer-live-p (current-buffer)))
    (setq vterm-ext--render-pending nil
          vterm-ext--last-render-time (float-time))
    (let ((inhibit-read-only t))
      (vterm--redraw vterm--term))))

(defun vterm-ext--schedule-render ()
  "Schedule a render, coalescing rapid updates.
This is the core of frame coalescing - multiple rapid invalidations
are batched into a single render at the configured frame rate."
  (setq vterm-ext--render-pending t)
  (let ((interval (vterm-ext--frame-interval)))
    (cond
     ((null interval)
      (vterm-ext--do-render))
     (vterm-ext--render-timer
      nil)
     (t
      (let* ((elapsed (- (float-time) vterm-ext--last-render-time))
             (delay (max 0 (- interval elapsed))))
        (setq vterm-ext--render-timer
              (run-at-time delay nil
                           (lambda ()
                             (when (buffer-live-p (current-buffer))
                               (with-current-buffer (current-buffer)
                                 (vterm-ext--do-render)))))))))))

(defun vterm-ext--cancel-render-timer ()
  "Cancel pending render timer."
  (when vterm-ext--render-timer
    (cancel-timer vterm-ext--render-timer)
    (setq vterm-ext--render-timer nil)))

;;; ============================================================
;;; Overridden vterm.el Functions
;;; ============================================================

(defun vterm-ext--send-key (key &optional shift meta ctrl accept-proc-output)
  "Send KEY to libvterm with immediate process output handling.
This overrides `vterm-send-key' to add `accept-process-output' call
which ensures shell responses are processed immediately after key input."
  (deactivate-mark)
  (when vterm--term
    (let ((inhibit-read-only t))
      (vterm--update vterm--term key shift meta ctrl)
      (when vterm--process
        (accept-process-output vterm--process 0 nil t))
      (setq vterm--redraw-immediately t))))

(defun vterm-ext--invalidate ()
  "Redraw terminal with frame coalescing.
This overrides `vterm--invalidate' to use frame coalescing instead of
the original timer-based approach. Frame coalescing batches multiple
rapid updates into a single render at the configured frame rate."
  (when vterm--term
    (vterm-ext--schedule-render)))

(defun vterm-ext--filter (process input)
  "Process filter for vterm with frame coalescing.
This overrides `vterm--filter' to use our frame coalescing system."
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
        (when vterm--undecoded-bytes
          (setq input (concat vterm--undecoded-bytes input))
          (setq vterm--undecoded-bytes nil)
          (setq str-length (length input)))
        (while (< i str-length)
          (setq funny (string-match vterm-control-seq-regexp input i))
          (let ((ctl-end (if funny (match-end 0)
                           (setq funny (string-match vterm-control-seq-prefix-regexp input i))
                           (if funny
                               (setq vterm--undecoded-bytes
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
                    (setq vterm--undecoded-bytes
                          (substring decoded-substring (- partial)))
                    (setq decoded-substring
                          (substring decoded-substring 0 (- partial)))
                    (cl-decf str-length partial)
                    (cl-decf funny partial))))
              (ignore-errors (vterm--write-input vterm--term decoded-substring))
              (setq i funny))
            (when (<= ctl-end str-length)
              (ignore-errors (vterm--write-input vterm--term (substring input i ctl-end))))
            (setq i ctl-end)))
        (vterm--update vterm--term)))))

;;; ============================================================
;;; Channel Setup (Emacs 28+)
;;; ============================================================

(defun vterm-ext--pipe-filter (_proc _output buf)
  "Filter function for pipe process. Triggers coalesced redraw when notified."
  (when (buffer-live-p buf)
    (with-current-buffer buf
      (when vterm--term
        (vterm-ext--schedule-render)))))

(defun vterm-ext--setup-channel ()
  "Set up the pipe channel for async notifications from Rust module."
  (when (and vterm--term
             (fboundp 'vterm--set-channel)
             (>= emacs-major-version 28))
    (condition-case err
        (let* ((buf (current-buffer))
               (pipe (make-pipe-process
                      :name (format "vterm-pipe-%s" (buffer-name))
                      :filter (lambda (proc output)
                                (vterm-ext--pipe-filter proc output buf))
                      :sentinel #'ignore
                      :noquery t)))
          (setq vterm-ext--pipe-process pipe)
          (vterm--set-channel vterm--term pipe))
      (error (message "vterm-ext: Failed to setup channel: %s" err)))))

(defun vterm-ext--cleanup-channel ()
  "Clean up the pipe channel."
  (when (and vterm-ext--pipe-process
             (process-live-p vterm-ext--pipe-process))
    (delete-process vterm-ext--pipe-process))
  (setq vterm-ext--pipe-process nil))

;;; ============================================================
;;; Buffer Face Setup
;;; ============================================================

(defun vterm-ext--setup-buffer-face ()
  "Set up buffer face to match terminal default colors.
When `vterm-ext-use-color-white-and-black' is non-nil, uses vterm-color-black
background and vterm-color-white foreground for traditional terminal appearance."
  (when vterm-ext-use-color-white-and-black
    (let ((bg (or (face-background 'vterm-color-black nil 'default) "#000000"))
          (fg (or (face-foreground 'vterm-color-white nil 'default) "#F0F0F0")))
      (face-remap-add-relative 'default
                               :background bg
                               :foreground fg))))

;;; ============================================================
;;; Public API
;;; ============================================================

(defun vterm-ext-get-backend ()
  "Return the current backend symbol."
  vterm-ext-backend)

(defun vterm-ext-set-backend (backend)
  "Set the backend for new vterm buffers.
BACKEND should be one of: `libvterm', `termwiz', `ghostty'."
  (interactive
   (list (intern (completing-read "Backend: "
                                  '("libvterm" "termwiz" "ghostty")
                                  nil t))))
  (setq vterm-ext-backend backend)
  (message "vterm backend set to: %s (affects new buffers only)" backend))

(defun vterm-ext-set-frame-rate (fps)
  "Set the frame rate for terminal rendering.
FPS should be a positive integer (e.g., 30, 60, 144) or 0 to disable."
  (interactive "nFrame rate (0 to disable): ")
  (setq vterm-ext-frame-rate fps)
  (message "vterm frame rate set to: %d fps" fps))

;;; ============================================================
;;; Mode Hook
;;; ============================================================

(defun vterm-ext--mode-hook ()
  "Hook to set up vterm-ext when vterm-mode is enabled."
  (vterm-ext--setup-channel)
  (vterm-ext--setup-buffer-face))

;;; ============================================================
;;; Initialization - Override vterm.el functions
;;; ============================================================

(add-hook 'vterm-mode-hook #'vterm-ext--mode-hook)
(add-hook 'kill-buffer-hook #'vterm-ext--cleanup-channel nil t)
(add-hook 'kill-buffer-hook #'vterm-ext--cancel-render-timer nil t)

(advice-add 'vterm-send-key :override #'vterm-ext--send-key)
(advice-add 'vterm--invalidate :override #'vterm-ext--invalidate)
(advice-add 'vterm--filter :override #'vterm-ext--filter)

(provide 'vterm-ext)
;;; vterm-ext.el ends here
