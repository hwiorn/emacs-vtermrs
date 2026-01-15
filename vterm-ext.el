;;; vterm-ext.el --- Extensions for Rust-based vterm module -*- lexical-binding: t; -*-

;; This file provides extensions and overrides for the Rust vterm module.
;; Load this after vterm.el: (require 'vterm-ext)

(require 'vterm)

(declare-function vterm--set-channel "vterm-module")

(defvar-local vterm-ext--pipe-process nil
  "Pipe process for receiving async notifications from Rust module.")

(defun vterm-ext--send-key (key &optional shift meta ctrl accept-proc-output)
  "Send KEY to libvterm with immediate redraw."
  (deactivate-mark)
  (when vterm--term
    (let ((inhibit-read-only t))
      (vterm--update vterm--term key shift meta ctrl)
      ;; Force immediate redraw instead of relying on timer
      (vterm--redraw vterm--term))))

(defun vterm-ext--pipe-filter (_proc _output buf)
  "Filter function for pipe process. Triggers redraw when notified."
  (when (buffer-live-p buf)
    (with-current-buffer buf
      (when vterm--term
        (let ((inhibit-read-only t))
          (vterm--redraw vterm--term))))))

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

(defun vterm-ext--mode-hook ()
  "Hook to set up vterm-ext when vterm-mode is enabled."
  (vterm-ext--setup-channel))

(add-hook 'vterm-mode-hook #'vterm-ext--mode-hook)
(add-hook 'kill-buffer-hook #'vterm-ext--cleanup-channel nil t)

(advice-add 'vterm-send-key :override #'vterm-ext--send-key)

(provide 'vterm-ext)
;;; vterm-ext.el ends here
