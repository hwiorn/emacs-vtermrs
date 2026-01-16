;;; vtermrs-compat.el --- vterm compatibility layer using vtermrs backend -*- lexical-binding: t; -*-

;; Author: emacs-vtermrs contributors
;; Version: 0.1.0
;; Package-Requires: ((emacs "27.1") (vtermrs "0.1.0"))
;; Keywords: terminals
;; URL: https://github.com/user/emacs-vtermrs

;;; Commentary:

;; Provides `vterm' command and `vterm-mode' using the vtermrs Rust backend.
;; No external vterm.el required.
;;
;; Usage:
;;   (require 'vtermrs-compat)
;;   (vterm)  ; or M-x vterm

;;; Code:

(when (and (featurep 'vterm-module)
           (not (featurep 'vtermrs)))
  (error "vtermrs-compat: C vterm-module already loaded. Cannot override with Rust backend"))

(require 'vtermrs)

;;; Module Function Aliases (vterm--* -> vtermrs--*)

(defalias 'vterm--new 'vtermrs--new)
(defalias 'vterm--write-input 'vtermrs--write-input)
(defalias 'vterm--update 'vtermrs--update)
(defalias 'vterm--redraw 'vtermrs--redraw)
(defalias 'vterm--redraw-diff 'vtermrs--redraw-diff)
(defalias 'vterm--redraw-char-diff 'vtermrs--redraw-char-diff)
(defalias 'vterm--set-size 'vtermrs--set-size)
(defalias 'vterm--poll-events 'vtermrs--poll-events)
(defalias 'vterm--get-prerendered-frame 'vtermrs--get-prerendered-frame)
(defalias 'vterm--set-pty-name 'vtermrs--set-pty-name)
(defalias 'vterm--get-pwd-raw 'vtermrs--get-pwd-raw)
(defalias 'vterm--reset-point 'vtermrs--reset-point)
(defalias 'vterm--get-icrnl 'vtermrs--get-icrnl)
(defalias 'vterm--flush-output 'vtermrs--flush-output)
(defalias 'vterm--invalidate 'vtermrs--invalidate)
(defalias 'vterm--get-color 'vtermrs--get-color)

;;; Variable Aliases

(defvaralias 'vterm-shell 'vtermrs-shell)
(defvaralias 'vterm-max-scrollback 'vtermrs-max-scrollback)
(defvaralias 'vterm-exit-functions 'vtermrs-exit-functions)

;;; Internal Variable Aliases

(defvaralias 'vterm--term 'vtermrs--term)
(defvaralias 'vterm--process 'vtermrs--process)

;;; Command Aliases

(defalias 'vterm 'vtermrs)
(defalias 'vterm-mode 'vtermrs-mode)
(defalias 'vterm-send-key 'vtermrs-send-key)
(defalias 'vterm-send-string 'vtermrs-send-string)
(defalias 'vterm-send-return 'vtermrs-send-return)

;;; Feature Provision

(provide 'vterm-module)
(provide 'vterm)
(provide 'vtermrs-compat)

;;; vtermrs-compat.el ends here
