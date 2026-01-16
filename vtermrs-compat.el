;;; vtermrs-compat.el --- vterm compatibility layer using vtermrs backend -*- lexical-binding: t; -*-

;; Author: emacs-vtermrs contributors
;; Version: 0.1.0
;; Package-Requires: ((emacs "27.1") (vtermrs "0.1.0"))
;; Keywords: terminals
;; URL: https://github.com/user/emacs-vtermrs

;;; Commentary:

;; Provides `vterm' command using the vtermrs Rust backend.
;; Can coexist with C vterm-module - this just overrides the `vterm' command.
;;
;; Usage:
;;   (require 'vtermrs-compat)
;;   (vterm)  ; runs vtermrs

;;; Code:

(require 'vtermrs)

;;;###autoload
(defun vterm (&optional arg)
  "Create a new terminal using vtermrs backend.
With prefix ARG, prompt for shell command."
  (interactive "P")
  (vtermrs arg))

(defalias 'vterm-mode 'vtermrs-mode)
(defalias 'vterm-send-key 'vtermrs-send-key)
(defalias 'vterm-send-string 'vtermrs-send-string)
(defalias 'vterm-send-return 'vtermrs-send-return)

(provide 'vtermrs-compat)

;;; vtermrs-compat.el ends here
