;;; vtermrs-compat.el --- Compatibility layer for vterm.el -*- lexical-binding: t; -*-

;; Author: emacs-vtermrs contributors
;; Version: 0.1.0
;; Package-Requires: ((emacs "27.1") (vtermrs "0.1.0"))
;; Keywords: terminals
;; URL: https://github.com/user/emacs-vtermrs

;;; Commentary:

;; This package provides a compatibility layer that allows vterm.el to use
;; the Rust-based vtermrs module as a drop-in replacement for the C module.
;;
;; Usage:
;;   (require 'vtermrs-compat)
;;   ;; Now vterm.el will use vtermrs-module.so instead of vterm-module.so
;;
;; This works by:
;; 1. Loading vtermrs-module.so (Rust)
;; 2. Creating aliases from vterm--* functions to vtermrs--* functions
;; 3. Providing vterm-module feature so vterm.el thinks the module is loaded
;;
;; Note: This is for users who want to use vterm.el's interface but with
;; the Rust backend. If you want to use vtermrs's native interface, use
;; vtermrs.el directly instead.

;;; Code:

(require 'vtermrs)

;;; ============================================================
;;; Module Function Aliases
;;; ============================================================

;; Core terminal functions
(defalias 'vterm--new 'vtermrs--new)
(defalias 'vterm--write-input 'vtermrs--write-input)
(defalias 'vterm--update 'vtermrs--update)
(defalias 'vterm--redraw 'vtermrs--redraw)
(defalias 'vterm--redraw-diff 'vtermrs--redraw-diff)
(defalias 'vterm--redraw-char-diff 'vtermrs--redraw-char-diff)
(defalias 'vterm--set-size 'vtermrs--set-size)
(defalias 'vterm--poll-events 'vtermrs--poll-events)
(defalias 'vterm--get-prerendered-frame 'vtermrs--get-prerendered-frame)

;; Stub functions (not implemented in Rust module but needed by vterm.el)
(defalias 'vterm--set-pty-name 'vtermrs--set-pty-name)
(defalias 'vterm--get-pwd-raw 'vtermrs--get-pwd-raw)
(defalias 'vterm--reset-point 'vtermrs--reset-point)
(defalias 'vterm--get-icrnl 'vtermrs--get-icrnl)

;;; ============================================================
;;; Elisp Function Aliases
;;; ============================================================

;; Functions called by the Rust module
(defalias 'vterm--flush-output 'vtermrs--flush-output)
(defalias 'vterm--invalidate 'vtermrs--invalidate)
(defalias 'vterm--get-color 'vtermrs--get-color)

;;; ============================================================
;;; Variable Aliases
;;; ============================================================

;; Backend selection (vterm.el doesn't have this, but we expose it)
(defvaralias 'vterm-backend 'vtermrs-backend)

;; Exit hook
(defvaralias 'vterm-exit-functions 'vtermrs-exit-functions)

;;; ============================================================
;;; Feature Provision
;;; ============================================================

;; Provide vterm-module feature so vterm.el thinks the module is loaded
;; This prevents vterm.el from trying to load vterm-module.so
(provide 'vterm-module)

;; Also provide vtermrs-compat
(provide 'vtermrs-compat)

;;; vtermrs-compat.el ends here
